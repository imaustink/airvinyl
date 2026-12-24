//! PCM plumbing between the Bluetooth capture and the AirPlay sender.
//!
//! The capture task reads raw bytes from BlueALSA. [`PcmTap`] turns those
//! bytes into interleaved `i16` frames, measures the signal level (used for
//! needle-drop / needle-lift detection) and forwards frames to the AirPlay
//! stream when one is running.

use airplay_client::{LiveAudioDecoder, LivePcmFrame};
use crossbeam_channel::{bounded, Receiver, Sender};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, info};

/// Sample format of the bytes coming out of BlueALSA.
#[allow(clippy::enum_variant_names)] // Named after ALSA's S16_LE etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    S16Le,
    /// 24-bit samples in a 4-byte little-endian container.
    S24Le,
    S32Le,
}

impl SampleFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "S16_LE" => Some(Self::S16Le),
            "S24_LE" => Some(Self::S24Le),
            "S32_LE" => Some(Self::S32Le),
            _ => None,
        }
    }

    pub fn bytes_per_sample(self) -> usize {
        match self {
            Self::S16Le => 2,
            Self::S24Le | Self::S32Le => 4,
        }
    }

    fn to_i16(self, b: &[u8]) -> i16 {
        match self {
            Self::S16Le => i16::from_le_bytes([b[0], b[1]]),
            // 24 significant bits in the low 3 bytes; keep the top 16.
            Self::S24Le => i16::from_le_bytes([b[1], b[2]]),
            Self::S32Le => i16::from_le_bytes([b[2], b[3]]),
        }
    }
}

/// Stream format of the current capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub sample_format: SampleFormat,
    pub sample_rate: u32,
    pub channels: u8,
}

impl Default for PcmFormat {
    fn default() -> Self {
        Self { sample_format: SampleFormat::S16Le, sample_rate: 44_100, channels: 2 }
    }
}

impl PcmFormat {
    pub fn frame_bytes(&self) -> usize {
        self.sample_format.bytes_per_sample() * self.channels as usize
    }
}

/// Signal level meter shared between the capture task and the AirPlay supervisor.
pub struct SignalMeter {
    started: Instant,
    /// Latest chunk level in dBFS, stored as `f32` bits.
    level_dbfs: AtomicU32,
    /// Milliseconds since `started` at which the last chunk arrived (0 = never).
    last_chunk_ms: AtomicU64,
    /// Milliseconds since `started` at which the level was last above the threshold.
    last_loud_ms: AtomicU64,
    threshold_dbfs: f32,
}

impl SignalMeter {
    pub fn new(threshold_dbfs: f32) -> Self {
        Self {
            started: Instant::now(),
            level_dbfs: AtomicU32::new((-120.0f32).to_bits()),
            last_chunk_ms: AtomicU64::new(0),
            last_loud_ms: AtomicU64::new(0),
            threshold_dbfs,
        }
    }

    fn now_ms(&self) -> u64 {
        // +1 so that 0 can mean "never".
        self.started.elapsed().as_millis() as u64 + 1
    }

    fn record(&self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        let dbfs = rms_dbfs(samples);
        let now = self.now_ms();
        self.level_dbfs.store(dbfs.to_bits(), Ordering::Relaxed);
        self.last_chunk_ms.store(now, Ordering::Relaxed);
        if dbfs > self.threshold_dbfs {
            self.last_loud_ms.store(now, Ordering::Relaxed);
        }
    }

    /// Current level in dBFS, or `None` if no audio arrived in the last 2 s.
    pub fn level_dbfs(&self) -> Option<f32> {
        let last = self.last_chunk_ms.load(Ordering::Relaxed);
        if last == 0 || self.now_ms().saturating_sub(last) > 2_000 {
            return None;
        }
        Some(f32::from_bits(self.level_dbfs.load(Ordering::Relaxed)))
    }

    /// How long the input has been below the threshold (or absent).
    /// `None` if it has never been above it.
    pub fn quiet_for(&self) -> Option<Duration> {
        let last = self.last_loud_ms.load(Ordering::Relaxed);
        if last == 0 {
            return None;
        }
        Some(Duration::from_millis(self.now_ms().saturating_sub(last)))
    }

    /// True if music was playing within the last two seconds.
    pub fn is_active(&self) -> bool {
        self.quiet_for().is_some_and(|d| d < Duration::from_secs(2))
    }

    pub fn threshold_dbfs(&self) -> f32 {
        self.threshold_dbfs
    }
}

/// RMS level of interleaved samples in dBFS.
pub fn rms_dbfs(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return -120.0;
    }
    let sum: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    let rms = (sum / samples.len() as f64).sqrt() / 32768.0;
    if rms <= 1e-6 {
        -120.0
    } else {
        (20.0 * rms.log10()) as f32
    }
}

/// How much audio to collect before handing it to the AirPlay stream.
///
/// BlueALSA returns small reads (~3 ms). The stream's queue holds a fixed
/// number of frames, not a fixed duration, so sending each read on its own
/// left only ~0.2 s of slack before audio was dropped.
pub const SEND_CHUNK: Duration = Duration::from_millis(20);

/// Room in the queue between capture and the AirPlay stream, in `SEND_CHUNK`s
/// (2 s). It fills up while a Wi-Fi stall blocks the sender.
const QUEUE_CHUNKS: usize = 100;

/// How much of the newest audio to keep while the speakers get ready, in
/// `SEND_CHUNK`s (1.2 s). Whatever is queued when the stream starts stays as
/// delay for the whole session, and takes up room meant for stalls. The
/// streamer needs 1 s to start.
const PREFILL_CHUNKS: usize = 60;

/// Queue feeding one AirPlay stream.
struct LiveQueue {
    tx: Sender<LivePcmFrame>,
    /// Second handle on the streamer's end, for discarding the oldest audio.
    rx: Receiver<LivePcmFrame>,
    /// Queue length after our last push, until the streamer starts reading.
    prefill: Option<usize>,
}

impl LiveQueue {
    /// Queue a frame. Returns how many frames of live audio were lost.
    fn push(&mut self, frame: LivePcmFrame) -> u64 {
        // Only the streamer shortens the queue between two pushes.
        if self.prefill.is_some_and(|len| self.rx.len() < len) {
            self.prefill = None;
        }
        let limit = if self.prefill.is_some() { PREFILL_CHUNKS } else { QUEUE_CHUNKS };
        let mut discarded = 0;
        while self.rx.len() >= limit && self.rx.try_recv().is_ok() {
            discarded += 1;
        }
        // Can't be full: this is the only producer and there is room now.
        let _ = self.tx.try_send(frame);
        if self.prefill.is_some() {
            self.prefill = Some(self.rx.len());
            return 0; // nothing is playing yet
        }
        discarded
    }
}

/// Converts captured bytes to frames and fans them out to the AirPlay stream.
pub struct PcmTap {
    queue: Mutex<Option<LiveQueue>>,
    /// Samples collected for the next frame sent to the AirPlay stream.
    pending: Mutex<Vec<i16>>,
    format: Mutex<PcmFormat>,
    /// Bytes left over from the previous read that didn't make up a whole frame.
    carry: Mutex<Vec<u8>>,
    pub meter: SignalMeter,
    dropped: AtomicU64,
    /// Bluetooth address of the device being captured, if any.
    source: Mutex<Option<String>>,
}

impl PcmTap {
    pub fn new(threshold_dbfs: f32) -> Arc<Self> {
        Arc::new(Self {
            queue: Mutex::new(None),
            pending: Mutex::new(Vec::new()),
            format: Mutex::new(PcmFormat::default()),
            carry: Mutex::new(Vec::new()),
            meter: SignalMeter::new(threshold_dbfs),
            dropped: AtomicU64::new(0),
            source: Mutex::new(None),
        })
    }

    /// Called by the capture task when a new capture starts.
    pub fn set_format(&self, format: PcmFormat) {
        *self.format.lock().unwrap() = format;
        self.carry.lock().unwrap().clear();
    }

    /// Record which Bluetooth device the capture is reading from.
    pub fn set_source(&self, address: Option<String>) {
        *self.source.lock().unwrap() = address;
    }

    pub fn source(&self) -> Option<String> {
        self.source.lock().unwrap().clone()
    }

    pub fn format(&self) -> PcmFormat {
        *self.format.lock().unwrap()
    }

    /// Start queueing frames for a new AirPlay stream, which reads them from
    /// the returned decoder.
    pub fn attach(&self) -> LiveAudioDecoder {
        let format = self.format();
        let (tx, rx) = bounded(QUEUE_CHUNKS);
        let decoder = LiveAudioDecoder::new(rx.clone(), format.sample_rate, format.channels);
        self.pending.lock().unwrap().clear();
        *self.queue.lock().unwrap() = Some(LiveQueue { tx, rx, prefill: Some(0) });
        info!("🔗 Capture attached to AirPlay stream");
        decoder
    }

    /// Stop forwarding frames.
    pub fn detach(&self) {
        self.pending.lock().unwrap().clear();
        if self.queue.lock().unwrap().take().is_some() {
            info!("🔌 Capture detached from AirPlay stream");
        }
    }

    pub fn frames_dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Feed raw captured bytes.
    pub fn push(&self, bytes: &[u8]) {
        let format = self.format();
        let frame_bytes = format.frame_bytes();
        let sample_bytes = format.sample_format.bytes_per_sample();

        let samples: Vec<i16> = {
            let mut carry = self.carry.lock().unwrap();
            carry.extend_from_slice(bytes);
            let whole = carry.len() / frame_bytes * frame_bytes;
            let samples = carry[..whole]
                .chunks_exact(sample_bytes)
                .map(|b| format.sample_format.to_i16(b))
                .collect();
            carry.drain(..whole);
            samples
        };
        if samples.is_empty() {
            return;
        }

        self.meter.record(&samples);

        let mut guard = self.queue.lock().unwrap();
        if let Some(queue) = guard.as_mut() {
            let chunk = format.sample_rate as usize * SEND_CHUNK.as_millis() as usize / 1000
                * format.channels as usize;
            let samples = {
                let mut pending = self.pending.lock().unwrap();
                pending.extend_from_slice(&samples);
                if pending.len() < chunk {
                    return;
                }
                std::mem::take(&mut *pending)
            };
            let frame = LivePcmFrame {
                samples,
                channels: format.channels,
                sample_rate: format.sample_rate,
            };
            let lost = queue.push(frame);
            if lost > 0 {
                let total = self.dropped.fetch_add(lost, Ordering::Relaxed) + lost;
                debug!("AirPlay queue full, dropped {} frames so far", total);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s16_conversion_handles_partial_frames() {
        let tap = PcmTap::new(-50.0);
        // Two stereo frames split across reads at odd byte offsets.
        let bytes: Vec<u8> = [1i16, -1, 1000, -1000]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        tap.push(&bytes[..3]);
        assert!(tap.meter.level_dbfs().is_none(), "no whole frame yet");
        tap.push(&bytes[3..]);
        assert!(tap.meter.level_dbfs().is_some());
        assert!(tap.carry.lock().unwrap().is_empty());
    }

    #[test]
    fn s24_keeps_top_bits() {
        // 0x123456 in a 4-byte container -> top 16 bits 0x1234.
        assert_eq!(SampleFormat::S24Le.to_i16(&[0x56, 0x34, 0x12, 0x00]), 0x1234);
        assert_eq!(SampleFormat::S32Le.to_i16(&[0, 0, 0x34, 0x12]), 0x1234);
    }

    #[test]
    fn meter_detects_signal_and_silence() {
        let tap = PcmTap::new(-50.0);
        let silence = vec![0u8; 4096];
        tap.push(&silence);
        assert!(!tap.meter.is_active());
        assert!(tap.meter.quiet_for().is_none());

        let loud: Vec<u8> = (0..1024)
            .flat_map(|i| (if i % 2 == 0 { 8000i16 } else { -8000 }).to_le_bytes())
            .collect();
        tap.push(&loud);
        assert!(tap.meter.is_active());
    }

    /// Push `n` chunks of `SEND_CHUNK`, each filled with its own number.
    fn push_chunks(tap: &PcmTap, numbers: std::ops::Range<i16>) {
        let format = tap.format();
        let samples = format.sample_rate as usize / 50 * format.channels as usize;
        for n in numbers {
            tap.push(&n.to_le_bytes().repeat(samples));
        }
    }

    fn next_chunk(decoder: &mut LiveAudioDecoder) -> Option<i16> {
        decoder.decode_frame().unwrap().map(|f| f.samples[0])
    }

    #[test]
    fn small_reads_are_batched_into_chunks() {
        let tap = PcmTap::new(-50.0);
        let _decoder = tap.attach();
        let format = tap.format();
        // 60 ms of audio in 3 ms reads, like BlueALSA's.
        let read = vec![0u8; format.sample_rate as usize * 3 / 1000 * format.frame_bytes()];
        for _ in 0..21 {
            tap.push(&read);
        }
        assert_eq!(tap.queue.lock().unwrap().as_ref().unwrap().rx.len(), 3);
    }

    #[test]
    fn keeps_only_the_newest_audio_until_the_stream_starts() {
        let tap = PcmTap::new(-50.0);
        let mut decoder = tap.attach();
        // Speakers take 5 s to get ready.
        push_chunks(&tap, 0..250);
        assert_eq!(tap.frames_dropped(), 0, "nothing was playing yet");
        assert_eq!(next_chunk(&mut decoder), Some(250 - PREFILL_CHUNKS as i16));
    }

    #[test]
    fn stalls_use_the_whole_queue_and_then_lose_the_oldest() {
        let tap = PcmTap::new(-50.0);
        let mut decoder = tap.attach();
        push_chunks(&tap, 0..60);
        for n in 0..50 {
            assert_eq!(next_chunk(&mut decoder), Some(n));
        }
        // 10 left, so 90 more fit without losing anything.
        push_chunks(&tap, 60..150);
        assert_eq!(tap.frames_dropped(), 0);
        push_chunks(&tap, 150..153);
        assert_eq!(tap.frames_dropped(), 3);
        assert_eq!(next_chunk(&mut decoder), Some(53));
    }

    #[test]
    fn detaching_ends_the_stream() {
        let tap = PcmTap::new(-50.0);
        let mut decoder = tap.attach();
        push_chunks(&tap, 0..1);
        tap.detach();
        assert_eq!(next_chunk(&mut decoder), Some(0));
        assert_eq!(next_chunk(&mut decoder), None);
        assert!(decoder.is_eof());
    }

    #[test]
    fn rms_of_full_scale_square_is_zero_dbfs() {
        let s = vec![i16::MAX, i16::MIN + 1, i16::MAX, i16::MIN + 1];
        assert!(rms_dbfs(&s).abs() < 0.01);
        assert_eq!(rms_dbfs(&[0, 0]), -120.0);
    }
}
