//! CORE-06 — logging, directories, panic hook, exit codes (SPEC.md 1.11).
//! Every value copied from the spec tables is compared against the code
//! (AGENTS.md rule). "Done when": a forced panic writes a complete crash
//! file — proven by `forced_panic_writes_a_complete_crash_file`, which runs
//! a child process that panics for real.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::Command;

use ufg_core::{crash, dirs, exit, log};

const ARCH: &str = include_str!("../../../docs/spec/01-architecture.md");

fn section() -> String {
    let start = ARCH.find("## 1.11").expect("section 1.11");
    let end = ARCH[start..]
        .find("\n## ")
        .map_or(ARCH.len(), |i| start + i);
    ARCH[start..end].to_owned()
}

#[test]
fn exit_codes_match_spec_1_11() {
    let spec = section();
    assert!(spec.contains("exit with code 2"), "no Vulkan row");
    assert!(spec.contains("exit with code 3"), "device lost row");
    assert!(
        spec.contains("message box and exit code 4"),
        "cooked file row"
    );
    assert_eq!(exit::EXIT_NO_VULKAN, 2);
    assert_eq!(exit::EXIT_DEVICE_LOST, 3);
    assert_eq!(exit::EXIT_BAD_COOKED_FILE, 4);
    assert_eq!(exit::EXIT_OK, 0);
    assert!(ARCH.contains("was logged; otherwise 5 |"), "smoke test row");
    assert_eq!(exit::EXIT_SMOKE_TEST, 5);
}

#[test]
fn logging_matches_spec_1_11() {
    let spec = section();
    assert!(spec.contains("Logs: `tracing`, level `info`, file `ufg.log`"));
    assert!(spec.contains("rotated at start, 5 files kept"));
    assert_eq!(log::LOG_FILE, "ufg.log");
    assert_eq!(log::LOG_FILES_KEPT, 5);
}

#[test]
fn directories_match_spec_1_11_table() {
    let spec = section();
    assert!(spec.contains("| Settings | `%APPDATA%\\ufg\\` | `$XDG_CONFIG_HOME/ufg/` |"));
    assert!(spec.contains(
        "| Logs, crash files, pipeline cache | `%LOCALAPPDATA%\\ufg\\` | `$XDG_DATA_HOME/ufg/` |"
    ));
}

#[test]
#[cfg(target_os = "linux")]
fn linux_directories_follow_xdg() {
    // Linux CI job only; the windows paths are gated below.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", "/tmp/ufg-cfg");
        std::env::set_var("XDG_DATA_HOME", "/tmp/ufg-data");
    }
    assert_eq!(dirs::settings_dir(), Path::new("/tmp/ufg-cfg/ufg"));
    assert_eq!(dirs::data_dir(), Path::new("/tmp/ufg-data/ufg"));
    // Fallbacks when the variables are unset.
    unsafe {
        std::env::remove_var("XDG_CONFIG_HOME");
        std::env::remove_var("XDG_DATA_HOME");
    }
    let home = std::env::var_os("HOME").expect("HOME in CI");
    assert!(dirs::settings_dir().starts_with(Path::new(&home)));
    assert!(dirs::data_dir().starts_with(Path::new(&home)));
}

/// Windows paths from the spec table, checked against the environment the
/// code actually reads (`%APPDATA%`, `%LOCALAPPDATA%`).
#[test]
#[cfg(windows)]
fn windows_directories_follow_appdata() {
    let appdata = std::env::var_os("APPDATA").expect("APPDATA in CI");
    let localappdata = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA in CI");
    assert_eq!(dirs::settings_dir(), Path::new(&appdata).join("ufg"));
    assert_eq!(dirs::data_dir(), Path::new(&localappdata).join("ufg"));
}

#[test]
fn rotation_keeps_five_files() {
    let dir = std::env::temp_dir().join("ufg-core06-rotate");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create");
    for name in [
        "ufg.log",
        "ufg.log.1",
        "ufg.log.2",
        "ufg.log.3",
        "ufg.log.4",
    ] {
        std::fs::write(dir.join(name), name).expect("seed");
    }
    log::rotate(&dir).expect("rotate");
    assert_eq!(
        std::fs::read_to_string(dir.join("ufg.log.1")).expect("read .1"),
        "ufg.log"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ufg.log.2")).expect("read .2"),
        "ufg.log.1"
    );
    // ufg.log.4 shifted out; five files remain (current + 4 rotated).
    assert!(!dir.join("ufg.log").exists());
    let kept = std::fs::read_dir(&dir).expect("read dir").count();
    assert_eq!(kept, 4);
    std::fs::remove_dir_all(&dir).ok();
}

/// Child mode: install the hook, panic, abort. Selected by env so the test
/// binary can re-execute itself.
const CHILD_ENV: &str = "UFG_CORE06_CHILD_DIR";

#[test]
fn forced_panic_writes_a_complete_crash_file() {
    if let Ok(dir) = std::env::var(CHILD_ENV) {
        crash::install_hook(
            Path::new(&dir),
            crash::CrashInfo {
                gpu: "unknown".to_owned(),
                settings: String::new(),
            },
        );
        // The GPU is known only after the hook is installed.
        crash::set_info(crash::CrashInfo {
            gpu: "test-gpu 1.0".to_owned(),
            settings: "vl=high".to_owned(),
        });
        panic!("forced panic");
    }

    let dir = std::env::temp_dir().join("ufg-core06-panic");
    let _ = std::fs::remove_dir_all(&dir);
    let status = Command::new(std::env::current_exe().expect("exe"))
        .args([
            "--exact",
            "forced_panic_writes_a_complete_crash_file",
            "--nocapture",
        ])
        .env(CHILD_ENV, &dir)
        .status()
        .expect("run child");
    assert!(!status.success(), "child aborted with a non-zero status");

    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("crash dir")
        .map(|e| {
            e.expect("entry")
                .file_name()
                .into_string()
                .expect("utf8 name")
        })
        .collect();
    assert_eq!(names.len(), 1, "exactly one crash file");
    let name = names.pop().expect("one name");
    assert!(
        name.starts_with("crash-") && name.ends_with(".txt") && name.len() == 26,
        "name {name:?} is crash-<utc>.txt"
    );
    let text = std::fs::read_to_string(dir.join(&name)).expect("read crash file");
    assert!(text.contains("message: forced panic"), "message");
    assert!(text.contains("location:"), "location");
    assert!(
        text.contains(&format!("version: {}", env!("CARGO_PKG_VERSION"))),
        "version"
    );
    assert!(text.contains("gpu: test-gpu 1.0"), "gpu");
    assert!(text.contains("settings: vl=high"), "settings");
    assert!(text.contains("backtrace:"), "backtrace");
    std::fs::remove_dir_all(&dir).ok();
}
