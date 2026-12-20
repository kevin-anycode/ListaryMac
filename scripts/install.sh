#!/usr/bin/env bash
# Build and install ListaryMac.app into /Applications (or $1), then launch it.
set -euo pipefail
cd "$(dirname "$0")/.."

./scripts/build_app.sh

DEST="${1:-/Applications/ListaryMac.app}"
if [ -e "$DEST" ]; then
  echo "==> Replacing existing ${DEST}"
  rm -rf "$DEST"
fi
cp -R dist/ListaryMac.app "$DEST"
echo "==> Installed ${DEST}"
open "$DEST"
