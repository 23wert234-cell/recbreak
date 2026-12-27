//! Layout file types (SPEC.md 12.8). Every table of chapter 12 is one
//! list; a list without a table is empty and may be missing in the file.
//! Unknown fields are an error (`#[serde(deny_unknown_fields)]`).
#![forbid(unsafe_code)]

use serde::Deserialize;

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub id: String,
    #[serde(default)]
    pub rooms: Vec<Room>,
    #[serde(default)]
    pub doors: Vec<Door>,
    #[serde(default)]
    pub flights: Vec<Flight>,
    #[serde(default)]
    pub platforms: Vec<Platform>,
    #[serde(default)]
    pub holes: Vec<Hole>,
    #[serde(default)]
    pub railings: Vec<Railing>,
    #[serde(default)]
    pub openings: Vec<FacadeOpening>,
    #[serde(default)]
    pub cover: Vec<Cover>,
    #[serde(default)]
    pub solids: Vec<ExtraSolid>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default)]
    pub targets: Vec<Target>,
    #[serde(default)]
    pub markers: Markers,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub y: [f64; 2],
    pub floor: String,
    pub wall: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Door {
    pub id: String,
    pub a: String,
    pub b: String,
    pub axis: String,
    pub wall: f64,
    pub at: f64,
    pub y: f64,
    pub width: f64,
    pub kind: String,
    pub cost: u16,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Flight {
    pub room: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub y: [f64; 2],
    pub steps: u32,
    pub rises: String,
    pub surface: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Platform {
    pub room: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub top: f64,
    pub thickness: f64,
    pub surface: String,
    pub name: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub room: String,
    pub below: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Railing {
    pub room: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub y: f64,
    pub surface: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct FacadeOpening {
    pub room: String,
    pub side: String,
    pub at: Vec<f64>,
    pub width: f64,
    pub y: [f64; 2],
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    pub prop: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct ExtraSolid {
    pub id: String,
    pub shape: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub y: [f64; 2],
    pub surface: String,
    pub high: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub kind: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub id: String,
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub kind: String,
    pub payload: String,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: String,
    pub x: f64,
    pub z: f64,
    pub x_to: Option<f64>,
    pub speed: f64,
}

/// Mode markers (SPEC.md 12.2, 12.3, 12.4, 12.5). `plant_volume` is
/// X minimum, X maximum, Z minimum, Z maximum; `yaw` is degrees.
#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields, default)]
pub struct Markers {
    pub bomb_attack_spawn: Option<String>,
    pub bomb_defence_spawn: Option<String>,
    pub bomb_site_a: Option<Site>,
    pub bomb_site_b: Option<Site>,
    pub tdm_team_a: Option<String>,
    pub tdm_team_b: Option<String>,
    pub zombies_start: Option<String>,
    pub player_spawn: Option<PlayerSpawn>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub room: String,
    pub plant_volume: [f64; 4],
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct PlayerSpawn {
    pub pos: [f64; 3],
    pub yaw: f64,
}
