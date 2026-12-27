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
