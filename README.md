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

**Tested on:** Raspberry Pi 4 (4GB) with Raspberry Pi OS Lite (Debian 13 "Trixie")  
**Also works on:** Raspberry Pi 3/5, Pi Zero 2 W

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

### Software
- Raspberry Pi OS Lite (64-bit) - Debian 13 "Trixie" or Debian 12 "Bookworm"
- BlueALSA (installed in setup)
- Rust toolchain (for building from source)

### For Development/Cross-Compilation
- Mac, Linux, or Windows PC with Rust and cross-compilation tools
- Or build directly on the Pi (slower but simpler)

## ⚡ Quick Start (TL;DR)

```bash
# 1. Flash Raspberry Pi OS Lite to SD card (use Raspberry Pi Imager)
# 2. Boot Pi, SSH in: ssh pi@airvinyl.local
# 3. Run the complete setup:

sudo apt update && sudo apt upgrade -y
sudo apt install -y bluez-alsa-utils libasound2-plugin-bluez avahi-utils
sudo systemctl stop bluealsa-aplay && sudo systemctl disable bluealsa-aplay

# Set Bluetooth class to Audio Sink (CRITICAL)
sudo hciconfig hci0 class 0x200414

# Build and deploy server (cross-compile or on Pi)
# See "Building" section below for detailed instructions

# 4. Start the server
sudo systemctl enable --now turntable-server

# 5. Open http://airvinyl.local/
#    Source:    put your device in pairing mode, press Scan, then Pair
#               (or pick "airvinyl" from the device's own Bluetooth menu)
#    Speakers:  tick your AirPlay speakers and save
#    Play something. The speakers start by themselves.
```

Detailed step-by-step guide below ↓

---

## 📖 Complete Setup Guide

### Step 1: Flash Raspberry Pi OS Lite to SD Card

1. **Download Raspberry Pi Imager**
   - Mac: `brew install --cask raspberry-pi-imager`
   - Or download from: https://www.raspberrypi.com/software/

2. **Flash the OS**
   - Insert SD card into your computer
   - Open Raspberry Pi Imager
   - Click "Choose Device" → Select your Pi model
   - Click "Choose OS" → **Raspberry Pi OS (other)** → **Raspberry Pi OS Lite (64-bit)**
   - Click "Choose Storage" → Select your SD card

3. **Configure Settings** (Click the gear icon or press Cmd+Shift+X)
   ```
   ✓ Set hostname: airvinyl (or your preferred name)
   ✓ Enable SSH
     └─ Use password authentication
   ✓ Set username and password
     └─ Username: pi (or your preferred username)
     └─ Password: [your password]
   ✓ Configure wireless LAN (if using WiFi)
     └─ SSID: [your WiFi name]
     └─ Password: [your WiFi password]
     └─ Country: US (or your country)
   ✓ Set locale settings
     └─ Time zone: America/New_York (or your timezone)
     └─ Keyboard layout: us (or your layout)
   ```

4. **Write to SD Card**
   - Click "Save" on settings
   - Click "Write"
   - Wait for write and verification to complete (5-10 minutes)
   - Eject SD card

---

### Step 2: Boot and Connect to Your Pi

1. **Insert SD card** into Raspberry Pi
2. **Connect power** (Pi will boot automatically)
3. **Wait 1-2 minutes** for first boot to complete
4. **Find your Pi on the network:**

```bash
# Try connecting via hostname (usually works)
ssh pi@airvinyl.local

# If hostname doesn't work, find IP address:
# On Mac/Linux:
ping airvinyl.local
# or
arp -a | grep -i "b8:27:eb\|dc:a6:32\|e4:5f:01"

# On Windows:
# Use "Advanced IP Scanner" or check your router's DHCP client list
```

5. **First login:**
```bash
ssh pi@airvinyl.local
# Or: ssh pi@<IP_ADDRESS>
# Enter the password you set in Step 1
```

**Troubleshooting connection:**
- Make sure Pi and computer are on same network
- Try `ssh pi@raspberrypi.local` if you didn't change hostname
- Check router admin panel for Pi's IP address
- Wait 2-3 minutes after first boot

---

### Step 3: Update System

```bash
# Update system packages
sudo apt update && sudo apt upgrade -y

# Reboot to apply all updates
sudo reboot
```

Wait for Pi to reboot (~30 seconds), then SSH back in.

---

### Step 4: Install BlueALSA and Avahi

**⚠️ CRITICAL:** BlueALSA is REQUIRED for the Pi to function as a Bluetooth audio receiver. Without it, Bluetooth devices won't see the Pi as an audio sink.

**Why BlueALSA?**
- Registers A2DP sink profiles with BlueZ's Service Discovery Protocol (SDP)
- Without this registration, your Bluetooth device queries SDP and gets "0 services available"
- PipeWire alone does NOT advertise A2DP profiles - you MUST use BlueALSA
- Decodes Bluetooth audio (SBC/aptX/AAC) to PCM for streaming

```bash
# Install BlueALSA and Avahi for mDNS discovery
sudo apt install -y bluez-alsa-utils libasound2-plugin-bluez avahi-utils

# Disable auto-play service (we'll capture audio ourselves)
sudo systemctl stop bluealsa-aplay
sudo systemctl disable bluealsa-aplay

# Verify BlueALSA is running and has registered A2DP sink
sudo systemctl status bluealsa
# Should show: "Exporting media endpoint object: /org/bluez/hci0/A2DP/SBC/sink/1"

# Check registered profiles
bluealsa-cli status
# Should show:
#   Profiles:
#     A2DP-source : SBC
#     A2DP-sink   : SBC
```

**Why disable bluealsa-aplay?**
- The service automatically plays audio through ALSA speakers
- This blocks our server from accessing the audio stream
- We disable it so airvinyl can capture the audio instead

---

### Step 5: Configure Bluetooth as Audio Sink

**CRITICAL:** The Pi must advertise itself as a Bluetooth Audio SINK (receiver), not just a generic Bluetooth device.

### Step 5: Configure Bluetooth as Audio Sink

**CRITICAL:** The Pi must advertise itself as a Bluetooth Audio SINK (receiver), not just a generic Bluetooth device.

**Understanding Bluetooth Classes:**
- `0x00000414` = Generic computer (devices ignore it for audio)
- `0x00200414` = Audio/Video device with Audio Sink capability (what we need!)
- The "20" prefix is critical - it's the Audio/Video major device class

#### Configure Bluetooth Settings

```bash
# Create Bluetooth configuration
sudo tee /etc/bluetooth/main.conf > /dev/null << 'EOF'
[General]
Name = airvinyl
Class = 0x200414
DiscoverableTimeout = 0
Discoverable = yes
PairableTimeout = 0
Pairable = yes
EOF

# Restart Bluetooth
sudo systemctl restart bluetooth
```

#### Verify and Fix Bluetooth Class

```bash
# Check if class was applied correctly
bluetoothctl show | grep Class
# MUST show: "Class: 0x00200414" (with the "00" prefix)
```

**⚠️ COMMON ISSUE:** BlueZ sometimes doesn't apply the class from main.conf correctly. If you see `Class: 0x00000414` instead of `0x00200414`, fix it manually:

```bash
# Manually set the correct class
sudo hciconfig hci0 class 0x200414

# Verify it's now correct
bluetoothctl show | grep Class
# Should NOW show: "Class: 0x00200414" ✓
```

#### Make Bluetooth Class Persistent

The `hciconfig` command doesn't persist across reboots. Choose ONE method to make it permanent:

**Method 1: Systemd Service (Recommended)**
```bash
sudo tee /etc/systemd/system/bluetooth-class.service > /dev/null << 'EOF'
[Unit]
Description=Set Bluetooth Class to Audio Sink
After=bluetooth.service
PartOf=bluetooth.service

[Service]
Type=oneshot
ExecStart=/usr/bin/hciconfig hci0 class 0x200414
RemainAfterExit=yes

[Install]
WantedBy=bluetooth.target
EOF

sudo systemctl daemon-reload
sudo systemctl enable bluetooth-class.service
sudo systemctl start bluetooth-class.service
```

**Method 2: rc.local Script**
```bash
# Create rc.local if it doesn't exist
if [ ! -f /etc/rc.local ]; then
    sudo tee /etc/rc.local > /dev/null << 'EOF'
#!/bin/bash
exit 0
EOF
    sudo chmod +x /etc/rc.local
fi

# Add Bluetooth class command before 'exit 0'
sudo sed -i '/^exit 0/i # Set Bluetooth class to Audio Sink\n/usr/bin/hciconfig hci0 class 0x200414\n' /etc/rc.local
```

**Verify persistence after reboot:**
```bash
sudo reboot
# After Pi reboots, SSH back in and check:
bluetoothctl show | grep Class
# Should show: "Class: 0x00200414" ✓
```

---

### Step 6: Set Up Automatic Pairing Agent
### Step 6: Set Up Automatic Pairing Agent

The bt-agent automatically accepts Bluetooth pairing requests without PIN prompts - essential for headless devices like turntables that can't display or enter PINs.

```bash
# Create systemd service for automatic pairing
sudo tee /etc/systemd/system/bt-agent.service > /dev/null << 'EOF'
[Unit]
Description=Bluetooth Auth Agent
After=bluetooth.service
PartOf=bluetooth.service

[Service]
Type=simple
ExecStart=/usr/bin/bt-agent -c NoInputNoOutput
Restart=always
RestartSec=5

[Install]
WantedBy=bluetooth.target
EOF

# Enable and start the service
sudo systemctl daemon-reload
sudo systemctl enable bt-agent
sudo systemctl start bt-agent

# Verify it's running
sudo systemctl status bt-agent
```

---

### Step 7: Pair Your Bluetooth Device

> **Easier way:** once the server is running (Step 9), open `http://airvinyl.local/`, put your device in pairing mode and use **Scan** → **Pair** in the Source card. It pairs, trusts and connects the device for you, and lets you connect, disconnect or forget it later. The manual steps below still work and are useful for troubleshooting.

**Important:** The device connects **TO** the Pi (not the other way around). The Pi is now a Bluetooth audio receiver.

#### Make Pi Discoverable

```bash
bluetoothctl power on
bluetoothctl discoverable on
bluetoothctl pairable on

# Verify settings
bluetoothctl show | grep -E "(Discoverable|Pairable|Class)"
# Should show:
#   Discoverable: yes
#   Pairable: yes
#   Class: 0x00200414
```

#### Pair and Connect Device

**🔑 CRITICAL:** Trust the device **BEFORE** it attempts to connect. This prevents connection flapping.

1. **Put your device in pairing mode**
   - AT-TT turntable: Press and hold Bluetooth button until LED is flashing
   - If previously paired to another device, reset first:
     - Hold button for ~10 seconds (turns off)
     - Wait 5 seconds
     - Hold button again until flashing (pairing mode)

2. **Start scanning and trust the device IMMEDIATELY when it appears**
   ```bash
   # Start Bluetooth scan
   bluetoothctl scan on
   
   # Wait for device to appear in scan results
   # You'll see something like:
   # [NEW] Device AA:BB:CC:DD:EE:FF AT-TT
   
   # List all discovered devices
   bluetoothctl devices
   
   # ⚠️ IMMEDIATELY trust the device (replace with your device's MAC)
   bluetoothctl trust <YOUR_DEVICE_MAC>
   
   # Stop scanning
   bluetoothctl scan off
   ```

3. **Wait 5-10 seconds for automatic connection**
   - The bt-agent will automatically accept the pairing request
   - The device will connect automatically because it's trusted
   - Turntable LED should change from flashing to solid when connected

4. **Verify connection and trust status**
   ```bash
   # Check device info (replace <YOUR_DEVICE_MAC> with your actual MAC address)
   bluetoothctl info <YOUR_DEVICE_MAC> | grep -E "(Connected|Trusted)"
   # Should show:
   #   Trusted: yes
   #   Connected: yes
   ```

**Why trust-before-connection works:**
- Trusting bypasses authentication failures that cause connection flapping
- The device (as A2DP source) initiates the connection TO the Pi (A2DP sink)
- BlueALSA's registered A2DP sink profile allows the connection to succeed
- Without trust first, connection repeatedly fails and creates connect/disconnect loops
- Enables automatic reconnection on boot and stable long-term operation

---

### Step 8: Build the Server

You have three options for building the Rust server:

#### Option A: Cross-Compile from Mac/Linux (Fastest - ~2 minutes)

**Requirements:**
- Rust toolchain
- Docker (for cross-compilation)

```bash
# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env

# Install cross-compilation tool
cargo install cross --git https://github.com/cross-rs/cross

# Clone repository
git clone https://github.com/yourusername/airvinyl.git
cd airvinyl

# Build for Raspberry Pi (64-bit ARM)
cross build --target aarch64-unknown-linux-gnu --release

# Copy to Pi
scp target/aarch64-unknown-linux-gnu/release/pipewire-turntable-server pi@airvinyl.local:~/

# Make executable
ssh pi@airvinyl.local "chmod +x ~/pipewire-turntable-server"
```

#### Option B: Build on Raspberry Pi (Slower - ~15-30 minutes)

```bash
# SSH into Pi
ssh pi@airvinyl.local

# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env

# Install build dependencies
sudo apt install -y pkg-config build-essential

# Clone repository
git clone git@github.com:imaustink/airvinyl.git
cd airvinyl

# Build
cargo build --release

# Move binary
cp target/release/pipewire-turntable-server ~/
```

#### Option C: Use Pre-Built Binary (Easiest)

Download from GitHub Releases page (coming soon).

---

### Step 9: Install Systemd Service

```bash
# Create systemd service
sudo tee /etc/systemd/system/turntable-server.service > /dev/null << 'EOF'
[Unit]
Description=AirVinyl: Bluetooth to AirPlay 2
After=network-online.target bluealsa.service bluetooth.target
Wants=network-online.target bluealsa.service

[Service]
Type=simple
User=pi
WorkingDirectory=/home/pi
# Optional: prefer this device when several paired sources are connected
# Environment="BLUETOOTH_MAC=AA:BB:CC:DD:EE:FF"
# Optional: speakers to use before you pick them on the web page
# Environment="AIRPLAY_TARGETS=Living Room,Kitchen"
Environment="RUST_LOG=info"
ExecStart=/home/pi/pipewire-turntable-server
Restart=always
RestartSec=5
Nice=-10
# Port 80, PTP ports 319/320 (multi-room), real-time audio thread
AmbientCapabilities=CAP_NET_BIND_SERVICE CAP_SYS_NICE

[Install]
WantedBy=multi-user.target
EOF

# Reload systemd
sudo systemctl daemon-reload

# Enable service to start on boot
sudo systemctl enable turntable-server

# Start the service
sudo systemctl start turntable-server

# Check status
sudo systemctl status turntable-server
```

**Service configuration notes:**
- `BLUETOOTH_MAC` - Optional. Audio comes from whichever paired device is connected; set this only to prefer one device when several sources are connected at once
- `User=pi` - Change to your username if different
- `Nice=-10` - Higher priority for audio processing
- `AmbientCapabilities=CAP_NET_BIND_SERVICE CAP_SYS_NICE` - Lets a non-root user bind port 80 and the PTP ports 319/320 (multi-room sync), and run the AirPlay sender thread at real-time priority
- `After=bluealsa.service` - Wait for BlueALSA to be ready
- `WorkingDirectory` - Where `airvinyl-settings.json` (your speaker choice and volume) and Apple TV pairing keys (`.airplay_sender_identity_*.json`) are saved

---

### Step 9b: Pick Your AirPlay Speakers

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

**Latency:** Expect about 1–2 seconds from your device to the speaker. That's normal for AirPlay.

---

### Step 10: Apply Performance Optimizations

> **Shortcut:** `config/airvinyl-tuning.service` applies the settings the AirPlay sender needs (CPU governor, Wi-Fi power saving off, low swappiness) at every boot:
> ```bash
> sudo apt install -y iw
> sudo cp config/airvinyl-tuning.service /etc/systemd/system/
> sudo cp config/airvinyl-wifi-powersave.conf /etc/NetworkManager/conf.d/
> sudo systemctl reload NetworkManager
> sudo systemctl enable --now airvinyl-tuning
> ```
> Wi-Fi power saving is the big one. If it's left on, the radio sleeps between packets and the speakers drop out.

These settings ensure smooth, uninterrupted audio streaming with no power-saving interference.

```bash
# Create rc.local for persistent optimizations
sudo tee /etc/rc.local > /dev/null << 'EOF'
#!/bin/bash

# CPU Performance Mode (no throttling)
echo performance | tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor > /dev/null

# Bluetooth Class (Audio Sink)
/usr/bin/hciconfig hci0 class 0x200414

# Disable USB Power Management
for usb in /sys/bus/usb/devices/*/power/control; do
  echo on > $usb 2>/dev/null
done

exit 0
EOF

sudo chmod +x /etc/rc.local

# Optimize network buffers for streaming
sudo tee -a /etc/sysctl.conf > /dev/null << 'EOF'

# Network buffer optimization for audio streaming
net.core.rmem_max = 16777216
net.core.wmem_max = 16777216
net.core.rmem_default = 1048576
net.core.wmem_default = 1048576
EOF

# Apply network settings immediately
sudo sysctl -p

# Apply all optimizations now
sudo /etc/rc.local

# Verify CPU governor
cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort -u
# Should show: performance

# Verify network buffers
cat /proc/sys/net/core/rmem_max
# Should show: 16777216
```

**What these do:**
- **CPU Performance Mode:** No throttling, keeps CPU at full speed
- **Network Buffers:** 16MB max (80x default) for smooth streaming
- **USB Power Management:** Disabled to prevent Bluetooth adapter sleep
- **Bluetooth Class:** Persists audio sink advertisement

**Performance impact:**
- Slightly higher power consumption (~0.5W)
- Eliminates audio stuttering and dropouts
- Ensures consistent low latency

---

### Step 11: Verify Everything Works

```bash
# 1. Check service is running
sudo systemctl status turntable-server

# 2. View live logs
sudo journalctl -u turntable-server -f

# 3. Check status API
curl http://localhost/api/airplay/status

# 4. Verify Bluetooth device is connected and trusted
bluetoothctl info <YOUR_DEVICE_MAC> | grep -E "(Connected|Trusted)"
# Both should be "yes"

# 5. Check BlueALSA has audio stream (play music first!)
bluealsa-cli list-pcms
# Should show your device's PCM when audio is playing
```

---

### Step 12: Verify Complete Setup

**✅ Success Indicators Checklist**

Before testing streaming, verify all components are working:

```bash
# 1. BlueALSA is running and registered A2DP sink profiles
sudo systemctl status bluealsa
# Should show: "Exporting media endpoint object: /org/bluez/hci0/A2DP/SBC/sink/1"

bluealsa-cli status
# Should show:
#   Profiles:
#     A2DP-source : SBC  
#     A2DP-sink   : SBC

# 2. Bluetooth class is correct
bluetoothctl show | grep Class
# MUST show: Class: 0x00200414 (not 0x00000414)

# 3. bt-agent is running
sudo systemctl status bt-agent
# Should show: "Agent registered"

# 4. Device is connected AND trusted
bluetoothctl info <YOUR_DEVICE_MAC> | grep -E "(Connected|Trusted)"
# Both should show: yes

# 5. Turntables: the Bluetooth LED is solid (not flashing) when connected

# 6. Server is running
sudo systemctl status turntable-server
# Should show: active (running)

# 7. When playing music, audio stream appears
bluealsa-cli list-pcms
# Should show PCM device for your source when audio is playing

# 8. Performance optimizations applied
cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort -u
# Should show: performance

cat /proc/sys/net/core/rmem_max
# Should show: 16777216
```

**If all checks pass, you're ready to stream! If any fail, see troubleshooting section.**

---

### Step 13: Play Something

Open `http://airvinyl.local/`, check that your device says "Connected" and that at least one speaker is ticked, then start some music. The page changes to "Playing" and the speakers start within a couple of seconds.

---

## 🔧 Troubleshooting

### Bluetooth Connection Issues

**Device won't connect:**
```bash
# 1. Verify Bluetooth class (MOST COMMON ISSUE)
bluetoothctl show | grep Class
# MUST show "Class: 0x00200414" not "0x00000414"

# Fix if wrong:
sudo hciconfig hci0 class 0x200414

# 2. Check bt-agent is running
sudo systemctl status bt-agent
# If not running:
sudo systemctl start bt-agent

# 3. Make Pi discoverable
bluetoothctl discoverable on
bluetoothctl pairable on

# 4. Verify BlueALSA registered A2DP sink
bluealsa-cli status
# Should show:
#   Profiles:
#     A2DP-source : SBC
#     A2DP-sink   : SBC

# If A2DP-sink is missing, restart BlueALSA:
sudo systemctl restart bluealsa
sudo journalctl -u bluealsa | grep "Exporting media endpoint"
# Should show: "Exporting media endpoint object: /org/bluez/hci0/A2DP/SBC/sink/1"

# 5. Reset device Bluetooth (for turntables)
# Hold Bluetooth button for 10 seconds (off), wait 5 seconds, hold again (pairing mode)

# 6. Remove device and re-pair with trust-first approach
bluetoothctl remove <DEVICE_MAC>
bluetoothctl scan on
# Wait for device to appear, then IMMEDIATELY:
bluetoothctl trust <DEVICE_MAC>
bluetoothctl scan off
# Wait 5-10 seconds for automatic connection
```

**Device connects but disconnects immediately (connection flapping):**
```bash
# ROOT CAUSE: Device not trusted before connection attempt
# SOLUTION: Trust the device
bluetoothctl trust <DEVICE_MAC>

# Verify trust status
bluetoothctl info <DEVICE_MAC> | grep Trusted
# Should show "Trusted: yes"

# If still flapping, remove and re-pair with trust-first:
bluetoothctl remove <DEVICE_MAC>
# Put device in pairing mode
bluetoothctl scan on
# When device appears:
bluetoothctl trust <DEVICE_MAC>
bluetoothctl scan off
# Wait for automatic connection
```

**Device was working but stopped connecting after reboot:**
```bash
# Check if Bluetooth class persisted
bluetoothctl show | grep Class
# If it shows 0x00000414 instead of 0x00200414:

# Verify bluetooth-class.service is enabled
sudo systemctl status bluetooth-class.service

# If not enabled or failing:
sudo systemctl enable bluetooth-class.service
sudo systemctl start bluetooth-class.service

# Manually set class and restart Bluetooth
sudo hciconfig hci0 class 0x200414
sudo systemctl restart bluetooth

# Device should reconnect automatically if trusted
bluetoothctl info <DEVICE_MAC> | grep -E "(Connected|Trusted)"
```

### Audio Stream Issues

**Server can't find audio stream:**
```bash
# 1. Make sure device is connected AND music is playing
bluetoothctl info <DEVICE_MAC> | grep Connected
# Should be "yes"

# 2. Check BlueALSA has the PCM stream
bluealsa-cli list-pcms
# Should show device when music is playing

# 3. Make sure bluealsa-aplay is disabled
sudo systemctl status bluealsa-aplay
# Should be "inactive (dead)"

# 4. Check server logs
sudo journalctl -u turntable-server -n 50

# 5. Restart server
sudo systemctl restart turntable-server
```

**Audio cuts out or stutters:**
```bash
# 1. Check playback state and stream health
curl http://localhost/api/airplay/status

# 2. Verify CPU is in performance mode
cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor
# Should show "performance"

# 3. Check network buffers
cat /proc/sys/net/core/rmem_max
# Should show "16777216"

# 4. View real-time logs for warnings
sudo journalctl -u turntable-server -f
```

### Service Issues

**Service won't start:**
```bash
# Check detailed error logs
sudo journalctl -u turntable-server -n 50 --no-pager

# Verify binary exists and is executable
ls -l ~/pipewire-turntable-server
# Should show "-rwxr-xr-x"

# Test running manually
cd ~
./pipewire-turntable-server
# Check for errors

# Verify BlueALSA is running
sudo systemctl status bluealsa

# Verify device is connected
bluetoothctl devices
bluetoothctl info <DEVICE_MAC>
```

**Service management commands:**
```bash
# Start service
sudo systemctl start turntable-server

# Stop service
sudo systemctl stop turntable-server

# Restart service
sudo systemctl restart turntable-server

# View status
sudo systemctl status turntable-server

# View logs (live)
sudo journalctl -u turntable-server -f

# View logs (last 50 lines)
sudo journalctl -u turntable-server -n 50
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

Set in the systemd service file:

```bash
sudo nano /etc/systemd/system/turntable-server.service
```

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
| `AIRPLAY_RENDER_DELAY_MS` | `500` | Extra buffering at the speaker for Wi-Fi hiccups |
| `AIRPLAY_TITLE` / `AIRPLAY_ARTIST` | `AirVinyl` / `Bluetooth audio` | Now Playing text (single speaker) |
| `AIRPLAY_DISABLED` | | `1` to turn off AirPlay output |
| `AIRVINYL_SETTINGS` | `airvinyl-settings.json` | Where web-page choices are saved |
| `BLUEALSA_CLI` | auto | `bluealsa-cli` or `bluealsactl` |

**Development:**
- `CAPTURE_CMD` - Shell command that writes raw PCM to stdout, replacing BlueALSA (e.g. `ffmpeg -re -i song.flac -f s16le -ar 44100 -ac 2 -`). Use with `CAPTURE_FORMAT` (`S16_LE`), `CAPTURE_RATE`, and `CAPTURE_CHANNELS`. Lets you run and test the whole thing on a Mac.

**Example:**
```ini
[Service]
Environment="AIRPLAY_TARGETS=Living Room,Kitchen"
Environment="RUST_LOG=info"
```

After editing, reload and restart:
```bash
sudo systemctl daemon-reload
sudo systemctl restart turntable-server
```

### Build-Time Configuration

Edit [src/pipewire-turntable-server.rs](src/pipewire-turntable-server.rs) and rebuild:

```rust
const CHUNK_SIZE: usize = 4096;           // Audio chunk size
const SERVER_PORT: u16 = 80;              // HTTP port (requires CAP_NET_BIND_SERVICE)
```

**Rebuild and deploy:**
```bash
cross build --target aarch64-unknown-linux-gnu --release
scp target/aarch64-unknown-linux-gnu/release/pipewire-turntable-server pi@airvinyl.local:~/
ssh pi@airvinyl.local "sudo systemctl restart turntable-server"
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
2. **Pi is discoverable** - The device sees "airvinyl" (class 0x00200414) as available audio device
3. **Device initiates connection** - Connects TO the Pi (not the other way around)
4. **BlueZ accepts connection** - Because Bluetooth class 0x00200414 is set (Audio/Video device)
5. **The device queries SDP** - Asks "do you support A2DP sink service?"
6. **BlueALSA responds** - "Yes, A2DP SBC sink available at /org/bluez/hci0/A2DP/SBC/sink/1"
7. **Authentication** - bt-agent auto-accepts with NoInputNoOutput mode (no PIN required)
8. **Trust check** - Connection succeeds because device was trusted beforehand
9. **Connection established** - The device shows solid LED, Pi shows "Connected: yes"
10. **Audio streaming begins** - BlueALSA creates PCM stream when the device plays music

**Why previous connection attempts fail:**
- **Without BlueALSA:** PipeWire/WirePlumber alone doesn't register A2DP profiles with BlueZ's SDP server. The device queries SDP and gets "0 services" response.
- **Without trust:** Authentication fails repeatedly, causing connection flapping (connect/disconnect loops).
- **Without correct class:** The device doesn't recognize Pi as audio receiver (class 0x00000414 = generic computer, not audio device).

### Bluetooth Connection Process (Technical Details)

Understanding what happens during a successful connection:

1. **Device enters pairing mode** - Broadcasts that it's an A2DP source looking for a sink
2. **Pi is discoverable** - The device sees "airvinyl" (class 0x00200414) as available audio device
3. **Device initiates connection** - Connects TO the Pi (not the other way around)
4. **BlueZ accepts connection** - Because Bluetooth class 0x00200414 is set (Audio/Video device)
5. **The device queries SDP** - Asks "do you support A2DP sink service?"
6. **BlueALSA responds** - "Yes, A2DP SBC sink available at /org/bluez/hci0/A2DP/SBC/sink/1"
7. **Authentication** - bt-agent auto-accepts with NoInputNoOutput mode (no PIN required)
8. **Trust check** - Connection succeeds because device was trusted beforehand
9. **Connection established** - The device shows solid LED, Pi shows "Connected: yes"
10. **Audio streaming begins** - BlueALSA creates PCM stream when the device plays music

**Why previous attempts failed:**
- **Without BlueALSA:** PipeWire/WirePlumber alone doesn't register A2DP profiles with BlueZ's SDP server. The device queries SDP and gets "0 services" response.
- **Without trust:** Authentication fails repeatedly, causing connection flapping (connect/disconnect loops).
- **Without correct class:** The device doesn't recognize Pi as audio receiver (class 0x00000414 = generic computer, not audio device).

```bash
# 1. FIRST: Verify Bluetooth class is correct (most common issue)
bluetoothctl show | grep Class
# MUST show "Class: 0x00200414" - if it shows "0x00000414" the Pi is NOT
# advertising as an audio sink and devices won't see it as an audio receiver!

# Fix incorrect class:
sudo hciconfig hci0 class 0x200414
bluetoothctl show | grep Class  # Verify it's now 0x00200414

# 2. Check if bt-agent is running (required for accepting pairing requests)
ps aux | grep bt-agent
# If not running, start it:
sudo systemctl status bt-agent
sudo systemctl start bt-agent

# 3. Make sure Pi is discoverable and pairable
bluetoothctl discoverable on
bluetoothctl pairable on
bluetoothctl show | grep -E "(Discoverable|Pairable|Class)"
# Should show:
#   Discoverable: yes
#   Pairable: yes  
#   Class: 0x00200414

# 4. If previously paired, remove the device and re-pair
bluetoothctl devices
bluetoothctl remove XX:XX:XX:XX:XX:XX

# 5. Put your device in pairing mode and select "airvinyl" from its Bluetooth menu
# The Pi will automatically accept the pairing request

# 6. CRITICAL: After pairing, TRUST the device
bluetoothctl trust XX:XX:XX:XX:XX:XX
bluetoothctl info XX:XX:XX:XX:XX:XX | grep -E "(Connected|Trusted)"
# Both should show "yes"
```

### If audio stream not found:
```bash
# 1. Verify PipeWire is running
systemctl --user status pipewire pipewire-pulse

# 2. Check if device is connected and trusted
bluetoothctl info XX:XX:XX:XX:XX:XX | grep -E "Connected|Trusted"

# 3. Start playing music on your device

# 4. Check server logs
sudo journalctl -u turntable-server -f

# 5. If needed, restart the server
sudo systemctl restart turntable-server
```

### If service won't start:
```bash
# Check logs for errors
sudo journalctl -u turntable-server -n 50

# Verify PipeWire is running
systemctl --user status pipewire pipewire-pulse

# Verify device is connected AND trusted
bluetoothctl devices
bluetoothctl info XX:XX:XX:XX:XX:XX | grep -E "Connected|Trusted"
# Both should be "yes"

# Make sure music is playing on your device
# Then restart the server
sudo systemctl restart turntable-server
```

### If audio cuts out:
```bash
# Check playback state and stream health
curl http://localhost/api/airplay/status

# View real-time logs
sudo journalctl -u turntable-server -f

# Restart service
sudo systemctl restart turntable-server
```

### Service management:
```bash
# Restart service
sudo systemctl restart turntable-server

# Stop service
sudo systemctl stop turntable-server

# Start service
sudo systemctl start turntable-server

# View status
sudo systemctl status turntable-server
```

---

## 🚀 Performance Optimizations

These optimizations ensure real-time audio streaming with no power-saving interference:

### Complete Optimization Script (Recommended)
```bash
# Create /etc/rc.local for CPU and USB optimizations
sudo bash -c 'cat > /etc/rc.local' << 'EOF'
#!/bin/bash
# Performance optimizations for audio streaming

# Set CPU governor to performance mode (no throttling)
echo performance | tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor > /dev/null

# Set Bluetooth class to Audio Sink
/usr/bin/hciconfig hci0 class 0x200414

# Disable USB power management
for usb in /sys/bus/usb/devices/*/power/control; do
  echo on > $usb 2>/dev/null
done

exit 0
EOF

sudo chmod +x /etc/rc.local

# Optimize network buffers for streaming
sudo bash -c 'cat >> /etc/sysctl.conf' << 'EOF'

# Network buffer optimization for audio streaming
net.core.rmem_max = 16777216
net.core.wmem_max = 16777216
net.core.rmem_default = 1048576
net.core.wmem_default = 1048576
EOF

# Apply network buffer settings immediately
sudo sysctl -p
```

### Verify Optimizations
```bash
# Check CPU governor (should show "performance")
cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort -u

# Check network buffers (should show 16777216)
cat /proc/sys/net/core/rmem_max

# Check Bluetooth class (should show 0x00200414)
bluetoothctl show | grep Class

# Check USB power management (should show "on")
cat /sys/bus/usb/devices/*/power/control | sort -u
```

### What These Do
- **CPU Governor:** Keeps CPU at full speed, no dynamic scaling (eliminates audio stuttering)
- **Network Buffers:** 16MB max (80x larger than default 208KB) for smooth network streaming
- **USB Power Management:** Disabled to prevent Bluetooth adapter from sleeping
- **Service Priority:** `Nice=-10` gives audio streaming higher scheduler priority

### Performance Impact
- **CPU Usage:** ~5-10% on Pi 4, ~15-20% on Pi Zero 2 W
- **Memory:** ~10MB
- **Power:** Slightly higher (~0.5W more) due to performance mode, but ensures glitch-free audio

---

## 🎛️ Configuration

### Runtime Configuration (No rebuild required)

Pair and switch devices from the web page. Audio comes from whichever paired source is connected. If you keep several connected at once, prefer one with the `BLUETOOTH_MAC` environment variable:

```bash
# Edit the service file
sudo nano /etc/systemd/system/turntable-server.service

# Add this line under [Service]:
Environment="BLUETOOTH_MAC=XX:XX:XX:XX:XX:XX"

# Reload and restart
sudo systemctl daemon-reload
sudo systemctl restart turntable-server
```

If `BLUETOOTH_MAC` is not set, or that device isn't connected, the server uses the first connected Bluetooth A2DP source.

### Building from Source

To modify the port or other constants:

```bash
# Clone the repository
git clone <repo>
cd airvinyl

# Edit src/pipewire-turntable-server.rs to customize:
# - Server port: SERVER_PORT constant

# Build using any method from Step 8:
# Option A (cross): cross build --target aarch64-unknown-linux-gnu --release
# Option B (musl): cargo build --release --target aarch64-unknown-linux-gnu
# Option C (Pi): cargo build --release

# Deploy and restart
scp target/aarch64-unknown-linux-gnu/release/pipewire-turntable-server pi@<PI_IP>:~/
ssh pi@<PI_IP> "sudo systemctl restart turntable-server"
```

### Testing on Mac (Development Only)

Bluetooth capture only works on Linux, but `CAPTURE_CMD` lets you feed in any audio and test everything else on a Mac, including streaming to real AirPlay speakers:

```bash
./build.sh
HTTP_PORT=8080 \
CAPTURE_CMD='ffmpeg -loglevel quiet -re -i song.flac -f s16le -ar 44100 -ac 2 -' \
./target/release/pipewire-turntable-server
# open http://localhost:8080/ and pick a speaker
```

### Configuration Constants

```rust
const CHUNK_SIZE: usize = 4096;              // Audio chunk size
const SERVER_PORT: u16 = 80;                 // HTTP server port (requires CAP_NET_BIND_SERVICE)
```

**Note:** Port 80 requires special privileges. The systemd service uses `AmbientCapabilities=CAP_NET_BIND_SERVICE` to allow the non-root user to bind to port 80.

---

## 📝 Quick Reference

**Check service status:**
```bash
sudo systemctl status turntable-server
```

**Restart service:**
```bash
sudo systemctl restart turntable-server
```

**View live logs:**
```bash
sudo journalctl -u turntable-server -f
```

**Check playback status:**
```bash
curl http://localhost/api/airplay/status
```

**Verify Bluetooth configuration (CRITICAL):**
```bash
# Check Bluetooth class - MUST be 0x00200414
bluetoothctl show | grep Class

# Fix if wrong:
sudo hciconfig hci0 class 0x200414

# Check discoverable/pairable:
bluetoothctl show | grep -E "(Discoverable|Pairable)"
```

**Connect device (device connects TO Pi, not from Pi):**
```bash
# Put device in pairing mode, it will connect to "airvinyl"
# After connection, trust the device:
bluetoothctl trust XX:XX:XX:XX:XX:XX
```

**List paired devices:**
```bash
bluetoothctl devices
```

**Check if device is connected and trusted:**
```bash
bluetoothctl info XX:XX:XX:XX:XX:XX | grep -E "(Connected|Trusted)"
# Both should show "yes"
```

---

## 🛠️ Technical Details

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
- **Latency:** About 1–2 seconds from your device to the speaker, normal for AirPlay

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
│   ├── bluetooth-main.conf.example     # Bluetooth configuration
│   └── config.example.json             # App configuration template
├── Cargo.toml                          # Rust dependencies
├── build.sh                            # Local Mac build script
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
A: About 1–2 seconds from your device to the speaker. That's normal for AirPlay.

**Q: Do I need a turntable?**  
A: No. Anything that can play to a Bluetooth speaker should work, since the Pi looks like one: phones, computers, tablets, music players. Most of our testing has been with an Audio Technica AT-TT turntable, so please open an issue if another device gives you trouble.

**Q: Can I use it for video or games?**  
A: Not really. The 1–2 second AirPlay delay puts the sound well behind the picture.

---

## 📞 Getting Help

1. **Start with troubleshooting section above** - covers 90% of issues
2. **Check Bluetooth class:** `bluetoothctl show | grep Class` → Must be `0x00200414`
3. **Verify BlueALSA:** `bluealsa-cli status` → Should show "A2DP-sink : SBC"
4. **Check logs:** `sudo journalctl -u turntable-server -f`
5. **Open an issue** on GitHub with logs and configuration details

---

**Setup time:** ~15-20 minutes on fresh Raspberry Pi  
**Difficulty:** Intermediate (basic Linux/SSH knowledge helpful)  
**Result:** Professional-quality network audio streaming from any Bluetooth device

Happy streaming! 🎵