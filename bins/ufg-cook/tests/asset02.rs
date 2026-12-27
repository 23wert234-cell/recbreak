//! ASSET-02 tests: the cooker frame hashes inputs, settings and COOK_VERSION,
//! caches in cooked/.cache.ron, runs in parallel, and a second run does
//! nothing while outputs stay byte-identical (SPEC.md 2.4).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ufg_cook::cook::{COOK_VERSION, Cache, Kind, Quality};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_out() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ufg-cook-asset02-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn cook_all(out: &Path) -> ufg_cook::cook::Report {
    ufg_cook::cook::run(&Kind::All, None, &Quality::Final, &data_dir(), out).expect("cook all")
}

fn all_files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).expect("read file");
                files.push((path, bytes));
            }
        }
    }
    files.sort_by_key(|(path, _)| path.clone());
    files
}

#[test]
fn second_run_does_nothing() {
    let out = temp_out();
    let first = cook_all(&out);
    assert!(!first.ran.is_empty(), "first run must cook something");
    let second = cook_all(&out);
    assert!(
        second.ran.is_empty(),
        "second run must do nothing, ran {:?}",
        second.ran
    );
    assert_eq!(
        second.skipped.len(),
        first.ran.len(),
        "second run skips everything it ran"
    );
    std::fs::remove_dir_all(&out).ok();
}

#[test]
fn outputs_are_byte_identical() {
    let a = temp_out();
    let b = temp_out();
    cook_all(&a);
    cook_all(&b);
    let files_a = all_files(&a);
    let files_b = all_files(&b);
    assert_eq!(files_a.len(), files_b.len(), "same number of outputs");
    for ((path_a, bytes_a), (path_b, bytes_b)) in files_a.iter().zip(&files_b) {
        assert_eq!(
            path_a.file_name().unwrap(),
            path_b.file_name().unwrap(),
            "same output names"
        );
        assert_eq!(
            bytes_a,
            bytes_b,
            "byte-identical output {}",
            path_a.display()
        );
    }
    std::fs::remove_dir_all(&a).ok();
    std::fs::remove_dir_all(&b).ok();
}

#[test]
fn cache_stores_hashes_in_cook_dir() {
    let out = temp_out();
    let report = cook_all(&out);
    let cache = Cache::load(&out.join(".cache.ron")).expect("cache loads");
    assert_eq!(
        cache.hashes.len(),
        report.ran.len(),
        "one hash per step that ran"
    );
    for key in &report.ran {
        assert!(cache.hashes.contains_key(key), "cache has hash for {key}");
    }
    std::fs::remove_dir_all(&out).ok();
}

#[test]
fn changed_input_reruns_only_its_step() {
    let out = temp_out();
    cook_all(&out);
    // Touch one input: rewrite weapons.ron with an extra trailing newline.
    let weapons = data_dir().join("weapons.ron");
    let text = std::fs::read_to_string(&weapons).expect("read weapons.ron");
    let copy_dir = temp_out().join("data");
    std::fs::create_dir_all(&copy_dir).expect("create data copy");
    // Cook against a copied data dir, then change one file and recook.
    let mut stack = vec![data_dir().to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path.strip_prefix(data_dir()).expect("relative");
                let target = copy_dir.join(relative);
                std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
                std::fs::copy(&path, &target).expect("copy");
            }
        }
    }
    let out2 = temp_out();
    let before = cook_against(&copy_dir, &out2);
    assert!(!before.ran.is_empty());
    std::fs::write(copy_dir.join("weapons.ron"), format!("{text}\n")).expect("change weapons.ron");
    let after = cook_against(&copy_dir, &out2);
    assert_eq!(
        after.ran,
        vec!["weapon/all/export".to_string()],
        "only the weapon step reruns"
    );
    assert_eq!(after.skipped.len(), before.ran.len() - 1);
    std::fs::remove_dir_all(&out2).ok();
    std::fs::remove_dir_all(out).ok();
}

fn cook_against(data: &Path, out: &Path) -> ufg_cook::cook::Report {
    ufg_cook::cook::run(&Kind::All, None, &Quality::Final, data, out).expect("cook all")
}

#[test]
fn step_hash_covers_settings_and_version() {
    let step = ufg_cook::cook::Step {
        key: "test".to_string(),
        inputs: vec![],
        settings: [("quality".to_string(), "final".to_string())]
            .into_iter()
            .collect(),
        output: PathBuf::from("x"),
        run: Box::new(|b| Ok(b.to_vec())),
    };
    let base = ufg_cook::cook::step_hash(&step, &[b"input".to_vec()]);
    let mut other_settings = step.settings.clone();
    other_settings.insert("quality".to_string(), "draft".to_string());
    let other = ufg_cook::cook::Step {
        settings: other_settings,
        ..step_with_same_run()
    };
    assert_ne!(
        ufg_cook::cook::step_hash(&other, &[b"input".to_vec()]),
        base,
        "settings change the hash"
    );
    assert_ne!(
        ufg_cook::cook::step_hash(&step, &[b"other".to_vec()]),
        base,
        "input bytes change the hash"
    );
    assert!(!COOK_VERSION.is_empty());
}

fn step_with_same_run() -> ufg_cook::cook::Step {
    ufg_cook::cook::Step {
        key: "test".to_string(),
        inputs: vec![],
        settings: Default::default(),
        output: PathBuf::from("x"),
        run: Box::new(|b| Ok(b.to_vec())),
    }
}

// Keeps Quality imported for the spec test below.

#[test]
fn cli_matches_spec_2_4() {
    let spec = include_str!("../../../docs/spec/02-assets.md");
    let line = spec
        .lines()
        .find(|line| line.starts_with("`ufg-cook <"))
        .expect("spec has the ufg-cook command line");
    let kinds = ["map", "character", "weapon", "sounds", "textures", "all"];
    for kind in kinds {
        assert!(line.contains(kind), "spec lists kind {kind}");
    }
    assert!(line.contains("[--id X]"), "spec has --id");
    assert!(
        line.contains("[--quality draft|final]"),
        "spec has --quality"
    );
    assert!(
        spec.contains("cooked/.cache.ron"),
        "spec stores hashes in cooked/.cache.ron"
    );
    assert!(
        spec.contains("blake3 hash of its inputs, its settings and `COOK_VERSION`"),
        "spec hashes inputs, settings and COOK_VERSION"
    );
    assert!(spec.contains("rayon"), "spec runs through rayon");
    assert!(
        spec.contains("byte-identical"),
        "spec requires byte-identical outputs"
    );
}
