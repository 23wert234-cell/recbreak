//! SPEC.md 1.11 — panic behaviour.
//!
//! The panic hook writes `crash-<utc>.txt` (message, backtrace, version,
//! GPU, settings) to the data directory, then the process aborts. The GPU
//! and settings lines are supplied by the caller ([`CrashInfo`]) because
//! only the renderer knows them; empty strings leave the line out.

use std::backtrace::Backtrace;
use std::fs;
use std::io;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Renderer-provided lines for the crash file.
#[derive(Debug, Clone, Default)]
pub struct CrashInfo {
    /// GPU name and driver, written when non-empty.
    pub gpu: String,
    /// Settings summary, written when non-empty.
    pub settings: String,
}

/// What the next crash file says about GPU and settings.
static INFO: Mutex<Option<CrashInfo>> = Mutex::new(None);

/// Replace the GPU and settings lines. The client calls this once the GPU is
/// known, which is after the hook is installed.
pub fn set_info(info: CrashInfo) {
    if let Ok(mut slot) = INFO.lock() {
        *slot = Some(info);
    }
}

/// Install the panic hook: write the crash file, then abort.
pub fn install_hook(data_dir: &Path, info: CrashInfo) {
    set_info(info);
    let dir = data_dir.to_path_buf();
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        // `try_lock`: the panicking thread may hold the lock.
        let info = INFO.try_lock().ok().and_then(|i| i.clone());
        let _ = write_crash_file(&dir, &info.unwrap_or_default(), panic_info);
        previous(panic_info);
        // The spec says the process aborts after the file is written.
        std::process::abort()
    }));
}

/// Write `crash-<utc>.txt` to `data_dir` and return its path.
pub fn write_crash_file(
    data_dir: &Path,
    info: &CrashInfo,
    panic_info: &panic::PanicHookInfo<'_>,
) -> io::Result<PathBuf> {
    fs::create_dir_all(data_dir)?;
    let path = data_dir.join(format!("crash-{}.txt", utc_stamp()));
    let message = panic_info
        .payload_as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{:?}", panic_info.payload()));
    let location = panic_info.location().map_or_else(String::new, |l| {
        format!("{}:{}:{}", l.file(), l.line(), l.column())
    });
    let mut text = String::new();
    text.push_str(&format!("message: {message}\n"));
    if !location.is_empty() {
        text.push_str(&format!("location: {location}\n"));
    }
    text.push_str(&format!("version: {}\n", env!("CARGO_PKG_VERSION")));
    if !info.gpu.is_empty() {
        text.push_str(&format!("gpu: {}\n", info.gpu));
    }
    if !info.settings.is_empty() {
        text.push_str(&format!("settings: {}\n", info.settings));
    }
    text.push_str(&format!("backtrace:\n{}", Backtrace::force_capture()));
    fs::write(&path, text)?;
    Ok(path)
}

/// `YYYYMMDDTHHMMSSZ` from the system clock (UTC).
fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day) — Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (y + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_270), (2025, 7, 1)); // 2025-07-01
    }

    #[test]
    fn stamp_ends_in_z() {
        let s = utc_stamp();
        assert!(s.ends_with('Z') && s.len() == 16, "{s}");
    }
}
