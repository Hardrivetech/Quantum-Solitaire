#!/usr/bin/env bash
# Uploads the release zips to itch.io with butler.
#
#   BUTLER_API_KEY=... scripts/itch_push.sh ARTIFACT_DIR TARGET VERSION [BUTLER_BIN]
#
#   ARTIFACT_DIR  folder whose sub-folders each hold one .zip (what download-artifact produces)
#   TARGET        "user/game" (a full https://user.itch.io/game URL is accepted too)
#   VERSION       shown on itch.io, e.g. 2.0.0
#   BUTLER_BIN    path to butler (default ./butler)
#
# Before pushing anything it checks the credentials, so a bad key fails fast with
# an explanation instead of a bare "403 invalid key" halfway through.
set -euo pipefail

ART="${1:?usage: itch_push.sh ARTIFACT_DIR TARGET VERSION [BUTLER_BIN]}"
TARGET_RAW="${2:?missing TARGET}"
VERSION="${3:?missing VERSION}"
BUTLER="${4:-./butler}"

fail() {
    echo "::error title=itch.io upload::$*"
    echo "ERROR: $*" >&2
    exit 1
}

# --- target: "user/game", also accepting https://user.itch.io/game -------------
# Trim only the ends (stray newline/quotes from copy-paste); never edit the middle,
# or a typo would silently point at a different project.
TARGET=$(printf '%s' "$TARGET_RAW" | sed -e "s/^[[:space:]\"']*//" -e "s/[[:space:]\"']*$//")
if [[ "$TARGET" =~ ^https?://([A-Za-z0-9_-]+)\.itch\.io/([A-Za-z0-9_-]+)/?([?#].*)?$ ]]; then
    TARGET="${BASH_REMATCH[1]}/${BASH_REMATCH[2]}"
    echo "ITCH_TARGET was a URL; using '$TARGET'"
fi
if [[ ! "$TARGET" =~ ^[A-Za-z0-9_-]+/[A-Za-z0-9_-]+$ ]]; then
    fail "ITCH_TARGET must look like 'username/game-url-slug' (for https://hardrivetech.itch.io/quantum-solitaire that is 'hardrivetech/quantum-solitaire'), but it is '$TARGET_RAW'."
fi

# --- key: strip whitespace/quotes that sneak in when pasting a secret ----------
RAW_KEY="${BUTLER_API_KEY:-}"
KEY=$(printf '%s' "$RAW_KEY" | tr -d '[:space:]"'"'")
[ -n "$KEY" ] || fail "BUTLER_API_KEY is empty. Add it under Settings > Secrets and variables > Actions > Secrets."
if [ "$KEY" != "$RAW_KEY" ]; then
    echo "::warning title=BUTLER_API_KEY::The secret contained whitespace or quotes (a trailing newline from copy/paste is the usual cause). They were removed for this run; re-save the secret without them."
fi
echo "using API key of ${#KEY} characters for $TARGET"
export BUTLER_API_KEY="$KEY"

# --- verify credentials before uploading anything ------------------------------
if ! STATUS=$("$BUTLER" status "$TARGET" 2>&1); then
    echo "$STATUS" >&2
    if grep -qi "invalid key" <<<"$STATUS"; then
        fail "itch.io rejected the API key (invalid key). Generate a NEW key at https://itch.io/user/settings/api-keys while logged in as the account that owns '$TARGET', paste it into the BUTLER_API_KEY *repository secret* with nothing else (no quotes, spaces or newline), and re-run. Check it is not stored as an Environment or Dependabot secret."
    fi
    if grep -qiE "not found|no such|404" <<<"$STATUS"; then
        fail "itch.io has no project '$TARGET'. Create the project page first (a draft is fine) and make sure the URL slug matches."
    fi
    fail "butler could not read the project status for '$TARGET'. See the log above."
fi
echo "$STATUS"

# --- push every platform -------------------------------------------------------
PY=$(command -v python3 || command -v python || true)
pushed=0
shopt -s nullglob
for f in "$ART"/*/*.zip "$ART"/*.zip; do
    case "$f" in
        *windows*)      channel=windows ;;
        *linux*)        channel=linux ;;
        *macos-arm64*)  channel=mac ;;
        *macos-x64*)    channel=mac-intel ;;
        *web*)          channel=web ;;
        *) echo "skipping $f (no channel for it)"; continue ;;
    esac
    if [ "$channel" = web ] && [ -n "$PY" ]; then
        "$PY" "$(dirname "$0")/check_web_zip.py" "$f" || fail "the web build is not something itch.io can run (see above). Nothing was uploaded for it."
    fi
    echo "==> $f -> $TARGET:$channel ($VERSION)"
    "$BUTLER" push "$f" "$TARGET:$channel" --userversion "$VERSION"
    pushed=$((pushed + 1))
done
[ "$pushed" -gt 0 ] || fail "no release zips found under '$ART'."
echo "uploaded $pushed build(s) to $TARGET"
echo "--- what itch.io now has:"
"$BUTLER" status "$TARGET" || true
