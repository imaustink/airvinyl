//! AirPlay 2 output: streams the turntable straight to AirPlay speakers.
//!
//! A single supervisor task owns the speaker session. It:
//! - starts streaming when the needle drops (signal above the silence threshold)
//! - tears the session down after the record has been quiet for a while
//! - handles pause/play sent from the speaker (single-speaker sessions)
//! - backs off and retries when a speaker drops off the network
//! - steps aside when the speaker ends the session (e.g. someone else started
//!   AirPlaying to it) and waits for the next needle drop before reconnecting
//!
//! HTTP handlers talk to it over a command channel and read a shared status.

use crate::pcm::PcmTap;
use airplay_audio::AlacEncoder;
use airplay_client::{
    AirPlayClient, Connection, LiveAudioDecoder, ReceiverEvent, RemoteCommand, TrackMetadata,
};
use airplay_core::{AudioFormat, AuthMethod, Device, StreamConfig};
use airplay_discovery::{Discovery, ServiceBrowser};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex, RwLock};
use tracing::{debug, error, info, warn};

/// How many live PCM frames (~23 ms each) to buffer between capture and sender.
/// Queue between capture and the AirPlay streamer, in `pcm::SEND_CHUNK`
/// (20 ms) frames: ~2 s of slack for Wi-Fi and scheduling hiccups.
const LIVE_CHANNEL_FRAMES: usize = 100;
/// How often to log stream health while playing.
const HEALTH_LOG_EVERY: Duration = Duration::from_secs(30);
const FEEDBACK_EVERY: Duration = Duration::from_secs(2);
const FEEDBACK_FAILURES_BEFORE_RECONNECT: u32 = 3;
const SCAN_TIMEOUT: Duration = Duration::from_secs(4);
/// How long the control page may reuse the last speaker list.
const SPEAKER_CACHE: Duration = Duration::from_secs(600);
/// Pairing with one speaker (the API's pair endpoint).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Setting up a session. The library sets speakers up one after another,
/// at 3–8 s each, so the budget grows with the group.
const SETUP_BASE: Duration = Duration::from_secs(20);
const SETUP_PER_SPEAKER: Duration = Duration::from_secs(10);
/// Starting audio on a session that is set up (fills the 1 s prefill).
const START_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Static configuration, from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    /// Speakers to use when no saved settings exist (`AIRPLAY_TARGETS`, comma-separated
    /// names or device IDs).
    pub default_targets: Vec<String>,
    pub render_delay_ms: u32,
    /// Stop streaming after the input has been quiet this long.
    pub idle_timeout: Duration,
    /// After stepping aside, a quiet gap this long re-arms auto-start.
    pub rearm_gap: Duration,
    pub silence_dbfs: f32,
    pub title: String,
    pub artist: String,
    pub settings_path: PathBuf,
}

impl Config {
    pub fn from_env() -> Self {
        let default_targets = std::env::var("AIRPLAY_TARGETS")
            .map(|v| parse_target_list(&v))
            .unwrap_or_default();
        Self {
            default_targets,
            render_delay_ms: env_or("AIRPLAY_RENDER_DELAY_MS", 500),
            idle_timeout: Duration::from_secs(env_or("AIRPLAY_IDLE_TIMEOUT_SECS", 90)),
            rearm_gap: Duration::from_secs(env_or("AIRPLAY_REARM_SECS", 10)),
            silence_dbfs: env_or("AIRPLAY_SILENCE_DBFS", -55.0),
            title: std::env::var("AIRPLAY_TITLE").unwrap_or_else(|_| "AirVinyl".into()),
            artist: std::env::var("AIRPLAY_ARTIST").unwrap_or_else(|_| "Bluetooth audio".into()),
            settings_path: std::env::var("AIRVINYL_SETTINGS")
                .unwrap_or_else(|_| "airvinyl-settings.json".into())
                .into(),
        }
    }
}

fn parse_target_list(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect()
}

/// User-changeable settings, persisted to disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub enabled: bool,
    pub targets: Vec<String>,
    /// 0.0–1.0. `None` leaves the speakers' own volume alone.
    pub volume: Option<f32>,
}

impl Settings {
    fn load(config: &Config) -> Self {
        match std::fs::read_to_string(&config.settings_path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(settings) => return settings,
                Err(e) => warn!("Ignoring unreadable {}: {}", config.settings_path.display(), e),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("Can't read {}: {}", config.settings_path.display(), e),
        }
        Self { enabled: true, targets: config.default_targets.clone(), volume: None }
    }

    fn save(&self, config: &Config) {
        let json = serde_json::to_string_pretty(self).expect("settings serialize");
        if let Err(e) = std::fs::write(&config.settings_path, json) {
            warn!("Can't save settings to {}: {}", config.settings_path.display(), e);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// AirPlay output switched off.
    Disabled,
    /// Waiting for the needle to drop.
    Idle,
    Connecting,
    Streaming,
    /// Paused from the speaker; session kept open.
    Paused,
    /// The session ended (speaker closed it, it was taken over, or the user
    /// pressed stop). Waits for the needle to lift and drop again, or Play,
    /// before reconnecting, so we never grab a speaker back from someone else.
    StandingBy,
    /// Couldn't connect at needle drop; will retry.
    Retrying,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub phase: Phase,
    pub enabled: bool,
    pub targets: Vec<String>,
    pub connected: Vec<String>,
    pub mode: Option<&'static str>,
    pub volume: Option<f32>,
    pub last_error: Option<String>,
    pub note: Option<String>,
    pub signal_dbfs: Option<f32>,
    pub silence_threshold_dbfs: f32,
    pub quiet_secs: Option<f64>,
    pub frames_dropped: u64,
    pub retry_in_secs: Option<f64>,
    /// Stream health for the current session, if streaming.
    pub stream: Option<StreamHealth>,
}

/// Counters from the AirPlay streamer. Rising `underruns` means audio isn't
/// reaching the sender in time (local); rising `retransmits_requested` means
/// packets are getting lost on the way to the speakers (Wi-Fi).
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct StreamHealth {
    pub packets_sent: u64,
    pub underruns: u64,
    pub retransmits_requested: u64,
    pub retransmits_sent: u64,
}

enum Command {
    SetTargets(Vec<String>),
    SetVolume(Option<f32>),
    SetEnabled(bool),
    Play,
    Stop,
}

/// Handle used by the HTTP layer.
#[derive(Clone)]
pub struct AirPlayHandle {
    tx: mpsc::Sender<Command>,
    status: Arc<RwLock<Status>>,
    browser: Arc<Browser>,
}

/// Speaker discovery shared by the supervisor and the HTTP layer. Uses the
/// system's Avahi when it's installed (the Pi), so we never bind UDP 5353
/// next to it; otherwise (e.g. a Mac) the library's own mDNS browser, which
/// only runs its daemon during a scan. Scans are serialised.
pub struct Browser {
    inner: Mutex<Arc<ServiceBrowser>>,
    use_avahi: bool,
    /// What the last successful scan found, and when.
    last: std::sync::Mutex<Option<(Instant, Vec<Device>)>>,
}

impl Browser {
    fn new() -> airplay_core::Result<Self> {
        let use_avahi = crate::avahi::available();
        info!("🔎 Speaker discovery via {}", if use_avahi { "Avahi" } else { "built-in mDNS" });
        Ok(Self { inner: Mutex::new(Arc::new(ServiceBrowser::new()?)), use_avahi, last: Default::default() })
    }

    /// AirPlay 2 speakers on the network, sorted by name.
    async fn scan(&self) -> airplay_core::Result<Vec<Device>> {
        let browser = self.inner.lock().await;
        let found = if self.use_avahi {
            match crate::avahi::scan(SCAN_TIMEOUT).await {
                Ok(d) => d,
                Err(e) => {
                    warn!("avahi-browse failed ({}), using built-in mDNS", e);
                    library_scan(&browser).await?
                }
            }
        } else {
            library_scan(&browser).await?
        };
        let mut devices: Vec<Device> = found
            .into_iter()
            .filter(|d| d.supports_airplay2())
            .collect();
        devices.sort_by_key(|d| d.name.to_lowercase());
        devices.dedup_by(|a, b| a.id == b.id);
        if !devices.is_empty() {
            *self.last.lock().unwrap() = Some((Instant::now(), devices.clone()));
        }
        Ok(devices)
    }

    /// The last scan's speakers, unless there are none or it's time to look
    /// again. While `busy` (music playing) an old list is better than a scan.
    fn cached(&self, busy: bool) -> Option<Vec<Device>> {
        let last = self.last.lock().unwrap();
        last.as_ref().filter(|(at, _)| busy || at.elapsed() < SPEAKER_CACHE).map(|(_, d)| d.clone())
    }

    async fn find(&self, target: &str) -> airplay_core::Result<Option<Device>> {
        Ok(self.scan().await?.into_iter().find(|d| matches_target(d, target)))
    }
}

/// The library's scan blocks its thread while it waits for replies, so keep it
/// off the threads that carry audio and web requests.
async fn library_scan(browser: &Arc<ServiceBrowser>) -> airplay_core::Result<Vec<Device>> {
    let browser = browser.clone();
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || runtime.block_on(browser.scan(SCAN_TIMEOUT)))
        .await
        .expect("speaker scan panicked")
}

/// Whether we can pair with a speaker. The library calls any speaker that
/// advertises Apple's MFi authentication "MfiRequired", but there it's the
/// speaker that proves itself to the sender, and speakers don't insist on it:
/// a Sonos Move plays with plain transient pairing.
fn can_pair(auth: AuthMethod, transient_pairing: bool) -> bool {
    transient_pairing || !matches!(auth, AuthMethod::MfiRequired)
}

fn matches_target(device: &Device, target: &str) -> bool {
    device.name.eq_ignore_ascii_case(target)
        || device.id.to_mac_string().eq_ignore_ascii_case(target)
}

/// Stream config for a single speaker: ALAC 44.1 kHz/16-bit stereo, NTP timing.
fn single_stream_config() -> Result<StreamConfig, String> {
    let audio_format = AudioFormat::default();
    let cookie = AlacEncoder::new(audio_format)
        .map_err(|e| format!("ALAC encoder: {e}"))?
        .magic_cookie();
    Ok(StreamConfig {
        audio_format,
        latency_min: 22_050, // ~500 ms
        latency_max: 88_200, // ~2 s
        asc: Some(cookie),
        ..StreamConfig::default()
    })
}

/// An open session with one speaker or a synchronised group.
enum Session {
    Single {
        conn: Box<Connection>,
        events: Option<mpsc::UnboundedReceiver<ReceiverEvent>>,
    },
    Group {
        client: Box<AirPlayClient>,
        names: Vec<String>,
    },
}

impl Session {
    fn names(&self) -> Vec<String> {
        match self {
            Session::Single { conn, .. } => vec![conn.device().name.clone()],
            Session::Group { names, .. } => names.clone(),
        }
    }

    fn mode(&self) -> &'static str {
        match self {
            Session::Single { .. } => "single",
            Session::Group { .. } => "group",
        }
    }

    async fn feedback(&mut self) -> airplay_core::Result<()> {
        match self {
            Session::Single { conn, .. } => conn.send_feedback().await,
            Session::Group { client, .. } => client.send_feedback().await,
        }
    }

    fn health(&self) -> StreamHealth {
        let snap = match self {
            Session::Single { conn, .. } => {
                let mut s = conn.stream_stats().snapshot();
                s.packets_sent = conn.streamer_packets_sent();
                s.underruns = conn.streamer_underruns();
                s
            }
            Session::Group { client, .. } => client.stats_snapshot(),
        };
        StreamHealth {
            packets_sent: snap.packets_sent,
            underruns: snap.underruns,
            retransmits_requested: snap.rtx_requested,
            retransmits_sent: snap.rtx_fulfilled,
        }
    }

    async fn set_volume(&mut self, volume: f32) -> airplay_core::Result<()> {
        match self {
            Session::Single { conn, .. } => conn.set_volume(volume).await,
            Session::Group { client, .. } => client.set_volume(volume).await,
        }
    }

    async fn start_stream(&mut self, decoder: LiveAudioDecoder) -> airplay_core::Result<()> {
        match self {
            Session::Single { conn, .. } => conn.start_streaming_live(decoder).await,
            Session::Group { client, .. } => client.start_live_streaming_to_group(decoder).await,
        }
    }

    /// Stop sending audio but keep the session open.
    async fn stop_stream(&mut self) -> airplay_core::Result<()> {
        match self {
            Session::Single { conn, .. } => conn.stop().await,
            Session::Group { client, .. } => client.stop().await,
        }
    }

    async fn set_metadata(&mut self, title: &str, artist: &str) {
        // The group client doesn't expose metadata yet.
        if let Session::Single { conn, .. } = self {
            let meta = TrackMetadata {
                title: Some(title.to_string()),
                artist: Some(artist.to_string()),
                album: None,
                duration_ms: None,
            };
            let rtptime = conn.stream_rtp_base();
            if let Err(e) = conn.set_track_metadata(&meta, rtptime).await {
                debug!("Speaker didn't take metadata: {}", e);
            }
        }
    }

    async fn close(self) {
        let result = tokio::time::timeout(Duration::from_secs(5), async move {
            match self {
                Session::Single { mut conn, .. } => {
                    let _ = conn.stop().await;
                    conn.disconnect().await
                }
                Session::Group { mut client, .. } => client.disconnect().await,
            }
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => debug!("Error while disconnecting: {}", e),
            Err(_) => warn!("Timed out disconnecting from speaker"),
        }
    }
}

/// How long setting up `speakers` speakers may take.
fn setup_budget(speakers: usize) -> Duration {
    SETUP_BASE + SETUP_PER_SPEAKER * speakers as u32
}

/// Wait for the next request from the speaker, or forever if there's no
/// events channel. `None` means the channel closed.
async fn next_receiver_event(session: &mut Option<Session>) -> Option<ReceiverEvent> {
    match session {
        Some(Session::Single { events: Some(rx), .. }) => rx.recv().await,
        _ => std::future::pending().await,
    }
}

struct Supervisor {
    config: Config,
    settings: Settings,
    tap: Arc<PcmTap>,
    browser: Arc<Browser>,
    status: Arc<RwLock<Status>>,
    rx: mpsc::Receiver<Command>,

    phase: Phase,
    session: Option<Session>,
    last_error: Option<String>,
    note: Option<String>,
    feedback_due: Instant,
    feedback_failures: u32,
    retry_at: Option<Instant>,
    retry_attempts: u32,
    /// Last logged health and when, for periodic deltas while streaming.
    health_logged: (Instant, StreamHealth, u64),
}

enum Wake {
    Command(Command),
    Tick,
    Receiver(Option<ReceiverEvent>),
}

impl Supervisor {
    async fn run(mut self) {
        info!(
            "🛜 AirPlay output {} | targets: {}",
            if self.settings.enabled { "enabled" } else { "disabled" },
            if self.settings.targets.is_empty() {
                "(none yet — pick speakers at http://<pi>/)".to_string()
            } else {
                self.settings.targets.join(", ")
            }
        );
        if !self.settings.enabled {
            self.phase = Phase::Disabled;
        }

        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            let wake = tokio::select! {
                Some(cmd) = self.rx.recv() => Wake::Command(cmd),
                _ = tick.tick() => Wake::Tick,
                ev = next_receiver_event(&mut self.session) => Wake::Receiver(ev),
            };
            match wake {
                Wake::Command(cmd) => self.on_command(cmd).await,
                Wake::Tick => self.on_tick().await,
                Wake::Receiver(ev) => self.on_receiver_event(ev).await,
            }
            self.publish().await;
        }
    }

    async fn publish(&self) {
        let meter = &self.tap.meter;
        let mut status = self.status.write().await;
        *status = Status {
            phase: self.phase,
            enabled: self.settings.enabled,
            targets: self.settings.targets.clone(),
            connected: self.session.as_ref().map(Session::names).unwrap_or_default(),
            mode: self.session.as_ref().map(Session::mode),
            volume: self.settings.volume,
            last_error: self.last_error.clone(),
            note: self.note.clone(),
            signal_dbfs: meter.level_dbfs(),
            silence_threshold_dbfs: meter.threshold_dbfs(),
            quiet_secs: meter.quiet_for().map(|d| d.as_secs_f64()),
            frames_dropped: self.tap.frames_dropped(),
            stream: self.session.as_ref().map(Session::health),
            retry_in_secs: self
                .retry_at
                .map(|t| t.saturating_duration_since(Instant::now()).as_secs_f64()),
        };
    }

    fn set_phase(&mut self, phase: Phase, note: impl Into<Option<String>>) {
        if self.phase != phase {
            info!("🛜 AirPlay: {:?} → {:?}", self.phase, phase);
            if phase == Phase::Streaming && self.phase != Phase::Paused {
                // New session: health counters start from zero.
                self.health_logged = (Instant::now(), StreamHealth::default(), self.tap.frames_dropped());
            }
        }
        self.phase = phase;
        self.note = note.into();
    }

    async fn on_command(&mut self, cmd: Command) {
        match cmd {
            Command::SetTargets(targets) => {
                if targets == self.settings.targets {
                    return;
                }
                info!("🎯 AirPlay targets: {:?}", targets);
                self.settings.targets = targets;
                self.settings.save(&self.config);
                self.last_error = None;
                self.retry_attempts = 0;
                // Reconnect to the new set. Keep playing if music is on.
                let was_live = matches!(self.phase, Phase::Streaming | Phase::Connecting);
                self.teardown().await;
                if self.settings.enabled {
                    self.set_phase(Phase::Idle, None);
                    if was_live {
                        self.start().await;
                    }
                }
            }
            Command::SetVolume(volume) => {
                self.settings.volume = volume.map(|v| v.clamp(0.0, 1.0));
                self.settings.save(&self.config);
                if let (Some(v), Some(session)) = (self.settings.volume, self.session.as_mut()) {
                    match session.set_volume(v).await {
                        Ok(()) => info!("🔉 Volume {:.0}%", v * 100.0),
                        Err(e) => warn!("Setting volume failed: {}", e),
                    }
                }
            }
            Command::SetEnabled(enabled) => {
                self.settings.enabled = enabled;
                self.settings.save(&self.config);
                self.retry_attempts = 0;
                self.last_error = None;
                if enabled {
                    if self.phase == Phase::Disabled {
                        self.set_phase(Phase::Idle, None);
                    }
                } else {
                    self.teardown().await;
                    self.set_phase(Phase::Disabled, None);
                }
            }
            Command::Play => {
                if !self.settings.enabled {
                    return;
                }
                self.retry_attempts = 0;
                match self.phase {
                    Phase::Paused => self.resume().await,
                    Phase::Idle | Phase::StandingBy | Phase::Retrying => self.start().await,
                    _ => {}
                }
            }
            Command::Stop => {
                if self.session.is_some() || self.phase == Phase::Retrying {
                    self.teardown().await;
                    self.retry_attempts = 0;
                    self.last_error = None;
                    self.set_phase(
                        Phase::StandingBy,
                        Some("Stopped. Pause the music for a moment and start it again, or press Play, to resume.".into()),
                    );
                }
            }
        }
    }

    async fn on_tick(&mut self) {
        let meter = &self.tap.meter;
        let quiet_for = meter.quiet_for().unwrap_or(Duration::MAX);
        let active = meter.is_active();

        match self.phase {
            Phase::Disabled | Phase::Connecting => {}
            Phase::Idle => {
                if active && !self.settings.targets.is_empty() {
                    info!("🎶 Needle drop detected");
                    self.start().await;
                }
            }
            Phase::Retrying => {
                if self.retry_at.is_some_and(|t| Instant::now() >= t) {
                    self.retry_at = None;
                    if active {
                        self.start().await;
                    } else {
                        self.set_phase(Phase::Idle, None);
                    }
                }
            }
            Phase::StandingBy => {
                if quiet_for >= self.config.rearm_gap {
                    self.set_phase(Phase::Idle, None);
                }
            }
            Phase::Streaming | Phase::Paused => {
                if quiet_for >= self.config.idle_timeout {
                    info!("💤 Quiet for {:?}, releasing speakers", self.config.idle_timeout);
                    self.teardown().await;
                    self.set_phase(Phase::Idle, None);
                    return;
                }
                self.log_health();
                if Instant::now() >= self.feedback_due {
                    self.feedback_due = Instant::now() + FEEDBACK_EVERY;
                    let Some(session) = self.session.as_mut() else { return };
                    match session.feedback().await {
                        Ok(()) => self.feedback_failures = 0,
                        Err(e) => {
                            self.feedback_failures += 1;
                            warn!(
                                "Speaker keepalive failed ({}/{}): {}",
                                self.feedback_failures, FEEDBACK_FAILURES_BEFORE_RECONNECT, e
                            );
                            if self.feedback_failures >= FEEDBACK_FAILURES_BEFORE_RECONNECT {
                                self.lost(format!("Lost connection to speaker: {e}")).await;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Every `HEALTH_LOG_EVERY` while streaming, log what went wrong since the
    /// last line, so crackles can be traced to a cause from the journal.
    fn log_health(&mut self) {
        let Some(session) = self.session.as_ref() else { return };
        let (at, prev, prev_dropped) = self.health_logged;
        if at.elapsed() < HEALTH_LOG_EVERY {
            return;
        }
        let now = session.health();
        let dropped = self.tap.frames_dropped();
        // Counters restart with each session.
        let base = if now.packets_sent < prev.packets_sent { StreamHealth::default() } else { prev };
        info!(
            "📈 Last {:?}: {} packets sent, {} underruns, {} retransmits requested ({} sent), {} capture chunks dropped",
            at.elapsed().as_secs(),
            now.packets_sent - base.packets_sent,
            now.underruns.saturating_sub(base.underruns),
            now.retransmits_requested.saturating_sub(base.retransmits_requested),
            now.retransmits_sent.saturating_sub(base.retransmits_sent),
            dropped - prev_dropped,
        );
        self.health_logged = (Instant::now(), now, dropped);
    }

    async fn on_receiver_event(&mut self, event: Option<ReceiverEvent>) {
        match event {
            Some(ReceiverEvent::Request(req)) => match req.remote_command() {
                Some(RemoteCommand::Pause) => {
                    if self.phase == Phase::Streaming {
                        info!("⏸️  Paused from speaker");
                        self.tap.detach();
                        if let Some(session) = self.session.as_mut() {
                            if let Err(e) = session.stop_stream().await {
                                warn!("Stopping stream failed: {}", e);
                            }
                        }
                        self.set_phase(Phase::Paused, Some("Paused from the speaker.".into()));
                    }
                }
                Some(RemoteCommand::Play) => {
                    if self.phase == Phase::Paused {
                        info!("▶️  Play from speaker");
                        self.resume().await;
                    }
                }
                Some(other) => debug!("Ignoring remote command {:?}", other),
                None => debug!("Speaker request: {} {}", req.method, req.uri),
            },
            Some(ReceiverEvent::Closed) | None => {
                let Some(session) = self.session.as_mut() else { return };
                if let Session::Single { events, .. } = session {
                    *events = None;
                }
                // The events channel can also close on a decode hiccup; only
                // give up if the session itself is gone.
                match session.feedback().await {
                    Ok(()) => debug!("Speaker events channel closed; session still alive"),
                    Err(e) => {
                        info!("🔚 Speaker ended the session");
                        self.lost(format!("The speaker ended the session: {e}")).await;
                    }
                }
            }
        }
    }

    /// Connect to the target speakers and start streaming.
    async fn start(&mut self) {
        if self.settings.targets.is_empty() {
            self.set_phase(Phase::Idle, Some("Pick at least one speaker.".into()));
            return;
        }
        self.teardown().await;
        self.set_phase(Phase::Connecting, None);
        self.publish().await;

        match self.connect_and_stream().await {
            Ok(session) => {
                info!("🔊 Streaming to {}", session.names().join(" + "));
                self.session = Some(session);
                self.last_error = None;
                self.retry_attempts = 0;
                self.feedback_failures = 0;
                self.feedback_due = Instant::now() + FEEDBACK_EVERY;
                self.set_phase(Phase::Streaming, None);
            }
            Err(e) => {
                self.tap.detach();
                self.fail(e).await;
            }
        }
    }

    async fn connect_and_stream(&mut self) -> Result<Session, String> {
        let found = self.browser.scan().await.map_err(|e| format!("Discovery failed: {e}"))?;
        let mut devices: Vec<Device> = Vec::new();
        let mut missing = Vec::new();
        for target in &self.settings.targets {
            match found.iter().find(|d| matches_target(d, target)) {
                Some(d) if !devices.iter().any(|x| x.id == d.id) => devices.push(d.clone()),
                Some(_) => {}
                None => missing.push(target.clone()),
            }
        }
        if devices.is_empty() {
            return Err(format!("Speakers not found on the network: {}", missing.join(", ")));
        }
        if !missing.is_empty() {
            warn!("Not found, streaming without them: {}", missing.join(", "));
            self.note = Some(format!("Not found: {}", missing.join(", ")));
        }

        // Nothing streams until start_stream, so dropping a half-set-up
        // session on timeout only closes sockets.
        let budget = setup_budget(devices.len());
        let render_delay = self.config.render_delay_ms;
        let session = tokio::time::timeout(budget, async move {
            if devices.len() == 1 {
                let device = devices.remove(0);
                info!("Connecting to {} ({})", device.name, device.id.to_mac_string());
                // Uses a saved identity from PIN pairing if there is one,
                // otherwise transient pairing (HomePod and most speakers).
                let mut conn = Connection::connect_auto(device, single_stream_config()?, "3939")
                    .await
                    .map_err(|e| format!("Pairing failed: {e}"))?;
                conn.set_render_delay_ms(render_delay);
                conn.setup().await.map_err(|e| format!("Setup failed: {e}"))?;
                let events = conn.take_receiver_events();
                Ok::<_, String>(Session::Single { conn: Box::new(conn), events })
            } else {
                let names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
                info!("Connecting group: {}", names.join(" + "));
                let mut client = AirPlayClient::new().map_err(|e| e.to_string())?;
                client.set_render_delay_ms(render_delay);
                client
                    .connect_group(&devices)
                    .await
                    .map_err(|e| format!("Group setup failed: {e}"))?;
                Ok(Session::Group { client: Box::new(client), names })
            }
        })
        .await
        .map_err(|_| format!("Timed out setting up the speakers ({}s)", budget.as_secs()))?;
        let mut session = session?;

        let format = self.tap.format();
        let (sender, decoder) =
            LiveAudioDecoder::create_pair(format.sample_rate, format.channels, LIVE_CHANNEL_FRAMES);
        // Attach before starting: the streamer waits for its buffer to fill.
        self.tap.attach(sender);
        // From here on the library runs sender threads, so a failure must
        // close the session to stop them.
        let started = match tokio::time::timeout(START_TIMEOUT, session.start_stream(decoder)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(format!("Starting stream failed: {e}")),
            Err(_) => Err("Timed out starting the stream".to_string()),
        };
        if let Err(e) = started {
            session.close().await;
            return Err(e);
        }
        if let Some(volume) = self.settings.volume {
            match tokio::time::timeout(Duration::from_secs(5), session.set_volume(volume)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => warn!("Setting volume failed: {}", e),
                Err(_) => warn!("Setting volume timed out"),
            }
        }
        session.set_metadata(&self.config.title, &self.config.artist).await;
        Ok(session)
    }

    /// Restart the stream on the open session after a pause.
    async fn resume(&mut self) {
        let format = self.tap.format();
        let Some(session) = self.session.as_mut() else {
            return self.start().await;
        };
        let (sender, decoder) =
            LiveAudioDecoder::create_pair(format.sample_rate, format.channels, LIVE_CHANNEL_FRAMES);
        self.tap.attach(sender);
        match session.start_stream(decoder).await {
            Ok(()) => {
                session.set_metadata(&self.config.title, &self.config.artist).await;
                self.feedback_due = Instant::now() + FEEDBACK_EVERY;
                self.set_phase(Phase::Streaming, None);
            }
            Err(e) => {
                warn!("Resume failed ({}), reconnecting", e);
                self.start().await;
            }
        }
    }

    async fn teardown(&mut self) {
        self.tap.detach();
        self.retry_at = None;
        if let Some(session) = self.session.take() {
            info!("Disconnecting from {}", session.names().join(" + "));
            session.close().await;
        }
    }

    /// An established session went away. This is usually another source
    /// taking over the speaker, so stand by instead of grabbing it back.
    async fn lost(&mut self, message: String) {
        warn!("AirPlay: {}", message);
        self.teardown().await;
        self.last_error = Some(message);
        self.set_phase(
            Phase::StandingBy,
            Some(
                "Disconnected (another source may have taken over the speaker). \
                 Reconnects on the next needle drop, or press Play."
                    .into(),
            ),
        );
    }

    /// Connecting failed; retry with backoff.
    async fn fail(&mut self, message: String) {
        error!("❌ AirPlay: {}", message);
        self.teardown().await;
        let backoff = Duration::from_secs(5)
            .saturating_mul(1 << self.retry_attempts.min(4))
            .min(MAX_BACKOFF);
        self.retry_attempts += 1;
        self.retry_at = Some(Instant::now() + backoff);
        self.last_error = Some(message);
        self.set_phase(Phase::Retrying, Some(format!("Retrying in {}s", backoff.as_secs())));
    }
}

/// Start the AirPlay supervisor.
pub fn spawn(config: Config, tap: Arc<PcmTap>) -> airplay_core::Result<AirPlayHandle> {
    let settings = Settings::load(&config);
    let browser = Arc::new(Browser::new()?);
    let (tx, rx) = mpsc::channel(16);
    let status = Arc::new(RwLock::new(Status {
        phase: if settings.enabled { Phase::Idle } else { Phase::Disabled },
        enabled: settings.enabled,
        targets: settings.targets.clone(),
        connected: vec![],
        mode: None,
        volume: settings.volume,
        last_error: None,
        note: None,
        signal_dbfs: None,
        silence_threshold_dbfs: config.silence_dbfs,
        quiet_secs: None,
        frames_dropped: 0,
        stream: None,
        retry_in_secs: None,
    }));
    let supervisor = Supervisor {
        config,
        settings,
        tap,
        browser: browser.clone(),
        status: status.clone(),
        rx,
        phase: Phase::Idle,
        session: None,
        last_error: None,
        note: None,
        feedback_due: Instant::now(),
        feedback_failures: 0,
        health_logged: (Instant::now(), StreamHealth::default(), 0),
        retry_at: None,
        retry_attempts: 0,
    };
    tokio::spawn(supervisor.run());
    Ok(AirPlayHandle { tx, status, browser })
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct SpeakerInfo {
    id: String,
    name: String,
    model: String,
    address: Option<String>,
    selected: bool,
    supports_ptp: bool,
    /// False if the speaker offers no pairing method we can do (see `can_pair`).
    supported: bool,
    /// True if the speaker needs a one-time PIN pairing (e.g. Apple TV).
    needs_pin: bool,
    paired: bool,
    auth: String,
    /// The stereo pair this speaker is half of, if both halves are around.
    stereo_pair: Option<StereoPair>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct StereoPair {
    /// Apple's id for the pair, the same on both halves.
    id: String,
    name: String,
}

/// Work out stereo pairs. HomePods in one advertise the same `tsid` ("tight
/// sync" id). Takes each speaker's id and name, and returns its pair, in order.
fn stereo_pairs(speakers: &[(Option<String>, &str)]) -> Vec<Option<StereoPair>> {
    speakers
        .iter()
        .map(|(id, _)| {
            let id = id.as_ref()?;
            let halves: Vec<&str> =
                speakers.iter().filter(|(i, _)| i.as_ref() == Some(id)).map(|(_, n)| *n).collect();
            let [a, b] = halves[..] else { return None };
            Some(StereoPair { id: id.clone(), name: pair_name(a, b) })
        })
        .collect()
}

/// The words both names start with: "Living Room" + "Living Room (2)" is
/// "Living Room". The advertised group name isn't used because it changes: it's
/// "Home Theater" for a pair linked to an Apple TV.
fn pair_name(a: &str, b: &str) -> String {
    let common: Vec<&str> = a
        .split_whitespace()
        .zip(b.split_whitespace())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect();
    if common.is_empty() { format!("{a} + {b}") } else { common.join(" ") }
}

fn api_error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": message.into() }))).into_response()
}

async fn get_status(State(h): State<AirPlayHandle>) -> Json<Status> {
    Json(h.status.read().await.clone())
}

#[derive(Deserialize)]
struct SpeakersQuery {
    /// Search the network now instead of using the last list.
    #[serde(default)]
    refresh: bool,
}

async fn get_speakers(State(h): State<AirPlayHandle>, Query(q): Query<SpeakersQuery>) -> Response {
    let (targets, busy) = {
        let s = h.status.read().await;
        (s.targets.clone(), matches!(s.phase, Phase::Connecting | Phase::Streaming | Phase::Paused))
    };
    let cached = if q.refresh { None } else { h.browser.cached(busy) };
    let found = match cached {
        Some(devices) => Ok(devices),
        None => h.browser.scan().await,
    };
    match found {
        Ok(devices) => {
            let ids: Vec<_> = devices
                .iter()
                .map(|d| (d.tight_sync_id.map(|id| id.to_string()), d.name.as_str()))
                .collect();
            let speakers: Vec<SpeakerInfo> = devices
                .iter()
                .zip(stereo_pairs(&ids))
                .map(|(d, stereo_pair)| {
                    let id = d.id.to_mac_string();
                    let identity_file =
                        format!(".airplay_sender_identity_{}.json", id.replace(':', "").to_lowercase());
                    SpeakerInfo {
                        selected: targets.iter().any(|t| matches_target(d, t)),
                        address: d.addresses.iter().find(|a| a.is_ipv4()).map(|a| a.to_string()),
                        supports_ptp: d.supports_ptp(),
                        supported: can_pair(d.auth_method(), d.features.supports_transient_pairing()),
                        needs_pin: d.requires_password || d.model.starts_with("AppleTV"),
                        paired: std::path::Path::new(&identity_file).exists(),
                        auth: format!("{:?}", d.auth_method()),
                        model: d.model.clone(),
                        name: d.name.clone(),
                        id,
                        stereo_pair,
                    }
                })
                .collect();
            Json(speakers).into_response()
        }
        Err(e) => api_error(StatusCode::SERVICE_UNAVAILABLE, format!("Discovery failed: {e}")),
    }
}

#[derive(Deserialize)]
struct TargetsBody {
    targets: Vec<String>,
}

#[derive(Deserialize)]
struct VolumeBody {
    /// 0.0–1.0, or null to stop controlling volume.
    volume: Option<f32>,
}

#[derive(Deserialize)]
struct EnabledBody {
    enabled: bool,
}

async fn send(h: &AirPlayHandle, cmd: Command) -> Response {
    match h.tx.send(cmd).await {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(_) => api_error(StatusCode::SERVICE_UNAVAILABLE, "AirPlay supervisor not running"),
    }
}

async fn put_targets(State(h): State<AirPlayHandle>, Json(b): Json<TargetsBody>) -> Response {
    let targets = b.targets.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    send(&h, Command::SetTargets(targets.collect())).await
}

async fn put_volume(State(h): State<AirPlayHandle>, Json(b): Json<VolumeBody>) -> Response {
    if b.volume.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
        return api_error(StatusCode::BAD_REQUEST, "volume must be between 0 and 1");
    }
    send(&h, Command::SetVolume(b.volume)).await
}

async fn put_enabled(State(h): State<AirPlayHandle>, Json(b): Json<EnabledBody>) -> Response {
    send(&h, Command::SetEnabled(b.enabled)).await
}

async fn post_play(State(h): State<AirPlayHandle>) -> Response {
    send(&h, Command::Play).await
}

async fn post_stop(State(h): State<AirPlayHandle>) -> Response {
    send(&h, Command::Stop).await
}

#[derive(Deserialize)]
struct PairStartBody {
    speaker: String,
}

#[derive(Deserialize)]
struct PairFinishBody {
    speaker: String,
    pin: String,
}

/// Ask a speaker (Apple TV) to show a one-time PIN on screen.
async fn post_pair_start(State(h): State<AirPlayHandle>, Json(b): Json<PairStartBody>) -> Response {
    let device = match h.browser.find(&b.speaker).await {
        Ok(Some(d)) => d,
        Ok(None) => return api_error(StatusCode::NOT_FOUND, "Speaker not found"),
        Err(e) => return api_error(StatusCode::SERVICE_UNAVAILABLE, e.to_string()),
    };
    let Some(addr) = device.socket_addr() else {
        return api_error(StatusCode::BAD_GATEWAY, "Speaker has no usable address");
    };
    match pin_start_request(addr).await {
        Ok(()) => Json(serde_json::json!({ "ok": true, "message": "Enter the PIN shown on screen" }))
            .into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, format!("Couldn't start PIN pairing: {e}")),
    }
}

async fn pin_start_request(addr: std::net::SocketAddr) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "connect timed out"))??;
    let request = format!(
        "POST /pair-pin-start HTTP/1.1\r\nHost: {addr}\r\nUser-Agent: AirPlay/381.13\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;
    let mut buf = [0u8; 256];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "no response"))??;
    let head = String::from_utf8_lossy(&buf[..n]);
    if head.starts_with("HTTP/1.1 200") || head.starts_with("RTSP/1.0 200") {
        Ok(())
    } else {
        Err(std::io::Error::other(head.lines().next().unwrap_or("empty response").to_string()))
    }
}

/// Finish PIN pairing; the identity is saved so later connects need no PIN.
async fn post_pair_finish(State(h): State<AirPlayHandle>, Json(b): Json<PairFinishBody>) -> Response {
    let pin = b.pin.trim();
    if pin.len() != 4 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return api_error(StatusCode::BAD_REQUEST, "PIN must be 4 digits");
    }
    let device = match h.browser.find(&b.speaker).await {
        Ok(Some(d)) => d,
        Ok(None) => return api_error(StatusCode::NOT_FOUND, "Speaker not found"),
        Err(e) => return api_error(StatusCode::SERVICE_UNAVAILABLE, e.to_string()),
    };
    let config = match single_stream_config() {
        Ok(c) => c,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let name = device.name.clone();
    let result = tokio::time::timeout(
        CONNECT_TIMEOUT,
        Connection::connect_with_pin_pairing(device, config, pin),
    )
    .await;
    match result {
        Ok(Ok(mut conn)) => {
            let _ = conn.disconnect().await;
            info!("🔐 Paired with {}", name);
            Json(serde_json::json!({ "ok": true, "message": format!("Paired with {name}") }))
                .into_response()
        }
        Ok(Err(e)) => api_error(StatusCode::BAD_GATEWAY, format!("Pairing failed: {e}")),
        Err(_) => api_error(StatusCode::GATEWAY_TIMEOUT, "Pairing timed out"),
    }
}

pub fn router(handle: AirPlayHandle) -> Router {
    Router::new()
        .route("/api/airplay/status", get(get_status))
        .route("/api/airplay/speakers", get(get_speakers))
        .route("/api/airplay/targets", post(put_targets).put(put_targets))
        .route("/api/airplay/volume", post(put_volume).put(put_volume))
        .route("/api/airplay/enabled", post(put_enabled).put(put_enabled))
        .route("/api/airplay/play", post(post_play))
        .route("/api/airplay/stop", post(post_stop))
        .route("/api/airplay/pair/start", post(post_pair_start))
        .route("/api/airplay/pair/finish", post(post_pair_finish))
        .with_state(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_list_parsing() {
        assert_eq!(parse_target_list(" Living Room, Kitchen ,,"), vec!["Living Room", "Kitchen"]);
        assert!(parse_target_list("").is_empty());
    }

    #[test]
    fn stereo_pairs_share_an_id() {
        let id = |s: &str| Some(s.to_string());
        let pairs = stereo_pairs(&[
            (id("A"), "Living Room"),
            (None, "Kitchen"),
            (id("A"), "Living Room (2)"),
            (id("B"), "Garage Left HomePod"),
            (id("C"), "Office"), // the other half is off the network
            (id("B"), "Garage Right HomePod"),
        ]);
        let names: Vec<_> = pairs.iter().map(|p| p.as_ref().map(|p| p.name.as_str())).collect();
        assert_eq!(
            names,
            [Some("Living Room"), None, Some("Living Room"), Some("Garage"), None, Some("Garage")]
        );
        assert_eq!(pairs[0], pairs[2]);
        assert_eq!(pair_name("Left", "Right"), "Left + Right");
    }

    #[test]
    fn mfi_speakers_with_transient_pairing_are_usable() {
        // Low and high words as a Sonos Move advertises them
        let sonos = airplay_core::features::Features::from_txt_value("0x445F8A00,0x1C340").unwrap();
        assert_eq!(sonos.auth_method(), AuthMethod::MfiRequired);
        assert!(can_pair(sonos.auth_method(), sonos.supports_transient_pairing()));
        assert!(!can_pair(AuthMethod::MfiRequired, false));
    }

    #[test]
    fn single_config_has_alac_cookie() {
        let c = single_stream_config().unwrap();
        assert_eq!(c.asc.as_ref().map(Vec::len), Some(24));
    }
}
