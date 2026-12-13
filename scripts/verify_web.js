#!/usr/bin/env node
// Headless checks for the browser build. Usage:
//   node scripts/verify_web.js <dist/web dir>
//
// 1. Every function the .wasm imports must be provided by gl.js or a plugin.
// 2. Plugin version numbers must match what the Rust crates report.
// 3. The localStorage plugin must work, and must degrade to in-memory storage
//    (instead of crashing the game) when localStorage throws, as it can inside
//    itch.io's sandboxed iframe.

const fs = require("fs");
const path = require("path");
const vm = require("vm");

const dir = process.argv[2];
if (!dir) {
    console.error("usage: node verify_web.js <web dir>");
    process.exit(2);
}

let failures = 0;
function check(ok, msg) {
    console.log((ok ? "  ok   " : "  FAIL ") + msg);
    if (!ok) failures++;
}

const wasmBytes = fs.readFileSync(path.join(dir, "quantumsolitaire.wasm"));
const wasm = new WebAssembly.Module(wasmBytes);
const imports = WebAssembly.Module.imports(wasm).filter((i) => i.kind === "function");
const exportNames = new Set(WebAssembly.Module.exports(wasm).map((e) => e.name));
const bundle = fs.readFileSync(path.join(dir, "mq_js_bundle.js"), "utf8");

console.log("wasm: " + imports.length + " imports, " + exportNames.size + " exports, " +
    (wasmBytes.length / 1024).toFixed(0) + " KiB");

// --- load the bundle's plugins into a stubbed browser ------------------------
// A stand-in for the DOM that accepts any call or property access, so gl.js's
// start-up code (canvas.focus(), getContext(...), addEventListener(...)) runs
// without a real browser. Only the plugin tables matter for these checks.
function anything() {
    const fn = function () { return anything(); };
    return new Proxy(fn, {
        get: (t, k) => (k === Symbol.toPrimitive ? () => 0 : k === "length" ? 0 : anything()),
        set: () => true,
        apply: () => anything(),
        construct: () => anything(),
    });
}

function makeContext(localStorage) {
    const noop = function () {};
    const ctx = {
        console: { log: noop, warn: noop, error: noop },
        document: anything(),
        window: { addEventListener: noop, localStorage, devicePixelRatio: 1, requestAnimationFrame: noop },
        navigator: { userAgent: "node", clipboard: anything() },
        location: { href: "http://localhost/" },
        requestAnimationFrame: noop,
        setTimeout: noop,
        fetch: () => new Promise(noop),
        performance: { now: () => 0 },
        AudioContext: function () { return anything(); },
        Uint8Array, Float32Array, Int8Array, Uint32Array, Int32Array, Float64Array, DataView,
        Uint16Array, Int16Array, ArrayBuffer, Object, Array, String, Number, Math, JSON, Promise, Date,
        WebAssembly, TextDecoder, TextEncoder,
    };
    ctx.window.window = ctx.window;
    ctx.window.document = ctx.document;
    vm.createContext(ctx);
    return { ctx };
}

function load(localStorage) {
    const { ctx } = makeContext(localStorage);
    // Everything in the bundle shares one global scope, like in a browser.
    vm.runInContext(bundle, ctx, { filename: "mq_js_bundle.js" });
    return ctx;
}

const ctx = load({ getItem() { return null; }, setItem() {}, removeItem() {}, key() { return null; }, length: 0, clear() {} });

// gl.js keeps its plugin list in a global `plugins` array and its import
// table in `importObject`.
check(typeof ctx.register_plugins === "function", "gl.js exposes the plugin loader");
vm.runInContext("register_plugins(plugins)", ctx);
const env = vm.runInContext("importObject.env", ctx);
const plugins = vm.runInContext("plugins", ctx);
console.log("plugins in bundle: " + plugins.map((p) => p.name + "@" + p.version).join(", "));

const missing = imports.map((i) => i.name).filter((n) => typeof env[n] !== "function");
check(missing.length === 0, "all " + imports.length + " wasm imports are provided" +
    (missing.length ? " (missing: " + missing.join(", ") + ")" : ""));

// --- plugin versions must match the Rust crates --------------------------------
for (const p of plugins) {
    const fn = p.name + "_crate_version";
    if (!exportNames.has(fn)) {
        // A plugin that is bundled but not used by the game is harmless.
        console.log("  note plugin '" + p.name + "' is bundled but unused by this build");
        continue;
    }
    // Exports need an instance to call; compare against the number embedded in
    // the exported function by instantiating with the real import table.
    const inst = new WebAssembly.Instance(wasm, { env: new Proxy(env, { get: (t, k) => t[k] || (() => 0) }) });
    const v = inst.exports[fn]();
    check(v === p.version, "plugin '" + p.name + "' version " + p.version + " matches crate (" + v + ")");
}
check(exportNames.has("quad_storage_crate_version"), "game uses the quad_storage plugin (saves will persist)");

// --- storage plugin behaviour -----------------------------------------------------
function storageApi(c) {
    const e = vm.runInContext("(function(){var o={env:{}}; plugins.forEach(function(p){p.register_plugin(o)}); return o.env;})()", c);
    const js = (v) => vm.runInContext("js_object", c)(v);
    const unwrap = (id) => vm.runInContext("consume_js_object", c)(id);
    const str = (s) => js(s);
    return {
        set: (k, v) => e.quad_storage_set(str(k), str(v)),
        get: (k) => {
            const key = str(k);
            const has = e.quad_storage_has_value(key);
            return has === 1 ? unwrap(e.quad_storage_get(key)) : null;
        },
        remove: (k) => e.quad_storage_remove(str(k)),
        length: () => e.quad_storage_length(),
        clear: () => e.quad_storage_clear(),
    };
}

console.log("storage plugin, working localStorage:");
{
    const data = {};
    const ls = {
        get length() { return Object.keys(data).length; },
        key: (i) => Object.keys(data)[i] ?? null,
        getItem: (k) => (k in data ? data[k] : null),
        setItem: (k, v) => { data[k] = String(v); },
        removeItem: (k) => { delete data[k]; },
        clear: () => { for (const k of Object.keys(data)) delete data[k]; },
    };
    const api = storageApi(load(ls));
    api.set("save.cfg", "variant=1\nvolume=0.5\n");
    check(api.get("save.cfg") === "variant=1\nvolume=0.5\n", "round-trips multi-line text");
    check(data["save.cfg"] !== undefined, "really writes to window.localStorage");
    check(api.get("nope") === null, "missing key reads as absent");
    api.set("emoji", "♠♥♦♣ héllo");
    check(api.get("emoji") === "♠♥♦♣ héllo", "round-trips unicode");
    api.set("save.cfg", "second");
    check(api.get("save.cfg") === "second", "overwrites");
    api.remove("save.cfg");
    check(api.get("save.cfg") === null, "removes");
    check(api.length() === 1, "length reflects contents");
    api.clear();
    check(api.length() === 0, "clear empties");
}

console.log("storage plugin, localStorage throws (sandboxed iframe / private mode):");
{
    const boom = () => { throw new Error("SecurityError: The operation is insecure."); };
    const ls = { getItem: boom, setItem: boom, removeItem: boom, key: boom, clear: boom };
    Object.defineProperty(ls, "length", { get: boom });
    let api;
    try { api = storageApi(load(ls)); } catch (e) { api = null; }
    check(api !== null, "plugin loads without throwing");
    if (api) {
        let threw = false;
        try {
            api.set("game.cfg", "state");
            check(api.get("game.cfg") === "state", "falls back to in-memory storage for this session");
            api.remove("game.cfg");
            check(api.get("game.cfg") === null, "remove works in fallback mode");
        } catch (e) { threw = true; console.log(e); }
        check(!threw, "never throws into the game loop");
    }
}

if (failures) {
    console.error("\n" + failures + " check(s) FAILED");
    process.exit(1);
}
console.log("\nweb bundle verified");
