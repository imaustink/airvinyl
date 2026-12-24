//! AirPlay speaker discovery through the system's Avahi daemon.
//!
//! Avahi already answers mDNS for the Pi (`airvinyl.local`). Asking it for
//! speakers with `avahi-browse` means we never open UDP 5353 ourselves, which
//! would compete with Avahi for unicast mDNS queries. The TXT records go
//! through airplay2-rs's own parser, so devices match what its browser finds.

use airplay_core::Device;
use airplay_discovery::TxtRecordParser;
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tracing::debug;

/// True if `avahi-browse` is on PATH.
pub fn available() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| dir.join("avahi-browse").is_file())
}

/// One resolved service from `avahi-browse -p -r`.
#[derive(Debug, PartialEq)]
pub struct Resolved {
    pub name: String,
    pub address: IpAddr,
    pub port: u16,
    pub txt: HashMap<String, String>,
}

/// Run `avahi-browse -prt <service>` and return its output, or what it printed
/// before `timeout` (a speaker that doesn't answer can hold up the rest).
async fn browse(service: &str, timeout: Duration) -> std::io::Result<String> {
    let mut child = Command::new("avahi-browse")
        .args(["-p", "-r", "-t", service])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut out = Vec::new();
    let _ = tokio::time::timeout(timeout, stdout.read_to_end(&mut out)).await;
    let _ = child.kill().await;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// AirPlay devices from Avahi, with RAOP details merged in like the library's
/// own browser does.
pub async fn scan(timeout: Duration) -> std::io::Result<Vec<Device>> {
    let (airplay, raop) = tokio::join!(browse("_airplay._tcp", timeout), browse("_raop._tcp", timeout));
    let airplay = airplay?;
    let raop = raop.unwrap_or_default();

    let mut devices: Vec<Device> = Vec::new();
    for r in group(parse(&airplay)) {
        match TxtRecordParser::parse_airplay_txt(&r.0, &r.1, r.2, r.3) {
            Ok(d) => devices.push(d),
            Err(e) => debug!("Skipping AirPlay service {}: {}", r.0, e),
        }
    }
    for r in group(parse(&raop)) {
        let Ok(rd) = TxtRecordParser::parse_raop_txt(&r.0, &r.1, r.2, r.3) else { continue };
        if let Some(d) = devices.iter_mut().find(|d| d.id == rd.id) {
            *d = TxtRecordParser::merge_device_info(d, &rd);
        }
    }
    Ok(devices)
}

/// A service's name, TXT record, addresses and port.
type Service = (String, HashMap<String, String>, Vec<IpAddr>, u16);

/// Merge rows for the same service seen on several interfaces/addresses.
fn group(rows: Vec<Resolved>) -> Vec<Service> {
    let mut out: Vec<Service> = Vec::new();
    for r in rows {
        if let Some(e) = out.iter_mut().find(|e| e.0 == r.name) {
            if !e.2.contains(&r.address) {
                e.2.push(r.address);
            }
        } else {
            out.push((r.name, r.txt, vec![r.address], r.port));
        }
    }
    out
}

/// Parse `avahi-browse -p -r` output, keeping resolved IPv4 rows.
///
/// Row format: `=;iface;IPv4;name;type;domain;host;address;port;"k=v" "k=v"`.
pub fn parse(output: &str) -> Vec<Resolved> {
    output
        .lines()
        .filter_map(|line| {
            let mut f = line.splitn(10, ';');
            if f.next()? != "=" {
                return None;
            }
            let _iface = f.next()?;
            if f.next()? != "IPv4" {
                return None;
            }
            let name = unescape(f.next()?);
            let (_type, _domain, _host) = (f.next()?, f.next()?, f.next()?);
            let address = f.next()?.parse().ok()?;
            let port = f.next()?.parse().ok()?;
            let txt = parse_txt(f.next().unwrap_or(""));
            Some(Resolved { name, address, port, txt })
        })
        .collect()
}

/// Undo avahi's `\DDD` (decimal byte) escapes in service names.
fn unescape(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if let Some(d) = bytes.get(i + 1..i + 4) {
                if d.iter().all(u8::is_ascii_digit) {
                    if let Ok(b) = std::str::from_utf8(d).unwrap().parse::<u8>() {
                        out.push(b);
                        i += 4;
                        continue;
                    }
                }
            }
            if let Some(&c) = bytes.get(i + 1) {
                out.push(c);
                i += 2;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `"k=v" "k2=v2"` TXT strings.
fn parse_txt(s: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut item = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        item.push(n);
                    }
                }
                '"' => break,
                _ => item.push(c),
            }
        }
        if let Some((k, v)) = item.split_once('=') {
            map.insert(k.to_ascii_lowercase(), v.to_string());
        } else if !item.is_empty() {
            map.insert(item.to_ascii_lowercase(), String::new());
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = concat!(
        "+;wlan0;IPv4;Living\\032Room;AirPlay Remote Video;local\n",
        "=;wlan0;IPv4;Stella\\226\\128\\153s\\032Room;AirPlay Remote Video;local;Stellas-Room.local;192.168.1.90;7000;",
        "\"srcvers=1005.13.2\" \"model=AudioAccessory5,1\" \"features=0x4A7FCA00,0x3C354BD0\" \"deviceid=A2:7F:F5:DA:70:89\" \"gpn=Home \\\"Theater\\\"\"\n",
        "=;wlan0;IPv6;Stella\\226\\128\\153s\\032Room;AirPlay Remote Video;local;Stellas-Room.local;fe80::1;7000;\"deviceid=A2:7F:F5:DA:70:89\"\n",
        "Failed to resolve service 'X' of type '_raop._tcp' in domain 'local': Timeout reached\n",
    );

    #[test]
    fn parses_resolved_ipv4_rows() {
        let rows = parse(SAMPLE);
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.name, "Stella\u{2019}s Room");
        assert_eq!(r.address.to_string(), "192.168.1.90");
        assert_eq!(r.port, 7000);
        assert_eq!(r.txt["deviceid"], "A2:7F:F5:DA:70:89");
        assert_eq!(r.txt["gpn"], "Home \"Theater\"");
    }

    #[test]
    fn library_parser_accepts_avahi_rows() {
        let rows = group(parse(SAMPLE));
        let (name, txt, addrs, port) = &rows[0];
        let d = TxtRecordParser::parse_airplay_txt(name, txt, addrs.clone(), *port).unwrap();
        assert_eq!(d.name, "Stella\u{2019}s Room");
        assert_eq!(d.model, "AudioAccessory5,1");
        assert!(d.supports_airplay2());
    }

    #[test]
    fn unescapes_names() {
        assert_eq!(unescape("Living\\032Room\\032\\0402\\041"), "Living Room (2)");
        assert_eq!(unescape("Austin\\039s"), "Austin's");
    }
}
