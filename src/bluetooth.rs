//! Bluetooth pairing from the control page.
//!
//! Talks to BlueZ over the system D-Bus. The default BlueZ D-Bus policy lets any
//! local user manage devices, so the server needs no extra privileges.
//!
//! Pairing itself needs an agent. The Pi setup runs `bt-agent -c NoInputNoOutput`,
//! which accepts "just works" pairing, the kind turntables use; BlueZ hands our
//! pairing requests to that default agent.

use crate::pcm::PcmTap;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};
use zbus::proxy::CacheProperties;
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "/org/bluez/hci0";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const AUDIO_SOURCE_UUID: &str = "0000110a-0000-1000-8000-00805f9b34fb";
const DEFAULT_SCAN_SECS: u64 = 30;

/// A D-Bus property value, reduced to the shapes we read.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Bool(bool),
    Str(String),
    Int(i64),
    List(Vec<String>),
    Other,
}

impl From<&Variant<'_>> for Prop {
    fn from(v: &Variant<'_>) -> Self {
        match v {
            Variant::Bool(b) => Prop::Bool(*b),
            Variant::Str(_) => String::try_from(v).map(Prop::Str).unwrap_or(Prop::Other),
            Variant::ObjectPath(p) => Prop::Str(p.as_str().to_string()),
            Variant::U8(n) => Prop::Int(*n as i64),
            Variant::I16(n) => Prop::Int(*n as i64),
            Variant::U16(n) => Prop::Int(*n as i64),
            Variant::I32(n) => Prop::Int(*n as i64),
            Variant::U32(n) => Prop::Int(*n as i64),
            Variant::I64(n) => Prop::Int(*n),
            Variant::Array(a) => Prop::List(a.inner().iter().filter_map(|x| String::try_from(x).ok()).collect()),
            Variant::Variant(inner) => Prop::from(inner.as_ref()),
            _ => Prop::Other,
        }
    }
}

pub type Props = HashMap<String, Prop>;
/// Object path → interface name → properties.
pub type Objects = HashMap<String, HashMap<String, Props>>;

type RawObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

fn convert(raw: RawObjects) -> Objects {
    raw.into_iter()
        .map(|(path, ifaces)| {
            let ifaces = ifaces
                .into_iter()
                .map(|(iface, props)| (iface, props.iter().map(|(k, v)| (k.clone(), Prop::from(&**v))).collect()))
                .collect();
            (path.as_str().to_string(), ifaces)
        })
        .collect()
}

#[derive(Clone, Serialize)]
pub struct Busy {
    pub address: String,
    pub action: &'static str,
}

#[derive(Default)]
struct OpState {
    busy: Option<Busy>,
    message: Option<String>,
    error: Option<String>,
}

pub struct Bluetooth {
    tap: Arc<PcmTap>,
    conn: tokio::sync::Mutex<Option<Connection>>,
    /// Running discovery: the task that stops it, and when it will.
    scan: tokio::sync::Mutex<Option<(tokio::task::JoinHandle<()>, Instant)>>,
    op: Mutex<OpState>,
}

pub type BluetoothHandle = Arc<Bluetooth>;

pub fn spawn(tap: Arc<PcmTap>) -> BluetoothHandle {
    Arc::new(Bluetooth {
        tap,
        conn: tokio::sync::Mutex::new(None),
        scan: tokio::sync::Mutex::new(None),
        op: Mutex::new(OpState::default()),
    })
}

#[derive(Serialize)]
pub struct AdapterInfo {
    pub address: String,
    pub name: String,
    pub powered: bool,
    pub discoverable: bool,
    pub pairable: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct DeviceInfo {
    pub address: String,
    /// The device's own name; `None` if it hasn't told us one.
    pub name: Option<String>,
    pub icon: Option<String>,
    /// `audio_source` (can send audio to us, like a turntable or phone),
    /// `audio` (other audio gear) or `other`.
    pub kind: &'static str,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    pub rssi: Option<i64>,
    /// We are capturing audio from this device right now.
    pub capturing: bool,
}

#[derive(Serialize)]
pub struct BtStatus {
    pub available: bool,
    pub error: Option<String>,
    pub adapter: Option<AdapterInfo>,
    pub scanning: bool,
    pub scan_secs_left: Option<u64>,
    pub devices: Vec<DeviceInfo>,
    /// Devices left out because they aren't audio gear (see `?all=1`).
    pub hidden: usize,
    pub capturing_from: Option<String>,
    pub busy: Option<Busy>,
    pub message: Option<String>,
    pub last_error: Option<String>,
}

/// Run a D-Bus call with a time limit, turning errors into strings.
async fn timed<T>(secs: u64, fut: impl Future<Output = zbus::Result<T>>) -> Result<T, String> {
    match tokio::time::timeout(Duration::from_secs(secs), fut).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timed out".into()),
    }
}

fn device_path(address: &str) -> String {
    format!("{ADAPTER}/dev_{}", address.replace(':', "_"))
}

pub fn valid_address(address: &str) -> bool {
    address.len() == 17
        && address.split(':').count() == 6
        && address.split(':').all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn prop_bool(props: &Props, key: &str) -> bool {
    matches!(props.get(key), Some(Prop::Bool(true)))
}

fn prop_str(props: &Props, key: &str) -> Option<String> {
    match props.get(key) {
        Some(Prop::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn prop_int(props: &Props, key: &str) -> Option<i64> {
    match props.get(key) {
        Some(Prop::Int(n)) => Some(*n),
        _ => None,
    }
}

fn classify(props: &Props) -> &'static str {
    let has_source_uuid = matches!(props.get("UUIDs"),
        Some(Prop::List(u)) if u.iter().any(|u| u.eq_ignore_ascii_case(AUDIO_SOURCE_UUID)));
    if has_source_uuid {
        return "audio_source";
    }
    let class = prop_int(props, "Class").unwrap_or(0);
    // Major device class 0x04 is Audio/Video; service bit 19 is "Capturing".
    if (class >> 8) & 0x1f == 0x04 || class & (1 << 19) != 0 {
        return "audio";
    }
    "other"
}

/// Pick the adapter and its devices out of BlueZ's object tree.
pub fn parse_objects(objects: &Objects, capturing_from: Option<&str>) -> (Option<AdapterInfo>, Vec<DeviceInfo>) {
    let adapter = objects.get(ADAPTER).and_then(|o| o.get(ADAPTER_IFACE)).map(|a| AdapterInfo {
        address: prop_str(a, "Address").unwrap_or_default(),
        name: prop_str(a, "Alias").or_else(|| prop_str(a, "Name")).unwrap_or_default(),
        powered: prop_bool(a, "Powered"),
        discoverable: prop_bool(a, "Discoverable"),
        pairable: prop_bool(a, "Pairable"),
    });

    let mut devices: Vec<DeviceInfo> = objects
        .values()
        .filter_map(|o| o.get(DEVICE_IFACE))
        .filter(|d| prop_str(d, "Adapter").as_deref() == Some(ADAPTER))
        .filter_map(|d| {
            let address = prop_str(d, "Address")?;
            Some(DeviceInfo {
                capturing: capturing_from.is_some_and(|c| c.eq_ignore_ascii_case(&address)),
                name: prop_str(d, "Name"),
                icon: prop_str(d, "Icon"),
                kind: classify(d),
                paired: prop_bool(d, "Paired"),
                trusted: prop_bool(d, "Trusted"),
                connected: prop_bool(d, "Connected"),
                rssi: prop_int(d, "RSSI"),
                address,
            })
        })
        .collect();
    // Connected first, then paired, then audio gear, then by signal strength.
    devices.sort_by_key(|d| {
        (!d.connected, !d.paired, d.kind == "other", d.name.is_none(), -d.rssi.unwrap_or(-127), d.address.clone())
    });
    (adapter, devices)
}

/// Show a device by default only if it is ours already or looks like audio gear.
fn is_relevant(d: &DeviceInfo) -> bool {
    d.paired || d.connected || (d.kind != "other" && d.name.is_some())
}

/// Turn BlueZ error names into something a person can act on.
fn friendly(action: &str, err: &str) -> String {
    let hint = if err.contains("UnknownObject") || err.contains("Unknown object") || err.contains("DoesNotExist") {
        "the Pi can't see it any more. Put it in pairing mode and scan again"
    } else if err.contains("Authentication") || err.contains("AuthenticationFailed") {
        "the device refused. Put it back in pairing mode and try again"
    } else if err.contains("Page Timeout") || err.contains("Host is down") || err.contains("timed out") || err.contains("Timeout") {
        "no answer. Make sure it's on, nearby and in pairing mode"
    } else if err.contains("InProgress") || err.contains("In Progress") {
        "another Bluetooth operation is still running; try again in a moment"
    } else {
        err
    };
    format!("Couldn't {action}: {hint}")
}

impl Bluetooth {
    /// The system bus connection, opened on first use (and retried after failures).
    async fn conn(&self) -> Result<Connection, String> {
        let mut conn = self.conn.lock().await;
        if let Some(c) = conn.as_ref() {
            return Ok(c.clone());
        }
        let c = timed(5, Connection::system()).await.map_err(|e| format!("can't reach the system D-Bus: {e}"))?;
        *conn = Some(c.clone());
        Ok(c)
    }

    async fn proxy(&self, path: String, iface: &'static str) -> Result<Proxy<'static>, String> {
        let conn = self.conn().await?;
        timed(
            5,
            zbus::proxy::Builder::<Proxy<'static>>::new(&conn)
                .destination(BLUEZ)
                .path(path)
                .interface(iface)
                .cache_properties(CacheProperties::No)
                .build(),
        )
        .await
    }

    async fn objects(&self) -> Result<Objects, String> {
        let om = self.proxy("/".into(), "org.freedesktop.DBus.ObjectManager").await?;
        let raw: RawObjects = timed(5, om.call("GetManagedObjects", &())).await?;
        Ok(convert(raw))
    }

    pub async fn status(&self, all: bool) -> BtStatus {
        let capturing_from = self.tap.source();
        let (busy, message, last_error) = {
            let op = self.op.lock().unwrap();
            (op.busy.clone(), op.message.clone(), op.error.clone())
        };
        let (scanning, scan_secs_left) = self.scan_state().await;
        let mut status = BtStatus {
            available: false,
            error: None,
            adapter: None,
            scanning,
            scan_secs_left,
            devices: Vec::new(),
            hidden: 0,
            capturing_from: capturing_from.clone(),
            busy,
            message,
            last_error,
        };
        let objects = match self.objects().await {
            Ok(o) => o,
            Err(e) => {
                // Drop the connection so the next poll reconnects (e.g. after bluetoothd restarts).
                *self.conn.lock().await = None;
                status.error = Some(format!("Bluetooth isn't available: {e}"));
                return status;
            }
        };
        let (adapter, devices) = parse_objects(&objects, capturing_from.as_deref());
        status.available = adapter.is_some();
        if adapter.is_none() {
            status.error = Some("No Bluetooth adapter (hci0) found".into());
        }
        status.adapter = adapter;
        let total = devices.len();
        status.devices = if all { devices } else { devices.into_iter().filter(is_relevant).collect() };
        status.hidden = total - status.devices.len();
        status
    }

    async fn scan_state(&self) -> (bool, Option<u64>) {
        let mut scan = self.scan.lock().await;
        if let Some((task, until)) = scan.as_ref() {
            if !task.is_finished() {
                return (true, Some(until.saturating_duration_since(Instant::now()).as_secs()));
            }
            *scan = None;
        }
        (false, None)
    }

    /// Discover Classic (BR/EDR) devices for `secs` seconds. Turntables are
    /// Classic devices; the filter keeps out the many BLE beacons nearby.
    /// Discovery is tied to our D-Bus connection, which stays open.
    pub async fn start_scan(self: &Arc<Self>, secs: u64) -> Result<(), String> {
        let adapter = self.proxy(ADAPTER.into(), ADAPTER_IFACE).await?;
        let mut scan = self.scan.lock().await;
        if let Some((task, _)) = scan.take() {
            task.abort();
        }
        let filter: HashMap<&str, Variant> = HashMap::from([("Transport", Variant::from("bredr"))]);
        timed(5, adapter.call::<_, _, ()>("SetDiscoveryFilter", &(filter,)))
            .await
            .map_err(|e| format!("Couldn't set up the scan: {e}"))?;
        if let Err(e) = timed(5, adapter.call::<_, _, ()>("StartDiscovery", &())).await {
            // InProgress: we're already discovering, which is what we want.
            if !e.contains("InProgress") {
                return Err(format!("Couldn't start a Bluetooth scan: {e}"));
            }
        }
        info!("🔍 Bluetooth scan for {}s", secs);
        let task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            let _ = timed(5, adapter.call::<_, _, ()>("StopDiscovery", &())).await;
            info!("🔍 Bluetooth scan finished");
        });
        *scan = Some((task, Instant::now() + Duration::from_secs(secs)));
        Ok(())
    }

    pub async fn stop_scan(&self) {
        let Some((task, _)) = self.scan.lock().await.take() else { return };
        task.abort();
        if let Ok(adapter) = self.proxy(ADAPTER.into(), ADAPTER_IFACE).await {
            let _ = timed(5, adapter.call::<_, _, ()>("StopDiscovery", &())).await;
        }
        info!("🔍 Bluetooth scan stopped");
    }

    pub async fn set_discoverable(&self, on: bool) -> Result<(), String> {
        let adapter = self.proxy(ADAPTER.into(), ADAPTER_IFACE).await?;
        match tokio::time::timeout(Duration::from_secs(5), adapter.set_property("Discoverable", on)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err("timed out".into()),
        }
        info!("📶 Discoverable: {}", on);
        Ok(())
    }

    /// Start a device action in the background. Fails if one is already running.
    pub fn run(self: &Arc<Self>, address: String, action: Action) -> Result<(), String> {
        {
            let mut op = self.op.lock().unwrap();
            if let Some(b) = &op.busy {
                return Err(format!("Still busy: {} {}", b.action, b.address));
            }
            op.busy = Some(Busy { address: address.clone(), action: action.verb() });
            op.message = None;
            op.error = None;
        }
        let this = self.clone();
        tokio::spawn(async move {
            let result = this.perform(&address, action).await;
            let mut op = this.op.lock().unwrap();
            op.busy = None;
            match result {
                Ok(msg) => {
                    info!("🔵 {}", msg);
                    op.message = Some(msg);
                }
                Err(e) => {
                    warn!("🔵 {}", e);
                    op.error = Some(e);
                }
            }
        });
        Ok(())
    }

    async fn perform(&self, address: &str, action: Action) -> Result<String, String> {
        let path = device_path(address);
        match action {
            Action::Pair => {
                // Discovery slows down paging; the device is known by now.
                self.stop_scan().await;
                info!("🔵 Pairing with {}", address);
                let dev = self.proxy(path.clone(), DEVICE_IFACE).await.map_err(|e| friendly("pair", &e))?;
                if let Err(e) = timed(60, dev.call::<_, _, ()>("Pair", &())).await {
                    if !e.contains("AlreadyExists") {
                        return Err(friendly("pair", &e));
                    }
                }
                // Trusted devices may reconnect on their own without an agent prompt.
                match tokio::time::timeout(Duration::from_secs(5), dev.set_property("Trusted", true)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => return Err(friendly("trust the device", &e.to_string())),
                    Err(_) => return Err(friendly("trust the device", "timed out")),
                }
                match timed(30, dev.call::<_, _, ()>("Connect", &())).await {
                    Ok(()) => Ok(format!("Paired and connected {address}")),
                    Err(e) => Ok(format!(
                        "Paired {address}, but it didn't connect yet ({e}). Turn the device off and on, or connect from its Bluetooth menu."
                    )),
                }
            }
            Action::Connect => {
                let dev = self.proxy(path, DEVICE_IFACE).await.map_err(|e| friendly("connect", &e))?;
                timed(30, dev.call::<_, _, ()>("Connect", &()))
                    .await
                    .map(|_| format!("Connected {address}"))
                    .map_err(|e| friendly("connect", &e))
            }
            Action::Disconnect => {
                let dev = self.proxy(path, DEVICE_IFACE).await.map_err(|e| friendly("disconnect", &e))?;
                timed(15, dev.call::<_, _, ()>("Disconnect", &()))
                    .await
                    .map(|_| format!("Disconnected {address}"))
                    .map_err(|e| friendly("disconnect", &e))
            }
            Action::Forget => {
                let adapter = self.proxy(ADAPTER.into(), ADAPTER_IFACE).await.map_err(|e| friendly("forget the device", &e))?;
                let obj = ObjectPath::try_from(path.as_str()).map_err(|e| e.to_string())?;
                timed(15, adapter.call::<_, _, ()>("RemoveDevice", &(obj,)))
                    .await
                    .map(|_| format!("Forgot {address}"))
                    .map_err(|e| friendly("forget the device", &e))
            }
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Pair,
    Connect,
    Disconnect,
    Forget,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Action::Pair => "pair",
            Action::Connect => "connect",
            Action::Disconnect => "disconnect",
            Action::Forget => "forget",
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

#[derive(Deserialize)]
struct StatusQuery {
    #[serde(default)]
    all: Option<String>,
}

async fn status(State(bt): State<BluetoothHandle>, Query(q): Query<StatusQuery>) -> Response {
    let all = q.all.as_deref().is_some_and(|v| v == "1" || v == "true");
    Json(bt.status(all).await).into_response()
}

#[derive(Deserialize)]
struct ScanBody {
    seconds: Option<u64>,
}

async fn scan(State(bt): State<BluetoothHandle>, body: Option<Json<ScanBody>>) -> Response {
    let secs = body.and_then(|b| b.seconds).unwrap_or(DEFAULT_SCAN_SECS);
    if !(5..=300).contains(&secs) {
        return error(StatusCode::BAD_REQUEST, "seconds must be between 5 and 300");
    }
    match bt.start_scan(secs).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn scan_stop(State(bt): State<BluetoothHandle>) -> Response {
    bt.stop_scan().await;
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct DiscoverableBody {
    on: bool,
}

async fn discoverable(State(bt): State<BluetoothHandle>, Json(b): Json<DiscoverableBody>) -> Response {
    match bt.set_discoverable(b.on).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct DeviceBody {
    address: String,
    action: Action,
}

async fn device(State(bt): State<BluetoothHandle>, Json(b): Json<DeviceBody>) -> Response {
    let address = b.address.trim().to_ascii_uppercase();
    if !valid_address(&address) {
        return error(StatusCode::BAD_REQUEST, "address must look like AA:BB:CC:DD:EE:FF");
    }
    match bt.run(address, b.action) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

pub fn router(handle: BluetoothHandle) -> Router {
    Router::new()
        .route("/api/bluetooth/status", get(status))
        .route("/api/bluetooth/scan", post(scan))
        .route("/api/bluetooth/scan/stop", post(scan_stop))
        .route("/api/bluetooth/discoverable", post(discoverable).put(discoverable))
        .route("/api/bluetooth/device", post(device))
        .with_state(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, Prop)]) -> Props {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn device(pairs: &[(&str, Prop)]) -> HashMap<String, Props> {
        let mut p = props(pairs);
        p.insert("Adapter".into(), Prop::Str(ADAPTER.into()));
        HashMap::from([(DEVICE_IFACE.to_string(), p)])
    }

    fn sample() -> Objects {
        use Prop::*;
        HashMap::from([
            ("/org/bluez".into(), HashMap::from([("org.bluez.AgentManager1".into(), Props::new())])),
            (ADAPTER.into(), HashMap::from([(ADAPTER_IFACE.into(), props(&[
                ("Address", Str("B8:27:EB:84:42:94".into())),
                ("Alias", Str("airvinyl".into())),
                ("Powered", Bool(true)),
                ("Discoverable", Bool(true)),
                ("Pairable", Bool(true)),
            ]))])),
            ("/org/bluez/hci0/dev_F4_04_4C_1A_E5_B9".into(), device(&[
                ("Address", Str("F4:04:4C:1A:E5:B9".into())),
                ("Name", Str("AT-TT".into())),
                ("Class", Int(525352)),
                ("Icon", Str("audio-card".into())),
                ("Paired", Bool(true)),
                ("Trusted", Bool(true)),
                ("Connected", Bool(false)),
            ])),
            ("/org/bluez/hci0/dev_67_09_75_A6_37_C8".into(), device(&[
                ("Address", Str("67:09:75:A6:37:C8".into())),
                ("RSSI", Int(-74)),
            ])),
            ("/org/bluez/hci0/dev_11_22_33_44_55_66".into(), device(&[
                ("Address", Str("11:22:33:44:55:66".into())),
                ("Name", Str("Phone".into())),
                ("RSSI", Int(-50)),
                ("UUIDs", List(vec![AUDIO_SOURCE_UUID.into()])),
            ])),
        ])
    }

    #[test]
    fn parses_adapter_and_devices() {
        let (adapter, devices) = parse_objects(&sample(), Some("f4:04:4c:1a:e5:b9"));
        let adapter = adapter.unwrap();
        assert_eq!(adapter.name, "airvinyl");
        assert!(adapter.discoverable);
        assert_eq!(devices.len(), 3);
        // Paired turntable first.
        assert_eq!(devices[0].name.as_deref(), Some("AT-TT"));
        assert_eq!(devices[0].kind, "audio");
        assert!(devices[0].capturing);
        assert_eq!(devices[1].kind, "audio_source");
        assert_eq!(devices[1].rssi, Some(-50));
        assert!(!is_relevant(&devices[2]), "unnamed devices are hidden");
    }

    #[test]
    fn converts_variants() {
        assert_eq!(Prop::from(&Variant::from(true)), Prop::Bool(true));
        assert_eq!(Prop::from(&Variant::from("x")), Prop::Str("x".into()));
        assert_eq!(Prop::from(&Variant::from(-74i16)), Prop::Int(-74));
        assert_eq!(Prop::from(&Variant::from(vec!["a", "b"])), Prop::List(vec!["a".into(), "b".into()]));
    }

    #[test]
    fn validates_addresses() {
        assert!(valid_address("F4:04:4C:1A:E5:B9"));
        assert!(!valid_address("F4:04:4C:1A:E5"));
        assert!(!valid_address("F4:04:4C:1A:E5:ZZ"));
        assert!(!valid_address("F4:04:4C:1A:E5:B9; rm"));
    }
}
