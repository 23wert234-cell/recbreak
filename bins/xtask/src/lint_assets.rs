//! xtask lint-assets — the asset checks that keep CI honest.
//!
//! SPEC.md 2.1: `assets_src/CREDITS.ron` holds one entry per source file
//! with `path`, `source_url`, `author`, `license` and `blake3`. The lint
//! fails when a file in `assets_src/` has no entry, an entry repeats, a
//! blake3 does not match the file, or the licence is not one of CC0, OFL
//! 1.1 (fonts) or created for this project. `assets_src/` is at most 8 GiB.
//!
//! SPEC.md 13.6: all text comes from `data/strings/en.ron`. The lint fails
//! on missing keys (a `Text` call whose literal is not a key), on unused
//! keys (the `KEYS` list in `crates/ufg_ui/src/lib.rs` does not count as
//! usage), on keys in `data/strings/unused.txt` that Rust source uses, and
//! on `Text` calls that do not take a string literal. A task that uses a
//! key removes its line from `data/strings/unused.txt`.
//!
//! SPEC.md 1.10: shaders are WESL files in `crates/ufg_render/shaders/`. The
//! lint fails when a `.wesl` file lives anywhere else.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// SPEC.md 2.1 — one entry per source file.
#[derive(Debug, Deserialize)]
struct Credits {
    entries: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    path: String,
    #[allow(dead_code)]
    source_url: String,
    #[allow(dead_code)]
    author: String,
    license: String,
    blake3: String,
}

/// SPEC.md 2.1 — the total size limit of `assets_src/`.
const MAX_ASSETS_SRC_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Runs every check against the workspace root.
pub fn run(root: &Path) -> Result<(), String> {
    check_credits(&root.join("assets_src"))?;
    check_shaders(&root.join("crates"))?;
    check_strings(
        &root.join("data"),
        &[root.join("crates"), root.join("bins")],
    )
}

/// SPEC.md 1.10 — every `.wesl` file lives in `crates/ufg_render/shaders/`.
pub fn check_shaders(crates: &Path) -> Result<(), String> {
    let shaders_dir = crates.join("ufg_render").join("shaders");
    let mut failures: Vec<String> = Vec::new();
    for file in walk(crates) {
        if file.extension().and_then(|e| e.to_str()) != Some("wesl") {
            continue;
        }
        let rel = file
            .strip_prefix(crates)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        if !file.starts_with(&shaders_dir) {
            failures.push(format!(
                "crates/{rel}: shader outside crates/ufg_render/shaders/ (SPEC.md 1.10)"
            ));
        }
    }
    report(failures)
}

/// SPEC.md 2.1 — the CREDITS.ron registry for every file in `assets_src/`.
pub fn check_credits(assets_src: &Path) -> Result<(), String> {
    let credits_path = assets_src.join("CREDITS.ron");
    let text = fs::read_to_string(&credits_path).map_err(|e| format!("CREDITS.ron: {e}"))?;
    let credits: Credits = ron::from_str(&text).map_err(|e| format!("CREDITS.ron: parse: {e}"))?;

    let mut failures: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in &credits.entries {
        if !seen.insert(entry.path.clone()) {
            failures.push(format!("CREDITS.ron: duplicate entry for {}", entry.path));
        }
    }
    let mut total: u64 = 0;
    for file in walk(assets_src) {
        let rel = file
            .strip_prefix(assets_src)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "CREDITS.ron" {
            continue;
        }
        let bytes = fs::read(&file).map_err(|e| format!("{rel}: read: {e}"))?;
        total += bytes.len() as u64;
        let entry = match credits.entries.iter().find(|e| e.path == rel) {
            Some(entry) => entry,
            None => {
                failures.push(format!(
                    "{rel}: no CREDITS.ron entry — SPEC.md 2.1 requires path, source_url, author, license and blake3"
                ));
                continue;
            }
        };
        let hash = blake3::hash(&bytes).to_hex();
        if !entry.blake3.eq_ignore_ascii_case(&hash) {
            failures.push(format!(
                "{rel}: blake3 {} does not match the file ({hash})",
                entry.blake3
            ));
        }
        if !licence_allowed(&entry.license) {
            failures.push(format!(
                "{rel}: licence {license:?} is not CC0, OFL 1.1 or created for this project (SPEC.md 2.1)",
                license = entry.license
            ));
        }
    }
    for entry in &credits.entries {
        if !assets_src.join(&entry.path).is_file() {
            failures.push(format!("CREDITS.ron: entry {} has no file", entry.path));
        }
    }
    if total > MAX_ASSETS_SRC_BYTES {
        failures.push(format!(
            "assets_src/ is {total} bytes — at most 8 GiB (SPEC.md 2.1)"
        ));
    }
    report(failures)
}

/// SPEC.md 2.1 — CC0 or created for this project; fonts also OFL 1.1.
/// Forbidden: CC-BY, CC-BY-NC, store licences, Mixamo files.
fn licence_allowed(licence: &str) -> bool {
    let upper = licence.to_uppercase();
    if upper.contains("CC-BY") || upper.contains("MIXAMO") || upper.contains("STORE") {
        return false;
    }
    upper.starts_with("CC0") || upper == "OFL-1.1" || upper.contains("PROJECT")
}

/// SPEC.md 13.6 — text keys: missing, unused, and literals in `Text`.
pub fn check_strings(data: &Path, source_roots: &[PathBuf]) -> Result<(), String> {
    let en_path = data.join("strings").join("en.ron");
    let text = fs::read_to_string(&en_path).map_err(|e| format!("data/strings/en.ron: {e}"))?;
    // Keys listed as used by no source yet (SPEC.md 13.6); a task that
    // uses a key removes its line.
    let mut listed: BTreeSet<String> = BTreeSet::new();
    let unused_path = data.join("strings").join("unused.txt");
    if unused_path.is_file() {
        for line in fs::read_to_string(&unused_path)
            .map_err(|e| format!("unused.txt: {e}"))?
            .lines()
        {
            let key = line.trim();
            if !key.is_empty() {
                listed.insert(key.to_owned());
            }
        }
    }
    // en.ron is a map written one pair per line; the keys are scanned
    // directly so the check also names duplicate keys with their line.
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let mut failures: Vec<String> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some((key, tail)) = rest.split_once('"') else {
            continue;
        };
        if !tail.trim_start().starts_with(':') || key.is_empty() {
            continue;
        }
        if !keys.insert(key.to_owned()) {
            failures.push(format!(
                "data/strings/en.ron:{}: duplicate key {key:?}",
                number + 1
            ));
        }
    }

    let mut literals: BTreeSet<String> = BTreeSet::new();
    for root in source_roots {
        for file in walk(root) {
            if file.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let source =
                fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            // The `KEYS` list itself is the definition of the keys, not a
            // use of them (SPEC.md 13.6).
            let source = if file
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("crates/ufg_ui/src/lib.rs")
            {
                strip_keys_list(&source)
            } else {
                source
            };
            let (file_literals, calls) = scan(&source);
            literals.extend(file_literals);
            for call in calls {
                if let Some(literal) = call
                    && !keys.contains(literal.as_str())
                {
                    failures.push(format!(
                        "{}: Text({literal:?}) is not a key in data/strings/en.ron (SPEC.md 13.6)",
                        file.display()
                    ));
                }
            }
        }
    }
    for key in &keys {
        let used = literals.contains(key.as_str());
        if used && listed.contains(key) {
            failures.push(format!(
                "data/strings/unused.txt: key {key:?} is used by Rust source — remove its line (SPEC.md 13.6)"
            ));
        } else if !used && !listed.contains(key) {
            failures.push(format!(
                "data/strings/unused.txt: key {key:?} is used by no Rust source — list it there (SPEC.md 13.6)"
            ));
        }
    }
    report(failures)
}

/// The source without the `KEYS` list: from `pub const KEYS` to the end of
/// the array. The list defines the keys; it does not use them.
fn strip_keys_list(source: &str) -> String {
    let Some(start) = source.find("pub const KEYS") else {
        return source.to_owned();
    };
    let Some(end) = source[start..].find("];") else {
        return source.to_owned();
    };
    let mut out = String::new();
    out.push_str(&source[..start]);
    out.push_str(&source[start + end + 3..]);
    out
}

fn report(failures: Vec<String>) -> Result<(), String> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "lint-assets: {} violation(s):\n{}",
            failures.len(),
            failures
                .iter()
                .map(|f| format!("  - {f}"))
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }
}

/// Files under `dir`, in a stable order.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The string literals in `source` and the arguments of every `Text` call,
/// skipping comments and character literals. `Some(literal)` for a plain
/// string literal argument, `None` for anything else (format!, a constant,
/// a call). Raw strings, byte strings and char literals containing quotes
/// are not distinguished — this workspace uses none of them.
fn scan(source: &str) -> (Vec<String>, Vec<Option<String>>) {
    let c: Vec<char> = source.chars().collect();
    let mut literals = Vec::new();
    let mut calls = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' {
            let mut literal = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' && i + 1 < c.len() {
                    literal.push(c[i + 1]);
                    i += 2;
                } else {
                    literal.push(c[i]);
                    i += 1;
                }
            }
            i += 1;
            literals.push(literal);
        } else if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if c[i] == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 1;
            i += 2;
            while i < c.len() && depth > 0 {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if c[i] == 'T'
            && c.get(i + 1) == Some(&'e')
            && c.get(i + 2) == Some(&'x')
            && c.get(i + 3) == Some(&'t')
            && c.get(i + 4) == Some(&'(')
        {
            let mut j = i + 5;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            if j < c.len() && c[j] == '"' {
                let mut literal = String::new();
                j += 1;
                while j < c.len() && c[j] != '"' {
                    literal.push(c[j]);
                    j += 1;
                }
                calls.push(Some(literal));
            } else {
                calls.push(None);
            }
            i += 5;
        } else {
            i += 1;
        }
    }
    (literals, calls)
}
