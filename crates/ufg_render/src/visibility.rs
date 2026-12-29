//! Portal traversal visibility (SPEC.md 6.7).
//!
//! Every frame the camera's room is found from its position (the last room
//! is kept when the position is outside all rooms), then a CPU portal
//! traversal decides which rooms are visible: start with the full view
//! rectangle, and for each portal of the current room that faces the
//! camera, intersect the bounding rectangle of its screen projection with
//! the current rectangle. A non-empty result makes the room behind visible;
//! the traversal continues there with the smaller rectangle, at most
//! [`MAX_PORTALS_DEEP`] portals deep. A portal that crosses the near plane
//! or is within [`NEAR_FILL_M`] of the camera fills the current rectangle.
//! Closed leaf doors stop the traversal. Rooms that were not reached get
//! [`Visibility::HIDDEN`] on their root entity; Bevy hides the contents
//! with it. Bevy frustum culling handles the rest; GPU occlusion stays off.
//!
//! Shadows (6.7.5): room meshes carry `NotShadowCaster` and sit on layer
//! [`WORLD_LAYER`]; the one low-polygon `shadow_proxy` mesh per map (built
//! by the cooker from the layout, 6.7.5) casts the static shadows on layer
//! [`SHADOW_PROXY_LAYER`]; the sun and flashlights use layers
//! [`WORLD_LAYER`] and [`SHADOW_PROXY_LAYER`]; `WorldCamera` uses layer
//! [`WORLD_LAYER`].
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::math::proj::perspective;
use bevy::prelude::*;
use ufg_core::data::Layout;
use ufg_map::geometry::Geometry;
use ufg_map::mapbin::PortalKind;

use crate::WorldCamera;

/// 6.7.2: at most this many portals deep.
pub const MAX_PORTALS_DEEP: usize = 8;

/// 6.7.2: a portal within this distance of the camera fills the current
/// rectangle.
pub const NEAR_FILL_M: f32 = 0.5;

/// 6.7.5: the layer room meshes, characters and dynamic props use.
pub const WORLD_LAYER: usize = 0;

/// 6.7.5: the layer the `shadow_proxy` mesh uses.
pub const SHADOW_PROXY_LAYER: usize = 1;

/// The render layers of the sun and flashlights (6.7.5).
pub fn light_layers() -> RenderLayers {
    RenderLayers::from_layers(&[WORLD_LAYER, SHADOW_PROXY_LAYER])
}

/// The render layers of the `shadow_proxy` mesh (6.7.5): layer 1 only.
pub fn shadow_proxy_layers() -> RenderLayers {
    RenderLayers::layer(SHADOW_PROXY_LAYER)
}

/// The render layers of room meshes, characters and the world camera
/// (6.7.5): layer 0 only. Room meshes also carry `NotShadowCaster`.
pub fn world_layers() -> RenderLayers {
    RenderLayers::layer(WORLD_LAYER)
}

/// A room as a box, for traversal and occlusion (12.1: the room extents
/// from the layout, converted once, 1.12).
#[derive(Clone, Debug, PartialEq)]
pub struct RoomBox {
    /// The room id, from the layout.
    pub id: String,
    /// Lower corner, metres.
    pub min: Vec3,
    /// Upper corner, metres.
    pub max: Vec3,
}

/// The room boxes of `layout`, in table order (1.12: room index is the row).
pub fn room_boxes(layout: &Layout) -> Vec<RoomBox> {
    layout
        .rooms
        .iter()
        .map(|room| RoomBox {
            id: room.id.clone(),
            min: Vec3::new(room.x[0] as f32, room.y[0] as f32, room.z[0] as f32),
            max: Vec3::new(room.x[1] as f32, room.y[1] as f32, room.z[1] as f32),
        })
        .collect()
}

/// The camera view parameters the traversal works with (1.12 conventions).
#[derive(Clone, Copy, Debug)]
pub struct ViewParams {
    /// Camera position, metres.
    pub pos: Vec3,
    /// Yaw, degrees (0 = north, −Z).
    pub yaw_deg: f32,
    /// Pitch, degrees, up positive.
    pub pitch_deg: f32,
    /// Vertical field of view, degrees.
    pub fov_deg: f32,
    /// Width / height.
    pub aspect: f64,
    /// Near plane, metres.
    pub near_m: f32,
    /// Far plane, metres.
    pub far_m: f32,
}

/// The rotation of a view with these parameters (1.12: `yaw * pitch * roll`,
/// roll 0).
fn view_rotation(view: &ViewParams) -> Quat {
    Quat::from_rotation_y(-view.yaw_deg.to_radians())
        * Quat::from_rotation_x(view.pitch_deg.to_radians())
}

/// The view and view-projection matrices of `view`.
fn view_matrices(view: &ViewParams) -> (Mat4, Mat4) {
    let rotation = view_rotation(view);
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

/// The room that contains `pos`, if any (6.7.1).
pub fn room_at(rooms: &[RoomBox], pos: Vec3) -> Option<u8> {
    rooms
        .iter()
        .position(|room| {
            pos.x >= room.min.x
                && pos.x <= room.max.x
                && pos.y >= room.min.y
                && pos.y <= room.max.y
                && pos.z >= room.min.z
                && pos.z <= room.max.z
        })
        .map(|index| index as u8)
}

/// An axis-aligned rectangle in NDC coordinates (−1 to 1 on both axes).
#[derive(Clone, Copy, Debug, PartialEq)]
struct NdcRect {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

const FULL_RECT: NdcRect = NdcRect {
    min_x: -1.0,
    min_y: -1.0,
    max_x: 1.0,
    max_y: 1.0,
};

/// The intersection of two rectangles, if it is not empty (6.7.2).
fn intersect(a: &NdcRect, b: &NdcRect) -> Option<NdcRect> {
    let min_x = a.min_x.max(b.min_x);
    let min_y = a.min_y.max(b.min_y);
    let max_x = a.max_x.min(b.max_x);
    let max_y = a.max_y.min(b.max_y);
    if min_x < max_x && min_y < max_y {
        Some(NdcRect {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    } else {
        None
    }
}

/// The bounding NDC rectangle of the screen projection of the box
/// `min..max` (6.7.2). Corners behind the camera do not count; a box
/// entirely behind the camera has no projection.
fn project_rect(view_projection: &Mat4, min: Vec3, max: Vec3) -> Option<NdcRect> {
    let mut found: Option<NdcRect> = None;
    for corner in [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ] {
        let clip = view_projection.mul_vec4(corner.extend(1.0));
        if clip.w <= 0.0 {
            continue;
        }
        let ndc = clip.truncate() / clip.w;
        found = Some(match found {
            Some(rect) => NdcRect {
                min_x: rect.min_x.min(ndc.x),
                min_y: rect.min_y.min(ndc.y),
                max_x: rect.max_x.max(ndc.x),
                max_y: rect.max_y.max(ndc.y),
            },
            None => NdcRect {
                min_x: ndc.x,
                min_y: ndc.y,
                max_x: ndc.x,
                max_y: ndc.y,
            },
        });
    }
    found
}

/// The distance from `pos` to the closest point of the box `min..max`.
fn distance_to_box(pos: Vec3, min: Vec3, max: Vec3) -> f32 {
    let closest = Vec3::new(
        pos.x.clamp(min.x, max.x),
        pos.y.clamp(min.y, max.y),
        pos.z.clamp(min.z, max.z),
    );
    (pos - closest).length()
}

/// The portal rectangle as a world-space box. Door portals store their
/// components as (x, z, y) (geometry.rs: the wall coordinate is the second
/// component); stair portals store (x, y, z). The spec only says "min = max
/// on one axis" (02-assets.md 2.4), so both orders occur.
pub fn portal_box(portal: &ufg_map::mapbin::Portal) -> (Vec3, Vec3) {
    if matches!(portal.kind, PortalKind::Stair) {
        (Vec3::from_array(portal.min), Vec3::from_array(portal.max))
    } else {
        (
            Vec3::new(portal.min[0], portal.min[2], portal.min[1]),
            Vec3::new(portal.max[0], portal.max[2], portal.max[1]),
        )
    }
}

/// True when the portal fills the current rectangle (6.7.2): it crosses the
/// near plane or is within [`NEAR_FILL_M`] of the camera.
fn portal_fills(portal: &ufg_map::mapbin::Portal, view: &ViewParams, view_matrix: &Mat4) -> bool {
    let (min, max) = portal_box(portal);
    if distance_to_box(view.pos, min, max) <= NEAR_FILL_M {
        return true;
    }
    // The near plane is `z = -near` in view space.
    let mut min_z = f32::MAX;
    let mut max_z = f32::MIN;
    for corner in [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ] {
        let view_z = view_matrix.mul_vec4(corner.extend(1.0)).z;
        min_z = min_z.min(view_z);
        max_z = max_z.max(view_z);
    }
    min_z < -view.near_m && max_z > -view.near_m
}

/// The rooms visible from `view` (6.7.2). `closed_doors` holds the indices
/// of closed doors (row in the door table, 1.12); a closed leaf door stops
/// the traversal. `last_room` is the room kept when the position is outside
/// all rooms (6.7.1).
pub fn visible_rooms(
    rooms: &[RoomBox],
    geometry: &Geometry,
    view: &ViewParams,
    closed_doors: &BTreeSet<u8>,
    last_room: Option<u8>,
) -> BTreeSet<u8> {
    let mut visible = BTreeSet::new();
    let Some(current) = room_at(rooms, view.pos).or(last_room) else {
        return visible;
    };
    let (view_matrix, view_projection) = view_matrices(view);
    let mut seen = BTreeSet::from([current]);
    let mut queue: Vec<(u8, NdcRect, usize)> = vec![(current, FULL_RECT, 0)];
    while let Some((room, rect, depth)) = queue.pop() {
        visible.insert(room);
        if depth >= MAX_PORTALS_DEEP {
            continue;
        }
        for portal in geometry
            .portals
            .iter()
            .filter(|portal| portal.a == room || portal.b == room)
        {
            let other = if portal.a == room { portal.b } else { portal.a };
            if seen.contains(&other) {
                continue;
            }
            if let PortalKind::Leaf { door } = portal.kind
                && closed_doors.contains(&door)
            {
                continue;
            }
            let (min, max) = portal_box(portal);
            // 6.7.2: a portal that fills the rectangle needs no projection.
            let next_rect = if portal_fills(portal, view, &view_matrix) {
                rect
            } else {
                let Some(projection) = project_rect(&view_projection, min, max) else {
                    continue;
                };
                let Some(intersection) = intersect(&rect, &projection) else {
                    continue;
                };
                intersection
            };
            seen.insert(other);
            queue.push((other, next_rect, depth + 1));
        }
    }
    visible
}

/// Marks the root entity of a room (6.7.2, 6.7.3). The index is the room
/// row in the layout table (1.12). Characters, props and particles spawned
/// under the root are hidden with it.
#[derive(Component)]
pub struct RoomRoot(pub u8);

/// Marks a door leaf mesh (6.7.3, 12.1): the leaf of a door is hidden with
/// its rooms. The door row in the door table is the index (1.12); `second`
/// is the second leaf of a two-leaf door, which turns the other way.
#[derive(Component)]
pub struct DoorLeaf {
    /// The row of the door in the door table (1.12).
    pub door: usize,
    /// Whether this is the second leaf of a two-leaf door.
    pub second: bool,
}

/// The map data the visibility system traverses: room boxes, the cooked
/// geometry and the indices of closed doors.
#[derive(Resource)]
pub struct MapVisibility {
    /// The room boxes, in table order.
    pub rooms: Vec<RoomBox>,
    /// The cooked geometry of the map.
    pub geometry: Geometry,
    /// Indices of closed doors (1.12: row in the door table).
    pub closed_doors: BTreeSet<u8>,
}

/// Sets [`Visibility`] on every [`RoomRoot`] every frame (6.7.2, 6.7.3).
/// The room of the camera is kept when the position is outside all rooms
/// (6.7.1). Rooms that were not reached are hidden; Bevy hides their
/// contents with the root.
pub fn apply_room_visibility(
    map: Option<Res<MapVisibility>>,
    mut last_room: Local<Option<u8>>,
    cameras: Query<(&GlobalTransform, &Projection), With<WorldCamera>>,
    mut entities: Query<(Option<&RoomRoot>, Option<&DoorLeaf>, &mut Visibility)>,
) {
    let Some(map) = map else {
        return;
    };
    let Ok((transform, projection)) = cameras.single() else {
        return;
    };
    let Projection::Perspective(perspective) = projection else {
        return;
    };
    let perspective_fov = perspective.fov;
    let forward = transform.forward();
    let view = ViewParams {
        pos: transform.translation(),
        yaw_deg: forward.x.atan2(-forward.z).to_degrees(),
        pitch_deg: (forward.y / forward.length()).asin().to_degrees(),
        fov_deg: perspective_fov.to_degrees(),
        aspect: perspective.aspect_ratio as f64,
        near_m: perspective.near,
        far_m: perspective.far,
    };
    let visible = visible_rooms(
        &map.rooms,
        &map.geometry,
        &view,
        &map.closed_doors,
        *last_room,
    );
    *last_room = room_at(&map.rooms, view.pos).or(*last_room);
    for (root, leaf, mut visibility) in entities.iter_mut() {
        if let Some(root) = root {
            *visibility = if visible.contains(&root.0) {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            continue;
        }
        // Bug #48 (6.7.3): a door leaf is visible while either of the two
        // rooms behind its portal is visible. A door without a portal (a
        // door of one room only) stays visible.
        if let Some(leaf) = leaf {
            let rooms = match map.geometry.doors.get(leaf.door) {
                Some(door) if door.portal < 255 => map
                    .geometry
                    .portals
                    .get(door.portal as usize)
                    .map(|portal| [portal.a, portal.b]),
                _ => None,
            };
            *visibility = match rooms {
                Some([a, b]) => {
                    if visible.contains(&a) || visible.contains(&b) {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    }
                }
                None => Visibility::Visible,
            };
        }
    }
}

/// The components of a room mesh (6.7.5): layer [`WORLD_LAYER`], no shadow.
pub fn room_mesh_bundle() -> (RenderLayers, NotShadowCaster) {
    (world_layers(), NotShadowCaster)
}
