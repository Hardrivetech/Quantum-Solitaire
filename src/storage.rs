//! Persistent key/value text storage with three interchangeable backends:
//!
//! * desktop: files in the user's config directory (written atomically),
//! * browser (WebAssembly): `localStorage` through `quad-storage`,
//! * unit tests: a private in-memory store per test thread, so tests exercise
//!   the real save/load code without ever touching the player's files.

#[cfg(test)]
mod backend {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static STORE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }

    pub fn read(name: &str) -> Option<String> {
        STORE.with(|s| s.borrow().get(name).cloned())
    }

    pub fn write(name: &str, data: &str) {
        STORE.with(|s| s.borrow_mut().insert(name.to_string(), data.to_string()));
    }

    pub fn remove(name: &str) {
        STORE.with(|s| s.borrow_mut().remove(name));
    }

    pub fn exists(name: &str) -> bool {
        STORE.with(|s| s.borrow().contains_key(name))
    }
}

#[cfg(all(not(test), target_arch = "wasm32"))]
mod backend {
    pub fn read(name: &str) -> Option<String> {
        quad_storage::STORAGE.lock().ok()?.get(name)
    }

    pub fn write(name: &str, data: &str) {
        if let Ok(mut s) = quad_storage::STORAGE.lock() {
            s.set(name, data);
        }
    }

    pub fn remove(name: &str) {
        if let Ok(mut s) = quad_storage::STORAGE.lock() {
            s.remove(name);
        }
    }

    pub fn exists(name: &str) -> bool {
        read(name).is_some()
    }
}

#[cfg(all(not(test), not(target_arch = "wasm32")))]
mod backend {
    use super::resolve_file;

    fn path(name: &str) -> Option<std::path::PathBuf> {
        resolve_file(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
            std::env::var_os("APPDATA"),
            name,
        )
    }

    pub fn read(name: &str) -> Option<String> {
        std::fs::read_to_string(path(name)?).ok()
    }

    /// Writes via a temp file + rename so a crash can never leave a truncated save.
    pub fn write(name: &str, data: &str) {
        let Some(path) = path(name) else {
            return;
        };
        if let Some(dir) = path.parent()
            && std::fs::create_dir_all(dir).is_err()
        {
            return;
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, data).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub fn remove(name: &str) {
        if let Some(path) = path(name) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub fn exists(name: &str) -> bool {
        path(name).is_some_and(|p| p.is_file())
    }
}

pub fn read(name: &str) -> Option<String> {
    backend::read(name)
}

pub fn write(name: &str, data: &str) {
    backend::write(name, data);
}

pub fn remove(name: &str) {
    backend::remove(name);
}

pub fn exists(name: &str) -> bool {
    backend::exists(name)
}

/// Directory layout used on desktop: `$XDG_CONFIG_HOME`, then `%APPDATA%`
/// (Windows), then `~/.config`.
#[cfg(any(test, not(target_arch = "wasm32")))]
pub fn resolve_file(
    xdg: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    appdata: Option<std::ffi::OsString>,
    file: &str,
) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let non_empty = |v: Option<std::ffi::OsString>| v.filter(|s| !s.is_empty()).map(PathBuf::from);
    if let Some(dir) = non_empty(xdg) {
        return Some(dir.join("quantum_solitaire").join(file));
    }
    if let Some(dir) = non_empty(appdata) {
        return Some(dir.join("QuantumSolitaire").join(file));
    }
    non_empty(home).map(|h| h.join(".config").join("quantum_solitaire").join(file))
}

/// Save file from before version 2 (a dot-file in the home directory); read
/// once for migration and never written. Always `None` outside desktop builds.
pub fn legacy_save() -> Option<String> {
    legacy_file(".quantum_solitaire_save.cfg", true)
}

/// Even older single-number high-score file.
pub fn legacy_highscore() -> Option<String> {
    legacy_file(".quantum_solitaire_highscore", false)
}

#[cfg(all(not(test), not(target_arch = "wasm32")))]
fn legacy_file(name: &str, allow_userprofile: bool) -> Option<String> {
    let home = std::env::var_os("HOME").or_else(|| {
        allow_userprofile
            .then(|| std::env::var_os("USERPROFILE"))
            .flatten()
    })?;
    std::fs::read_to_string(std::path::PathBuf::from(home).join(name)).ok()
}

#[cfg(any(test, target_arch = "wasm32"))]
fn legacy_file(_name: &str, _allow_userprofile: bool) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn write_read_remove_round_trip() {
        assert_eq!(read("a.cfg"), None);
        assert!(!exists("a.cfg"));
        write("a.cfg", "hello");
        assert_eq!(read("a.cfg").as_deref(), Some("hello"));
        assert!(exists("a.cfg"));
        write("a.cfg", "again");
        assert_eq!(read("a.cfg").as_deref(), Some("again"), "overwrites");
        remove("a.cfg");
        assert!(!exists("a.cfg"));
        remove("a.cfg");
    }

    #[test]
    fn files_are_independent_and_tests_are_isolated() {
        write("one", "1");
        write("two", "2");
        assert_eq!(read("one").as_deref(), Some("1"));
        assert_eq!(read("two").as_deref(), Some("2"));
        remove("one");
        assert_eq!(read("two").as_deref(), Some("2"));
        // Nothing from other tests leaks in (each test thread has its own store).
        assert_eq!(read("a.cfg"), None);
    }

    #[test]
    fn legacy_files_are_never_read_under_test() {
        assert_eq!(legacy_save(), None);
        assert_eq!(legacy_highscore(), None);
    }

    #[test]
    fn config_dir_prefers_xdg_then_appdata_then_home() {
        let os = |s: &str| Some(OsString::from(s));
        let tail = |p: Option<std::path::PathBuf>| p.unwrap().to_string_lossy().replace('\\', "/");
        let resolve = |xdg, home, appdata| resolve_file(xdg, home, appdata, "save.cfg");
        assert_eq!(
            tail(resolve(os("/x"), os("/h"), None)),
            "/x/quantum_solitaire/save.cfg"
        );
        assert_eq!(
            tail(resolve(None, os("/h"), None)),
            "/h/.config/quantum_solitaire/save.cfg"
        );
        assert_eq!(
            tail(resolve(None, os("/h"), os("/a"))),
            "/a/QuantumSolitaire/save.cfg"
        );
        assert_eq!(
            tail(resolve(os(""), os("/h"), None)),
            "/h/.config/quantum_solitaire/save.cfg"
        );
        assert!(resolve(None, None, None).is_none());
        assert_eq!(
            tail(resolve_file(os("/x"), None, None, "game.cfg")),
            "/x/quantum_solitaire/game.cfg"
        );
    }
}
