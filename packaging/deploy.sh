#!/bin/sh
# Copy the freshly built binary to a running frame and restart its service.
# Usage: PI_HOST=frame.local ./packaging/deploy.sh
set -eu

HERE=$(cd "$(dirname "$0")/.." && pwd)
BIN="$HERE/target/arm-unknown-linux-musleabihf/release/immich-pi-frame"
HOST=${PI_HOST:?set PI_HOST (e.g. frame.local)}
DEST=${PI_DEST:-/usr/local/bin/immich-pi-frame}

[ -f "$BIN" ] || { echo "build first: ./build.sh"; exit 1; }

echo "==> copying $BIN to $HOST:$DEST"
scp "$BIN" "root@$HOST:$DEST"

echo "==> restarting service on $HOST"
ssh "root@$HOST" 'if command -v rc-service >/dev/null 2>&1; then rc-service immich-pi-frame restart; else systemctl restart immich-pi-frame; fi'
