<p align="center">
  <img src="assets/logo/airvinyl-icon-rounded.svg" alt="AirVinyl logo: a record with a slice of its grooves lifting off as pixelated waves" width="160">
</p>

# AirVinyl: Bluetooth → AirPlay 2 Proxy

AirVinyl turns a Raspberry Pi into a bridge between Bluetooth and AirPlay. Anything that can play to a Bluetooth speaker (a turntable, an Android phone, a Windows PC, an old MP3 player) can play to your **AirPlay 2 speakers** instead: HomePods, AirPlay 2 TVs and more, in sync across rooms.

Pair your device with the Pi once and pick your speakers on a web page. When music starts, the speakers start. When it goes quiet, they're released. The device doesn't need to support AirPlay or be on your Wi-Fi.

It started as a way to play a Bluetooth turntable through HomePods, which is where the name and the record come from. Nothing in it is specific to turntables.

> ### 🙌 Made possible by Lucas McGartland
> AirVinyl exists because of [**airplay2-rs**](https://github.com/lmcgartland/airplay2-rs), the open-source AirPlay 2 sender by [**Lucas McGartland**](https://github.com/lmcgartland). When this project started, we couldn't find a working open-source way to send AirPlay 2 audio, so getting music to a HomePod meant putting VLC and an Apple device in the middle. Lucas's library handles the hard part: pairing, encryption, timing and multi-room sync. We couldn't have done this without that work. If you like AirVinyl, please go give [airplay2-rs](https://github.com/lmcgartland/airplay2-rs) a star.

Built in **Rust** for maximum performance and reliability on Raspberry Pi.

**Runs on:** Raspberry Pi Zero 2 W, 3, 4 or 5 with Raspberry Pi OS Lite 64-bit (Trixie). Tested on a Zero 2 W and a Pi 4.

**Architecture:** Bluetooth A2DP → BlueALSA → airvinyl → AirPlay 2 speakers

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)

## ✨ Features

- 🛜 **Direct AirPlay 2 output** - Streams to HomePods and other AirPlay 2 speakers using [airplay2-rs](https://github.com/lmcgartland/airplay2-rs). No phone or Mac in between.
- 🏠 **Multi-room sync** - Pick several speakers and they play in sync (PTP timing). A HomePod stereo pair shows up as one speaker.
- 🎶 **Automatic start and stop** - Starts streaming when music starts, releases the speakers after it goes quiet
- ⏯️ **Speaker controls** - Pausing from the HomePod / Control Center pauses the stream; play resumes it
- 🎛️ **Web control page** - Pair your devices, pick speakers, set volume, pair an Apple TV, and watch the input level at `http://airvinyl.local/`
- 🔵 **Bluetooth pairing from the browser** - Scan, pair, connect and forget devices without SSH. Audio follows whichever paired device is connected.
- 🎧 **Any Bluetooth source** - The Pi looks like a Bluetooth speaker, so any device that plays Bluetooth audio (A2DP) can connect
- 🚀 **Rust Performance** - Async I/O and a real-time audio thread, light enough for a Pi Zero 2 W
- 💪 **Memory Efficient** - ~5-10MB RAM usage (vs ~50MB in Python)
- ✅ **Production Ready** - Systemd service, automatic reconnection, comprehensive error handling
- 📊 **Monitoring** - JSON status API with playback state, input level and stream health
- ⚡ **Optimized for Pi** - CPU governor, network buffers, and USB power management tuned for audio

## 🎯 What This Does

**The Problem:** AirPlay speakers like the HomePod don't accept Bluetooth audio, and plenty of things that play music can't use AirPlay: turntables, Android phones, Windows PCs, older players.

**The Solution:** AirVinyl runs on a Raspberry Pi and passes audio from one to the other. It:
1. Appears as "airvinyl" (or your chosen name) when you scan for Bluetooth devices
2. Accepts audio from your device over Bluetooth (A2DP)
3. Sends it straight to the AirPlay 2 speakers you picked, starting when the music does

**Some examples:**
- Drop the needle on a Bluetooth turntable and hear the record in the living room and kitchen, in sync.
- Play from an Android phone or a Windows PC to HomePods.
- Give an older Bluetooth player whole-home audio.

**Good to know:** AirPlay adds a delay of about 1–2 seconds. That's fine for music, but not for video or games. Only one device can play at a time.

## 📋 Requirements

### Hardware
- **Raspberry Pi 4** (recommended - 2GB or 4GB model)
  - Also works: Pi 3 Model B+, Pi 5, Pi Zero 2 W
  - **NOT supported:** Original Pi Zero W (Bluetooth hardware limitations)
- **MicroSD Card** - 8GB minimum, 16GB+ recommended (Class 10 or UHS-I)
- **Power Supply** - Official Raspberry Pi USB-C power supply (5V 3A for Pi 4)
- **Network** - Ethernet cable OR WiFi
- **Bluetooth Device** - Any A2DP-capable audio source (turntable, phone, computer)

### Operating system
**Raspberry Pi OS Lite (64-bit), based on Debian 13 "Trixie".** The installer checks for this. Older versions (Bookworm) and 32-bit won't run the prebuilt app. We test on the 2025-12-04 release.

## ⚡ Setup

### 1. Flash the SD card

In [Raspberry Pi Imager](https://www.raspberrypi.com/software/):
1. Pick your Pi, then **Raspberry Pi OS (other)** → **Raspberry Pi OS Lite (64-bit)**. Check that it says Trixie.
2. In the settings, set the hostname to `airvinyl`, choose a username and password, enter your Wi-Fi details and country, and turn on SSH.
3. Write the card, put it in the Pi and give it a few minutes to start.

### 2. Run the installer

```bash
ssh <your-username>@airvinyl.local
curl -fsSL https://raw.githubusercontent.com/imaustink/airvinyl/main/install.sh | sudo bash
```

It installs BlueALSA and Avahi, sets up Bluetooth and pairing, tunes the Pi for steady audio, and starts AirVinyl. Run it again any time to update or repair. Your speakers, pairings and settings are kept. To see what it does first, read [install.sh](install.sh).

To show a different name in Bluetooth menus, end the command with `sudo bash -s -- --name "Living Room Pi"`.

### 3. Connect your music

Open **http://airvinyl.local/**. Put your turntable, phone or other player in pairing mode, tap **Scan**, then **Pair**. Or turn on **Visible to new devices** and pick `airvinyl` in the device's own Bluetooth menu.

### 4. Pick your speakers

1. Open **http://airvinyl.local/** on any phone or computer on your network.
2. Wait for the speaker list to load (a few seconds), tick one or more speakers, and press **Use selected speakers**.
   - One speaker: streams directly, with "AirVinyl" shown as Now Playing and pause/play from the speaker.
   - Several speakers: they play as a synced group. The first one you tick leads the sync.
3. Play something on your Bluetooth device. Within a couple of seconds the status changes to **Playing** and the speakers start.

**What happens automatically:**

| Situation | What airvinyl does |
|---|---|
| Music starts (input above `AIRPLAY_SILENCE_DBFS`) | Connects to your speakers and starts streaming |
| Quiet for `AIRPLAY_IDLE_TIMEOUT_SECS` (default 90 s) | Disconnects so the speakers are free for other things. The default is long enough to flip a record without disconnecting. |
| You pause on the HomePod / Control Center | Pauses the stream; press play to resume |
| Someone else AirPlays to the speaker | Steps aside and waits for the music to stop and start again (or **Play** on the web page) before reconnecting |
| Speaker drops off Wi-Fi | Retries after 5 s, 10 s, 20 s, … up to 60 s |

**Apple TV:** Tick it, press **Pair**, and type the 4-digit PIN shown on the TV. You only have to do this once.

**Compatibility:** HomePod / HomePod mini and most AirPlay 2 speakers that accept HomeKit transient pairing work. That includes speakers that advertise Apple's MFi authentication, as long as they also offer transient pairing: a Sonos Move has been tested on its own, but not yet in a group with HomePods. Speakers with no pairing method we can use are shown as "Not supported" and can't be ticked. The AirPlay receiver built into macOS currently rejects this sender's pairing. The control page shows a stereo-paired HomePod set as one speaker and always picks both halves. See [airplay2-rs](https://github.com/lmcgartland/airplay2-rs) for the current device list.

**Latency:** Expect about 3 seconds from your device to the speaker. Most of that is buffering, so short Wi-Fi stalls don't become gaps in the music.

---

## 🔧 Troubleshooting

Start by running the installer again. It puts back anything that's missing or stopped.

**A device can't find or connect to the Pi**
```bash
systemctl status bluetooth bluealsa bt-agent   # all three should be active
bluealsa-cli status                            # should list "A2DP-sink"
hciconfig hci0 class                           # should say "Audio/Video, Loudspeaker"
```
Check that **Visible to new devices** is on. If it still won't connect, tap **Forget** on the control page, forget `airvinyl` on the device too, and pair again.

**It's connected, but there's no sound**
```bash
bluealsa-cli list-pcms                         # lists your device while it's connected
systemctl is-active bluealsa-aplay             # should be "inactive", or it takes the audio
curl -s http://localhost/api/airplay/status    # playback state, input level, last error
```

**Audio skips or cuts out**
```bash
iw dev wlan0 get power_save                    # should be "off"
cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor   # should be "performance"
```
Move the Pi closer to the router, or use Ethernet if it has it. On the Zero 2 W, Wi-Fi and Bluetooth share one radio, and every speaker gets its own copy of the music, so using fewer speakers also helps. While music plays, the log reports every 30 seconds how many packets had to be resent.

**Logs and restarting**
```bash
journalctl -u turntable-server -f
sudo systemctl restart turntable-server
```

---

## 📊 API Reference

### `GET /`
Control page: AirPlay speakers, volume, status, input level meter.

### AirPlay API

All bodies are JSON. Changes are saved to `airvinyl-settings.json`.

| Method & path | Body | Does |
|---|---|---|
| `GET /api/airplay/status` | | Phase (`idle`, `connecting`, `streaming`, `paused`, `standing_by`, `retrying`, `disabled`), connected speakers, input level, last error |
| `GET /api/airplay/speakers` | | AirPlay 2 speakers from the last scan. Scans (up to ~4 s) if there is no recent list, or with `?refresh=true` |
| `POST /api/airplay/targets` | `{"targets": ["Living Room", "Kitchen"]}` | Speakers to stream to (names or device IDs). The first one leads group sync. |
| `POST /api/airplay/volume` | `{"volume": 0.4}` or `{"volume": null}` | Volume 0–1 applied when streaming. `null` leaves the speakers' volume alone. |
| `POST /api/airplay/enabled` | `{"enabled": false}` | Turn AirPlay output off/on |
| `POST /api/airplay/play` | | Start now, even without signal, or resume after a pause |
| `POST /api/airplay/stop` | | Stop and stand by until music stops and starts again |
| `POST /api/airplay/pair/start` | `{"speaker": "Bedroom Apple TV"}` | Show a pairing PIN on an Apple TV |
| `POST /api/airplay/pair/finish` | `{"speaker": "...", "pin": "1234"}` | Finish pairing and save the key |

### Bluetooth API

| Method & path | Body | Does |
|---|---|---|
| `GET /api/bluetooth/status` | | Adapter state, scan state, devices (`?all=1` includes non-audio devices), which device audio comes from, and the result of the last action |
| `POST /api/bluetooth/scan` | `{"seconds": 30}` | Look for Classic Bluetooth devices (5–300 s) |
| `POST /api/bluetooth/scan/stop` | | Stop looking |
| `POST /api/bluetooth/device` | `{"address": "AA:BB:CC:DD:EE:FF", "action": "pair"}` | `pair` (pair, trust and connect), `connect`, `disconnect` or `forget`. Runs in the background; poll status for the result. |
| `POST /api/bluetooth/discoverable` | `{"on": true}` | Let other devices find the Pi and connect to it |

```bash
curl -s http://airvinyl.local/api/airplay/status | jq
curl -X POST http://airvinyl.local/api/airplay/targets -H 'Content-Type: application/json' \
     -d '{"targets": ["Living Room"]}'
```

---

## ⚙️ Configuration

### Environment Variables

Put these in `/etc/default/airvinyl`, one per line. Updates leave that file alone.

**Available variables:**
- `BLUETOOTH_MAC` - Optional preferred Bluetooth source (e.g., `AA:BB:CC:DD:EE:FF`), used when several are connected. If unset, audio comes from whichever paired source is connected. Pair devices from the web page.
- `RUST_LOG` - Logging level: `error`, `warn`, `info`, `debug`, `trace`
- `HTTP_PORT` - HTTP port (default `80`)

**AirPlay:**

| Variable | Default | Meaning |
|---|---|---|
| `AIRPLAY_TARGETS` | *(none)* | Comma-separated speaker names or device IDs. Only used until you save a choice on the web page. |
| `AIRPLAY_SILENCE_DBFS` | `-55` | Input level that counts as "music playing" |
| `AIRPLAY_IDLE_TIMEOUT_SECS` | `90` | Quiet time before the speakers are released |
| `AIRPLAY_REARM_SECS` | `10` | After stepping aside, a quiet gap this long re-arms automatic start |
| `AIRPLAY_RENDER_DELAY_MS` | `1500` | How long speakers hold audio before playing it, in ms. Longer survives worse Wi-Fi; keep it below 2000. |
| `AIRPLAY_TITLE` / `AIRPLAY_ARTIST` | `AirVinyl` / `Bluetooth audio` | Now Playing text (single speaker) |
| `AIRPLAY_DISABLED` | | `1` to turn off AirPlay output |
| `AIRVINYL_SETTINGS` | `airvinyl-settings.json` | Where web-page choices are saved |
| `BLUEALSA_CLI` | auto | `bluealsa-cli` or `bluealsactl` |

**Development:**
- `CAPTURE_CMD` - Shell command that writes raw PCM to stdout, replacing BlueALSA (e.g. `ffmpeg -re -i song.flac -f s16le -ar 44100 -ac 2 -`). Use with `CAPTURE_FORMAT` (`S16_LE`), `CAPTURE_RATE`, and `CAPTURE_CHANNELS`. Lets you run and test the whole thing on a Mac.

**Example:**
```bash
AIRPLAY_TARGETS="Living Room,Kitchen"
AIRPLAY_IDLE_TIMEOUT_SECS=120
```

Then restart:
```bash
sudo systemctl restart turntable-server
```

---

## 🛠️ Building from Source

On a Mac or Linux PC with Docker and [cross](https://github.com/cross-rs/cross) (`cargo install cross`):

```bash
git clone https://github.com/imaustink/airvinyl.git && cd airvinyl
./build.sh pi                              # build and pack dist/airvinyl-aarch64.tar.gz
./build.sh pi <your-username>@airvinyl.local   # ...and install it on the Pi
```

You can also build on the Pi itself with `cargo build --release`, then `sudo ./install.sh`. It's slow, and a Zero 2 W may run out of memory.

To publish a release, push a tag such as `v0.2.0`. GitHub Actions builds the bundle that the installer downloads.

### Testing on Mac (Development Only)

Bluetooth capture only works on Linux, but `CAPTURE_CMD` lets you feed in any audio and test everything else on a Mac, including streaming to real AirPlay speakers:

```bash
./build.sh
HTTP_PORT=8080 \
CAPTURE_CMD='ffmpeg -loglevel quiet -re -i song.flac -f s16le -ar 44100 -ac 2 -' \
./target/release/pipewire-turntable-server
# open http://localhost:8080/ and pick a speaker
```

---

## 🚀 Technical Details

### Architecture

```
┌─────────────────────────────────────────────────────────────┐
│  Bluetooth Device (Turntable, Phone, Computer)              │
│  Codec: SBC / aptX / AAC                                    │
└───────────────────────┬─────────────────────────────────────┘
                        │ A2DP Connection
┌───────────────────────▼─────────────────────────────────────┐
│  Raspberry Pi Bluetooth (BlueZ + BlueALSA)                  │
│  • BlueZ: Bluetooth stack                                   │
│  • BlueALSA: A2DP profile registration + decoding to PCM    │
└───────────────────────┬─────────────────────────────────────┘
                        │ PCM Audio Stream
┌───────────────────────▼─────────────────────────────────────┐
│  bluealsa-cli capture subprocess                            │
│  Reads: /org/bluealsa/hci0/dev_XX_XX_XX_XX_XX_XX/a2dpsnk   │
└───────────────────────┬─────────────────────────────────────┘
                        │ Raw PCM Data
┌───────────────────────▼─────────────────────────────────────┐
│  PcmTap: S16/S24/S32 → i16 frames, level meter              │
│  (detects music starting and stopping)                      │
└───────────┬─────────────────────────────────────────────────┘
            │ LivePcmFrame (crossbeam channel)
┌───────────▼──────────────────────┐
│  AirPlay supervisor (airplay2-rs)│
│  • Discovery (mDNS)              │
│  • HomeKit transient pairing     │
│  • ALAC encode, RTP, NTP / PTP   │
│  • Group sync, retry, keepalive  │
└───────────┬──────────────────────┘
            ▼
   HomePods / AirPlay 2 speakers
```

### Implementation Stack

- **Language:** Rust 1.93.0+ 
- **Runtime:** Tokio (async multi-threaded)
- **HTTP Framework:** Axum 0.7
- **Audio Capture:** BlueALSA via `bluealsa-cli` subprocess
- **Bluetooth:** BlueZ 5.66+ with BlueALSA
- **Audio Output:** AirPlay 2 via airplay2-rs (ALAC over RTP)

### Performance Metrics

| Metric | Raspberry Pi 4 | Pi Zero 2 W |
|--------|----------------|-------------|
| CPU Usage | 5-10% | 15-20% |
| Memory | ~5-10MB | ~5-10MB |

**Comparison to Python implementation:**
- **5x lower memory** (~5-10MB vs ~50MB)
- **2x lower CPU** (~5-10% vs ~15-25%)
- **Better stability** (no GIL contention, proper async)

### Bluetooth Connection Process (Technical Details)

Understanding what happens during a successful connection:

1. **Device enters pairing mode** - Broadcasts that it's an A2DP source looking for a sink
2. **Pi is discoverable** - The device sees "airvinyl" as available audio device
3. **Device initiates connection** - Connects TO the Pi (not the other way around)
4. **BlueZ accepts connection** - The Pi presents itself as a loudspeaker
5. **The device queries SDP** - Asks "do you support A2DP sink service?"
6. **BlueALSA responds** - "Yes, A2DP SBC sink available at /org/bluez/hci0/A2DP/SBC/sink/1"
7. **Authentication** - bt-agent auto-accepts with NoInputNoOutput mode (no PIN required)
8. **Trust check** - Connection succeeds because device was trusted beforehand
9. **Connection established** - The device shows solid LED, Pi shows "Connected: yes"
10. **Audio streaming begins** - BlueALSA creates PCM stream when the device plays music

**Why previous connection attempts fail:**
- **Without BlueALSA:** PipeWire/WirePlumber alone doesn't register A2DP profiles with BlueZ's SDP server. The device queries SDP and gets "0 services" response.
- **Without trust:** Authentication fails repeatedly, causing connection flapping (connect/disconnect loops).
- **Without correct class:** The device doesn't recognize Pi as audio receiver.

---

## 🔩 Implementation Notes

### Implementation
- **Language:** Rust 1.93.0
- **Runtime:** Tokio async runtime
- **HTTP Framework:** Axum (high-performance async web framework)
- **Audio Capture:** bluealsa-cli subprocess with BlueALSA integration
- **Audio Output:** AirPlay 2 via airplay2-rs

### Audio Pipeline

```
Bluetooth Device (SBC/aptX/AAC) 
    ↓
BlueZ (Bluetooth stack)
    ↓
BlueALSA (A2DP sink, decoded to PCM)
    ↓
BlueALSA PCM (/org/bluealsa/hci0/dev_XX_XX_XX_XX_XX_XX/a2dpsnk/source)
    ↓
bluealsa-cli open (captures raw PCM)
    ↓
PcmTap (level meter, music start/stop detection)
    ↓
airplay2-rs (ALAC encode, encrypt, sync)
    ↓
AirPlay 2 speakers
```

### Audio Format
- **Input Codec:** A2DP (SBC, aptX, or AAC from Bluetooth)
- **Capture:** 16, 24 or 32-bit PCM from BlueALSA
- **Output:** ALAC over AirPlay 2

### Performance Characteristics
- **Memory Usage:** ~5-10MB (vs ~50MB Python)
- **CPU Usage:** ~5-10% on Pi 4 (vs ~15-25% Python)
- **Latency:** About 3 seconds from your device to the speaker, mostly buffering

### System Requirements
- **Hardware:** Raspberry Pi 4 (2GB+), Pi 3B+, Pi 5, or Pi Zero 2 W
- **RAM:** 512MB minimum (1GB recommended)
- **CPU:** ARM Cortex-A53 or newer

---

## 📚 Repository Structure

```
airvinyl/
├── src/
│   ├── pipewire-turntable-server.rs    # Capture, HTTP server, main
│   ├── airplay.rs                      # AirPlay 2 supervisor + /api/airplay
│   ├── pcm.rs                          # PCM conversion, level meter, fan-out
│   ├── web.rs                          # Low-priority web server thread, control page
│   ├── icons.rs                        # Favicon, home screen icons, web manifest
│   └── control.html                    # Web control page (served at /)
├── assets/logo/                        # Logo files, usage notes and generator
├── config/
│   ├── airvinyl-tuning.service         # Boot-time OS tuning for AirPlay
│   ├── airvinyl-wifi-powersave.conf    # NetworkManager: keep Wi-Fi power saving off
│   ├── bluetooth-main.conf             # Bluetooth name and device type
│   └── bt-agent.service                # Accepts pairing without a PIN
├── Cargo.toml                          # Rust dependencies
├── install.sh                          # Sets up or updates a Pi
├── build.sh                            # Builds for Mac or Pi, packs releases
├── turntable-server.service            # The systemd service
└── README.md                           # This file
```

---

## 🤝 Contributing

Contributions welcome! Please:
1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Commit your changes (`git commit -m 'Add amazing feature'`)
4. Push to the branch (`git push origin feature/amazing-feature`)
5. Open a Pull Request

---

## 📄 License

GNU General Public License v3.0 or later. See [LICENSE](LICENSE).

airvinyl was MIT licensed until AirPlay 2 support was added. It now links [airplay2-rs](https://github.com/lmcgartland/airplay2-rs), which is GPL-3.0-or-later, so the project as a whole is GPL-3.0-or-later.

---

## 🎯 Project Status

**Status:** Production Ready ✅

This project has been tested extensively on Raspberry Pi 4 with an Audio Technica AT-TT turntable and various iOS/macOS devices.

**Known Working Configurations:**
- ✅ Raspberry Pi 4 4GB + AT-TT Turntable
- ✅ Raspberry Pi Zero 2 W + AT-TT Turntable + HomePods
- ✅ Raspberry Pi OS Lite (Debian 13 "Trixie") 64-bit
- ✅ BlueALSA 4.3.1 + BlueZ 5.82

---

## 🙏 Acknowledgments

**Above all, [Lucas McGartland](https://github.com/lmcgartland) and the [airplay2-rs contributors](https://github.com/lmcgartland/airplay2-rs/graphs/contributors)**, whose AirPlay 2 sender makes this whole project possible.

Thanks also to:

- [Rust Programming Language](https://www.rust-lang.org/) - For making systems programming accessible
- [Tokio](https://tokio.rs/) - Async runtime excellence
- [Axum](https://github.com/tokio-rs/axum) - Clean web framework
- [BlueALSA Project](https://github.com/Arkq/bluez-alsa) - Essential A2DP support
- [BlueZ](http://www.bluez.org/) - Linux Bluetooth stack
- [Raspberry Pi Foundation](https://www.raspberrypi.org/) - Affordable, capable hardware
- [Audio Technica](https://www.audio-technica.com/) - The AT-TT turntable that started this project

---

## ❓ FAQ

**Q: Which AirPlay speakers work?**  
A: HomePod and HomePod mini, plus speakers and TVs that accept HomeKit transient pairing. Apple TV works after a one-time PIN pairing on the web page. A Sonos Move works on its own; grouping it with HomePods is untested. Speakers that offer no pairing method we can use are marked "Not supported" in the speaker list.

**Q: Why not use PulseAudio/PipeWire directly for Bluetooth?**  
A: PipeWire doesn't register A2DP profiles with BlueZ's SDP server. Devices querying for audio sinks get "0 services" and refuse to connect. BlueALSA solves this by properly registering the A2DP sink endpoints.

**Q: Can I use this with multiple Bluetooth devices?**  
A: Yes! Pair each one from the web page. The server plays whichever paired source is connected, or prefers one set via `BLUETOOTH_MAC`. However, only one device can stream at a time (Bluetooth limitation).

**Q: What's the latency?**  
A: About 3 seconds from your device to the speaker, mostly buffering to ride out Wi-Fi stalls. `AIRPLAY_RENDER_DELAY_MS` changes it.

**Q: Do I need a turntable?**  
A: No. Anything that can play to a Bluetooth speaker should work, since the Pi looks like one: phones, computers, tablets, music players. Most of our testing has been with an Audio Technica AT-TT turntable, so please open an issue if another device gives you trouble.

**Q: Can I use it for video or games?**  
A: Not really. The 1–2 second AirPlay delay puts the sound well behind the picture.

---

## 📞 Getting Help

Try the [troubleshooting](#-troubleshooting) steps first. If you're still stuck, open an issue with your Pi model, what you're connecting, and the output of `journalctl -u turntable-server -n 100`.
