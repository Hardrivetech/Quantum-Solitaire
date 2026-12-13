#!/usr/bin/env bash
# Builds an optimised native release and zips it for itch.io.
#
#   scripts/package.sh                          # for the machine you are on
#   scripts/package.sh x86_64-pc-windows-msvc   # for another target (needs that target installed)
#
# Output: dist/quantum-solitaire-<version>-<platform>.zip containing the game,
# README.md, LICENSE and THIRD_PARTY_NOTICES.txt.
set -euo pipefail
cd "$(dirname "$0")/.."

# Windows runners (Git Bash) may only provide `python`, not `python3`.
PY=$(command -v python3 || command -v python)

TARGET="${1:-}"
VERSION=$(cargo pkgid | sed 's/.*[#@]//')

# Refuse to ship if a dependency licence changed without the notices being regenerated.
"$PY" scripts/gen_notices.py --check

if [ -n "$TARGET" ]; then
    echo "==> building $VERSION for $TARGET"
    cargo build --release --locked --target "$TARGET"
    BIN_DIR="target/$TARGET/release"
    TRIPLE="$TARGET"
else
    echo "==> building $VERSION for this machine"
    cargo build --release --locked
    BIN_DIR="target/release"
    TRIPLE=$(rustc -vV | sed -n 's/^host: //p')
fi

case "$TRIPLE" in
    *windows*) EXE="quantumsolitaire.exe"; LABEL="windows" ;;
    *apple*)   EXE="quantumsolitaire";     LABEL="macos" ;;
    *)         EXE="quantumsolitaire";     LABEL="linux" ;;
esac
case "$TRIPLE" in
    aarch64*) LABEL="$LABEL-arm64" ;;
    *)        LABEL="$LABEL-x64" ;;
esac

NAME="quantum-solitaire-$VERSION-$LABEL"
STAGE="dist/$NAME"
rm -rf "$STAGE" "dist/$NAME.zip"
mkdir -p "$STAGE"

cp "$BIN_DIR/$EXE" "$STAGE/$EXE"
cp README.md THIRD_PARTY_NOTICES.txt "$STAGE/"
cp LICENSE "$STAGE/"
chmod +x "$STAGE/$EXE"

"$PY" scripts/zipdir.py "dist/$NAME.zip" "$STAGE" --keep-top
echo
ls -l "dist/$NAME.zip"
echo "Binary size: $(du -h "$STAGE/$EXE" | cut -f1)"
