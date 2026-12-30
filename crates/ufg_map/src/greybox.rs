//! `xtask greybox` — greybox geometry built from a layout file (SPEC.md 12,
//! 12.8). The layout is loaded through `crate::load`, `crate::geometry::
//! build` produces the solids, portals and doors, `crate::geometry::check`
//! must return no violations, and the result is written as a `.glb`: one mesh
//! per room and surface named `<room>__<surface>`, plus one mesh per door
//! leaf (`door_<id>_0`, and `door_<id>_1` for two-leaf doors), closed, with
//! the origin at the hinge (12.8 output table). Solids of part `Opening` are
//! not in the file.
#![forbid(unsafe_code)]

use crate::geometry::Geometry;
use crate::mapbin::{Axis, Part, Shape, Solid};

/// The greybox result: the GLB bytes and the mesh names it contains.
pub struct Greybox {
    pub glb: Vec<u8>,
    pub mesh_names: Vec<String>,
    pub solids: usize,
}

const LEAF_THICKNESS_M: f32 = 0.04;

/// Tolerance for equal coordinates (12.8).
const EPS: f32 = 0.001;

/// Bug #57: the flat ceiling of a room under a room above whose floor slab
/// touches the ceiling sits this far below the ceiling height.
const ABOVE_CEILING_OFFSET_M: f32 = 0.002;

/// Solids with their index in `Geometry::solids`.
type SolidList<'a> = Vec<(usize, &'a Solid)>;

/// Accumulates the vertex data of one mesh (12.8: positions, flat normals,
/// tangents, UV0).
struct MeshBuf {
    positions: Vec<f32>,
    normals: Vec<f32>,
    tangents: Vec<f32>,
    uv: Vec<f32>,
    indices: Vec<u32>,
}

/// Builds the greybox for `id`. Fails on an unknown map, a build error or any
/// `geometry::check` violation.
pub fn build(id: &str) -> Result<Greybox, String> {
    let layout = crate::load(id).map_err(|e| format!("load {id}: {e}"))?;
    let geometry = crate::geometry::build(&layout)
        .map_err(|errors| format!("build {id}: {}", errors.join("; ")))?;
    let violations = crate::geometry::check(&layout, &geometry);
    if !violations.is_empty() {
        return Err(format!(
            "check {id}: {} violation(s): {}",
            violations.len(),
            violations.join("; ")
        ));
    }

    // One mesh per room and surface (12.8): every solid of that room with
    // that surface, merged. `Opening` solids are not in the file.
    let mut groups: Vec<((u8, u8), SolidList)> = Vec::new();
    for (index, solid) in geometry.solids.iter().enumerate() {
        if solid.part == Part::Opening {
            continue;
        }
        match groups
            .iter_mut()
            .find(|((r, s), _)| *r == solid.room && *s == solid.surface)
        {
            Some((_, solids)) => solids.push((index, solid)),
            None => groups.push(((solid.room, solid.surface), vec![(index, solid)])),
        }
    }

    let mut meshes: Vec<crate::glb::FullMesh> = Vec::new();
    // Bug #57 rule 1: the flat ceilings under rooms above.
    let fills = above_ceiling_fills(&layout);
    let mut names: Vec<String> = Vec::new();
    for ((room, surface), solids) in &groups {
        let room_id = layout
            .rooms
            .get(*room as usize)
            .map(|r| r.id.as_str())
            .unwrap_or("room");
        let surface_name = crate::SURFACES
            .get(*surface as usize)
            .copied()
            .unwrap_or("unknown");
        let name = format!("{room_id}__{surface_name}");
        let material = format!("{surface_name}_plain");
        let mut buf = MeshBuf {
            positions: Vec::new(),
            normals: Vec::new(),
            tangents: Vec::new(),
            uv: Vec::new(),
            indices: Vec::new(),
        };
        for &(index, solid) in solids {
            match &solid.shape {
                Shape::Wedge { min, max, high } => push_wedge(*min, *max, *high, &mut buf),
                _ => push_clipped_box(index, &geometry.solids, &layout.rooms, &mut buf),
            }
        }
        // Bug #57 rule 1: one flat rectangle facing down at `c − 0.002 m`
        // in the room's `Wall` mesh, where the ceiling is a hole because a
        // room above has its floor slab directly at the ceiling height.
        if let Some(r) = layout.rooms.get(*room as usize)
            && crate::surface_of(&r.wall) == *surface
        {
            let y = r.y[1] as f32 - ABOVE_CEILING_OFFSET_M;
            for &[x0, x1, z0, z1] in &fills[*room as usize] {
                // Same winding as the bottom face of a box (12.8).
                push_quad(
                    [x0, y, z0],
                    [x1, y, z0],
                    [x1, y, z1],
                    [x0, y, z1],
                    [0.0, -1.0, 0.0],
                    [0.0; 3],
                    &mut buf,
                );
            }
        }
        names.push(name.clone());
        meshes.push(crate::glb::FullMesh {
            name,
            translation: [0.0; 3],
            positions: buf.positions,
            normals: buf.normals,
            tangents: buf.tangents,
            uv: buf.uv,
            indices: buf.indices,
            material,
        });
    }

    // One mesh per door leaf, closed, origin at the hinge (12.8). A `leaf`
    // door of width >= 2.0 m has two leaves of half the width hinged at both
    // ends (12.2 door leaf); the leaf is 0.04 m thick, centred on the wall
    // plane (12.2).
    for door in &geometry.doors {
        if !door.leaf {
            continue;
        }
        let two_leaves = door.width >= 2.0;
        let half = if two_leaves {
            door.width / 2.0
        } else {
            door.width
        };
        let material = "wood_plain".to_string();
        for leaf in 0..if two_leaves { 2 } else { 1 } {
            let name = format!("door_{}_{}", door.id, leaf);
            let (translation, world_min, world_max) = leaf_box(door, leaf, half);
            // Geometry is relative to the hinge (the node origin); UV0 stays
            // world-based (12.8).
            let min: [f32; 3] = [
                world_min[0] - translation[0],
                world_min[1] - translation[1],
                world_min[2] - translation[2],
            ];
            let max: [f32; 3] = [
                world_max[0] - translation[0],
                world_max[1] - translation[1],
                world_max[2] - translation[2],
            ];
            let mut buf = MeshBuf {
                positions: Vec::new(),
                normals: Vec::new(),
                tangents: Vec::new(),
                uv: Vec::new(),
                indices: Vec::new(),
            };
            push_box(
                min,
                max,
                translation,
                [true, false, false, false, false, false],
                &mut buf,
            );
            names.push(name.clone());
            meshes.push(crate::glb::FullMesh {
                name,
                translation,
                positions: buf.positions,
                normals: buf.normals,
                tangents: buf.tangents,
                uv: buf.uv,
                indices: buf.indices,
                material: material.clone(),
            });
        }
    }

    // 6.7.5: one low-polygon shadow proxy per map: walls, slabs, stairs and
    // cover above 1.0 m, as boxes and wedges only.
    let proxy = shadow_proxy_mesh(&geometry);
    names.push("shadow_proxy".to_string());
    meshes.push(crate::glb::FullMesh {
        name: "shadow_proxy".to_string(),
        translation: [0.0; 3],
        positions: proxy.positions,
        normals: proxy.normals,
        tangents: proxy.tangents,
        uv: proxy.uv,
        indices: proxy.indices,
        material: "concrete_plain".to_string(),
    });

    let glb = crate::glb::build_glb_full(&meshes);
    Ok(Greybox {
        glb,
        mesh_names: names,
        solids: geometry.solids.len(),
    })
}

/// Bug #57 rule 1: per room, the rectangles that get a flat ceiling — for
/// every room above whose floor slab directly touches this room's ceiling
/// (thickness 0, kind `hole`), the room above inside this room, without the
/// holes of this room.
fn above_ceiling_fills(layout: &ufg_core::data::Layout) -> Vec<Vec<[f32; 4]>> {
    let mut fills: Vec<Vec<[f32; 4]>> = vec![Vec::new(); layout.rooms.len()];
    for (ri, r) in layout.rooms.iter().enumerate() {
        let cuts: Vec<[f32; 4]> = layout
            .holes
            .iter()
            .filter(|h| h.below == r.id)
            .map(|h| [h.x[0] as f32, h.x[1] as f32, h.z[0] as f32, h.z[1] as f32])
            .collect();
        for o in &layout.rooms {
            let gap = o.y[0] - r.y[1];
            if gap <= 0.001 || gap > 1.5 || o.y[0] - 0.40 - r.y[1] > 0.001 {
                continue;
            }
            let base = [r.x[0] as f32, r.x[1] as f32, r.z[0] as f32, r.z[1] as f32];
            let above = [o.x[0] as f32, o.x[1] as f32, o.z[0] as f32, o.z[1] as f32];
            if let Some(hit) = intersect(base, above) {
                fills[ri].extend(subtract_rects(hit, &cuts));
            }
        }
    }
    fills
}

/// The intersection of two `[x0, x1, z0, z1]` rectangles, or `None`.
fn intersect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let x0 = a[0].max(b[0]);
    let x1 = a[1].min(b[1]);
    let z0 = a[2].max(b[2]);
    let z1 = a[3].min(b[3]);
    if x1 > x0 && z1 > z0 {
        Some([x0, x1, z0, z1])
    } else {
        None
    }
}

/// A base rectangle without the cut rectangles: split at every cut
/// boundary and keep the cells no cut covers.
fn subtract_rects(base: [f32; 4], cuts: &[[f32; 4]]) -> Vec<[f32; 4]> {
    let mut xs = vec![base[0], base[1]];
    let mut zs = vec![base[2], base[3]];
    for c in cuts {
        for v in [c[0], c[1]] {
            if v > base[0] && v < base[1] {
                xs.push(v);
            }
        }
        for v in [c[2], c[3]] {
            if v > base[2] && v < base[3] {
                zs.push(v);
            }
        }
    }
    xs.sort_by(f32::total_cmp);
    zs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < EPS);
    zs.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let mut out = Vec::new();
    for i in 0..xs.len().saturating_sub(1) {
        for j in 0..zs.len().saturating_sub(1) {
            let cell = [xs[i], xs[i + 1], zs[j], zs[j + 1]];
            let cx = (cell[0] + cell[1]) / 2.0;
            let cz = (cell[2] + cell[3]) / 2.0;
            let covered = cuts
                .iter()
                .any(|c| c[0] <= cx && c[1] >= cx && c[2] <= cz && c[3] >= cz);
            if !covered {
                out.push(cell);
            }
        }
    }
    out
}

/// The shadow proxy mesh (6.7.5): walls, slabs (floor and ceiling), stairs
/// and cover above 1.0 m, boxes and wedges only.
fn shadow_proxy_mesh(geometry: &Geometry) -> MeshBuf {
    let mut proxy = MeshBuf {
        positions: Vec::new(),
        normals: Vec::new(),
        tangents: Vec::new(),
        uv: Vec::new(),
        indices: Vec::new(),
    };
    for solid in &geometry.solids {
        if in_shadow_proxy(solid) {
            push_solid(solid, &mut proxy);
        }
    }
    proxy
}

/// True when a solid belongs in the shadow proxy (6.7.5): walls, slabs
/// (floor and ceiling), stairs, and cover above 1.0 m.
fn in_shadow_proxy(solid: &Solid) -> bool {
    match solid.part {
        Part::Wall | Part::Floor | Part::Ceiling | Part::Stair => true,
        Part::Cover => solid_height(solid) > 1.0,
        _ => false,
    }
}

/// The height of a solid: the Y extent of its shape.
fn solid_height(solid: &Solid) -> f32 {
    match &solid.shape {
        Shape::Box { min, max } => max[1] - min[1],
        Shape::Wedge { min, max, .. } => max[1] - min[1],
        Shape::Hull { points } => {
            let low = points.iter().fold(f32::MAX, |acc, p| acc.min(p[1]));
            let high = points.iter().fold(f32::MIN, |acc, p| acc.max(p[1]));
            high - low
        }
    }
}

/// The box of one leaf in world coordinates plus the node translation (the
/// hinge). `leaf` 0 hinges at the end with the lower coordinate, `leaf` 1 at
/// the higher end, growing back towards the middle.
fn leaf_box(
    door: &crate::mapbin::DoorBin,
    leaf: usize,
    half: f32,
) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let t = LEAF_THICKNESS_M / 2.0;
    match door.axis {
        Axis::X => {
            let hinge = door.hinge;
            let translation = if leaf == 0 {
                [hinge[0], hinge[1], hinge[2]]
            } else {
                [hinge[0], hinge[1], hinge[2] + door.width]
            };
            let z0 = if leaf == 0 { 0.0 } else { -half };
            let z1 = if leaf == 0 { half } else { 0.0 };
            (
                translation,
                [hinge[0] - t, hinge[1], translation[2] + z0],
                [hinge[0] + t, hinge[1] + door.height, translation[2] + z1],
            )
        }
        Axis::Z => {
            let hinge = door.hinge;
            let translation = if leaf == 0 {
                [hinge[0], hinge[1], hinge[2]]
            } else {
                [hinge[0] + door.width, hinge[1], hinge[2]]
            };
            let x0 = if leaf == 0 { 0.0 } else { -half };
            let x1 = if leaf == 0 { half } else { 0.0 };
            (
                translation,
                [translation[0] + x0, hinge[1], hinge[2] - t],
                [translation[0] + x1, hinge[1] + door.height, hinge[2] + t],
            )
        }
    }
}

/// Appends one solid as world-space triangles with flat normals, tangents and
/// UV0 (12.8 output rules). Boxes become 6-sided meshes; wedges become a
/// bottom face, a high-side face, two end triangles and two sloped faces.
fn push_solid(solid: &Solid, out: &mut MeshBuf) {
    match &solid.shape {
        Shape::Wedge { min, max, high } => push_wedge(*min, *max, *high, out),
        shape => {
            let (min, max) = shape_bounds(shape);
            push_box(min, max, [0.0; 3], [false; 6], out);
        }
    }
}

/// The bounding box of a shape.
fn shape_bounds(shape: &Shape) -> ([f32; 3], [f32; 3]) {
    match shape {
        Shape::Box { min, max } | Shape::Wedge { min, max, .. } => (*min, *max),
        Shape::Hull { points } => {
            let mut min = [f32::MAX; 3];
            let mut max = [f32::MIN; 3];
            for p in points {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            (min, max)
        }
    }
}

/// Which of two faces in one plane is drawn; the smaller one wins. First
/// the solid of the room the face looks into (`front` is a point just before
/// the face), because 6.7 can hide every other room; then walls; then the
/// order of the solids.
fn draw_rank(
    index: usize,
    solid: &Solid,
    rooms: &[ufg_core::data::Room],
    front: [f32; 3],
) -> (bool, bool, usize) {
    let inside = rooms.get(solid.room as usize).is_some_and(|r| {
        [r.x, r.y, r.z]
            .iter()
            .zip(front)
            .all(|(range, v)| v > range[0] as f32 && v < range[1] as f32)
    });
    (!inside, solid.part != Part::Wall, index)
}

/// One solid box without the parts of its faces that another solid draws
/// already: same plane, same direction, smaller [`draw_rank`] (12.8, bug
/// #57). Everything else stays, also jambs and wall ends.
fn push_clipped_box(
    index: usize,
    solids: &[Solid],
    rooms: &[ufg_core::data::Room],
    out: &mut MeshBuf,
) {
    let (min, max) = shape_bounds(&solids[index].shape);
    for axis in 0..3 {
        // The two axes of the face plane, X before Y before Z.
        let (u, v) = [(1, 2), (0, 2), (0, 1)][axis];
        for high in [false, true] {
            let plane = if high { max[axis] } else { min[axis] };
            let face = [min[u], max[u], min[v], max[v]];
            let mut cuts: Vec<[f32; 4]> = Vec::new();
            for (i, o) in solids.iter().enumerate() {
                if i == index || o.part == Part::Opening || matches!(o.shape, Shape::Wedge { .. }) {
                    continue;
                }
                let (a, b) = shape_bounds(&o.shape);
                let other = if high { b[axis] } else { a[axis] };
                if (other - plane).abs() >= EPS {
                    continue;
                }
                let Some(hit) = intersect(face, [a[u], b[u], a[v], b[v]]) else {
                    continue;
                };
                let mut front = [0.0; 3];
                front[axis] = plane + if high { 0.01 } else { -0.01 };
                front[u] = (hit[0] + hit[1]) / 2.0;
                front[v] = (hit[2] + hit[3]) / 2.0;
                if draw_rank(i, o, rooms, front) < draw_rank(index, &solids[index], rooms, front) {
                    cuts.push(hit);
                }
            }
            for [u0, u1, v0, v1] in subtract_rects(face, &cuts) {
                let (mut lo, mut hi) = (min, max);
                (lo[u], hi[u], lo[v], hi[v]) = (u0, u1, v0, v1);
                // Order of `push_box`: bottom, top, −X, +X, −Z, +Z.
                let mut mask = [true; 6];
                mask[[2, 0, 4][axis] + usize::from(high)] = false;
                push_box(lo, hi, [0.0; 3], mask, out);
            }
        }
    }
}

/// Six axis-aligned faces, each with its own vertices (flat normals), a
/// tangent and UV0 from the world position: floors and tops (X, Z), sides
/// facing X (Z, −Y), sides facing Z (X, −Y) (12.8).
fn push_box(
    min: [f32; 3],
    max: [f32; 3],
    translation: [f32; 3],
    mask: [bool; 6],
    out: &mut MeshBuf,
) {
    let x0 = min[0];
    let y0 = min[1];
    let z0 = min[2];
    let x1 = max[0];
    let y1 = max[1];
    let z1 = max[2];
    let a = [x0, y0, z0];
    let b = [x1, y0, z0];
    let c = [x1, y1, z0];
    let d = [x0, y1, z0];
    let e = [x0, y0, z1];
    let f = [x1, y0, z1];
    let g = [x1, y1, z1];
    let h = [x0, y1, z1];
    // Bug #57: the mask selects the faces that are not drawn.
    if !mask[0] {
        push_quad(a, b, f, e, [0.0, -1.0, 0.0], translation, out);
    }

    if !mask[1] {
        push_quad(d, h, g, c, [0.0, 1.0, 0.0], translation, out);
    }

    if !mask[2] {
        push_quad(a, e, h, d, [-1.0, 0.0, 0.0], translation, out);
    }

    if !mask[3] {
        push_quad(b, c, g, f, [1.0, 0.0, 0.0], translation, out);
    }

    if !mask[4] {
        push_quad(a, d, c, b, [0.0, 0.0, -1.0], translation, out);
    }

    if !mask[5] {
        push_quad(e, f, g, h, [0.0, 0.0, 1.0], translation, out);
    }
}

/// A wedge: bottom face at `min[1]`, the high side at `max[1]`, the opposite
/// side tapering to zero height. `high` names the side that carries the full
/// height.
fn push_wedge(min: [f32; 3], max: [f32; 3], high: crate::mapbin::Side, out: &mut MeshBuf) {
    let x0 = min[0];
    let y0 = min[1];
    let z0 = min[2];
    let x1 = max[0];
    let y1 = max[1];
    let z1 = max[2];
    // Bottom face (normal -Y).
    push_quad(
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y0, z1],
        [x0, y0, z1],
        [0.0, -1.0, 0.0],
        [0.0; 3],
        out,
    );

    // High-side vertical face and the slope down to the low edge, plus the
    // two end triangles.
    match high {
        crate::mapbin::Side::North => {
            push_quad(
                [x1, y0, z0],
                [x0, y0, z0],
                [x0, y1, z0],
                [x1, y1, z0],
                [0.0, 0.0, -1.0],
                [0.0; 3],
                out,
            );
            let ny = normalize([0.0, z1 - z0, y1 - y0]);
            push_quad(
                [x0, y1, z0],
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z0],
                ny,
                [0.0; 3],
                out,
            );
            push_tri(
                [x0, y0, z0],
                [x0, y0, z1],
                [x0, y1, z0],
                [-1.0, 0.0, 0.0],
                out,
            );
            push_tri(
                [x1, y0, z0],
                [x1, y1, z0],
                [x1, y0, z1],
                [1.0, 0.0, 0.0],
                out,
            );
        }
        crate::mapbin::Side::South => {
            push_quad(
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z1],
                [x0, y1, z1],
                [0.0, 0.0, 1.0],
                [0.0; 3],
                out,
            );
            let ny = normalize([0.0, z1 - z0, y0 - y1]);
            push_quad(
                [x0, y1, z1],
                [x1, y1, z1],
                [x1, y0, z0],
                [x0, y0, z0],
                ny,
                [0.0; 3],
                out,
            );
            push_tri(
                [x0, y0, z1],
                [x0, y1, z1],
                [x0, y0, z0],
                [-1.0, 0.0, 0.0],
                out,
            );
            push_tri(
                [x1, y0, z1],
                [x1, y0, z0],
                [x1, y1, z1],
                [1.0, 0.0, 0.0],
                out,
            );
        }
        crate::mapbin::Side::West => {
            push_quad(
                [x0, y0, z0],
                [x0, y0, z1],
                [x0, y1, z1],
                [x0, y1, z0],
                [-1.0, 0.0, 0.0],
                [0.0; 3],
                out,
            );
            let ny = normalize([y1 - y0, x1 - x0, 0.0]);
            push_quad(
                [x0, y1, z0],
                [x0, y1, z1],
                [x1, y0, z1],
                [x1, y0, z0],
                ny,
                [0.0; 3],
                out,
            );
            push_tri(
                [x0, y0, z0],
                [x0, y1, z0],
                [x1, y0, z0],
                [0.0, 0.0, -1.0],
                out,
            );
            push_tri(
                [x0, y0, z1],
                [x1, y0, z1],
                [x0, y1, z1],
                [0.0, 0.0, 1.0],
                out,
            );
        }
        crate::mapbin::Side::East => {
            push_quad(
                [x1, y0, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [x1, y0, z1],
                [1.0, 0.0, 0.0],
                [0.0; 3],
                out,
            );
            let ny = normalize([y1 - y0, x0 - x1, 0.0]);
            push_quad(
                [x1, y1, z0],
                [x1, y1, z1],
                [x0, y0, z1],
                [x0, y0, z0],
                ny,
                [0.0; 3],
                out,
            );
            push_tri(
                [x1, y0, z0],
                [x0, y0, z0],
                [x1, y1, z0],
                [0.0, 0.0, -1.0],
                out,
            );
            push_tri(
                [x1, y0, z1],
                [x1, y1, z1],
                [x0, y0, z1],
                [0.0, 0.0, 1.0],
                out,
            );
        }
    }
}

/// One triangle with a flat normal, a tangent and UV0 from the world
/// position, then one triangle index triplet.
fn push_tri(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], normal: [f32; 3], out: &mut MeshBuf) {
    let base = (out.positions.len() / 3) as u32;
    for p in [p0, p1, p2] {
        out.positions.extend_from_slice(&p);
        out.normals.extend_from_slice(&normal);
        let tangent = match dominant(normal) {
            0 => [0.0, 0.0, 1.0],
            1 => [1.0, 0.0, 0.0],
            _ => [1.0, 0.0, 0.0],
        };
        out.tangents.extend_from_slice(&tangent);
        out.tangents.push(1.0);
        out.uv.extend_from_slice(&face_uv(p, [0.0; 3], normal));
    }
    out.indices.extend_from_slice(&[base, base + 1, base + 2]);
}

/// One quad: four vertices with a flat normal, a tangent and UV0 from the
/// world position (translation added), then two triangles.
#[allow(clippy::too_many_arguments)]
fn push_quad(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    p3: [f32; 3],
    normal: [f32; 3],
    translation: [f32; 3],
    out: &mut MeshBuf,
) {
    let base = (out.positions.len() / 3) as u32;
    for p in [p0, p1, p2, p3] {
        out.positions.extend_from_slice(&p);
        out.normals.extend_from_slice(&normal);
        // Tangent: the +X or +Z axis matching the UV mapping (12.8).
        let tangent = match dominant(normal) {
            0 => [0.0, 0.0, 1.0],
            1 => [1.0, 0.0, 0.0],
            _ => [1.0, 0.0, 0.0],
        };
        out.tangents.extend_from_slice(&tangent);
        out.tangents.push(1.0);
        out.uv.extend_from_slice(&face_uv(p, translation, normal));
    }
    out.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / len, v[1] / len, v[2] / len]
}

fn dominant(normal: [f32; 3]) -> usize {
    let x = normal[0].abs();
    let y = normal[1].abs();
    let z = normal[2].abs();
    if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    }
}

/// UV0 from the world position, 1 m per UV unit (12.8): floors and tops
/// (X, Z), sides facing X (Z, −Y), sides facing Z (X, −Y).
fn face_uv(p: [f32; 3], translation: [f32; 3], normal: [f32; 3]) -> [f32; 2] {
    let x = p[0] + translation[0];
    let y = p[1] + translation[1];
    let z = p[2] + translation[2];
    match dominant(normal) {
        0 => [z, -y],
        1 => [x, z],
        _ => [x, -y],
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::geometry::Geometry;
    use crate::mapbin::Layer;

    fn box_solid(min: [f32; 3], max: [f32; 3], part: Part) -> Solid {
        Solid {
            shape: Shape::Box { min, max },
            surface: 0,
            layer: Layer::World,
            part,
            room: 0,
        }
    }

    /// 6.7.5: walls, slabs, stairs and cover above 1.0 m are in the proxy;
    /// cover at or below 1.0 m, railings and props are not.
    #[test]
    fn shadow_proxy_selects_only_spec_solids() {
        let geometry = Geometry {
            solids: vec![
                box_solid([0.0, 0.0, 0.0], [1.0, 2.0, 1.0], Part::Wall),
                box_solid([0.0, 0.0, 0.0], [1.0, 0.1, 1.0], Part::Floor),
                box_solid([0.0, 2.0, 0.0], [1.0, 2.1, 1.0], Part::Ceiling),
                box_solid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], Part::Stair),
                box_solid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], Part::Cover),
                box_solid([0.0, 0.0, 0.0], [1.0, 1.01, 1.0], Part::Cover),
                box_solid([0.0, 0.0, 0.0], [1.0, 0.5, 1.0], Part::Railing),
                box_solid([0.0, 0.0, 0.0], [1.0, 2.0, 1.0], Part::Prop),
            ],
            portals: Vec::new(),
            doors: Vec::new(),
        };
        let proxy = shadow_proxy_mesh(&geometry);
        // Five solids in (four boxes and one cover above 1.0 m): 12 triangles
        // (36 indices) and 24 vertices per box.
        assert_eq!(proxy.indices.len(), 5 * 36);
        assert_eq!(proxy.positions.len(), 5 * 24 * 3);
    }

    /// Bug #46: every box has 12 triangles, 2 per each of 6 directions.
    #[test]
    fn box_has_12_triangles_2_per_direction() {
        let mut out = MeshBuf {
            positions: Vec::new(),
            normals: Vec::new(),
            tangents: Vec::new(),
            uv: Vec::new(),
            indices: Vec::new(),
        };
        push_box(
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 3.0],
            [0.0; 3],
            [false; 6],
            &mut out,
        );
        assert_eq!(out.indices.len(), 36, "one box is 12 triangles");
        // The mask leaves faces out.
        let mut clipped = MeshBuf {
            positions: Vec::new(),
            normals: Vec::new(),
            tangents: Vec::new(),
            uv: Vec::new(),
            indices: Vec::new(),
        };
        push_box(
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 3.0],
            [0.0; 3],
            [false, false, true, true, true, true],
            &mut clipped,
        );
        assert_eq!(clipped.indices.len(), 12, "four side faces are not drawn");
        // A door leaf has no bottom face.
        let mut no_bottom = MeshBuf {
            positions: Vec::new(),
            normals: Vec::new(),
            tangents: Vec::new(),
            uv: Vec::new(),
            indices: Vec::new(),
        };
        push_box(
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 3.0],
            [0.0; 3],
            [true, false, false, false, false, false],
            &mut no_bottom,
        );
        assert_eq!(no_bottom.indices.len(), 30, "the bottom face is not drawn");
        let dirs = [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ];
        for dir in dirs {
            let n = out
                .indices
                .chunks(3)
                .filter(|t| {
                    let normal = [
                        out.normals[t[0] as usize * 3],
                        out.normals[t[0] as usize * 3 + 1],
                        out.normals[t[0] as usize * 3 + 2],
                    ];
                    let dot: f32 = normal.iter().zip(dir).map(|(a, b)| a * b).sum::<f32>();
                    dot > 0.99
                })
                .count();
            assert_eq!(n, 2, "direction {dir:?} has {n} triangles, want 2");
        }
    }

    /// Bug #46: every wedge (one per Side) has valid indices, outward
    /// triangles and unit normals.
    #[test]
    fn wedges_face_outward_with_unit_normals() {
        for side in [
            crate::mapbin::Side::North,
            crate::mapbin::Side::South,
            crate::mapbin::Side::West,
            crate::mapbin::Side::East,
        ] {
            let mut out = MeshBuf {
                positions: Vec::new(),
                normals: Vec::new(),
                tangents: Vec::new(),
                uv: Vec::new(),
                indices: Vec::new(),
            };
            push_wedge([1.0, 0.0, 2.0], [5.0, 2.0, 6.0], side, &mut out);
            let vertices = out.positions.len() / 3;
            for t in out.indices.chunks(3) {
                for &i in t {
                    assert!((i as usize) < vertices, "{side:?} index {i}");
                }
                let p = |k: u32| {
                    let k = k as usize;
                    [
                        out.positions[k * 3],
                        out.positions[k * 3 + 1],
                        out.positions[k * 3 + 2],
                    ]
                };
                let n = [
                    out.normals[t[0] as usize * 3],
                    out.normals[t[0] as usize * 3 + 1],
                    out.normals[t[0] as usize * 3 + 2],
                ];
                let u: [f32; 3] = [
                    p(t[1])[0] - p(t[0])[0],
                    p(t[1])[1] - p(t[0])[1],
                    p(t[1])[2] - p(t[0])[2],
                ];
                let v: [f32; 3] = [
                    p(t[2])[0] - p(t[0])[0],
                    p(t[2])[1] - p(t[0])[1],
                    p(t[2])[2] - p(t[0])[2],
                ];
                let cross = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let dot: f32 = cross.iter().zip(n).map(|(a, b)| a * b).sum();
                assert!(dot > 0.0, "{side:?} triangle faces inward");
                let len: f32 = n.iter().map(|a| a * a).sum::<f32>().sqrt();
                assert!((len - 1.0).abs() < 0.001, "{side:?} normal length {len}");
            }
        }
    }

    /// Every cooked map carries the shadow proxy mesh (6.7.5).
    #[test]
    fn every_map_has_shadow_proxy() {
        for map in ["depot", "range", "testbox", "tower", "ward"] {
            let greybox = super::build(map).expect("greybox build");
            assert!(
                greybox.mesh_names.iter().any(|name| name == "shadow_proxy"),
                "{map} has no shadow_proxy"
            );
        }
    }
}
