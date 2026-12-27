//! CORE-03 — `xtask lint-deps` enforces the SPEC.md 1.2 dependency table.
//! Done when: a forbidden dependency makes the job fail.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::Path;
use std::process::Command;

fn run_lint_deps(cwd: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["lint-deps"])
        .current_dir(cwd)
        .output()
        .expect("failed to run xtask lint-deps")
}

/// Copy the workspace manifests (root, `Cargo.lock`, every member's
/// `Cargo.toml`) into a temp directory. The forbidden-dependency check runs
/// there, so concurrent tests never see a mutated manifest in the real
/// workspace (a plain rewrite made `cargo build` in other tests fail with
/// "cyclic package dependency" or a half-written manifest).
fn copy_workspace_manifests(dst: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");
    std::fs::create_dir_all(dst).expect("create temp workspace");
    for file in ["Cargo.toml", "Cargo.lock"] {
        std::fs::copy(root.join(file), dst.join(file)).expect("copy root file");
    }
    for dir in ["crates", "bins"] {
        for entry in std::fs::read_dir(root.join(dir)).expect("read members") {
            let member = entry.expect("member entry").path();
            let manifest = member.join("Cargo.toml");
            if manifest.is_file() {
                let name = member.file_name().expect("member name");
                let dst_member = dst.join(dir).join(name);
                std::fs::create_dir_all(dst_member.join("src")).expect("create member dirs");
                std::fs::copy(&manifest, dst_member.join("Cargo.toml"))
                    .expect("copy member manifest");
                // cargo metadata needs the target files to exist; empty
                // sources are enough because nothing is compiled.
                let target = if dir == "bins" { "main.rs" } else { "lib.rs" };
                std::fs::write(dst_member.join("src").join(target), "").expect("write target");
            }
        }
    }
}

#[test]
fn lint_deps_enforces_the_dependency_table() {
    // 1. The current workspace passes.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    let out = run_lint_deps(&root);
    assert!(
        out.status.success(),
        "lint-deps should pass, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. A forbidden dependency makes the job fail, in a copy of the
    // workspace so the real manifests stay untouched.
    let tmp = std::env::temp_dir().join(format!(
        "ufg-lint-deps-test-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_workspace_manifests(&tmp);

    let manifest = tmp.join("crates").join("ufg_core").join("Cargo.toml");
    let original = std::fs::read_to_string(&manifest).expect("read ufg_core manifest");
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
    std::fs::write(&manifest, &broken).expect("write broken manifest");

    let out = run_lint_deps(&tmp);
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let status = out.status.code();
    std::fs::remove_dir_all(&tmp).ok();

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
