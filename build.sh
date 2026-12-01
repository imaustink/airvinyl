#!/bin/bash
# Build airvinyl.
#   ./build.sh        native build (macOS for development, or on the Pi)
#   ./build.sh pi     cross-compile for 64-bit Raspberry Pi OS (needs Docker + `cargo install cross`)
#   ./build.sh pi user@airvinyl.local   ...and copy to the Pi and restart the service

set -e

if [[ "$1" == "pi" ]]; then
    TARGET=aarch64-unknown-linux-gnu
    echo "🦀 Cross-compiling for Raspberry Pi ($TARGET)..."
    cross build --release --target "$TARGET"
    BIN="target/$TARGET/release/pipewire-turntable-server"
    echo "✅ Binary: $BIN"
    if [[ -n "$2" ]]; then
        echo "🚀 Deploying to $2..."
        scp "$BIN" "$2:/tmp/pipewire-turntable-server"
        ssh "$2" 'sudo systemctl stop turntable-server; mv /tmp/pipewire-turntable-server ~/ && sudo systemctl start turntable-server && systemctl --no-pager status turntable-server | head -5'
    fi
    exit 0
fi

echo "🦀 Building airvinyl..."
cargo build --release
echo "✅ Binary: target/release/pipewire-turntable-server"
echo ""
echo "🚀 To run locally without Bluetooth (feeds a test file instead):"
echo "   HTTP_PORT=8080 CAPTURE_CMD='ffmpeg -loglevel quiet -re -i song.flac -f s16le -ar 44100 -ac 2 -' ./target/release/pipewire-turntable-server"
echo ""
echo "📦 To cross-compile for Raspberry Pi: ./build.sh pi [user@host]"
