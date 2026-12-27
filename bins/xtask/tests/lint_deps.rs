//! CORE-03 — `xtask lint-deps` enforces the SPEC.md 1.2 dependency table.
//! Done when: a forbidden dependency makes the job fail.
#![forbid(unsafe_code)]

use std::process::Command;

fn run_lint_deps() -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["lint-deps"])
        .output()
        .expect("failed to run xtask lint-deps")
}

/// Write `text` to `path` atomically: a temp file in the same directory,
/// then rename. Concurrent tests run cargo against this workspace while the
/// manifest is swapped; a plain `fs::write` leaves a window where a reader
/// sees a half-written file ("manifest is missing either a [package] or a
/// [workspace]").
fn write_atomic(path: impl AsRef<std::path::Path>, text: &str) {
    let path = path.as_ref();
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).expect("write temp manifest");
    std::fs::rename(&tmp, path).expect("rename manifest");
}

#[test]
fn lint_deps_enforces_the_dependency_table() {
    // 1. The current workspace passes.
    let out = run_lint_deps();
    assert!(
        out.status.success(),
        "lint-deps should pass, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. A forbidden dependency makes the job fail.
    let manifest = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/ufg_core/Cargo.toml"
    );
    let original = std::fs::read_to_string(manifest).expect("read ufg_core manifest");

    // ufg_core may depend on nothing (1.2); ufg_map is forbidden for it.
    let broken = original.replace(
        "[dependencies]\n",
        "[dependencies]\nufg_map = { path = \"../ufg_map\" }\n",
    );
    // Windows checkouts use CRLF.
    let broken = if broken == original {
        original.replace(
            "[dependencies]\r\n",
            "[dependencies]\r\nufg_map = { path = \"../ufg_map\" }\r\n",
        )
    } else {
        broken
    };
    assert_ne!(
        broken, original,
        "ufg_core manifest has no [dependencies] section"
    );
    write_atomic(manifest, &broken);

    let out = run_lint_deps();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let status = out.status.code();

    write_atomic(manifest, &original);

    assert!(
        !out.status.success(),
        "lint-deps should fail, stdout: {stderr}"
    );
    assert_eq!(status, Some(1), "lint-deps should exit 1");
    assert!(
        stderr.contains("ufg_map"),
        "error should name the offending crate, got: {stderr}"
    );
}
