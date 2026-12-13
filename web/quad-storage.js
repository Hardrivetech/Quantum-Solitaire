// localStorage plugin for miniquad/macroquad, matching the `quad-storage-sys`
// crate's imports. Must be loaded after gl.js and sapp_jsutils.js and before
// the game is loaded.
//
// Games on itch.io run inside a sandboxed iframe, and some browsers throw a
// SecurityError the moment localStorage is touched (private mode, blocked
// third-party storage). In that case this falls back to an in-memory store so
// the game still runs, it just cannot remember anything between visits.

(function () {
    var memory = {};
    var store = null;

    function backend() {
        if (store) return store;
        try {
            var probe = "__quantum_solitaire_probe__";
            window.localStorage.setItem(probe, "1");
            window.localStorage.removeItem(probe);
            store = {
                length: function () { return window.localStorage.length; },
                key: function (i) { return window.localStorage.key(i); },
                get: function (k) { return window.localStorage.getItem(k); },
                set: function (k, v) { window.localStorage.setItem(k, v); },
                remove: function (k) { window.localStorage.removeItem(k); },
                clear: function () { window.localStorage.clear(); },
            };
        } catch (e) {
            console.warn("localStorage unavailable, progress will not be saved:", e);
            store = {
                length: function () { return Object.keys(memory).length; },
                key: function (i) { var k = Object.keys(memory)[i]; return k === undefined ? null : k; },
                get: function (k) { return Object.prototype.hasOwnProperty.call(memory, k) ? memory[k] : null; },
                set: function (k, v) { memory[k] = String(v); },
                remove: function (k) { delete memory[k]; },
                clear: function () { memory = {}; },
            };
        }
        return store;
    }

    // Writes can still fail later (quota exceeded); never let that kill the game loop.
    function safely(fn, fallback) {
        try { return fn(); } catch (e) { console.warn("storage error:", e); return fallback; }
    }

    function register_plugin(importObject) {
        importObject.env.quad_storage_length = function () {
            return safely(function () { return backend().length(); }, 0);
        };
        importObject.env.quad_storage_has_key = function (i) {
            return safely(function () { return backend().key(i) !== null ? 1 : 0; }, 0);
        };
        importObject.env.quad_storage_key = function (i) {
            return js_object(safely(function () { return backend().key(i); }, null));
        };
        importObject.env.quad_storage_has_value = function (key) {
            return safely(function () {
                return backend().get(get_js_object(key)) !== null ? 1 : 0;
            }, 0);
        };
        importObject.env.quad_storage_get = function (key) {
            return js_object(safely(function () { return backend().get(get_js_object(key)); }, null));
        };
        importObject.env.quad_storage_set = function (key, value) {
            safely(function () { backend().set(get_js_object(key), get_js_object(value)); });
        };
        importObject.env.quad_storage_remove = function (key) {
            safely(function () { backend().remove(get_js_object(key)); });
        };
        importObject.env.quad_storage_clear = function () {
            safely(function () { backend().clear(); });
        };
    }

    // `version` must equal the Rust crate's (major << 24) + (minor << 16) + patch;
    // quad-storage-sys 0.1.0 reports 0 << 24 + 1 << 16 + 0 = 65536.
    miniquad_add_plugin({ register_plugin: register_plugin, version: 65536, name: "quad_storage" });
})();
