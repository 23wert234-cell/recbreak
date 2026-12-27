//! `xtask placeholders` — a valid placeholder for every asset ID in `data/`
//! (SPEC.md 2.2), so every task can run before final art exists. Final files
//! replace placeholders by having the same ID.
//!
//! Placeholder per asset kind (2.2):
//! - Weapon: boxes for receiver, barrel, stock and magazine with the lengths
//!   from chapter 05 (`length_m` in `data/weapons.ron`) and all sockets from
//!   section 2.6 as named nodes.
//! - Character: 15 capsules (the stand hitboxes of chapter 05) skinned to the
//!   skeleton of chapter 07.
//! - Animation clip: two-pose clip with the exact duration and events of
//!   chapter 07 (`data/anims.ron`).
//! - Texture: 64×64 checker of 8×8 fields per 2.2 — `bc` in #FFFFFF and
//!   #A0A0A0, `n` in #8080FF, `orm` in #FFFF00, `e` in black.
//! - Sound: synthesised noise burst with the loudness of chapter 08
//!   (`data/sounds.ron` groups).
//!
//! Maps are built by `xtask greybox` (MAP-02).
#![forbid(unsafe_code)]

use std::path::Path;

use serde::Deserialize;

use crate::glb;

const SOCKET_NAMES: &[&str] = &[
    "s_muzzle",
    "s_sight_iron",
    "s_sight_dot",
    "s_sight_scope",
    "s_eject",
    "s_grip_r",
    "s_grip_l",
    "s_mag",
    "s_light",
];

// ---------------------------------------------------------------- data types

#[derive(Deserialize)]
struct WeaponEntry {
    id: String,
    length_m: f64,
}

#[derive(Deserialize)]
struct Capsule {
    name: String,
    a: Vec<f32>,
    b: Vec<f32>,
    radius: f32,
}

#[derive(Deserialize)]
struct Hitboxes {
    stand: Vec<Capsule>,
}

#[derive(Deserialize)]
struct AnimClip {
    id: String,
    length_s: f64,
    #[serde(rename = "loop", default)]
    loop_: bool,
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
    group: String,
    ids: Vec<String>,
    #[allow(dead_code)]
    variations: u32,
}

#[derive(Deserialize)]
struct Sounds {
    events: Vec<SoundGroup>,
}

#[derive(Deserialize)]
struct Material {
    id: String,
}

// ---------------------------------------------------------------- generation

/// Writes every placeholder under `out`. Returns the number of files.
pub fn generate(data_dir: &Path, out: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let mut count = 0;

    // Weapons: boxes with chapter-05 lengths + all 2.6 sockets.
    let weapons: Vec<WeaponEntry> = read_ron(data_dir.join("weapons.ron"))?;
    for weapon in &weapons {
        let l = weapon.length_m as f32;
        // Part lengths derived from the total length: receiver 40 %, barrel
        // 30 %, stock 20 %, magazine 10 %. Barrels point +Y (2.1 direction).
        let mut nodes = Vec::new();
        let mut y = 0.0f32;
        for (name, share) in [("stock", 0.20f32), ("receiver", 0.40), ("barrel", 0.30)] {
            let len = l * share;
            let half = [0.03f32, len / 2.0, 0.04];
            nodes.push(glb::MeshNode {
                name,
                geometry: glb::box_geometry([0.0, y + len / 2.0, 0.0], half),
                joints: &[],
            });
            y += len;
        }
        let mag_len = l * 0.10;
        nodes.push(glb::MeshNode {
            name: "magazine",
            geometry: glb::box_geometry(
                [0.0, l * 0.35, -mag_len / 2.0 - 0.04],
                [0.025, mag_len / 2.0, 0.02],
            ),
            joints: &[],
        });
        // Sockets (2.6) as named nodes at fixed offsets from the pivot.
        for (i, socket) in SOCKET_NAMES.iter().enumerate() {
            let t = 0.1 + 0.8 * i as f32 / SOCKET_NAMES.len() as f32;
            nodes.push(glb::MeshNode {
                name: socket,
                geometry: glb::box_geometry([0.0, l * t, 0.0], [0.0, 0.0, 0.0]),
                joints: &[],
            });
        }
        let dir = out.join("wpn");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_file(
            &dir.join(format!("{}.glb", weapon.id)),
            &glb::build_glb(&nodes),
        )?;
        count += 1;
    }

    // Characters: 15 capsules skinned to the chapter-07 skeleton.
    let hitboxes: Hitboxes = read_ron(data_dir.join("hitboxes.ron"))?;
    let anims: Anims = read_ron(data_dir.join("anims.ron"))?;
    let chr_dir = out.join("chr");
    std::fs::create_dir_all(&chr_dir).map_err(|e| e.to_string())?;
    for chr in &anims.characters {
        let joints: Vec<String> = hitboxes.stand.iter().map(|c| joint_name(&c.name)).collect();
        let joint_strs: Vec<&str> = joints.iter().map(String::as_str).collect();
        let mut nodes = Vec::new();
        for (capsule, joint) in hitboxes.stand.iter().zip(&joint_strs) {
            nodes.push(glb::MeshNode {
                name: &capsule.name,
                geometry: glb::capsule_geometry(
                    [capsule.a[0], capsule.a[1], capsule.a[2]],
                    [capsule.b[0], capsule.b[1], capsule.b[2]],
                    capsule.radius,
                ),
                joints: std::slice::from_ref(joint),
            });
        }
        write_file(&chr_dir.join(format!("{chr}.glb")), &glb::build_glb(&nodes))?;
        count += 1;
    }

    // Animation clips: two-pose clip with the exact duration and events.
    let anim_dir = out.join("anims");
    std::fs::create_dir_all(&anim_dir).map_err(|e| e.to_string())?;
    for clip in anims.body_clips.iter().chain(&anims.zombie_clips) {
        let ron = format!(
            "(id: \"{}\", length_s: {}, loop: {}, fps: 30.0,\n  events: [{}],\n  poses: [(t: 0.0, joint: \"root\", offset: [0.0, 0.0, 0.0]), (t: {}, joint: \"root\", offset: [0.0, 0.01, 0.0])])",
            clip.id,
            clip.length_s,
            clip.loop_,
            clip.events
                .iter()
                .map(|(name, at)| format!("(\"{name}\", {at})"))
                .collect::<Vec<_>>()
                .join(", "),
            clip.length_s,
        );
        write_file(&anim_dir.join(format!("{}.ron", clip.id)), ron.as_bytes())?;
        count += 1;
    }

    // Textures: 64×64 checker of 8×8 pixel fields, per the 2.2 texture row.
    // bc alternates #FFFFFF and #A0A0A0, n is #8080FF, orm is #FFFF00,
    // e is black.
    let materials: Vec<Material> = read_ron(data_dir.join("materials.ron"))?;
    let tex_dir = out.join("tex");
    std::fs::create_dir_all(&tex_dir).map_err(|e| e.to_string())?;
    for material in &materials {
        for suffix in ["bc", "n", "orm", "e"] {
            let path = tex_dir.join(format!("{}_{}.png", material.id, suffix));
            let img = image::RgbaImage::from_fn(64, 64, |x, y| {
                let checker = (x / 8 + y / 8) % 2 == 0;
                let rgb: [u8; 3] = match suffix {
                    "bc" => {
                        if checker {
                            [255, 255, 255]
                        } else {
                            [160, 160, 160]
                        }
                    }
                    "n" => [128, 128, 255],
                    "orm" => [255, 255, 0],
                    _ => [0, 0, 0],
                };
                image::Rgba([rgb[0], rgb[1], rgb[2], 255])
            });
            img.save_with_format(&path, image::ImageFormat::Png)
                .map_err(|e| format!("save {}: {e}", path.display()))?;
            count += 1;
        }
    }

    // Sounds: synthesised noise burst with the loudness of chapter 08.
    let sounds: Sounds = read_ron(data_dir.join("sounds.ron"))?;
    let sound_dir = out.join("sounds");
    std::fs::create_dir_all(&sound_dir).map_err(|e| e.to_string())?;
    for group in &sounds.events {
        for id in &group.ids {
            let level_db = group_level(&group.group);
            let samples = noise_burst(level_db, 0.2, 48_000);
            write_file(
                &sound_dir.join(format!("{id}.wav")),
                &wav(samples.as_slice()),
            )?;
            count += 1;
        }
    }

    Ok(count)
}

/// Maps a stand hitbox name to a chapter-07 skeleton joint.
fn joint_name(capsule: &str) -> String {
    match capsule {
        "head" => "head".into(),
        "neck" => "neck".into(),
        "chest" => "spine_03".into(),
        "abdomen" => "spine_02".into(),
        "pelvis" => "pelvis".into(),
        other => other.to_string(),
    }
}

/// Peak level (dBFS) per sound group, from the chapter-08 loudness table.
/// Groups without a table row keep a level inside the table's range.
fn group_level(group: &str) -> f32 {
    match group {
        "weapons" => -3.0,         // Shot: rifles, DMR, bolt, shotgun, revolver
        "weapons_single" => -34.0, // Dry click, fire mode
        "weapons_shared" => -26.0, // Reload, magazine check, draw
        "melee" => -20.0,          // Bullet impact
        "impacts" | "impacts_extra" => -20.0,
        "grenades" => -26.0,                                     // Grenade pin
        "grenades_loop" => -22.0,                                // Grenade bounce
        "movement" => -26.0,                                     // Step: walk
        "body" | "body_loop" => -22.0,                           // Body falls
        "world" => -20.0,                                        // Door
        "world_single" => -18.0,                                 // Plant, defuse beeps
        "zombies" | "zombies_extra" | "zombies_single" => -16.0, // Zombie voices
        "interface" => -34.0,                                    // Dry click
        "music" => -12.0, // no table row; inside the table's range
        _ => -20.0,
    }
}

/// Deterministic noise burst scaled to `level_db`, `seconds` long at `rate`.
fn noise_burst(level_db: f32, seconds: f32, rate: u32) -> Vec<i16> {
    let amplitude = 10f32.powf(level_db / 20.0);
    let n = (seconds * rate as f32) as usize;
    let mut state: u64 = 0x2545F4914F46_u64;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        // xorshift for a deterministic pseudo-random sample
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let sample = ((state >> 40) as f32 / 8_388_608.0 - 1.0).clamp(-1.0, 1.0);
        let fade = 1.0 - i as f32 / n as f32; // burst decays to silence
        out.push((sample * amplitude * fade * 32767.0) as i16);
    }
    out
}

/// 16-bit PCM mono WAV.
fn wav(samples: &[i16]) -> Vec<u8> {
    let data_size = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_size);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_size) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&(48_000u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_size as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn read_ron<T: for<'de> Deserialize<'de>>(path: impl AsRef<Path>) -> Result<T, String> {
    let text = std::fs::read_to_string(path.as_ref())
        .map_err(|e| format!("read {}: {e}", path.as_ref().display()))?;
    ron::from_str(&text).map_err(|e| format!("parse {}: {e}", path.as_ref().display()))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("write {}: {e}", path.display()))
}
