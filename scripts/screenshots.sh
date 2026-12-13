#!/usr/bin/env bash
# Plays a fixed, scripted tour of the game and saves PNG screenshots of every
# screen (only the game's own window contents are captured, never the desktop).
#
#   scripts/screenshots.sh [output-dir]      # default: dist/screenshots
#
# Needs a display. Uses a throwaway config directory, so it never touches your
# real saves or settings. Handy for the itch.io page and as a release smoke test.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-dist/screenshots}"
cargo build --release --locked
CONFIG=$(mktemp -d)
trap 'rm -rf "$CONFIG"' EXIT
XDG_CONFIG_HOME="$CONFIG" QUANTUM_SOLITAIRE_SHOTS="$OUT" ./target/release/quantumsolitaire
ls -l "$OUT"
