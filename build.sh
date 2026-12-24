#!/bin/bash
# Build airvinyl.
#   ./build.sh        native build (macOS for development, or on the Pi)
#   ./build.sh pi     cross-compile for 64-bit Raspberry Pi OS (needs Docker + `cargo install cross`)
#                     and pack it with the installer as dist/airvinyl-aarch64.tar.gz
#   ./build.sh pi pi@airvinyl.local     ...and install it on that Pi
#   ./build.sh bundle PATH              pack a binary that's already built

set -e

cd "$(dirname "$0")"

bundle() {
    local dir=dist/airvinyl
    rm -rf "$dir"
    mkdir -p "$dir"
    cp "$1" "$dir/pipewire-turntable-server"
    cp -R install.sh turntable-server.service config LICENSE "$dir/"
    # Keep macOS metadata out of the archive.
    COPYFILE_DISABLE=1 tar -czf dist/airvinyl-aarch64.tar.gz -C dist airvinyl
    (cd dist && shasum -a 256 airvinyl-aarch64.tar.gz > airvinyl-aarch64.tar.gz.sha256)
    echo "✅ Bundle: dist/airvinyl-aarch64.tar.gz"
}

if [[ "$1" == "bundle" ]]; then
    bundle "${2:?usage: ./build.sh bundle PATH}"
    exit 0
fi

if [[ "$1" == "pi" ]]; then
    TARGET=aarch64-unknown-linux-gnu
    echo "🦀 Cross-compiling for Raspberry Pi ($TARGET)..."
    CARGO_PROFILE_RELEASE_STRIP=true cross build --release --target "$TARGET"
    bundle "target/$TARGET/release/pipewire-turntable-server"
    if [[ -n "$2" ]]; then
        echo "🚀 Installing on $2..."
        scp dist/airvinyl-aarch64.tar.gz "$2:/tmp/"
        ssh -t "$2" 'cd /tmp && tar -xzf airvinyl-aarch64.tar.gz && sudo airvinyl/install.sh'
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
