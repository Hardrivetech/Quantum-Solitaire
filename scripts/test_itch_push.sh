#!/usr/bin/env bash
# Tests scripts/itch_push.sh against a fake `butler`.   Run: scripts/test_itch_push.sh
set -uo pipefail
cd "$(dirname "$0")/.."

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
PASS=0; FAIL=0
ok()  { PASS=$((PASS+1)); echo "  ok   $1"; }
bad() { FAIL=$((FAIL+1)); echo "  FAIL $1"; }
expect() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

# Fake butler: logs every call; behaviour is chosen with FAKE_MODE.
cat > "$WORK/butler" <<'EOF'
#!/usr/bin/env bash
echo "$*|KEY=$BUTLER_API_KEY" >> "$FAKE_LOG"
case "$1" in
  status)
    case "$FAKE_MODE" in
      invalid) echo "itch.io API error (403): /wharf/builds: invalid key" >&2; exit 1 ;;
      missing) echo "itch.io API error (404): project not found" >&2; exit 1 ;;
      *)       echo "web: no builds yet"; exit 0 ;;
    esac ;;
  push) exit 0 ;;
esac
EOF
chmod +x "$WORK/butler"

# Artifact layout produced by actions/download-artifact@v4
ART="$WORK/artifacts"
for d in linux-x64 windows-x64 macos-arm64 macos-x64; do
    mkdir -p "$ART/$d"; : > "$ART/$d/quantum-solitaire-2.0.0-$d.zip"
done
mkdir -p "$ART/web"
make_web_zip() { # $1 = output zip, remaining args = entry names (put at the zip top level)
    python3 - "$@" <<'PYEOF'
import sys, zipfile
out, names = sys.argv[1], sys.argv[2:]
with zipfile.ZipFile(out, "w") as z:
    for n in names:
        z.writestr(n, b"\0" * (200000 if n.endswith(".wasm") else 10))
PYEOF
}
make_web_zip "$ART/web/quantum-solitaire-web.zip" index.html mq_js_bundle.js quantumsolitaire.wasm

run() { # mode key target -> sets OUT and CODE
    : > "$WORK/log"
    OUT=$(FAKE_MODE="$1" FAKE_LOG="$WORK/log" BUTLER_API_KEY="$2" bash scripts/itch_push.sh "$ART" "$3" 2.0.0 "$WORK/butler" 2>&1)
    CODE=$?
}

echo "success path:"
run ok "secretkey123" "hardrivetech/quantum-solitaire"
expect "exits 0" '[ $CODE -eq 0 ]'
expect "pushes five builds" '[ "$(grep -c "^push" "$WORK/log")" -eq 5 ]'
expect "windows -> :windows" 'grep -q "windows-x64.zip hardrivetech/quantum-solitaire:windows --userversion 2.0.0" "$WORK/log"'
expect "linux -> :linux"     'grep -q "linux-x64.zip hardrivetech/quantum-solitaire:linux " "$WORK/log"'
expect "mac arm64 -> :mac"   'grep -q "macos-arm64.zip hardrivetech/quantum-solitaire:mac " "$WORK/log"'
expect "mac x64 -> :mac-intel (not :mac)" 'grep -q "macos-x64.zip hardrivetech/quantum-solitaire:mac-intel " "$WORK/log"'
expect "web -> :web"         'grep -q "quantum-solitaire-web.zip hardrivetech/quantum-solitaire:web " "$WORK/log"'
expect "credentials checked before the first push" '[ "$(head -1 "$WORK/log" | cut -d" " -f1)" = "status" ]'

echo "the exact failure you hit (invalid key):"
run invalid "badkey" "hardrivetech/quantum-solitaire"
expect "fails" '[ $CODE -ne 0 ]'
expect "gives actionable advice" 'grep -q "Generate a NEW key" <<<"$OUT"'
expect "nothing is pushed" '! grep -q "^push" "$WORK/log"'

echo "missing project:"
run missing "k" "hardrivetech/quantum-solitaire"
expect "fails with a clear message" '[ $CODE -ne 0 ] && grep -q "has no project" <<<"$OUT"'
expect "nothing is pushed" '! grep -q "^push" "$WORK/log"'

echo "the most common copy/paste mistakes:"
run ok $'secretkey123\n' "hardrivetech/quantum-solitaire"
expect "trailing newline is removed before use" '[ $CODE -eq 0 ] && grep -q "KEY=secretkey123$" "$WORK/log" && ! grep -q "KEY=secretkey123." "$WORK/log"'
expect "and a warning explains it" 'grep -q "contained whitespace or quotes" <<<"$OUT"'
run ok '"secretkey123"' "hardrivetech/quantum-solitaire"
expect "surrounding quotes are removed" '[ $CODE -eq 0 ] && grep -q "KEY=secretkey123$" "$WORK/log"'
run ok "secretkey123" "https://hardrivetech.itch.io/quantum-solitaire"
expect "a full itch.io URL is accepted as the target" '[ $CODE -eq 0 ] && grep -q "hardrivetech/quantum-solitaire:web" "$WORK/log"'
run ok "secretkey123" "https://hardrivetech.itch.io/quantum-solitaire/"
expect "URL with a trailing slash too" '[ $CODE -eq 0 ] && grep -q "hardrivetech/quantum-solitaire:web" "$WORK/log"'

echo "a broken web build never reaches itch.io (the 'Failed to find index.html' page):"
make_web_zip "$ART/web/quantum-solitaire-web.zip" web/index.html web/mq_js_bundle.js web/quantumsolitaire.wasm
run ok "secretkey123" "hardrivetech/quantum-solitaire"
expect "files inside a folder: upload is refused" '[ $CODE -ne 0 ] && grep -q "not something itch.io can run" <<<"$OUT"'
expect "and the reason is explained" 'grep -q "TOP LEVEL" <<<"$OUT"'
expect "the web channel is not pushed" '! grep -q ":web" "$WORK/log"'
make_web_zip "$ART/web/quantum-solitaire-web.zip" quantum-solitaire-web.zip
run ok "secretkey123" "hardrivetech/quantum-solitaire"
expect "a zip nested in a zip is refused with the right hint" '[ $CODE -ne 0 ] && grep -q "another zip" <<<"$OUT"'
make_web_zip "$ART/web/quantum-solitaire-web.zip" index.html mq_js_bundle.js quantumsolitaire.wasm
run ok "secretkey123" "hardrivetech/quantum-solitaire"
expect "a correct web build uploads again" '[ $CODE -eq 0 ] && grep -q ":web" "$WORK/log"'

echo "bad input is rejected early:"
run ok "" "hardrivetech/quantum-solitaire"
expect "empty key" '[ $CODE -ne 0 ] && grep -q "BUTLER_API_KEY is empty" <<<"$OUT"'
run ok "k" "quantum-solitaire"
expect "target without a user" '[ $CODE -ne 0 ] && grep -q "must look like" <<<"$OUT"'
run ok "k" "a/b/c"
expect "target with too many parts" '[ $CODE -ne 0 ] && grep -q "must look like" <<<"$OUT"'
run ok "k" "hardrivetech/quantum solitaire"
expect "a space inside the target is an error, never silently 'fixed'" '[ $CODE -ne 0 ] && grep -q "must look like" <<<"$OUT" && ! grep -q "^push" "$WORK/log"'
run ok "k" $'  "hardrivetech/quantum-solitaire"\n'
expect "but stray quotes/newline around the target are trimmed" '[ $CODE -eq 0 ] && grep -q "hardrivetech/quantum-solitaire:web" "$WORK/log"'
EMPTY="$WORK/empty"; mkdir -p "$EMPTY"
: > "$WORK/log"; OUT=$(FAKE_MODE=ok FAKE_LOG="$WORK/log" BUTLER_API_KEY=k bash scripts/itch_push.sh "$EMPTY" "hardrivetech/quantum-solitaire" 2.0.0 "$WORK/butler" 2>&1); CODE=$?
expect "no zips found is an error, not a silent success" '[ $CODE -ne 0 ] && grep -q "no release zips" <<<"$OUT"'
expect "the key is never printed, only its length" '! grep -q "secretkey123" <<<"$OUT"'

echo
echo "$PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
