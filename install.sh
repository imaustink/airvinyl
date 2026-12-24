#!/bin/bash
# Set up AirVinyl on a Raspberry Pi. Safe to run again, to update or repair.
#
#   sudo ./install.sh                    from a release bundle or a checkout
#   curl -fsSL https://raw.githubusercontent.com/imaustink/airvinyl/main/install.sh | sudo bash
#                                        downloads the latest release first
#
# Options:
#   --binary PATH    install this build instead of the bundled one
#   --version TAG    download this release instead of the latest
#   --name NAME      Bluetooth name to show (default: airvinyl, or what's set now)
#   --no-start       set everything up but don't start it (used to build images)
#
# Needs Raspberry Pi OS Lite (64-bit), Trixie.
set -euo pipefail

REPO=imaustink/airvinyl
BIN=pipewire-turntable-server
BUNDLE=airvinyl-aarch64.tar.gz
STATE=/var/lib/airvinyl

say()  { printf '\n==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die()  { printf 'error: %s\n' "$*" >&2; exit 1; }

# Everything is in main() so a download that's cut short never runs half a script.
main() {
  local binary="" version="" name="" start=1
  while [ $# -gt 0 ]; do
    case "$1" in
      --binary|--version|--name)
        [ $# -ge 2 ] || die "$1 needs a value"
        case "$1" in --binary) binary=$2 ;; --version) version=$2 ;; --name) name=$2 ;; esac
        shift 2 ;;
      --no-start) start=0; shift ;;
      -h|--help) sed -n '2,/^set -euo/p' "$0" | sed -e '$d' -e 's/^# \{0,1\}//'; exit 0 ;;
      *) die "unknown option: $1" ;;
    esac
  done

  [ "$(id -u)" = 0 ] || die "run this with sudo"
  [ "$(dpkg --print-architecture 2>/dev/null)" = arm64 ] || die "needs 64-bit Raspberry Pi OS (arm64)"
  local glibc; glibc=$(dpkg-query -W -f '${Version}' libc6)
  dpkg --compare-versions "$glibc" ge 2.39 || die "needs Raspberry Pi OS Trixie (Debian 13) or newer"
  case "$name" in *[!A-Za-z0-9\ ._-]*) die "--name can use letters, numbers, spaces, dots, dashes and underscores" ;; esac

  # Files come from beside this script, or from a release when it was piped in.
  local src="" self="${BASH_SOURCE[0]:-}"
  if [ -n "$self" ] && [ -f "$self" ]; then src=$(cd "$(dirname "$self")" && pwd); fi
  [ -n "$src" ] && [ -f "$src/turntable-server.service" ] && [ -d "$src/config" ] || src=""
  if [ -z "$binary" ] && [ -n "$src" ]; then
    for b in "$src/$BIN" "$src/target/aarch64-unknown-linux-gnu/release/$BIN" "$src/target/release/$BIN"; do
      if [ -f "$b" ]; then binary=$b; break; fi
    done
  fi

  say "Installing packages"
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -q
  # Keep config files that are already there instead of stopping to ask.
  apt-get install -qy --no-install-recommends -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold \
    ca-certificates curl bluez bluez-alsa-utils bluez-tools avahi-daemon avahi-utils libnss-mdns iw rfkill

  if [ -z "$src" ] || [ -z "$binary" ]; then
    local url=https://github.com/$REPO/releases tmp
    if [ -n "$version" ]; then url=$url/download/$version; else url=$url/latest/download; fi
    say "Downloading AirVinyl ${version:-(latest release)}"
    tmp=$(mktemp -d)
    # shellcheck disable=SC2064  # $tmp is local, so it has to be filled in now
    trap "rm -rf '$tmp'" EXIT
    curl -fsSL --retry 3 -o "$tmp/$BUNDLE" "$url/$BUNDLE" || die "couldn't download $url/$BUNDLE"
    curl -fsSL --retry 3 -o "$tmp/$BUNDLE.sha256" "$url/$BUNDLE.sha256" || die "couldn't download the checksum"
    (cd "$tmp" && sha256sum -c --quiet "$BUNDLE.sha256") || die "the download is damaged; try again"
    tar -xzf "$tmp/$BUNDLE" -C "$tmp"
    src=$tmp/airvinyl
    [ -n "$binary" ] || binary=$src/$BIN
  fi
  [ -f "$binary" ] || die "no such file: $binary"

  say "Setting up Bluetooth"
  # bluealsa-aplay would play to the Pi's own sound card and take the audio from us.
  systemctl disable --now bluealsa-aplay.service 2>/dev/null || true
  local conf=/etc/bluetooth/main.conf
  if grep -qs "AirVinyl" "$conf"; then
    # Already ours. Leave any edits alone and only change the name if asked.
    if [ -n "$name" ]; then sed -i "s/^Name[ =].*/Name = $name/" "$conf"; fi
  else
    if [ -z "$name" ]; then name=$(sed -n 's/^[[:space:]]*Name[[:space:]]*=[[:space:]]*//p' "$conf" 2>/dev/null | head -1) || true; fi
    if [ -f "$conf" ]; then cp -p "$conf" "$conf.before-airvinyl"; fi
    install -D -m 644 "$src/config/bluetooth-main.conf" "$conf"
    sed -i "s/^Name[ =].*/Name = ${name:-airvinyl}/" "$conf"
  fi
  install -m 644 "$src/config/bt-agent.service" /etc/systemd/system/bt-agent.service

  say "Tuning for steady audio"
  install -m 644 "$src/config/airvinyl-tuning.service" /etc/systemd/system/
  if [ -d /etc/NetworkManager ]; then
    install -D -m 644 "$src/config/airvinyl-wifi-powersave.conf" /etc/NetworkManager/conf.d/airvinyl-wifi-powersave.conf
  fi

  say "Installing AirVinyl"
  if ! id airvinyl >/dev/null 2>&1; then
    useradd --system --home-dir "$STATE" --no-create-home --shell /usr/sbin/nologin airvinyl
  fi
  usermod -aG audio airvinyl   # BlueALSA only talks to root and the audio group
  install -d -o airvinyl -g airvinyl -m 700 "$STATE"

  # Older setups ran from a home folder. Bring speaker choices and pairings along.
  local unit=/etc/systemd/system/turntable-server.service old f
  old=$(sed -n 's/^WorkingDirectory=//p' "$unit" 2>/dev/null | head -1) || true
  if [ -n "$old" ] && [ "$old" != "$STATE" ] && [ -d "$old" ]; then
    for f in "$old"/airvinyl-settings.json "$old"/.airplay_sender_identity_*.json; do
      if [ -f "$f" ] && [ ! -e "$STATE/$(basename "$f")" ]; then
        install -o airvinyl -g airvinyl -m 600 "$f" "$STATE/"; echo "kept $(basename "$f") from $old"
      fi
    done
  fi
  # Your own settings live in /etc/default/airvinyl, which updates never touch.
  if [ ! -e /etc/default/airvinyl ]; then
    {
      echo "# AirVinyl settings, one NAME=value per line. The README lists them."
      echo "# Apply changes with: sudo systemctl restart turntable-server"
      sed -n 's/^Environment=//p' "$unit" 2>/dev/null | grep -v 'RUST_LOG=info' | sed -E 's/^"(.*)"$/\1/; s/^([A-Z_]+)=(.*)$/\1="\2"/' || true
    } > /etc/default/airvinyl
  fi
  if [ -f "$unit" ] && ! cmp -s "$unit" "$src/turntable-server.service"; then cp -p "$unit" "$unit.old"; fi
  install -m 644 "$src/turntable-server.service" "$unit"
  # Swap the file in with a rename, which works while the old one is running.
  install -m 755 "$binary" "/usr/local/bin/.$BIN.new"
  if [ -f "/usr/local/bin/$BIN" ]; then cp -p "/usr/local/bin/$BIN" "/usr/local/bin/$BIN.prev"; fi
  mv "/usr/local/bin/.$BIN.new" "/usr/local/bin/$BIN"

  local units="bluetooth bluealsa avahi-daemon bt-agent airvinyl-tuning turntable-server"
  if [ "$start" = 0 ]; then
    systemctl enable $units
    say "Installed. AirVinyl will start on the next boot."
    return
  fi

  say "Starting"
  systemctl daemon-reload
  systemctl enable -q $units
  rfkill unblock bluetooth 2>/dev/null || true
  if systemctl is-active -q NetworkManager; then systemctl reload NetworkManager || true; fi
  systemctl restart bluetooth || warn "Bluetooth didn't start"
  systemctl restart bluealsa bt-agent || warn "Bluetooth audio didn't start"
  systemctl restart avahi-daemon airvinyl-tuning || warn "some services didn't start"
  systemctl restart turntable-server

  local ok=0
  for _ in $(seq 20); do
    if curl -fs -m 2 -o /dev/null http://localhost/; then ok=1; break; fi
    sleep 1
  done
  [ "$ok" = 1 ] || { journalctl -u turntable-server -n 20 --no-pager >&2; die "AirVinyl didn't start; its log is above"; }
  systemctl is-active -q bluetooth || warn "Bluetooth isn't running, so nothing can connect yet. Try restarting the Pi."
  say "AirVinyl is ready. Open http://$(hostname).local/ and pick your speakers."
}

main "$@"
