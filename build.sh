#!/bin/sh
# Cross-compile immich-pi-frame as a static ARMv6 (Raspberry Pi Zero W) binary.
# Usage: ./build.sh [--features https]
set -eu

TARGET=arm-unknown-linux-musleabihf
HERE=$(cd "$(dirname "$0")" && pwd)
TC_DIR=${TOOLCHAIN_DIR:-$HERE/.toolchain}
PREFIX=$TC_DIR/arm-linux-musleabihf-cross
CC=$PREFIX/bin/arm-linux-musleabihf-gcc

if [ ! -x "$CC" ]; then
    echo "==> fetching musl.cc ARMv6 cross toolchain into $TC_DIR"
    mkdir -p "$TC_DIR"
    curl -fsSL https://musl.cc/arm-linux-musleabihf-cross.tgz | tar xz -C "$TC_DIR"
fi

export CC_arm_unknown_linux_musleabihf="$CC"
export AR_arm_unknown_linux_musleabihf="$PREFIX/bin/arm-linux-musleabihf-ar"
export CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_LINKER="$CC"

rustup target add "$TARGET" >/dev/null 2>&1 || true

cd "$HERE"
cargo build --release --target "$TARGET" "$@"

BIN="target/$TARGET/release/immich-pi-frame"
echo "==> built $BIN"
ls -lh "$BIN"
command -v file >/dev/null 2>&1 && file "$BIN" || true
