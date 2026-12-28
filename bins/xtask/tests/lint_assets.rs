//! ASSET-03 acceptance test: `xtask lint-assets` checks the CREDITS.ron
//! registry (SPEC.md 2.1) and the text keys (SPEC.md 13.6). Done when: a
//! missing entry makes CI fail — tested here by running the check against
//! a temporary `assets_src/` with a file and no entry.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use xtask::lint_assets;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("recbreak-asset03-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("parent")).expect("create dirs");
    fs::write(path, text).expect("write");
}

fn credits(entries: &[&str]) -> String {
    format!("(\n    entries: [{}],\n)\n", entries.join(", "))
}

fn entry(path: &str, license: &str, hash: &str) -> String {
    format!(
        "(path: {path:?}, source_url: \"https://example.org/{path}\", author: \"tester\", license: {license:?}, blake3: {hash:?})"
    )
}

#[test]
fn missing_entry_fails() {
    // Done when: a file in assets_src/ with no CREDITS.ron entry fails.
    let dir = temp_dir("missing-entry");
    write(&dir, "assets_src/CREDITS.ron", &credits(&[]));
    write(&dir, "assets_src/model.blend", "binary-ish");
    let err = lint_assets::check_credits(&dir.join("assets_src"))
        .expect_err("a file without an entry must fail");
    assert!(err.contains("model.blend"), "{err}");
    assert!(err.contains("no CREDITS.ron entry"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn correct_entry_passes() {
    let dir = temp_dir("correct-entry");
    let bytes = b"a texture placeholder".to_vec();
    let hash = blake3::hash(&bytes).to_hex();
    write(
        &dir,
        "assets_src/CREDITS.ron",
        &credits(&[&entry("tex/checker.png", "CC0", &hash)]),
    );
    write(
        &dir,
        "assets_src/tex/checker.png",
        &String::from_utf8_lossy(&bytes),
    );
    lint_assets::check_credits(&dir.join("assets_src")).expect("a correct entry must pass");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wrong_blake3_fails() {
    let dir = temp_dir("wrong-hash");
    write(
        &dir,
        "assets_src/CREDITS.ron",
        &credits(&[&entry("model.blend", "CC0", &"0".repeat(64))]),
    );
    write(&dir, "assets_src/model.blend", "binary-ish");
    let err = lint_assets::check_credits(&dir.join("assets_src")).expect_err("hash mismatch fails");
    assert!(err.contains("does not match"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn forbidden_licences_fail() {
    for (i, licence) in [
        "CC-BY 4.0",
        "CC-BY-NC 4.0",
        "Mixamo EULA",
        "Steam store licence",
    ]
    .into_iter()
    .enumerate()
    {
        let dir = temp_dir(&format!("licence-{i}"));
        write(
            &dir,
            "assets_src/CREDITS.ron",
            &credits(&[&entry("a.blend", licence, &"0".repeat(64))]),
        );
        write(&dir, "assets_src/a.blend", "x");
        let err = lint_assets::check_credits(&dir.join("assets_src"))
            .expect_err(&format!("{licence} must fail"));
        assert!(err.contains("licence"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn project_and_ofl_licences_pass() {
    for (i, licence) in ["Created for this project", "CC0-1.0", "OFL-1.1"]
        .into_iter()
        .enumerate()
    {
        let dir = temp_dir(&format!("licence-ok-{i}"));
        write(
            &dir,
            "assets_src/CREDITS.ron",
            &credits(&[&entry("a.png", licence, &"0".repeat(64))]),
        );
        write(&dir, "assets_src/a.png", "x");
        let hash = blake3::hash(b"x").to_hex();
        let text = fs::read_to_string(dir.join("assets_src/CREDITS.ron")).expect("read");
        let _ = fs::write(
            dir.join("assets_src/CREDITS.ron"),
            text.replace(&"0".repeat(64), &hash),
        );
        lint_assets::check_credits(&dir.join("assets_src"))
            .unwrap_or_else(|e| panic!("{licence} must pass: {e}"));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn duplicate_entry_fails() {
    let dir = temp_dir("duplicate");
    let hash = blake3::hash(b"x").to_hex();
    write(
        &dir,
        "assets_src/CREDITS.ron",
        &credits(&[
            &entry("a.blend", "CC0", &hash),
            &entry("a.blend", "CC0", &hash),
        ]),
    );
    write(&dir, "assets_src/a.blend", "x");
    let err = lint_assets::check_credits(&dir.join("assets_src")).expect_err("duplicate fails");
    assert!(err.contains("duplicate"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn entry_without_file_fails() {
    let dir = temp_dir("entry-no-file");
    write(
        &dir,
        "assets_src/CREDITS.ron",
        &credits(&[&entry("gone.blend", "CC0", &"0".repeat(64))]),
    );
    let err = lint_assets::check_credits(&dir.join("assets_src")).expect_err("fails");
    assert!(err.contains("has no file"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_key_fails() {
    let dir = temp_dir("missing-key");
    write(
        &dir,
        "data/strings/en.ron",
        "(\n    \"a\": \"A\",\n    \"b\": \"B\",\n)",
    );
    write(&dir, "src/ui.rs", "fn main() { draw(Text(\"c\")); }");
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("src")])
        .expect_err("a Text literal that is not a key fails");
    assert!(err.contains("is not a key"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unused_key_fails() {
    let dir = temp_dir("unused-key");
    write(
        &dir,
        "data/strings/en.ron",
        "(\n    \"a\": \"A\",\n    \"b\": \"B\",\n)",
    );
    write(&dir, "src/ui.rs", "fn main() { draw(Text(\"a\")); }");
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("src")])
        .expect_err("an unreferenced key fails");
    assert!(err.contains("key \"b\""), "{err}");
    assert!(err.contains("list it there"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

/// The `KEYS` list defines the keys; it does not use them (SPEC.md 13.6).
#[test]
fn keys_list_does_not_count_as_usage() {
    let dir = temp_dir("keys-list");
    write(
        &dir,
        "data/strings/en.ron",
        "(\n    \"a\": \"A\",\n    \"b\": \"B\",\n)",
    );
    write(
        &dir,
        "crates/ufg_ui/src/lib.rs",
        "pub const KEYS: &[&str] = &[\"a\", \"b\"];
",
    );
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("crates")])
        .expect_err("keys only in the KEYS list must fail");
    assert!(err.contains("key \"a\""), "{err}");
    assert!(err.contains("key \"b\""), "{err}");
    // Listed in unused.txt: passes.
    write(&dir, "data/strings/unused.txt", "a\nb\n");
    lint_assets::check_strings(&dir.join("data"), &[dir.join("crates")])
        .expect("listed unused keys must pass");
    let _ = fs::remove_dir_all(&dir);
}

/// A key that Rust source uses must not be listed in unused.txt.
#[test]
fn used_key_in_unused_txt_fails() {
    let dir = temp_dir("used-in-unused");
    write(
        &dir,
        "data/strings/en.ron",
        "(\n    \"a\": \"A\",\n    \"b\": \"B\",\n)",
    );
    write(&dir, "src/ui.rs", "fn main() { draw(Text(\"a\")); }");
    write(&dir, "data/strings/unused.txt", "a\n");
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("src")])
        .expect_err("a used key listed in unused.txt must fail");
    assert!(err.contains("key \"a\""), "{err}");
    assert!(err.contains("remove its line"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn text_with_format_is_not_a_missing_key() {
    // Text(format!(...)) is not a string literal, so it is not a missing
    // key; the key "a" stays unused, which fails.
    let dir = temp_dir("text-no-literal");
    write(&dir, "data/strings/en.ron", "(\n    \"a\": \"A\",\n)");
    write(
        &dir,
        "src/ui.rs",
        "fn main() { draw(Text(format!(\"{}\", name))); }",
    );
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("src")])
        .expect_err("the unused key fails");
    assert!(err.contains("key \"a\""), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn comments_do_not_count_as_usage() {
    let dir = temp_dir("comment-only");
    write(&dir, "data/strings/en.ron", "(\n    \"a\": \"A\",\n)");
    write(&dir, "src/ui.rs", "// Text(\"a\") is only a comment\n");
    let err = lint_assets::check_strings(&dir.join("data"), &[dir.join("src")])
        .expect_err("a key used only in a comment is unused");
    assert!(err.contains("used by no Rust source"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gitattributes_has_the_lfs_rules() {
    // SPEC.md 2.1 — Git LFS for *.blend *.png *.exr *.wav *.glb *.ttf.
    let text = fs::read_to_string(workspace_root().join(".gitattributes")).expect("read");
    assert!(text.contains("* text=auto eol=lf"), "line-ending rule kept");
    for ext in ["blend", "png", "exr", "wav", "glb", "ttf"] {
        assert!(
            text.contains(&format!("*.{ext} filter=lfs diff=lfs merge=lfs -text")),
            "missing LFS rule for *.{ext}"
        );
    }
}

#[test]
fn the_repository_passes_lint_assets() {
    // The CREDITS.ron registry and the text keys of this repository are
    // clean; the CI lint job runs `xtask lint-assets` and must pass.
    lint_assets::run(&workspace_root()).expect("lint-assets must pass on the repository");
}

#[test]
fn shader_outside_shaders_dir_fails() {
    // SPEC.md 1.10: a .wesl file anywhere else than
    // crates/ufg_render/shaders/ makes the lint fail.
    let dir = temp_dir("shader-location");
    write(&dir, "crates/ufg_render/src/lens.wesl", "// shader");
    let err = lint_assets::check_shaders(&dir.join("crates"))
        .expect_err("a shader outside the shaders dir must fail");
    assert!(err.contains("crates/ufg_render/src/lens.wesl"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shader_in_shaders_dir_passes() {
    let dir = temp_dir("shader-ok");
    write(&dir, "crates/ufg_render/shaders/lens.wesl", "// shader");
    lint_assets::check_shaders(&dir.join("crates")).expect("the shaders dir passes");
    let _ = fs::remove_dir_all(&dir);
}
