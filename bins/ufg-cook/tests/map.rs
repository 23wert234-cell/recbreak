//! Bug #22 tests: `ufg-cook map` writes cooked/maps/<id>/map.bin and
//! cooked/maps/<id>/rooms.glb for every map; the loader reads them; a
//! second run skips everything (SPEC.md 2.4).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ufg_cook::cook::{Kind, Quality};

const MAPS: [&str; 5] = ["depot", "tower", "ward", "range", "testbox"];

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_out() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ufg-cook-map-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn map_cook_writes_map_bin_and_rooms_glb() {
    let out = temp_out();
    let first = ufg_cook::cook::run(&Kind::Map, None, &Quality::Final, &data_dir(), &out)
        .expect("cook map");
    assert!(!first.ran.is_empty(), "first run must cook something");

    for id in MAPS {
        let bin_path = out.join("maps").join(id).join("map.bin");
        let glb_path = out.join("maps").join(id).join("rooms.glb");
        assert!(bin_path.exists(), "{id} map.bin missing");
        assert!(glb_path.exists(), "{id} rooms.glb missing");

        let bytes = std::fs::read(&bin_path).expect("read map.bin");
        let decoded = ufg_map::mapbin::decode(&bytes).expect("decode map.bin");
        assert_eq!(decoded.id, id, "{id} cooked id");
        assert_eq!(decoded.version, ufg_map::mapbin::VERSION);

        let glb = std::fs::read(&glb_path).expect("read rooms.glb");
        assert_eq!(&glb[..4], b"glTF", "{id} rooms.glb magic");
    }

    let second = ufg_cook::cook::run(&Kind::Map, None, &Quality::Final, &data_dir(), &out)
        .expect("second run");
    assert!(
        second.ran.is_empty(),
        "second run must do nothing, ran {:?}",
        second.ran
    );
}
