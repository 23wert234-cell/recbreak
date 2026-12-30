//! The cooker frame (SPEC.md 2.4): steps, blake3 hashing of inputs, settings
//! and `COOK_VERSION`, an incremental cache in `cooked/.cache.ron`, and a
//! parallel run over all CPU cores through rayon. Same inputs produce
//! byte-identical outputs.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use blake3::Hasher;
use clap::ValueEnum;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// What `ufg-cook` can cook (2.4).
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum Kind {
    Map,
    Character,
    Weapon,
    Sounds,
    Textures,
    All,
}

/// Cook quality (2.4): draft and final cook separately.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum Quality {
    Draft,
    Final,
}

impl Quality {
    fn as_str(self) -> &'static str {
        match self {
            Quality::Draft => "draft",
            Quality::Final => "final",
        }
    }
}

/// Bumped when a step's output changes for unchanged inputs (2.4).
pub const COOK_VERSION: &str = "3";

/// Incremental cache: step key -> blake3 hash of inputs, settings and
/// `COOK_VERSION` (2.4). Stored in `cooked/.cache.ron`.
#[derive(Serialize, Deserialize, Default)]
pub struct Cache {
    pub hashes: BTreeMap<String, String>,
}

impl Cache {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("read cache {}: {e}", path.display()))?;
        ron::from_str(&text).map_err(|e| format!("parse cache {}: {e}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = ron::to_string(self).map_err(|e| format!("serialize cache: {e}"))?;
        std::fs::write(path, text).map_err(|e| format!("write cache {}: {e}", path.display()))
    }
}

/// A step body: deterministic bytes from the combined input bytes.
pub type StepBody = Box<dyn Fn(&[u8]) -> Result<Vec<u8>, String> + Send + Sync>;

/// One cooker step: its inputs, its settings and its output file. The step
/// runs again only if the hash of its inputs, settings and `COOK_VERSION`
/// changed (2.4).
pub struct Step {
    /// Cache key, unique per step and asset.
    pub key: String,
    /// Input files; their bytes feed the hash and the step body.
    pub inputs: Vec<PathBuf>,
    /// Settings that change the output (quality, parameters).
    pub settings: BTreeMap<String, String>,
    /// Output file under `cooked/`.
    pub output: PathBuf,
    /// Deterministic body: same inputs produce the same bytes.
    pub run: StepBody,
}

/// What a cook run did.
#[derive(Default, Serialize, Deserialize)]
pub struct Report {
    pub ran: Vec<String>,
    pub skipped: Vec<String>,
}

/// Hash of one step: `COOK_VERSION`, its settings and its input bytes (2.4).
pub fn step_hash(step: &Step, inputs: &[Vec<u8>]) -> String {
    let mut hasher = Hasher::new();
    hasher.update(COOK_VERSION.as_bytes());
    for (key, value) in &step.settings {
        hasher.update(key.as_bytes());
        hasher.update(b"=");
        hasher.update(value.as_bytes());
    }
    for input in inputs {
        hasher.update(input);
    }
    hasher.finalize().to_hex().to_string()
}

/// Runs every step in parallel (rayon, all cores): a step runs again only if
/// its hash changed; otherwise it is skipped (2.4). Returns what ran.
pub fn run_steps(steps: &[Step], cache: &mut Cache) -> Result<Report, String> {
    let hashes: Vec<(usize, String)> = steps
        .par_iter()
        .enumerate()
        .map(|(index, step)| {
            let inputs: Vec<Vec<u8>> = step
                .inputs
                .iter()
                .map(|path| {
                    std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
                })
                .collect::<Result<_, String>>()?;
            Ok((index, step_hash(step, &inputs)))
        })
        .collect::<Result<_, String>>()?;

    let mut report = Report::default();
    for (index, hash) in hashes {
        let step = &steps[index];
        if cache.hashes.get(&step.key) == Some(&hash) {
            report.skipped.push(step.key.clone());
            continue;
        }
        let inputs: Vec<Vec<u8>> = step
            .inputs
            .iter()
            .map(|path| std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display())))
            .collect::<Result<_, String>>()?;
        let combined: Vec<u8> = inputs.concat();
        let output = (step.run)(&combined).map_err(|e| format!("step {}: {e}", step.key))?;
        if let Some(parent) = step.output.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }
        std::fs::write(&step.output, &output)
            .map_err(|e| format!("write {}: {e}", step.output.display()))?;
        cache.hashes.insert(step.key.clone(), hash);
        report.ran.push(step.key.clone());
    }
    Ok(report)
}

/// Cooks everything of `kind` (or `--id`) into `out`, incrementally through
/// `out/.cache.ron` (2.4). Returns what ran and what was skipped.
pub fn run(
    kind: &Kind,
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
) -> Result<Report, String> {
    let cache_path = out.join(".cache.ron");
    let mut cache = Cache::load(&cache_path)?;
    let steps = steps_for(kind, id, quality, data_dir, out)?;
    let report = run_steps(&steps, &mut cache)?;
    cache.save(&cache_path)?;
    Ok(report)
}

/// Steps for one kind of asset. `quality` feeds the settings, so `draft` and
/// `final` cook separately (2.4).
pub fn steps_for(
    kind: &Kind,
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    match kind {
        Kind::Map => map_steps(id, quality, data_dir, out, &mut steps)?,
        Kind::Character => character_steps(id, quality, data_dir, out, &mut steps)?,
        Kind::Weapon => weapon_steps(id, quality, data_dir, out, &mut steps)?,
        Kind::Sounds => sounds_steps(id, quality, data_dir, out, &mut steps)?,
        Kind::Textures => texture_steps(id, quality, data_dir, out, &mut steps)?,
        Kind::All => {
            map_steps(id, quality, data_dir, out, &mut steps)?;
            character_steps(id, quality, data_dir, out, &mut steps)?;
            weapon_steps(id, quality, data_dir, out, &mut steps)?;
            sounds_steps(id, quality, data_dir, out, &mut steps)?;
            texture_steps(id, quality, data_dir, out, &mut steps)?;
        }
    }
    Ok(steps)
}

fn settings(quality: &Quality) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("quality".to_string(), quality.as_str().to_string());
    map
}

/// Lists map ids from `data/maps/*.layout.ron`.
fn map_ids(data_dir: &Path) -> Result<Vec<String>, String> {
    let dir = data_dir.join("maps");
    let mut ids = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && let Some(id) = stem.strip_suffix(".layout")
        {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

fn selected(id: Option<&str>, ids: Vec<String>) -> Vec<String> {
    match id {
        Some(id) => vec![id.to_string()],
        None => ids,
    }
}

fn map_steps(
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let materials = data_dir.join("materials.ron");
    for name in selected(id, map_ids(data_dir)?) {
        let layout = data_dir.join("maps").join(format!("{name}.layout.ron"));
        steps.push(Step {
            key: format!("map/{name}/export"),
            inputs: vec![layout.clone(), materials.clone()],
            settings: settings(quality),
            output: out.join("maps").join(format!("{name}.layout.ron")),
            run: Box::new(|combined| Ok(combined.to_vec())),
        });
        // SPEC.md 2.4: the cooked map file (PVS and spawn points per 12.1),
        // and the 12.8 greybox .glb.
        let bin_name = name.clone();
        steps.push(Step {
            key: format!("map/{name}/map.bin"),
            inputs: vec![layout.clone(), materials.clone()],
            settings: settings(quality),
            output: out.join("maps").join(&name).join("map.bin"),
            run: Box::new(move |_| {
                let layout = ufg_map::load(&bin_name).map_err(|e| format!("load: {e}"))?;
                let mut map = ufg_map::mapbin::from_layout(&layout)
                    .map_err(|e| format!("from_layout: {e:?}"))?;
                map.pvs = crate::roomdata::pvs(&layout);
                map.spawns = crate::roomdata::spawn_points(&layout)
                    .map_err(|e| format!("spawn points: {e:?}"))?;
                ufg_map::mapbin::encode(&map)
            }),
        });
        let glb_name = name.clone();
        steps.push(Step {
            key: format!("map/{name}/rooms.glb"),
            inputs: vec![layout.clone(), materials.clone()],
            settings: settings(quality),
            output: out.join("maps").join(&name).join("rooms.glb"),
            run: Box::new(move |_| {
                let greybox =
                    ufg_map::greybox::build(&glb_name).map_err(|e| format!("greybox: {e}"))?;
                Ok(greybox.glb)
            }),
        });
    }
    Ok(())
}

fn character_steps(
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let inputs = vec![data_dir.join("anims.ron"), data_dir.join("hitboxes.ron")];
    let names = selected(id, vec!["all".to_string()]);
    for name in names {
        steps.push(Step {
            key: format!("character/{name}/export"),
            inputs: inputs.clone(),
            settings: settings(quality),
            output: out.join("characters").join(format!("{name}.postcard")),
            run: Box::new(|combined| Ok(combined.to_vec())),
        });
    }
    Ok(())
}

fn weapon_steps(
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let weapons = data_dir.join("weapons.ron");
    let names = selected(id, vec!["all".to_string()]);
    for name in names {
        steps.push(Step {
            key: format!("weapon/{name}/export"),
            inputs: vec![weapons.clone()],
            settings: settings(quality),
            output: out.join("weapons").join(format!("{name}.postcard")),
            run: Box::new(|combined| Ok(combined.to_vec())),
        });
    }
    Ok(())
}

fn sounds_steps(
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let sounds = data_dir.join("sounds.ron");
    let names = selected(id, vec!["all".to_string()]);
    for name in names {
        steps.push(Step {
            key: format!("sounds/{name}/export"),
            inputs: vec![sounds.clone()],
            settings: settings(quality),
            output: out.join("sounds").join(format!("{name}.postcard")),
            run: Box::new(|combined| Ok(combined.to_vec())),
        });
    }
    Ok(())
}

fn texture_steps(
    id: Option<&str>,
    quality: &Quality,
    data_dir: &Path,
    out: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let materials = data_dir.join("materials.ron");
    let names = selected(id, vec!["all".to_string()]);
    for name in names {
        steps.push(Step {
            key: format!("textures/{name}/export"),
            inputs: vec![materials.clone()],
            settings: settings(quality),
            output: out.join("textures").join(format!("{name}.postcard")),
            run: Box::new(|combined| Ok(combined.to_vec())),
        });
    }
    Ok(())
}
