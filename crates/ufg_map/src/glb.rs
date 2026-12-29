//! Minimal glTF 2.0 / GLB writer for the greybox output (SPEC.md 12.8).
//!
//! Builds one GLB from full meshes: one node per mesh at its translation,
//! one material per distinct name. Enough of the format to be a valid,
//! loadable glTF file; the placeholder writer in `xtask` covers weapons
//! and characters.
#![forbid(unsafe_code)]

use serde_json::{Value, json};

/// A mesh with the full vertex data of SPEC.md 12.8: positions, flat
/// normals, tangents, UV0 (UV1 = UV0), a material name and a node
/// translation (the origin, e.g. a door hinge).
pub struct FullMesh {
    pub name: String,
    pub translation: [f32; 3],
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub tangents: Vec<f32>,
    pub uv: Vec<f32>,
    pub indices: Vec<u32>,
    pub material: String,
}

fn type_len(type_: &str) -> usize {
    match type_ {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT4" => 4,
        other => unreachable!("unknown type {other}"),
    }
}

struct Gltf {
    json: Value,
    bin: Vec<u8>,
}

impl Gltf {
    fn new() -> Self {
        Self {
            json: json!({
                "asset": { "version": "2.0" },
                "scenes": [{ "nodes": [0] }],
                "scene": 0,
                "nodes": [{ "name": "root", "children": [] }],
                "meshes": [],
                "materials": [],
                "accessors": [],
                "bufferViews": [],
                "buffers": [{ "byteLength": 0 }],
            }),
            bin: Vec::new(),
        }
    }

    fn add(&mut self, key: &str, value: Value) -> usize {
        if !self.json[key].is_array() {
            self.json[key] = json!([]);
        }
        if let Value::Array(items) = &mut self.json[key] {
            items.push(value);
            items.len() - 1
        } else {
            0
        }
    }

    fn push(&mut self, bytes: &[u8]) -> usize {
        let offset = self.bin.len();
        self.bin.extend_from_slice(bytes);
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.add(
            "bufferViews",
            json!({
                "buffer": 0,
                "byteOffset": offset,
                "byteLength": bytes.len(),
            }),
        )
    }

    fn f32_accessor(&mut self, data: &[f32], type_: &str) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.push(&bytes);
        self.add(
            "accessors",
            json!({
                "bufferView": view,
                "componentType": 5126,
                "count": data.len() / type_len(type_),
                "type": type_,
            }),
        )
    }

    /// Adds `min`/`max` to an f32 VEC3 accessor (the glTF validator wants
    /// bounds on every POSITION accessor).
    fn f32_accessor_with_bounds(&mut self, data: &[f32]) -> usize {
        let acc = self.f32_accessor(data, "VEC3");
        if data.is_empty() {
            return acc;
        }
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for chunk in data.chunks(3) {
            for k in 0..3 {
                min[k] = min[k].min(chunk[k]);
                max[k] = max[k].max(chunk[k]);
            }
        }
        if let Some(accessors) = self.json["accessors"].as_array_mut() {
            accessors[acc]["min"] = json!(min);
            accessors[acc]["max"] = json!(max);
        }
        acc
    }

    fn u32_accessor(&mut self, data: &[u32]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.push(&bytes);
        self.add(
            "accessors",
            json!({
                "bufferView": view,
                "componentType": 5125,
                "count": data.len(),
                "type": "SCALAR",
            }),
        )
    }

    fn material(&mut self, name: &str) -> usize {
        let existing = self
            .json
            .get("materials")
            .and_then(|m| m.as_array())
            .and_then(|list| list.iter().position(|m| m["name"].as_str() == Some(name)));
        if let Some(i) = existing {
            return i;
        }
        self.add("materials", json!({ "name": name }))
    }

    fn node(&mut self, name: &str, mesh: usize, translation: [f32; 3]) -> usize {
        let index = self.add(
            "nodes",
            json!({
                "name": name,
                "mesh": mesh,
                "translation": translation,
            }),
        );
        if !self.json["nodes"][0]["children"].is_array() {
            self.json["nodes"][0]["children"] = json!([]);
        }
        if let Value::Array(children) = &mut self.json["nodes"][0]["children"] {
            children.push(json!(index));
        }
        index
    }

    fn write_glb(&mut self) -> Vec<u8> {
        self.json["buffers"][0]["byteLength"] = json!(self.bin.len());
        let json_str = self.json.to_string();
        let json_pad = json_str.len().div_ceil(4) * 4;
        let total = 12 + 8 + json_pad + 8 + self.bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_pad as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(json_str.as_bytes());
        out.resize(12 + 8 + json_pad, b' ');
        out.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&self.bin);
        out
    }
}

/// Builds one GLB from full meshes: one node per mesh at its translation,
/// one material per distinct name (12.8: the `.glb` contains only names).
pub fn build_glb_full(meshes: &[FullMesh]) -> Vec<u8> {
    let mut gltf = Gltf::new();
    for mesh in meshes {
        let mat = gltf.material(&mesh.material);
        let mut prim = json!({
            "attributes": {
                "POSITION": gltf.f32_accessor_with_bounds(&mesh.positions),
                "NORMAL": gltf.f32_accessor(&mesh.normals, "VEC3"),
                "TANGENT": gltf.f32_accessor(&mesh.tangents, "VEC4"),
                "TEXCOORD_0": gltf.f32_accessor(&mesh.uv, "VEC2"),
            },
            "indices": gltf.u32_accessor(&mesh.indices),
            "material": mat,
        });
        prim["attributes"]["TEXCOORD_1"] = prim["attributes"]["TEXCOORD_0"].clone();
        let mesh_idx = gltf.add("meshes", json!({ "primitives": [prim] }));
        gltf.node(&mesh.name, mesh_idx, mesh.translation);
    }
    gltf.write_glb()
}
