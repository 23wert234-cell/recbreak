//! SPEC.md 1.11 — settings and data directories.
//!
//! | Directory | Windows | Linux |
//! |---|---|---|
//! | Settings | `%APPDATA%\ufg\` | `$XDG_CONFIG_HOME/ufg/` |
//! | Logs, crash files, pipeline cache | `%LOCALAPPDATA%\ufg\` | `$XDG_DATA_HOME/ufg/` |
//!
//! The XDG variables fall back to the usual defaults when unset.

use std::path::PathBuf;

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var_os(var).map_or_else(|| PathBuf::from("."), PathBuf::from)
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map_or_else(|| home_dir().join(fallback), PathBuf::from)
}

/// Settings directory: `%APPDATA%\ufg\` on Windows, `$XDG_CONFIG_HOME/ufg/`
/// (default `~/.config/ufg/`) on Linux.
pub fn settings_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home_dir(), PathBuf::from);
    #[cfg(not(windows))]
    let base = xdg("XDG_CONFIG_HOME", ".config");
    base.join("ufg")
}

/// Data directory (logs, crash files, pipeline cache): `%LOCALAPPDATA%\ufg\`
/// on Windows, `$XDG_DATA_HOME/ufg/` (default `~/.local/share/ufg/`) on
/// Linux.
pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home_dir(), PathBuf::from);
    #[cfg(not(windows))]
    let base = xdg("XDG_DATA_HOME", ".local/share");
    base.join("ufg")
}

/// The asset directory (SPEC.md 1.15). The client, the server and
/// `ufg-cook` look for `cooked/` in this order; the first that exists is
/// used: the environment variable `UFG_COOKED`, `cooked/` next to the
/// executable, `cooked/` in the working directory. All asset paths that
/// start with `cooked/` are relative to it. Returns `None` when none of
/// the three exists.
pub fn cooked_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(value) = std::env::var("UFG_COOKED")
        && !value.is_empty()
    {
        candidates.push(PathBuf::from(value));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("cooked"));
    }
    candidates.push(PathBuf::from("cooked"));
    candidates.into_iter().find(|path| path.is_dir())
}
