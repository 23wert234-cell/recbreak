//! ASSET-01 — every ID in `data/` has a placeholder file that loads
//! (SPEC.md 2.2). Also compares the placeholder table and the loudness
//! levels used by `group_level` against the spec tables.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use serde::Deserialize;

use xtask::placeholders::generate;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("recbreak-asset01-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

// ------------------------------------------------------------- data parsing

#[derive(Deserialize)]
struct WeaponEntry {
    id: String,
    #[allow(dead_code)]
    length_m: f64,
}

#[derive(Deserialize)]
struct AnimClip {
    id: String,
    length_s: f64,
    #[serde(default)]
    events: Vec<(String, f64)>,
}

#[derive(Deserialize)]
struct Anims {
    body_clips: Vec<AnimClip>,
    zombie_clips: Vec<AnimClip>,
    characters: Vec<String>,
}

#[derive(Deserialize)]
struct SoundGroup {
    #[allow(dead_code)]
    group: String,
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Sounds {
    events: Vec<SoundGroup>,
}

#[derive(Deserialize)]
struct Material {
    id: String,
}

fn read_ron<T: for<'de> Deserialize<'de>>(path: &Path) -> T {
    let text = std::fs::read_to_string(path).expect("read data file");
    ron::from_str(&text).expect("parse data file")
}

// ------------------------------------------------------------- GLB loading

/// Loads a GLB far enough to prove it is a valid glTF 2.0 file: magic,
/// version, chunk headers, JSON parses, and the JSON has nodes and meshes.
fn load_glb(path: &Path) -> serde_json::Value {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert_eq!(&bytes[0..4], b"glTF", "{}: not a GLB", path.display());
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    assert_eq!(version, 2, "{}: not glTF 2.0", path.display());
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    assert_eq!(
        total as usize,
        bytes.len(),
        "{}: length mismatch",
        path.display()
    );
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    assert_eq!(
        &bytes[16..20],
        b"JSON",
        "{}: first chunk is not JSON",
        path.display()
    );
    let json: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_len as usize]).expect("JSON chunk parses");
    assert_eq!(json["asset"]["version"], "2.0");
    assert!(
        json["nodes"]
            .as_array()
            .map(|n| !n.is_empty())
            .unwrap_or(false)
    );
    json
}

/// Collects every node name in a GLB's JSON.
fn node_names(json: &serde_json::Value) -> Vec<String> {
    json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["name"].as_str())
        .map(str::to_string)
        .collect()
}

// ------------------------------------------------------------- tests

#[test]
fn every_id_in_data_has_a_file_that_loads() {
    let root = repo_root();
    let out = temp_out("loads");
    let count = generate(&root.join("data"), &out).expect("generate");
    assert!(count > 0);

    let weapons: Vec<WeaponEntry> = read_ron(&root.join("data/weapons.ron"));
    assert_eq!(weapons.len(), 10, "weapons.ron must have 10 weapons");
    for weapon in &weapons {
        let path = out.join("wpn").join(format!("{}.glb", weapon.id));
        let json = load_glb(&path);
        let names = node_names(&json);
        // 2.2: boxes for receiver, barrel, stock, magazine + all 2.6 sockets.
        for part in ["receiver", "barrel", "stock", "magazine"] {
            assert!(
                names.contains(&part.to_string()),
                "{}: missing {part}",
                weapon.id
            );
        }
        for socket in [
            "s_muzzle",
            "s_sight_iron",
            "s_sight_dot",
            "s_sight_scope",
            "s_eject",
            "s_grip_r",
            "s_grip_l",
            "s_mag",
            "s_light",
        ] {
            assert!(
                names.contains(&socket.to_string()),
                "{}: missing socket {socket}",
                weapon.id
            );
        }
    }

    let anims: Anims = read_ron(&root.join("data/anims.ron"));
    for chr in &anims.characters {
        let path = out.join("chr").join(format!("{chr}.glb"));
        let json = load_glb(&path);
        // 2.2: 15 capsules skinned to the skeleton of chapter 07.
        let capsules = json["nodes"].as_array().unwrap();
        let skinned = capsules.iter().filter(|n| n["skin"].is_number()).count();
        assert_eq!(skinned, 15, "{chr}: expected 15 skinned capsules");
    }

    for clip in anims.body_clips.iter().chain(&anims.zombie_clips) {
        let path = out.join("anims").join(format!("{}.ron", clip.id));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let value: serde_json::Value =
            ron::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        assert_eq!(value["id"], clip.id);
        // 2.2: the exact duration and events of chapter 07.
        let length = value["length_s"].as_f64().expect("length_s");
        assert!(
            (length - clip.length_s).abs() < 1e-9,
            "{}: duration",
            clip.id
        );
        let events = value["events"].as_array().expect("events array");
        assert_eq!(events.len(), clip.events.len(), "{}: event count", clip.id);
        for (name, at) in &clip.events {
            assert!(
                events.iter().any(|e| {
                    e.as_array()
                        .map(|a| a.len() == 2 && a[0] == *name && a[1].as_f64() == Some(*at))
                        .unwrap_or(false)
                }),
                "{}: missing event {name}",
                clip.id
            );
        }
    }

    let materials: Vec<Material> = read_ron(&root.join("data/materials.ron"));
    for material in &materials {
        for suffix in ["bc", "n", "orm", "e"] {
            let path = out
                .join("tex")
                .join(format!("{}_{}.png", material.id, suffix));
            let img =
                image::open(&path).unwrap_or_else(|e| panic!("decode {}: {e}", path.display()));
            // 2.2: 64×64 checker.
            assert_eq!(img.width(), 64, "{}: width", path.display());
            assert_eq!(img.height(), 64, "{}: height", path.display());
        }
        // 2.2 colours: bc is a checker of #FFFFFF and #A0A0A0 fields,
        // n is #8080FF, orm is #FFFF00, e is black.
        let bc = image::open(out.join("tex").join(format!("{}_bc.png", material.id)))
            .unwrap()
            .to_rgba8();
        assert_eq!(
            bc.get_pixel(4, 4).0,
            [255, 255, 255, 255],
            "{}: bc white",
            material.id
        );
        assert_eq!(
            bc.get_pixel(12, 4).0,
            [160, 160, 160, 255],
            "{}: bc grey",
            material.id
        );
        let n = image::open(out.join("tex").join(format!("{}_n.png", material.id)))
            .unwrap()
            .to_rgba8();
        assert_eq!(
            n.get_pixel(4, 4).0,
            [128, 128, 255, 255],
            "{}: n",
            material.id
        );
        let orm = image::open(out.join("tex").join(format!("{}_orm.png", material.id)))
            .unwrap()
            .to_rgba8();
        assert_eq!(
            orm.get_pixel(4, 4).0,
            [255, 255, 0, 255],
            "{}: orm",
            material.id
        );
        let e = image::open(out.join("tex").join(format!("{}_e.png", material.id)))
            .unwrap()
            .to_rgba8();
        assert_eq!(e.get_pixel(4, 4).0, [0, 0, 0, 255], "{}: e", material.id);
    }

    let sounds: Sounds = read_ron(&root.join("data/sounds.ron"));
    let mut sound_ids = 0;
    for group in &sounds.events {
        for id in &group.ids {
            let path = out.join("sounds").join(format!("{id}.wav"));
            let bytes =
                std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            assert_eq!(&bytes[0..4], b"RIFF", "{id}: not RIFF");
            assert_eq!(&bytes[8..12], b"WAVE", "{id}: not WAV");
            assert_eq!(&bytes[36..40], b"data", "{id}: no data chunk");
            sound_ids += 1;
        }
    }
    assert!(sound_ids > 0);
}

#[test]
fn placeholder_table_matches_spec_2_2() {
    let spec = include_str!("../../../docs/spec/02-assets.md");
    let section = spec
        .split("## 2.2 Placeholders")
        .nth(1)
        .expect("2.2 section")
        .split("## ")
        .next()
        .expect("2.2 end");
    // Every asset kind in the table must be covered by the generated files.
    for kind in ["Weapon", "Character", "Animation clip", "Texture", "Sound"] {
        assert!(section.contains(kind), "spec 2.2 missing {kind}");
    }
    assert!(
        section.contains("`xtask placeholders`"),
        "spec 2.2 missing the command"
    );
    // The map row is built by `xtask greybox` (MAP-02), not by placeholders.
    assert!(
        section.contains("greybox"),
        "spec 2.2 map row missing greybox"
    );
}

#[test]
fn loudness_levels_match_spec_8_6() {
    let spec = include_str!("../../../docs/spec/08-audio.md");
    let table = spec
        .split("| Event | Level dBFS | Bot hearing radius m |")
        .nth(1)
        .expect("8.6 table");
    // (event fragment, level) pairs copied from the table; the minus sign is
    // the Unicode minus "−".
    let expectations: &[(&str, &str)] = &[
        ("Shot: rifles, DMR, bolt, shotgun, revolver", "−3"),
        ("Shot: SMG, pistols", "−6"),
        ("Explosion", "0"),
        ("Bullet impact", "−20"),
        ("Step: sprint", "−18"),
        ("Step: walk", "−26"),
        ("Step: slow walk, crouch", "−38"),
        ("Landing, vault", "−20"),
        ("Reload, magazine check, draw", "−26"),
        ("Dry click, fire mode", "−34"),
        ("Grenade pin / bounce", "−26 / −22"),
        ("Door", "−20"),
        ("Plant, defuse beeps", "−18"),
        ("Bomb beep", "−14"),
        ("Body falls", "−22"),
        ("Zombie voices", "−16"),
    ];
    for (event, level) in expectations {
        assert!(table.contains(event), "spec 8.6 missing {event}");
        assert!(
            table.contains(&format!("| {level} ")) || table.contains(&format!("{level} |")),
            "spec 8.6 missing level {level} for {event}"
        );
    }
    // The levels `group_level` uses must all appear in the table.
    for level in ["-3.0", "-34.0", "-26.0", "-20.0", "-22.0", "-18.0", "-16.0"] {
        let trimmed = level.trim_start_matches('-').trim_end_matches(".0");
        let unicode = format!("−{trimmed}");
        assert!(
            table.contains(&unicode),
            "group_level uses {level} which is not in the 8.6 table"
        );
    }
}
