#!/usr/bin/env bash
# Builds the browser (WebAssembly) version and zips it for itch.io.
#
#   scripts/build_web.sh
#
# Output: dist/web/ (index.html, quantumsolitaire.wasm, mq_js_bundle.js) and
#         dist/quantum-solitaire-web.zip (index.html at the zip root, as itch.io requires).
#
# Requirements: `rustup target add wasm32-unknown-unknown`, node (for the
# verification step), python3. The JavaScript glue is assembled from the exact
# crate versions in Cargo.lock, so it can never drift out of sync with the .wasm.
set -euo pipefail
cd "$(dirname "$0")/.."

# Windows runners (Git Bash) may only provide `python`, not `python3`.
PY=$(command -v python3 || command -v python)

NAME=quantumsolitaire
OUT=dist/web
VERSION=$(cargo pkgid | sed 's/.*[#@]//')

"$PY" scripts/gen_notices.py --check

echo "==> building $NAME $VERSION for wasm32"
cargo build --release --target wasm32-unknown-unknown --locked

echo "==> assembling bundle"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "target/wasm32-unknown-unknown/release/$NAME.wasm" "$OUT/$NAME.wasm"

# Locate the JS files shipped inside the dependency crates.
crate_dir() {
    cargo metadata --format-version 1 --locked --filter-platform wasm32-unknown-unknown |
        python3 -c "import json,sys; m=json.load(sys.stdin); print(next(p['manifest_path'].rsplit('/',1)[0] for p in m['packages'] if p['name']=='$1'))"
}
MINIQUAD=$(crate_dir miniquad)
QUAD_SND=$(crate_dir quad-snd)
JSUTILS=$(crate_dir sapp-jsutils)

# Order matters: gl.js defines miniquad_add_plugin, which every plugin calls.
#
# sapp_jsutils.js and audio.js both declare a top-level `register_plugin`.
# Concatenated into one script the second would silently replace the first
# (function declarations hoist), leaving the sapp_jsutils imports undefined and
# the game unable to start. audio.js therefore gets its own function scope.
# (scripts/verify_web.js fails the build if any wasm import ends up unresolved.)
{
    cat "$MINIQUAD/js/gl.js"
    echo
    cat "$JSUTILS/js/sapp_jsutils.js"
    echo
    echo "(function () {"
    cat "$QUAD_SND/js/audio.js"
    echo
    echo "})();"
    cat web/quad-storage.js
} > "$OUT/mq_js_bundle.js"

cat > "$OUT/index.html" <<'HTML'
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, user-scalable=no">
<title>Quantum Solitaire</title>
<style>
    html, body { margin: 0; padding: 0; width: 100%; height: 100%; overflow: hidden; background: #0d1626; }
    canvas#glcanvas { display: block; width: 100%; height: 100%; outline: none; }
    #loading { position: fixed; inset: 0; display: flex; align-items: center; justify-content: center;
               color: #e8c95a; font: 20px/1.4 sans-serif; pointer-events: none; }
</style>
</head>
<body>
<canvas id="glcanvas" tabindex="1" oncontextmenu="return false;"></canvas>
<div id="loading">Loading Quantum Solitaire&hellip;</div>
<script src="mq_js_bundle.js"></script>
<script>
    load("quantumsolitaire.wasm");
    // The game draws its first frame within a couple of seconds; hide the notice then.
    setTimeout(function () { var l = document.getElementById("loading"); if (l) l.style.display = "none"; }, 3000);
    document.getElementById("glcanvas").focus();
</script>
</body>
</html>
HTML

cp THIRD_PARTY_NOTICES.txt LICENSE "$OUT/"

echo "==> verifying"
node scripts/verify_web.js "$OUT"

echo "==> zipping"
mkdir -p dist
ZIP="$PWD/dist/quantum-solitaire-web.zip"
rm -f "$ZIP"
"$PY" scripts/zipdir.py "$ZIP" "$OUT"
"$PY" scripts/check_web_zip.py "$ZIP"

echo
ls -l "$ZIP"
echo "Upload $ZIP to itch.io as an HTML5 project (tick 'This file will be played in the browser')."
