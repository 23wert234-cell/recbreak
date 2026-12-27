//! map.bin — the cooked map file (SPEC.md 2.4).
//!
//! `postcard`, zstd level 19: version, rooms, portals, colliders and
//! markers. The server loads only map.bin. PVS bitsets, spawns, navmesh,
//! tactical points and the mesh list are filled in by later tasks; this
//! writer serialises the room/portal/collider/marker core and keeps the
//! remaining sections empty so the file layout is stable.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::Room;
use ufg_core::data::Layout;

/// File format version (SPEC.md 2.4).
pub const VERSION: u32 = 1;

/// zstd compression level for map.bin (SPEC.md 2.4).
const ZSTD_LEVEL: i32 = 19;

/// A room as stored in map.bin: bounds, materials and tags.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct RoomBin {
    pub id: String,
    pub x: [f64; 2],
    pub z: [f64; 2],
    pub y: [f64; 2],
    pub floor: String,
    pub wall: String,
    pub tags: Vec<String>,
}

impl RoomBin {
    fn new(r: &Room) -> Self {
        Self {
            id: r.id.clone(),
            x: [r.x[0], r.x[1]],
            z: [r.z[0], r.z[1]],
            y: [r.y[0], r.y[1]],
            floor: r.floor.clone(),
            wall: r.wall.clone(),
            tags: r.tags.clone(),
        }
    }
}

/// A portal between two rooms (doors and stairs are both portals).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Portal {
    pub id: String,
    pub a: String,
    pub b: String,
}

/// An axis-aligned collider box with a surface id (SPEC.md 2.2 step 8).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Collider {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub surface: String,
}

/// A mode marker. The layout file stores markers as RON; map.bin keeps
/// the room ids the markers point at plus plant volumes as f64 pairs.
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Marker {
    pub key: String,
    pub rooms: Vec<String>,
    pub volumes: Vec<[f64; 4]>,
}

/// Everything the game loads for one map (SPEC.md 2.4).
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct MapBin {
    pub version: u32,
    pub rooms: Vec<RoomBin>,
    pub portals: Vec<Portal>,
    /// PVS bitsets — filled by MAP-04.
    pub pvs: Vec<u64>,
    pub colliders: Vec<Collider>,
    /// Spawn points — filled by MAP-04.
    pub spawns: Vec<[f32; 3]>,
    /// Navmesh — chapter 09.
    pub navmesh: Vec<u8>,
    /// Tactical points — chapter 09.
    pub tactical_points: Vec<[f32; 3]>,
    pub markers: Vec<Marker>,
    /// Mesh list with material and lightmap placement — filled by cook.
    pub meshes: Vec<String>,
}

/// Derive a MapBin from a validated layout.
pub fn from_layout(l: &Layout) -> MapBin {
    let rooms: Vec<RoomBin> = l.rooms.iter().map(RoomBin::new).collect();
    let portals: Vec<Portal> = l
        .doors
        .iter()
        .map(|d| Portal {
            id: d.id.clone(),
            a: d.a.clone(),
            b: d.b.clone(),
        })
        .collect();

    let mut colliders = Vec::new();
    for r in &l.rooms {
        // Floor slab, SLAB_THICKNESS_M deep under the room floor.
        colliders.push(Collider {
            lo: [
                r.x[0] as f32,
                (r.y[0] - crate::SLAB_THICKNESS_M) as f32,
                r.z[0] as f32,
            ],
            hi: [r.x[1] as f32, r.y[0] as f32, r.z[1] as f32],
            surface: r.floor.clone(),
        });
        // Four walls, WALL_THICKNESS_M centred on the room boundary.
        let half = (crate::WALL_THICKNESS_M / 2.0) as f32;
        let walls: [[[f64; 2]; 2]; 4] = [
            // [across-range, along-range] for x0, x1, z0, z1 sides
            [
                [r.x[0] - half as f64, r.x[0] + half as f64],
                [r.z[0], r.z[1]],
            ],
            [
                [r.x[1] - half as f64, r.x[1] + half as f64],
                [r.z[0], r.z[1]],
            ],
            [
                [r.z[0] - half as f64, r.z[0] + half as f64],
                [r.x[0], r.x[1]],
            ],
            [
                [r.z[1] - half as f64, r.z[1] + half as f64],
                [r.x[0], r.x[1]],
            ],
        ];
        for w in walls {
            colliders.push(Collider {
                lo: [w[0][0] as f32, r.y[0] as f32, w[1][0] as f32],
                hi: [w[0][1] as f32, r.y[1] as f32, w[1][1] as f32],
                surface: r.wall.clone(),
            });
        }
    }

    let markers = markers_from_layout(l);

    MapBin {
        version: VERSION,
        rooms,
        portals,
        pvs: Vec::new(),
        colliders,
        spawns: Vec::new(),
        navmesh: Vec::new(),
        tactical_points: Vec::new(),
        markers,
        meshes: Vec::new(),
    }
}

/// Pull the mode markers out of the layout's RON marker value.
fn markers_from_layout(l: &Layout) -> Vec<Marker> {
    let value = match &l.markers {
        Some(v) => v,
        None => return Vec::new(),
    };
    let ron::Value::Map(map) = value else {
        return Vec::new();
    };
    let mut markers = Vec::new();
    for (key, val) in map.iter() {
        let key = match key {
            ron::Value::String(s) => s.as_str().to_owned(),
            _ => continue,
        };
        let mut rooms = Vec::new();
        let mut volumes = Vec::new();
        match val {
            ron::Value::String(s) => rooms.push(s.as_str().to_owned()),
            ron::Value::Map(inner) => {
                for (k, v) in inner.iter() {
                    let k = match k {
                        ron::Value::String(s) => s.as_str().to_owned(),
                        _ => continue,
                    };
                    match k.as_str() {
                        "room" => {
                            if let ron::Value::String(s) = v {
                                rooms.push(s.as_str().to_owned());
                            }
                        }
                        "plant_volume" => {
                            if let ron::Value::Seq(seq) = v
                                && seq.len() == 4
                            {
                                let mut out = [0.0f64; 4];
                                for (i, item) in seq.iter().enumerate() {
                                    out[i] = match item {
                                        ron::Value::Number(n) => match *n {
                                            ron::Number::F64(f) => f.get(),
                                            ron::Number::F32(f) => f64::from(f.get()),
                                            ron::Number::U8(n) => f64::from(n),
                                            ron::Number::U16(n) => f64::from(n),
                                            ron::Number::U32(n) => f64::from(n),
                                            ron::Number::U64(n) => n as f64,
                                            ron::Number::I8(n) => f64::from(n),
                                            ron::Number::I16(n) => f64::from(n),
                                            ron::Number::I32(n) => f64::from(n),
                                            ron::Number::I64(n) => n as f64,
                                            _ => 0.0,
                                        },
                                        _ => 0.0,
                                    };
                                }
                                volumes.push(out);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        markers.push(Marker {
            key,
            rooms,
            volumes,
        });
    }
    markers
}

/// Serialise a MapBin: postcard, then zstd level 19 (SPEC.md 2.4).
pub fn encode(m: &MapBin) -> Result<Vec<u8>, String> {
    let bytes = postcard::to_stdvec(m).map_err(|e| format!("postcard encode: {e}"))?;
    zstd::bulk::compress(&bytes, ZSTD_LEVEL).map_err(|e| format!("zstd compress: {e}"))
}

/// Deserialise a map.bin file: zstd decompress, then postcard.
pub fn decode(bytes: &[u8]) -> Result<MapBin, String> {
    let bytes = zstd::bulk::decompress(bytes, MAX_DECOMPRESSED_HINT)
        .map_err(|e| format!("zstd decompress: {e}"))?;
    postcard::from_bytes(&bytes).map_err(|e| format!("postcard decode: {e}"))
}

/// Hints the decompressed size; map.bin is capped at 16 MB (SPEC.md 2.3).
const MAX_DECOMPRESSED_HINT: usize = 64 * 1024 * 1024;
