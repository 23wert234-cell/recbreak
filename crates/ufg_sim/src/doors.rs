//! Doors: state, movement and collision (SPEC.md 12.1, 3.3).
//!
//! A leaf door opens 100° away from the user in 0.45 s = 29 ticks, with
//! the angle `100° · smoothstep(t / 0.45 s)`. While the leaf moves it
//! does not touch Bodies; bullets, sight and sound use its real angle.
//! The leaf is a kinematic collider on layer `Door`. A `DoorState`
//! (`open`, `dir`) is server-owned and replicated on change; the client
//! computes the angle from `changed`.
#![forbid(unsafe_code)]

use ufg_map::mapbin::{Axis, DoorBin};

/// Ticks a leaf takes to move fully (0.45 s at 64 Hz, rounded).
pub const MOVE_TICKS: u32 = 29;
/// The full swing of a leaf, in degrees.
pub const OPEN_DEG: f32 = 100.0;
/// USE reach in metres from the door centre, and the view cone in
/// degrees (12.1 "Door use").
pub const USE_REACH_M: f32 = 1.5;
pub const USE_CONE_DEG: f32 = 40.0;
/// Leaf thickness in metres (12.1 "Door leaf").
pub const LEAF_THICK_M: f32 = 0.04;

/// The replicated state of one door (SPEC.md 3.3, mode R).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct DoorState {
    /// True once the door is open or opening.
    pub open: bool,
    /// Sign of the swing around the hinge, chosen away from the user
    /// (12.1 "opens 100° away from the user").
    pub dir: i8,
}

/// Server-side runtime of one door: the replicated state plus the
/// tick counter of the current movement (SPEC.md 12.1 "Moving leaf").
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DoorSim {
    pub state: DoorState,
    /// Ticks since the last toggle; at or above `MOVE_TICKS` the leaf
    /// has settled and no longer moves.
    pub ticks: u32,
}

impl Default for DoorSim {
    fn default() -> Self {
        Self::new()
    }
}

impl DoorSim {
    pub fn new() -> Self {
        Self {
            state: DoorState::default(),
            ticks: MOVE_TICKS,
        }
    }

    /// True while the leaf moves (12.1 "No effect while the leaf moves").
    pub fn moving(&self) -> bool {
        self.ticks < MOVE_TICKS
    }

    /// The current leaf angle in degrees (12.1 "Moving leaf").
    pub fn angle_deg(&self) -> f32 {
        let t = (self.ticks.min(MOVE_TICKS) as f32) / (MOVE_TICKS as f32);
        let s = t * t * (3.0 - 2.0 * t); // smoothstep
        if self.state.open {
            OPEN_DEG * s
        } else {
            OPEN_DEG * (1.0 - s)
        }
    }
}

/// Press USE on a door from the camera position and view yaw (degrees,
/// 1.12 convention: 0 = north, clockwise). Returns the new state when
/// the press takes effect: within `USE_REACH_M` of the door centre,
/// within `USE_CONE_DEG` of the view direction, and the leaf not
/// moving. `side_sign` is the sign of the camera's side of the door
/// plane; the leaf opens away from that side.
pub fn use_door(
    sim: &mut DoorSim,
    cam: [f32; 3],
    view_yaw_deg: f32,
    door: &DoorBin,
    side_sign: f32,
) -> Option<DoorState> {
    if sim.moving() {
        return None; // no effect while the leaf moves
    }
    let centre = door_centre(door);
    let to = [centre[0] - cam[0], centre[1] - cam[1], centre[2] - cam[2]];
    let dist = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
    if dist > USE_REACH_M {
        return None;
    }
    // Horizontal angle between the view direction and the door centre.
    let view = yaw_dir(view_yaw_deg);
    let len = (to[0] * to[0] + to[2] * to[2]).sqrt();
    if len < 1e-6 {
        return None;
    }
    let dot = (view[0] * to[0] + view[1] * to[2]) / len;
    if dot < USE_CONE_DEG.to_radians().cos() {
        return None;
    }
    sim.state.open = !sim.state.open;
    // Away from the user: the swing sign is opposite the camera side.
    sim.state.dir = if side_sign >= 0.0 { -1 } else { 1 };
    sim.ticks = 0;
    Some(sim.state)
}

/// Advance one door by one tick. A closing leaf that a Body blocks
/// stays open (12.1: the moving leaf is a kinematic collider, so it
/// does not pass through Bodies). Returns the replicated state when
/// this tick changed it.
pub fn step_door(sim: &mut DoorSim, door: &DoorBin, bodies: &[Body]) -> Option<DoorState> {
    if sim.ticks < MOVE_TICKS {
        sim.ticks += 1;
        if !sim.state.open && leaf_hits_body(door, sim.state.dir, 0.0, bodies) {
            // The Body keeps the leaf open.
            sim.state.open = true;
            sim.ticks = 0;
            return Some(sim.state);
        }
    }
    None
}

/// A Body as a vertical capsule: `pos` is the bottom centre (1.12),
/// `radius` and `height` in metres.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Body {
    pub pos: [f32; 3],
    pub radius: f32,
    pub height: f32,
}

/// True when the leaf at `angle_deg` (around the hinge, swing sign
/// `dir`) touches the capsule.
pub fn leaf_hits_body(door: &DoorBin, dir: i8, angle_deg: f32, bodies: &[Body]) -> bool {
    bodies
        .iter()
        .any(|b| capsule_hits_leaf(b, door, dir, angle_deg))
}

/// The leaves of a door along the wall, from the hinge point: where each
/// one is hinged and how far it reaches (12.1 "Door leaf"). A door of
/// 2.0 m or more has two leaves, hinged at both ends.
pub fn leaves(door: &DoorBin) -> Vec<(f32, f32)> {
    let w = door.width;
    if !door.leaf {
        Vec::new()
    } else if w >= 2.0 {
        vec![(0.0, w / 2.0), (w, -w / 2.0)]
    } else {
        vec![(0.0, w)]
    }
}

/// One leaf (`(start, span)` of [`leaves`]), rotated by `angle_deg` around
/// its hinge. Returns its axis-aligned bounds in world space, used for
/// capsule and ray tests. It is `LEAF_THICK_M` thick, centred on the wall
/// plane (12.1 "Door leaf"). Both leaves of a door swing to the same side.
pub fn leaf_bounds(
    door: &DoorBin,
    (start, span): (f32, f32),
    dir: i8,
    angle_deg: f32,
) -> ([f32; 3], [f32; 3]) {
    let a = (dir as f32) * angle_deg.to_radians() * span.signum();
    let (cos, sin) = (a.cos(), a.sin());
    let h = door.hinge;
    // Wall direction and its perpendicular in the horizontal plane.
    let (wx, wz) = match door.axis {
        Axis::X => (0.0, 1.0),
        Axis::Z => (1.0, 0.0),
    };
    let h = [h[0] + wx * start, h[1], h[2] + wz * start];
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for s in [0.0, span] {
        for u in [-LEAF_THICK_M / 2.0, LEAF_THICK_M / 2.0] {
            // Rotate the wall direction by `a` around the vertical
            // hinge axis, add the thickness offset along the rotated
            // perpendicular.
            let dx = s * (wx * cos - wz * sin) + u * (-wz * cos - wx * sin);
            let dz = s * (wx * sin + wz * cos) + u * (wx * cos - wz * sin);
            for (axis, value) in [(0, h[0] + dx), (2, h[2] + dz)] {
                min[axis] = min[axis].min(value);
                max[axis] = max[axis].max(value);
            }
        }
    }
    min[1] = h[1];
    max[1] = h[1] + door.height;
    (min, max)
}

fn capsule_hits_leaf(b: &Body, door: &DoorBin, dir: i8, angle_deg: f32) -> bool {
    leaves(door)
        .into_iter()
        .any(|leaf| capsule_hits_box(b, leaf_bounds(door, leaf, dir, angle_deg)))
}

fn capsule_hits_box(b: &Body, (min, max): ([f32; 3], [f32; 3])) -> bool {
    let r = b.radius;
    let dx = if b.pos[0] < min[0] {
        min[0] - b.pos[0]
    } else if b.pos[0] > max[0] {
        b.pos[0] - max[0]
    } else {
        0.0
    };
    let dz = if b.pos[2] < min[2] {
        min[2] - b.pos[2]
    } else if b.pos[2] > max[2] {
        b.pos[2] - max[2]
    } else {
        0.0
    };
    if dx * dx + dz * dz > r * r {
        return false;
    }
    let y0 = b.pos[1];
    let y1 = b.pos[1] + b.height;
    y0 < max[1] && min[1] < y1
}

/// True when the segment a-b is free of the leaf at its current angle.
/// Used for the ray test of 12.1 and by bullets and sight.
pub fn leaf_blocks_ray(door: &DoorBin, dir: i8, angle_deg: f32, a: [f32; 3], b: [f32; 3]) -> bool {
    // An opening without a leaf is always free.
    leaves(door).into_iter().any(|leaf| {
        let (min, max) = leaf_bounds(door, leaf, dir, angle_deg);
        segment_hits_aabb(a, b, min, max)
    })
}

/// Slab test of the segment against the axis-aligned box.
pub fn segment_hits_aabb(a: [f32; 3], b: [f32; 3], min: [f32; 3], max: [f32; 3]) -> bool {
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for axis in 0..3 {
        let d = b[axis] - a[axis];
        if d.abs() < 1e-9 {
            if a[axis] < min[axis] || a[axis] > max[axis] {
                return false;
            }
            continue;
        }
        let (mut lo, mut hi) = ((min[axis] - a[axis]) / d, (max[axis] - a[axis]) / d);
        if lo > hi {
            std::mem::swap(&mut lo, &mut hi);
        }
        t0 = t0.max(lo);
        t1 = t1.min(hi);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// The centre of the door opening, in metres.
pub fn door_centre(door: &DoorBin) -> [f32; 3] {
    match door.axis {
        Axis::X => [
            door.hinge[0],
            door.hinge[1] + door.height / 2.0,
            door.hinge[2] + door.width / 2.0,
        ],
        Axis::Z => [
            door.hinge[0] + door.width / 2.0,
            door.hinge[1] + door.height / 2.0,
            door.hinge[2],
        ],
    }
}

/// The horizontal direction of a view yaw (1.12: 0 = north (−Z),
/// clockwise seen from above, so 90 = east (+X)).
pub fn yaw_dir(yaw_deg: f32) -> [f32; 2] {
    let r = yaw_deg.to_radians();
    [r.sin(), -r.cos()]
}

/// The side of the door plane a point is on: +1 when the point is on
/// the +side of the wall coordinate, −1 on the −side, 0 on the plane.
pub fn side_of(door: &DoorBin, point: [f32; 3]) -> f32 {
    let wall = match door.axis {
        Axis::X => door.hinge[0],
        Axis::Z => door.hinge[2],
    };
    let coord = match door.axis {
        Axis::X => point[0],
        Axis::Z => point[2],
    };
    if (coord - wall).abs() < 1e-6 {
        0.0
    } else if coord > wall {
        1.0
    } else {
        -1.0
    }
}
