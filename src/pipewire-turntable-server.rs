mod airplay;
mod avahi;
mod bluetooth;
mod icons;
mod pcm;

use axum::{
    extract::{FromRef, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response, Html},
    routing::get,
    Router,
};
use bytes::Bytes;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use tracing::{info, warn, error};
use pcm::{PcmFormat, PcmTap, SampleFormat};

const BUFFER_SIZE_MB: usize = 5;
const BUFFER_SIZE_BYTES: usize = BUFFER_SIZE_MB * 1024 * 1024;
const MAX_CHUNKS: usize = (BUFFER_SIZE_BYTES / CHUNK_SIZE) + 256; // ~1280 + extra headroom
const PREBUFFER_PERCENT: f32 = 0.60; // 60% - ~3MB, ~17 seconds
const PREBUFFER_CHUNKS: usize = (MAX_CHUNKS as f32 * PREBUFFER_PERCENT) as usize; // ~768 chunks
const CHUNK_SIZE: usize = 4096; // Match Python working version
const SERVER_PORT: u16 = 80;

/// Optional preferred Bluetooth source (`BLUETOOTH_MAC`). Without it, audio
/// comes from whichever paired device is connected.
fn get_target_device() -> Option<String> {
    std::env::var("BLUETOOTH_MAC").ok().filter(|m| !m.trim().is_empty())
}

/// High-performance ring buffer for audio data
#[derive(Clone)]
struct AudioBuffer {
    buffer: Arc<RwLock<VecDeque<Bytes>>>,
    stats: Arc<RwLock<BufferStats>>,
    prebuffer_semaphore: Arc<Semaphore>,
}

#[derive(Debug, Clone, Default)]
struct BufferStats {
    current_size: usize,
    bytes_written: u64,
    bytes_read: u64,
    chunks_written: u64,
    chunks_read: u64,
    is_prebuffered: bool,
}

impl AudioBuffer {
    fn new() -> Self {
        Self {
            buffer: Arc::new(RwLock::new(VecDeque::with_capacity(MAX_CHUNKS))),
            stats: Arc::new(RwLock::new(BufferStats::default())),
            prebuffer_semaphore: Arc::new(Semaphore::new(0)),
        }
    }

    async fn put(&self, data: Bytes) {
        let data_len = data.len();
        
        let mut buffer = self.buffer.write().await;
        let mut stats = self.stats.write().await;
        
        // Enforce hard limit on number of chunks
        while buffer.len() >= MAX_CHUNKS {
            if let Some(old_data) = buffer.pop_front() {
                stats.current_size -= old_data.len();
            }
        }
        
        buffer.push_back(data);
        stats.current_size += data_len;
        stats.bytes_written += data_len as u64;
        stats.chunks_written += 1;

        // Signal prebuffer complete when we reach chunk threshold
        if buffer.len() >= PREBUFFER_CHUNKS {
            if !stats.is_prebuffered {
                stats.is_prebuffered = true;
                self.prebuffer_semaphore.add_permits(1000); // Allow many waiters
            }
        } else {
            // Reset flag when buffer drops below threshold
            if stats.is_prebuffered {
                stats.is_prebuffered = false;
            }
        }
    }

    async fn get(&self) -> Option<Bytes> {
        let mut buffer = self.buffer.write().await;
        let mut stats = self.stats.write().await;
        
        if let Some(data) = buffer.pop_front() {
            stats.current_size -= data.len();
            stats.bytes_read += data.len() as u64;
            stats.chunks_read += 1;
            
            // Reset prebuffer flag when empty
            if buffer.is_empty() {
                stats.is_prebuffered = false;
            }
            
            Some(data)
        } else {
            // Reset prebuffer when empty
            stats.is_prebuffered = false;
            None
        }
    }

    async fn wait_for_prebuffer(&self, timeout: Duration) -> bool {
        tokio::time::timeout(timeout, self.prebuffer_semaphore.acquire())
            .await
            .is_ok()
    }

    async fn get_stats(&self) -> BufferStats {
        self.stats.read().await.clone()
    }

    async fn get_fill_percentage(&self) -> f32 {
        let stats = self.stats.read().await;
        if BUFFER_SIZE_BYTES == 0 {
            0.0
        } else {
            (stats.current_size as f32 / BUFFER_SIZE_BYTES as f32) * 100.0
        }
    }
}

/// Shared state for the HTTP handlers.
#[derive(Clone)]
struct AppState {
    buffer: AudioBuffer,
    tap: Arc<PcmTap>,
}

impl FromRef<AppState> for AudioBuffer {
    fn from_ref(state: &AppState) -> Self {
        state.buffer.clone()
    }
}

impl FromRef<AppState> for Arc<PcmTap> {
    fn from_ref(state: &AppState) -> Self {
        state.tap.clone()
    }
}

/// Streaming WAV header (unknown length) for the capture's PCM format.
fn wav_header(format: PcmFormat) -> Vec<u8> {
    let channels = format.channels as u16;
    let container_bytes = format.sample_format.bytes_per_sample() as u16;
    let block_align = channels * container_bytes;
    let byte_rate = format.sample_rate * block_align as u32;
    // WAV can't describe 24-in-32 without WAVE_FORMAT_EXTENSIBLE; call it 32-bit.
    let bits = if format.sample_format == SampleFormat::S24Le { 32 } else { format.sample_format.wav_bits() };

    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&u32::MAX.to_le_bytes()); // File size (unknown)
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&format.sample_rate.to_le_bytes());
    h.extend_from_slice(&byte_rate.to_le_bytes());
    h.extend_from_slice(&block_align.to_le_bytes());
    h.extend_from_slice(&bits.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&u32::MAX.to_le_bytes()); // Data size (unknown)
    h
}

/// Stream audio endpoint
async fn stream_audio(State(buffer): State<AudioBuffer>, State(tap): State<Arc<PcmTap>>) -> Response {
    let start_time = Instant::now();
    info!("New client connected for streaming");

    // Wait for prebuffer
    info!("Waiting for audio buffer to fill...");
    if !buffer.wait_for_prebuffer(Duration::from_secs(10)).await {
        warn!("Timeout waiting for buffer, starting anyway");
    }

    let audio_stream = async_stream::stream! {
        // Send WAV header first
        yield Ok::<_, std::io::Error>(Bytes::from(wav_header(tap.format())));

        let mut chunk_count = 0u64;
        let mut empty_count = 0u32;
        let mut last_log = Instant::now();
        let mut last_activity = Instant::now();

        loop {
            // Disconnect detection: if we've been waiting too long, assume client is gone
            if last_activity.elapsed() > Duration::from_secs(30) {
                warn!("⚠️  No activity for 30s, assuming client disconnected");
                break;
            }

            if let Some(data) = buffer.get().await {
                yield Ok(data);
                chunk_count += 1;
                empty_count = 0;
                last_activity = Instant::now();

                // Log every 100 chunks or every 5 seconds
                if chunk_count % 100 == 0 || last_log.elapsed() > Duration::from_secs(5) {
                    let stats = buffer.get_stats().await;
                    let fill = buffer.get_fill_percentage().await;
                    let actual_chunks = {
                        let b = buffer.buffer.read().await;
                        b.len()
                    };
                    info!(
                        "🔊 Streaming | Buffer: {:.1}% ({:.1}MB) | Sent: {} | In buffer: {}/{}",
                        fill,
                        stats.current_size as f32 / (1024.0 * 1024.0),
                        chunk_count,
                        actual_chunks,
                        MAX_CHUNKS
                    );
                    last_log = Instant::now();
                }
            } else {
                // Buffer empty - wait for refill
                empty_count += 1;
                if empty_count == 1 {
                    warn!("⚠️  Buffer empty, waiting to refill...");
                }
                
                if !buffer.wait_for_prebuffer(Duration::from_secs(10)).await {
                    warn!("⚠️  Buffer refill timeout");
                }
                
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }

        // Log when stream ends
        let duration = start_time.elapsed();
        info!(
            "🔌 Client disconnected after {:.1}s ({} chunks sent, {:.1}MB)",
            duration.as_secs_f64(),
            chunk_count,
            (chunk_count * CHUNK_SIZE as u64) as f32 / (1024.0 * 1024.0)
        );
    };

    let body = axum::body::Body::from_stream(audio_stream);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "audio/wav")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .unwrap()
}

    

/// Status endpoint
async fn status(State(buffer): State<AudioBuffer>) -> impl IntoResponse {
    let stats = buffer.get_stats().await;
    let fill_pct = buffer.get_fill_percentage().await;
    
    // Get actual buffer length
    let actual_chunks = {
        let buffer = buffer.buffer.read().await;
        buffer.len()
    };
    
    let status = serde_json::json!({
        "buffer_fill_percentage": fill_pct,
        "buffer_size_mb": stats.current_size as f32 / (1024.0 * 1024.0),
        "max_buffer_mb": BUFFER_SIZE_MB,
        "chunks_in_buffer": actual_chunks,
        "max_chunks": MAX_CHUNKS,
        "total_bytes_written": stats.bytes_written,
        "total_bytes_read": stats.bytes_read,
        "total_chunks_written": stats.chunks_written,
        "total_chunks_read": stats.chunks_read,
        "prebuffered": stats.is_prebuffered,
        "server": "running"
    });
    (StatusCode::OK, axum::Json(status))
}

/// Info endpoint
async fn info(State(buffer): State<AudioBuffer>) -> Html<String> {
    let stats = buffer.get_stats().await;
    let fill_pct = buffer.get_fill_percentage().await;
    let actual_chunks = {
        let buf = buffer.buffer.read().await;
        buf.len()
    };
    
    let html = format!(
        r#"
        <html><body>
        <h2>🎵 BlueALSA Bluetooth Turntable Audio Server (Rust)</h2>
        <p><a href="/">← AirPlay controls</a></p>
        <p><strong>Stream URL:</strong> http://[server-ip]:{}/stream</p>
        <p><strong>Status:</strong> <a href="/status">/status</a></p>
        <p><strong>Buffer Fill:</strong> {:.1}% ({:.2}MB / {}MB)</p>
        <p><strong>Chunks in Buffer:</strong> {} / {}</p>
        <p><strong>Total Data:</strong> Written: {:.1}MB, Read: {:.1}MB</p>
        <p><strong>Features:</strong></p>
        <ul>
            <li>✅ {}MB Audio Buffer</li>
            <li>✅ BlueALSA Bluetooth Audio</li>
            <li>✅ Zero-Copy Streaming</li>
            <li>✅ Async I/O (Tokio)</li>
            <li>✅ Multiple Client Support</li>
        </ul>
        <p><strong>Configuration:</strong></p>
        <ul>
            <li>Pair turntables from the control page at <a href="/">/</a></li>
            <li>Otherwise auto-discovers first A2DP Bluetooth source</li>
        </ul>
        </body></html>
        "#,
        SERVER_PORT,
        fill_pct,
        stats.current_size as f32 / (1024.0 * 1024.0),
        BUFFER_SIZE_MB,
        actual_chunks,
        MAX_CHUNKS,
        stats.bytes_written as f32 / (1024.0 * 1024.0),
        stats.bytes_read as f32 / (1024.0 * 1024.0),
        BUFFER_SIZE_MB
    );

    Html(html)
}

/// Audio capture task: reads PCM from BlueALSA and feeds the HTTP buffer and
/// the AirPlay output.
async fn audio_capture_task(buffer: AudioBuffer, tap: Arc<PcmTap>) {
    info!("🎤 Starting BlueALSA audio capture...");

    let mut waiting = false;
    loop {
        match start_bluealsa_capture(&buffer, &tap).await {
            Ok(Capture::Ended) => {
                waiting = false;
                warn!("Audio capture ended, restarting in 2s...");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Ok(Capture::NoSource) => {
                if !waiting {
                    info!("⏳ Waiting for a Bluetooth audio source (turn on or pair the turntable)");
                    waiting = true;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => {
                waiting = false;
                error!("❌ Audio capture error: {}, restarting in 5s...", e);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

enum Capture {
    /// The capture ran and then the stream ended.
    Ended,
    /// No Bluetooth audio source is connected.
    NoSource,
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The BlueALSA control CLI: `BLUEALSA_CLI`, else `bluealsa-cli` (BlueALSA ≤ 4.0)
/// or `bluealsactl` (4.1+), whichever is on PATH.
fn bluealsa_cli() -> String {
    if let Ok(cli) = std::env::var("BLUEALSA_CLI") {
        return cli;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for name in ["bluealsa-cli", "bluealsactl"] {
        if std::env::split_paths(&path).any(|dir| dir.join(name).is_file()) {
            return name.to_string();
        }
    }
    "bluealsa-cli".to_string()
}

/// D-Bus path of the A2DP capture PCM of a connected source: the one for
/// `BLUETOOTH_MAC` if that is connected, otherwise the first one.
async fn find_a2dp_pcm(cli: &str) -> Result<Option<String>, BoxError> {
    let output = tokio::process::Command::new(cli).arg("list-pcms").output().await?;
    Ok(pick_a2dp_pcm(&String::from_utf8_lossy(&output.stdout), get_target_device().as_deref()))
}

fn pick_a2dp_pcm(list: &str, preferred: Option<&str>) -> Option<String> {
    let sources: Vec<&str> = list.lines().map(str::trim).filter(|l| l.ends_with("/a2dpsnk/source")).collect();
    let wanted = preferred.map(|m| format!("/dev_{}/", m.trim().replace(':', "_")));
    wanted
        .and_then(|w| sources.iter().find(|p| p.to_ascii_uppercase().contains(&w.to_ascii_uppercase())))
        .or(sources.first())
        .map(|p| p.to_string())
}

/// Bluetooth address from a BlueALSA PCM path (`.../dev_F4_04_..._B9/a2dpsnk/source`).
fn pcm_address(path: &str) -> Option<String> {
    let dev = path.split('/').find_map(|p| p.strip_prefix("dev_"))?;
    Some(dev.replace('_', ":"))
}

/// Parse `bluealsa-cli info` output for the PCM's format.
fn parse_pcm_info(info: &str) -> Option<PcmFormat> {
    let mut format = PcmFormat::default();
    let mut found = false;
    for line in info.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let first_number = || value.split_whitespace().next().and_then(|v| v.parse::<u32>().ok());
        match key.trim() {
            "Format" => {
                format.sample_format = SampleFormat::parse(value)?;
                found = true;
            }
            "Channels" => format.channels = first_number()? as u8,
            "Sampling" | "Rate" => format.sample_rate = first_number()?,
            _ => {}
        }
    }
    found.then_some(format)
}

/// Optional override for development: a shell command that writes raw PCM in
/// the format given by `CAPTURE_FORMAT` (default S16_LE), `CAPTURE_RATE` and
/// `CAPTURE_CHANNELS`, e.g. `ffmpeg -re -i song.flac -f s16le -ar 44100 -ac 2 -`.
fn capture_override() -> Option<(String, PcmFormat)> {
    let cmd = std::env::var("CAPTURE_CMD").ok()?;
    let mut format = PcmFormat::default();
    if let Some(f) = std::env::var("CAPTURE_FORMAT").ok().and_then(|f| SampleFormat::parse(&f)) {
        format.sample_format = f;
    }
    if let Some(r) = std::env::var("CAPTURE_RATE").ok().and_then(|r| r.parse().ok()) {
        format.sample_rate = r;
    }
    if let Some(c) = std::env::var("CAPTURE_CHANNELS").ok().and_then(|c| c.parse().ok()) {
        format.channels = c;
    }
    Some((cmd, format))
}

async fn start_bluealsa_capture(buffer: &AudioBuffer, tap: &PcmTap) -> Result<Capture, BoxError> {
    use tokio::process::Command;
    use tokio::io::AsyncReadExt;

    let mut command;
    if let Some((cmd, format)) = capture_override() {
        info!("📡 Capturing from CAPTURE_CMD: {} ({:?})", cmd, format);
        tap.set_format(format);
        command = Command::new("sh");
        command.args(["-c", &cmd]);
    } else {
        let cli = bluealsa_cli();
        let Some(pcm_path) = find_a2dp_pcm(&cli).await? else {
            tap.set_source(None);
            return Ok(Capture::NoSource);
        };
        info!("📡 Opening BlueALSA PCM: {}", pcm_path);
        tap.set_source(pcm_address(&pcm_path));

        let info_out = Command::new(&cli).args(["info", &pcm_path]).output().await?;
        let format = match parse_pcm_info(&String::from_utf8_lossy(&info_out.stdout)) {
            Some(f) => f,
            None => {
                warn!("Couldn't read PCM format from `{} info`, assuming 16-bit 44.1 kHz stereo", cli);
                PcmFormat::default()
            }
        };
        info!(
            "🎚️  Format: {:?}, {} Hz, {} ch",
            format.sample_format, format.sample_rate, format.channels
        );
        tap.set_format(format);
        command = Command::new(&cli);
        command.args(["open", &pcm_path]);
    }

    let mut child = command
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    let mut stdout = child.stdout.take()
        .ok_or("Failed to get stdout")?;

    info!("📡 Audio capture started, filling buffer...");

    let mut chunk_buf = vec![0u8; CHUNK_SIZE];
    let mut chunk_count = 0u64;
    let mut last_log = Instant::now();

    loop {
        match stdout.read(&mut chunk_buf).await {
            Ok(n) if n > 0 => {
                tap.push(&chunk_buf[..n]);
                buffer.put(Bytes::copy_from_slice(&chunk_buf[..n])).await;
                chunk_count += 1;

                if last_log.elapsed() > Duration::from_secs(10) {
                    let stats = buffer.get_stats().await;
                    let fill = buffer.get_fill_percentage().await;
                    let level = tap.meter.level_dbfs()
                        .map(|db| format!("{:.0} dBFS", db))
                        .unwrap_or_else(|| "-".into());
                    info!(
                        "🔊 Capture | Level: {} | HTTP buffer: {:.1}% ({:.1}MB) | Chunks: {}",
                        level,
                        fill,
                        stats.current_size as f32 / (1024.0 * 1024.0),
                        chunk_count,
                    );
                    last_log = Instant::now();
                }
            }
            Ok(_) => {
                warn!("Audio stream ended");
                break;
            }
            Err(e) => {
                error!("Read error: {}", e);
                break;
            }
        }
    }

    let _ = child.kill().await;
    tap.set_source(None);
    Ok(Capture::Ended)
}

/// Control page: AirPlay speakers, volume, status.
async fn control_page() -> Html<&'static str> {
    Html(include_str!("control.html"))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing. RUST_LOG sets the level; the AirPlay library's
    // per-packet timing logs and mDNS chatter stay quiet unless RUST_LOG
    // names those crates explicitly.
    let mut filter = std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into());
    for (krate, level) in [
        ("airplay_audio", "error"),
        ("airplay_timing", "warn"),
        ("airplay_discovery", "error"),
        ("mdns_sd", "error"),
    ] {
        if !filter.contains(krate) {
            filter.push_str(&format!(",{krate}={level}"));
        }
    }
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
        .with_target(false)
        .with_thread_ids(false)
        .with_level(true)
        .init();

    info!("🎵 airvinyl: Bluetooth turntable → AirPlay 2 + HTTP");
    info!("============================================================");

    let airplay_config = airplay::Config::from_env();
    let tap = PcmTap::new(airplay_config.silence_dbfs);

    // Create shared audio buffer
    let audio_buffer = AudioBuffer::new();

    // Start audio capture task
    let capture_buffer = audio_buffer.clone();
    let capture_tap = tap.clone();
    tokio::spawn(async move {
        audio_capture_task(capture_buffer, capture_tap).await;
    });

    // Start AirPlay output
    let airplay_enabled = std::env::var("AIRPLAY_DISABLED").map(|v| v != "1" && v != "true").unwrap_or(true);
    let airplay_routes = if airplay_enabled {
        let handle = airplay::spawn(airplay_config, tap.clone())?;
        airplay::router(handle)
    } else {
        info!("AirPlay output disabled by AIRPLAY_DISABLED");
        Router::new()
    };

    let bluetooth_routes = bluetooth::router(bluetooth::spawn(tap.clone()));
    let state = AppState { buffer: audio_buffer.clone(), tap };

    // Build HTTP router
    let app = Router::new()
        .route("/", get(control_page))
        .route("/info", get(info))
        .route("/stream", get(stream_audio))
        .route("/stream.wav", get(stream_audio))
        .route("/status", get(status))
        .with_state(state)
        .merge(airplay_routes)
        .merge(bluetooth_routes)
        .merge(icons::router());

    // Start HTTP server
    let port: u16 = std::env::var("HTTP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(SERVER_PORT);
    let addr = format!("0.0.0.0:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    info!("🌐 HTTP server on port {}", port);
    info!("🎛️  Controls:   http://[server-ip]:{}/", port);
    info!("📱 Stream URL: http://[server-ip]:{}/stream", port);

    if let Some(mac) = get_target_device() {
        info!("🎯 Preferring Bluetooth device {} when it's connected", mac);
    } else {
        info!("🔍 Capturing from whichever paired Bluetooth source connects");
    }

    info!("");
    info!("🎧 Server is ready!");
    info!("   Press Ctrl+C to stop");

    // Setup signal handling
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut tx_opt = Some(tx);

    ctrlc::set_handler(move || {
        if let Some(tx) = tx_opt.take() {
            let _ = tx.send(());
        }
    })?;

    // Run server with graceful shutdown
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            rx.await.ok();
            info!("🛑 Shutting down gracefully...");
        })
        .await?;

    info!("✅ Shutdown complete");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluealsa_info() {
        let info = "Device: /org/bluealsa/hci0/dev_AA_BB/a2dpsnk/source\n\
                    Transport: A2DP-sink\nMode: source\nFormat: S24_LE\nChannels: 2\nSampling: 48000 Hz\n";
        let f = parse_pcm_info(info).unwrap();
        assert_eq!(f.sample_format, SampleFormat::S24Le);
        assert_eq!(f.sample_rate, 48_000);
        assert_eq!(f.channels, 2);

        let newer = "Format: S16_LE\nChannels: 2\nRate: 44100 Hz\n";
        assert_eq!(parse_pcm_info(newer).unwrap().sample_rate, 44_100);
        assert!(parse_pcm_info("garbage").is_none());
    }

    #[test]
    fn picks_preferred_pcm_when_connected() {
        let list = "/org/bluealsa/hci0/dev_11_22_33_44_55_66/a2dpsnk/source\n\
                    /org/bluealsa/hci0/dev_F4_04_4C_1A_E5_B9/a2dpsnk/source\n\
                    /org/bluealsa/hci0/dev_F4_04_4C_1A_E5_B9/a2dpsrc/sink\n";
        let first = "/org/bluealsa/hci0/dev_11_22_33_44_55_66/a2dpsnk/source";
        let tt = "/org/bluealsa/hci0/dev_F4_04_4C_1A_E5_B9/a2dpsnk/source";
        assert_eq!(pick_a2dp_pcm(list, None).as_deref(), Some(first));
        assert_eq!(pick_a2dp_pcm(list, Some("f4:04:4c:1a:e5:b9")).as_deref(), Some(tt));
        assert_eq!(pick_a2dp_pcm(list, Some("AA:AA:AA:AA:AA:AA")).as_deref(), Some(first));
        assert_eq!(pick_a2dp_pcm("", None), None);
        assert_eq!(pcm_address(tt).as_deref(), Some("F4:04:4C:1A:E5:B9"));
    }

    #[test]
    fn wav_header_matches_format() {
        let h = wav_header(PcmFormat::default());
        assert_eq!(h.len(), 44);
        assert_eq!(&h[24..28], &44_100u32.to_le_bytes());
        assert_eq!(&h[28..32], &176_400u32.to_le_bytes());
        assert_eq!(&h[34..36], &16u16.to_le_bytes());
    }
}
