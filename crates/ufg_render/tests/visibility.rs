//! REN-04 — portal traversal visibility (SPEC.md 6.7).
//!
//! Done when: "In 1 000 random views per map no visible surface is missing
//! compared with drawing all rooms; traversal below 0.05 ms". The oracle is
//! segment-vs-solid occlusion plus the frustum: a room is visible when one
//! of its sample points is on screen and not blocked by any solid. The
//! traversal must reach every such room. The time limit is written in
//! chapter 16, so CI checks 5 times it (15.7): 0.25 ms mean.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::Instant;

use bevy::math::proj::perspective;
use bevy::prelude::*;
use ufg_map::geometry::{Geometry, build};
use ufg_map::mapbin::{Portal, PortalKind, Shape};
use ufg_render::WorldCamera;
use ufg_render::visibility::{
    MAX_PORTALS_DEEP, MapVisibility, RoomBox, RoomRoot, ViewParams, apply_room_visibility, room_at,
    room_boxes, visible_rooms,
};

const VIEWS_PER_MAP: usize = 1000;
/// 5 times the 0.05 ms limit of chapter 16 (15.7).
const TIME_LIMIT_MS: f64 = 0.25;
const MAPS: [&str; 5] = ["depot", "range", "testbox", "tower", "ward"];

fn test_view(pos: Vec3, yaw_deg: f32, pitch_deg: f32) -> ViewParams {
    ViewParams {
        pos,
        yaw_deg,
        pitch_deg,
        fov_deg: 60.0,
        aspect: 1.6,
        near_m: 0.03,
        far_m: 250.0,
    }
}

fn view_matrices(view: &ViewParams) -> (Mat4, Mat4) {
    let rotation = Quat::from_rotation_y(-view.yaw_deg.to_radians())
        * Quat::from_rotation_x(view.pitch_deg.to_radians());
    let view_matrix = Transform::from_rotation(rotation)
        .with_translation(view.pos)
        .to_matrix()
        .inverse();
    let projection = perspective(
        view.fov_deg.to_radians(),
        view.aspect as f32,
        view.near_m,
        view.far_m,
    );
    (view_matrix, projection * view_matrix)
}

/// The bounding box of a solid shape (wedges and hulls as boxes: the oracle
/// then occludes a little more than the exact shape).
fn shape_bounds(shape: &Shape) -> (Vec3, Vec3) {
    match shape {
        Shape::Box { min, max } => (Vec3::from_array(*min), Vec3::from_array(*max)),
        Shape::Wedge { min, max, .. } => (Vec3::from_array(*min), Vec3::from_array(*max)),
        Shape::Hull { points } => {
            let mut min = Vec3::splat(f32::MAX);
            let mut max = Vec3::splat(f32::MIN);
            for point in points {
                let p = Vec3::from_array(*point);
                min = min.min(p);
                max = max.max(p);
            }
            (min, max)
        }
    }
}

/// True when the segment `pos..target` crosses the box, strictly between
/// the two ends.
fn segment_hits_box(pos: Vec3, target: Vec3, min: Vec3, max: Vec3) -> bool {
    let dir = target - pos;
    let eps = 1e-4_f32;
    let mut t_min = eps;
    let mut t_max = 1.0 - eps;
    for axis in 0..3 {
        let d = dir[axis];
        let o = pos[axis];
        if d.abs() < 1e-7 {
            if o < min[axis] || o > max[axis] {
                return false;
            }
        } else {
            let inv = 1.0 / d;
            let t0 = (min[axis] - o) * inv;
            let t1 = (max[axis] - o) * inv;
            let (lo, hi) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
            t_min = t_min.max(lo);
            t_max = t_max.min(hi);
            if t_min > t_max {
                return false;
            }
        }
    }
    true
}

/// True when the point is inside the view frustum.
fn on_screen(view_projection: &Mat4, point: Vec3) -> bool {
    let clip = view_projection.mul_vec4(point.extend(1.0));
    clip.w > 0.0 && (clip.x / clip.w).abs() <= 1.0 && (clip.y / clip.w).abs() <= 1.0
}

/// The sample points of a room: the centre and the corners, moved
/// [`INSET_M`] towards the centre so every sample is strictly in air.
fn room_samples(room: &RoomBox) -> Vec<Vec3> {
    const INSET_M: f32 = 0.15;
    let centre = (room.min + room.max) * 0.5;
    let mut points = vec![centre];
    for corner in 0..8u8 {
        let c = Vec3::new(
            if corner & 1 == 0 {
                room.min.x
            } else {
                room.max.x
            },
            if corner & 2 == 0 {
                room.min.y
            } else {
                room.max.y
            },
            if corner & 4 == 0 {
                room.min.z
            } else {
                room.max.z
            },
        );
        let towards = (centre - c).normalize_or_zero();
        points.push(c + towards * INSET_M);
    }
    points
}

/// The rooms the oracle says are visible (6.7 done when: "compared with
/// drawing all rooms").
fn oracle_visible_rooms(rooms: &[RoomBox], geometry: &Geometry, view: &ViewParams) -> BTreeSet<u8> {
    let (_, view_projection) = view_matrices(view);
    let mut visible = BTreeSet::new();
    for (index, room) in rooms.iter().enumerate() {
        let occluded = room_samples(room).iter().all(|sample| {
            !on_screen(&view_projection, *sample)
                || geometry.solids.iter().any(|solid| {
                    let (min, max) = shape_bounds(&solid.shape);
                    segment_hits_box(view.pos, *sample, min, max)
                })
        });
        if !occluded {
            visible.insert(index as u8);
        }
    }
    visible
}

/// 1 000 random views per map: every room the oracle finds visible is in
/// the traversal result, and the mean traversal time stays below 5 times
/// the 0.05 ms limit (15.7).
#[test]
fn traversal_covers_every_visible_room() {
    let draws = ufg_core::rng::draw_u32(20261229, 7, 0, 0, VIEWS_PER_MAP * 6 + MAPS.len() * 2);
    let mut worst_mean_ms = 0.0_f64;
    for (map_index, map) in MAPS.iter().enumerate() {
        let layout = ufg_map::load(map).unwrap_or_else(|e| panic!("{map}: {e}"));
        let geometry = build(&layout).unwrap_or_else(|e| panic!("{map}: {e:?}"));
        let rooms = room_boxes(&layout);
        let mut total = std::time::Duration::ZERO;
        for view_index in 0..VIEWS_PER_MAP {
            let base = map_index * 2 + view_index * 6;
            let room_index = (draws[base] % rooms.len() as u32) as usize;
            let room = rooms
                .get(room_index)
                .unwrap_or_else(|| panic!("room {room_index} of {map}"));
            let span = room.max - room.min;
            let fraction = |draw: u32, axis_span: f32| -> f32 {
                0.05 + (draw % 1000) as f32 / 1000.0 * (axis_span - 0.1).max(0.0)
            };
            let pos = Vec3::new(
                room.min.x + fraction(draws[base + 1], span.x),
                room.min.y + fraction(draws[base + 2], span.y),
                room.min.z + fraction(draws[base + 3], span.z),
            );
            let yaw_deg = (draws[base + 4] % 3600) as f32 / 10.0;
            let pitch_deg = ((draws[base + 5] % 1200) as f32 / 10.0) - 60.0;
            let view = test_view(pos, yaw_deg, pitch_deg);
            let start = Instant::now();
            let traversal = visible_rooms(&rooms, &geometry, &view, &BTreeSet::new(), None);
            total += start.elapsed();
            let oracle = oracle_visible_rooms(&rooms, &geometry, &view);
            for room in &oracle {
                if !traversal.contains(room) {
                    eprintln!(
                        "MISS {map} view {view_index}: room {room} {:?}..{:?} cam {:?} yaw {yaw_deg} pitch {pitch_deg}",
                        rooms[*room as usize].min, rooms[*room as usize].max, pos
                    );
                    for portal in &geometry.portals {
                        let a = &rooms[portal.a as usize];
                        let b = &rooms[portal.b as usize];
                        if portal.a == *room || portal.b == *room {
                            eprintln!(
                                "  portal {:?}..{:?} kind {:?} between {:?} and {:?}",
                                portal.min, portal.max, portal.kind, a.min, b.min
                            );
                        }
                    }
                    panic!(
                        "{map} view {view_index}: room {room} visible per oracle but \
                         missing from traversal"
                    );
                }
            }
        }
        let mean_ms = total.as_secs_f64() * 1000.0 / VIEWS_PER_MAP as f64;
        worst_mean_ms = worst_mean_ms.max(mean_ms);
        println!("{map}: mean traversal {mean_ms:.4} ms");
    }
    assert!(
        worst_mean_ms < TIME_LIMIT_MS,
        "mean traversal {worst_mean_ms:.4} ms over the limit {TIME_LIMIT_MS}"
    );
}

fn box_room(id: &str, x0: f32, x1: f32) -> RoomBox {
    RoomBox {
        id: id.to_string(),
        min: Vec3::new(x0, 0.0, 0.0),
        max: Vec3::new(x1, 2.0, 2.0),
    }
}

fn portal(a: u8, b: u8, kind: PortalKind, x: f32) -> Portal {
    Portal {
        a,
        b,
        kind,
        min: [x, 0.0, 0.0],
        max: [x, 2.0, 2.0],
    }
}

fn chain_geometry(links: usize) -> Geometry {
    Geometry {
        solids: Vec::new(),
        portals: (0..links)
            .map(|i| portal(i as u8, i as u8 + 1, PortalKind::Open, (i + 1) as f32 * 2.0))
            .collect(),
        doors: Vec::new(),
    }
}

fn chain_rooms(links: usize) -> Vec<RoomBox> {
    (0..=links)
        .map(|i| box_room(&format!("room{i}"), i as f32 * 2.0, (i + 1) as f32 * 2.0))
        .collect()
}

/// 6.7.2: a closed leaf door stops the traversal.
#[test]
fn closed_leaf_door_stops_traversal() {
    let rooms = vec![box_room("a", 0.0, 2.0), box_room("b", 2.0, 4.0)];
    let open = Geometry {
        solids: Vec::new(),
        portals: vec![portal(0, 1, PortalKind::Leaf { door: 0 }, 2.0)],
        doors: Vec::new(),
    };
    let view = test_view(Vec3::new(1.0, 1.0, 1.0), 90.0, 0.0);
    assert!(visible_rooms(&rooms, &open, &view, &BTreeSet::new(), None).contains(&1));
    assert_eq!(
        visible_rooms(&rooms, &open, &view, &BTreeSet::from([0]), None),
        BTreeSet::from([0])
    );
}

/// 6.7.2: a portal within 0.5 m of the camera fills the current rectangle,
/// even behind the camera.
#[test]
fn near_portal_fills_rectangle() {
    let rooms = vec![box_room("a", 0.0, 2.0), box_room("b", 2.0, 4.0)];
    let geometry = Geometry {
        solids: Vec::new(),
        portals: vec![portal(0, 1, PortalKind::Open, 2.0)],
        doors: Vec::new(),
    };
    // 0.3 m from the portal, looking away from it.
    let view = test_view(Vec3::new(1.7, 1.0, 1.0), 270.0, 0.0);
    assert!(visible_rooms(&rooms, &geometry, &view, &BTreeSet::new(), None).contains(&1));
    // Farther than 0.5 m and behind the camera: not visible.
    let far = test_view(Vec3::new(0.5, 1.0, 1.0), 270.0, 0.0);
    assert!(!visible_rooms(&rooms, &geometry, &far, &BTreeSet::new(), None).contains(&1));
}

/// 6.7.2: at most 8 portals deep. Room k is k portals away: rooms up to 8
/// are visible, room 9 is not.
#[test]
fn traversal_stops_at_eight_portals() {
    let links = 9;
    let rooms = chain_rooms(links);
    let geometry = chain_geometry(links);
    let view = test_view(Vec3::new(1.0, 1.0, 1.0), 90.0, 0.0);
    let visible = visible_rooms(&rooms, &geometry, &view, &BTreeSet::new(), None);
    assert_eq!(visible.len(), MAX_PORTALS_DEEP + 1);
    assert!(visible.contains(&(MAX_PORTALS_DEEP as u8)));
    assert!(!visible.contains(&(MAX_PORTALS_DEEP as u8 + 1)));
}

/// 6.7.1: keep the last room when the position is outside all rooms.
#[test]
fn outside_all_rooms_keeps_last() {
    let rooms = vec![box_room("a", 0.0, 2.0)];
    let geometry = Geometry {
        solids: Vec::new(),
        portals: Vec::new(),
        doors: Vec::new(),
    };
    let view = test_view(Vec3::new(50.0, 1.0, 1.0), 0.0, 0.0);
    assert_eq!(room_at(&rooms, view.pos), None);
    assert_eq!(
        visible_rooms(&rooms, &geometry, &view, &BTreeSet::new(), Some(0)),
        BTreeSet::from([0])
    );
    assert!(visible_rooms(&rooms, &geometry, &view, &BTreeSet::new(), None).is_empty());
}

/// 6.7.2, 6.7.3: the system hides the root entities of rooms the traversal
/// did not reach.
#[test]
fn system_hides_unreached_rooms() {
    let rooms = vec![
        box_room("a", 0.0, 2.0),
        box_room("b", 2.0, 4.0),
        box_room("c", 4.0, 6.0),
    ];
    let geometry = Geometry {
        solids: Vec::new(),
        portals: vec![
            portal(0, 1, PortalKind::Open, 2.0),
            portal(1, 2, PortalKind::Leaf { door: 0 }, 4.0),
        ],
        doors: Vec::new(),
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_systems(Update, apply_room_visibility);
    app.insert_resource(MapVisibility {
        rooms,
        geometry,
        closed_doors: BTreeSet::from([0]),
    });
    app.add_systems(Startup, move |mut commands: Commands| {
        let transform = Transform::from_rotation(Quat::from_rotation_y(-90.0_f32.to_radians()))
            .with_translation(Vec3::new(1.0, 1.0, 1.0));
        commands.spawn((
            Camera3d::default(),
            WorldCamera,
            Projection::Perspective(PerspectiveProjection {
                fov: 45.0_f32.to_radians(),
                aspect_ratio: 1.0,
                near: 0.03,
                far: 250.0,
                near_clip_plane: Vec4::ZERO,
            }),
            transform,
            // MinimalPlugins has no transform sync system, so the system's
            // query on GlobalTransform needs it set at spawn.
            GlobalTransform::from_isometry(transform.to_isometry()),
        ));
        for room in 0..3u8 {
            commands.spawn((RoomRoot(room), Visibility::Visible));
        }
    });
    app.world_mut().run_schedule(Startup);
    app.world_mut().run_schedule(Update);
    let worlds = app.world();
    let mut hidden = Vec::new();
    for (root, visibility) in worlds
        .iter_entities()
        .filter_map(|entity| {
            let root = entity.get::<RoomRoot>()?;
            let visibility = entity.get::<Visibility>()?;
            Some((root.0, *visibility))
        })
        .collect::<Vec<_>>()
    {
        if visibility == Visibility::Hidden {
            hidden.push(root);
        }
    }
    assert_eq!(
        hidden,
        vec![2],
        "room behind the closed door must be hidden"
    );
}
