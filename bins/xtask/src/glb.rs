//! Minimal glTF 2.0 / GLB writer for placeholders (SPEC.md 2.2).
//!
//! Builds one GLB per asset: boxes (weapons), capsules skinned to the
//! `hum52` skeleton (characters) and greybox walls/floors (maps). Enough of
//! the format to be a valid, loadable glTF file.
#![forbid(unsafe_code)]

use serde_json::{Value, json};

/// Append `value` to a JSON list and return its index. Anything that is not
/// a list becomes one.
fn append(list: &mut Value, value: Value) -> usize {
    if !list.is_array() {
        *list = json!([]);
    }
    match list {
        Value::Array(items) => {
            items.push(value);
            items.len() - 1
        }
        _ => 0,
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
                "skins": [],
                "accessors": [],
                "bufferViews": [],
                "buffers": [{ "byteLength": 0 }],
            }),
            bin: Vec::new(),
        }
    }

    /// Append `value` to the list `key` and return its index.
    fn add(&mut self, key: &str, value: Value) -> usize {
        append(&mut self.json[key], value)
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
                "byteOffset": offset,
                "byteLength": bytes.len(),
            }),
        )
    }

    fn accessor(
        &mut self,
        view: usize,
        component_type: i32,
        type_: &str,
        count: usize,
        min_max: Option<(Vec<f32>, Vec<f32>)>,
    ) -> usize {
        let mut acc = json!({
            "bufferView": view,
            "componentType": component_type,
            "count": count,
            "type": type_,
        });
        if let Some((min, max)) = min_max {
            acc["min"] = json!(min);
            acc["max"] = json!(max);
        }
        self.add("accessors", acc)
    }

    fn f32_accessor(
        &mut self,
        data: &[f32],
        type_: &str,
        min_max: Option<(Vec<f32>, Vec<f32>)>,
    ) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.push(&bytes);
        self.accessor(view, 5126, type_, data.len() / type_len(type_), min_max)
    }

    fn u32_accessor(&mut self, data: &[u32]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let view = self.push(&bytes);
        self.accessor(view, 5125, "SCALAR", data.len(), None)
    }

    fn mesh(
        &mut self,
        positions: &[f32],
        indices: &[u32],
        joints: Option<&[u16]>,
        weights: Option<&[f32]>,
    ) -> usize {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for chunk in positions.chunks(3) {
            for k in 0..3 {
                min[k] = min[k].min(chunk[k]);
                max[k] = max[k].max(chunk[k]);
            }
        }
        let pos = self.f32_accessor(positions, "VEC3", Some((min.to_vec(), max.to_vec())));
        let idx = self.u32_accessor(indices);
        let mut primitive = json!({ "attributes": { "POSITION": pos } });
        if let Some(joints) = joints {
            let flat: Vec<f32> = joints.iter().map(|&j| j as f32).collect();
            primitive["attributes"]["JOINTS_0"] = json!(self.f32_accessor(&flat, "VEC4", None));
        }
        if let Some(weights) = weights {
            primitive["attributes"]["WEIGHTS_0"] = json!(self.f32_accessor(weights, "VEC4", None));
        }
        primitive["indices"] = json!(idx);
        self.add("meshes", json!({ "primitives": [primitive] }))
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

    fn node(&mut self, name: &str, mesh: Option<usize>, skin: Option<usize>) -> usize {
        let mut node = json!({ "name": name });
        if let Some(mesh) = mesh {
            node["mesh"] = json!(mesh);
        }
        if let Some(skin) = skin {
            node["skin"] = json!(skin);
        }
        self.add("nodes", node)
    }

    fn child(&mut self, parent: usize, child: usize) {
        append(&mut self.json["nodes"][parent]["children"], json!(child));
    }

    /// One skin whose joints are the given node indices; every vertex is
    /// rigidly bound to joint 0 of its own mesh (weights set by the caller is
    /// not needed for placeholders: each capsule is its own mesh + skin entry).
    fn skin(&mut self, joints: &[usize], inverse_bind: &[[f32; 16]]) -> usize {
        let flat: Vec<f32> = inverse_bind
            .iter()
            .flat_map(|m| m.iter().copied())
            .collect();
        let ibm = self.f32_accessor(&flat, "MAT4", None);
        self.add(
            "skins",
            json!({
                "joints": joints,
                "inverseBindMatrices": ibm,
            }),
        )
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

fn type_len(type_: &str) -> usize {
    match type_ {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT4" => 4,
        other => unreachable!("unknown glTF type {other}"),
    }
}

/// Axis-aligned box centred at `centre` with half sizes `half`.
pub fn box_geometry(centre: [f32; 3], half: [f32; 3]) -> (Vec<f32>, Vec<u32>) {
    let mut positions = Vec::with_capacity(72);
    for sx in [-1.0f32, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                positions.extend_from_slice(&[
                    centre[0] + sx * half[0],
                    centre[1] + sy * half[1],
                    centre[2] + sz * half[2],
                ]);
            }
        }
    }
    let faces: [i32; 36] = [
        0, 4, 6, 0, 6, 2, // -X
        1, 3, 5, 1, 5, 7, // +X
        0, 1, 3, 0, 3, 2, // -Y
        4, 5, 7, 4, 7, 6, // +Y
        0, 2, 6, 0, 6, 4, // -Z
        1, 5, 7, 1, 7, 3, // +Z
    ];
    let indices = faces.iter().map(|&i| i as u32).collect::<Vec<_>>();
    (positions, indices)
}

/// Capsule from `a` to `b` with radius `r`: low-poly surface (bottom pole,
/// bottom cap, cylinder, top cap, top pole stitched into triangles).
pub fn capsule_geometry(a: [f32; 3], b: [f32; 3], r: f32) -> (Vec<f32>, Vec<u32>) {
    let axis = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let yhat = [axis[0] / len, axis[1] / len, axis[2] / len];
    let mut uhat = [yhat[1], yhat[2], yhat[0]];
    let dot = uhat[0] * yhat[0] + uhat[1] * yhat[1] + uhat[2] * yhat[2];
    for k in 0..3 {
        uhat[k] -= dot * yhat[k];
    }
    let ulen = (uhat[0] * uhat[0] + uhat[1] * uhat[1] + uhat[2] * uhat[2]).sqrt();
    let uhat = [uhat[0] / ulen, uhat[1] / ulen, uhat[2] / ulen];
    let vhat = [
        yhat[1] * uhat[2] - yhat[2] * uhat[1],
        yhat[2] * uhat[0] - yhat[0] * uhat[2],
        yhat[0] * uhat[1] - yhat[1] * uhat[0],
    ];
    let point = |t: f32, rad: f32, phi: f32| -> [f32; 3] {
        let c = phi.cos() * rad;
        let s = phi.sin() * rad;
        [
            a[0] + yhat[0] * t + uhat[0] * c + vhat[0] * s,
            a[1] + yhat[1] * t + uhat[1] * c + vhat[1] * s,
            a[2] + yhat[2] * t + uhat[2] * c + vhat[2] * s,
        ]
    };
    const SEG: usize = 8;
    const CAP: usize = 3;
    let mut rings: Vec<Vec<[f32; 3]>> = Vec::new();
    rings.push(vec![point(0.0, 0.0, 0.0); SEG + 1]);
    for i in 1..=CAP {
        let ang = (i as f32 / CAP as f32) * std::f32::consts::FRAC_PI_2;
        let ring: Vec<[f32; 3]> = (0..=SEG)
            .map(|j| {
                point(
                    -r * (1.0 - ang.cos()),
                    r * ang.sin(),
                    j as f32 * 2.0 * std::f32::consts::PI / SEG as f32,
                )
            })
            .collect();
        rings.push(ring);
    }
    for i in 0..=1 {
        let ring: Vec<[f32; 3]> = (0..=SEG)
            .map(|j| {
                point(
                    i as f32 * len,
                    r,
                    j as f32 * 2.0 * std::f32::consts::PI / SEG as f32,
                )
            })
            .collect();
        rings.push(ring);
    }
    for i in 1..=CAP {
        let ang = (i as f32 / CAP as f32) * std::f32::consts::FRAC_PI_2;
        let ring: Vec<[f32; 3]> = (0..=SEG)
            .map(|j| {
                point(
                    len + r * ang.sin(),
                    r * ang.cos(),
                    j as f32 * 2.0 * std::f32::consts::PI / SEG as f32,
                )
            })
            .collect();
        rings.push(ring);
    }
    rings.push(vec![point(len, 0.0, 0.0); SEG + 1]);

    let mut positions = Vec::new();
    for ring in &rings {
        for p in ring {
            positions.extend_from_slice(p);
        }
    }
    let mut indices = Vec::new();
    for (ring_idx, _) in rings.iter().enumerate().take(rings.len() - 1) {
        let base0 = ring_idx * (SEG + 1);
        let base1 = base0 + SEG + 1;
        for j in 0..SEG {
            indices.extend_from_slice(&[
                (base0 + j) as u32,
                (base1 + j) as u32,
                (base1 + j + 1) as u32,
                (base0 + j) as u32,
                (base1 + j + 1) as u32,
                (base0 + j + 1) as u32,
            ]);
        }
    }
    (positions, indices)
}

/// A named mesh node.
pub struct MeshNode<'a> {
    pub name: &'a str,
    pub geometry: (Vec<f32>, Vec<u32>),
    /// Joint names this node is bound to (one skin per node, rigid weights).
    pub joints: &'a [&'a str],
}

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

/// Builds one GLB from full meshes: one node per mesh at its translation,
/// one material per distinct name (12.8: the `.glb` contains only names).
pub fn build_glb_full(meshes: &[FullMesh]) -> Vec<u8> {
    let mut gltf = Gltf::new();
    gltf.json["materials"] = json!([]);
    for mesh in meshes {
        let mat = gltf.material(&mesh.material);
        let mut prim = json!({
            "attributes": {
                "POSITION": gltf.f32_accessor(&mesh.positions, "VEC3", None),
                "NORMAL": gltf.f32_accessor(&mesh.normals, "VEC3", None),
                "TANGENT": gltf.f32_accessor(&mesh.tangents, "VEC4", None),
                "TEXCOORD_0": gltf.f32_accessor(&mesh.uv, "VEC2", None),
            },
            "indices": gltf.u32_accessor(&mesh.indices),
            "material": mat,
        });
        prim["attributes"]["TEXCOORD_1"] = prim["attributes"]["TEXCOORD_0"].clone();
        let mesh_idx = gltf.add("meshes", json!({ "primitives": [prim] }));
        let node = gltf.node(&mesh.name, Some(mesh_idx), None);
        gltf.json["nodes"][node]["translation"] = json!(mesh.translation);
        gltf.child(0, node);
    }
    gltf.write_glb()
}

/// Builds one GLB. Each `MeshNode` becomes a mesh + node; skinned nodes get a
/// one-joint skin with identity inverse bind matrices (bind pose = world).
pub fn build_glb(nodes: &[MeshNode<'_>]) -> Vec<u8> {
    let mut gltf = Gltf::new();
    for node in nodes {
        if node.joints.is_empty() {
            let mesh = gltf.mesh(&node.geometry.0, &node.geometry.1, None, None);
            let idx = gltf.node(node.name, Some(mesh), None);
            gltf.child(0, idx);
        } else {
            // rigid binding: every vertex weighted 1.0 to joint 0
            let n = node.geometry.0.len() / 3;
            let joints = vec![0u16; n * 4];
            let weights = vec![1.0f32; n * 4];
            let mesh = gltf.mesh(
                &node.geometry.0,
                &node.geometry.1,
                Some(&joints),
                Some(&weights),
            );
            let mut joint_nodes = Vec::new();
            let mut ibm = Vec::new();
            for name in node.joints {
                joint_nodes.push(gltf.node(name, None, None));
                ibm.push([
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ]);
            }
            let skin = gltf.skin(&joint_nodes, &ibm);
            let idx = gltf.node(node.name, Some(mesh), Some(skin));
            gltf.child(0, idx);
        }
    }
    gltf.write_glb()
}
