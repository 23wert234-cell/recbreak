//! SPEC.md 3.5 — per-body hitbox history and lag-compensated poses.
//!
//! Every body slot has a fixed 32-entry ring. A sample contains the geometry
//! of all fifteen capsules and one bounding sphere; no ring entry allocates.
//! Samples are world-space, so interpolation uses exactly the same capsule
//! endpoints as `crate::hitbox::body_hitboxes`, without a second pose model.

use bevy::ecs::resource::Resource;
use ufg_core::data::{Capsule, Hitboxes};

use crate::hitbox::HITBOX_COUNT;

/// The fixed number of independently interpolated bodies (3.3, 14.2).
pub const BODY_SLOTS: usize = 16;
/// The history length required by 3.5 step 1.
pub const HISTORY_TICKS: usize = 32;

/// One capsule in a historical sample. Geometry only: names are static data
/// and are kept in the reusable cache, not cloned into every ring sample.
#[derive(Clone, Copy)]
pub struct HistoryCapsule {
    /// The first endpoint of the segment on the capsule's central line.
    pub a: [f64; 3],
    /// The second endpoint of the segment on the capsule's central line.
    pub b: [f64; 3],
    /// The capsule radius (5.6).
    pub radius: f64,
}

/// A bounding sphere in world space (3.5 step 1). The sphere is centred on
/// the capsules' world AABB and includes every capsule endpoint and radius.
#[derive(Clone, Copy)]
pub struct HistorySphere {
    /// Enclosing sphere centre.
    pub center: [f64; 3],
    /// Distance to the farthest capsule geometry, including its radius.
    pub radius: f64,
}

/// A complete sampled pose at one integer tick.
#[derive(Clone, Copy)]
pub struct BodyHistorySample {
    /// The exact simulation tick in which this sample was recorded.
    pub tick: u32,
    /// False for an absent or dead body; such a sample is not shootable.
    pub living: bool,
    /// World-space capsule geometry at the recorded integer tick.
    pub capsules: [HistoryCapsule; HITBOX_COUNT],
    /// A sphere bounding all fifteen capsules at that tick.
    pub sphere: HistorySphere,
}

impl Default for BodyHistorySample {
    fn default() -> Self {
        Self {
            tick: u32::MAX,
            living: false,
            capsules: [const {
                HistoryCapsule {
                    a: [0.0; 3],
                    b: [0.0; 3],
                    radius: 0.0,
                }
            }; HITBOX_COUNT],
            sphere: HistorySphere {
                center: [0.0; 3],
                radius: 0.0,
            },
        }
    }
}

/// The ring for one reused Body entity. A nonliving sample invalidates the
/// whole slot until it next becomes living, so an old pre-death pose cannot be
/// selected after a gap or a respawn.
#[derive(Clone, Copy)]
struct BodyHistory {
    ring: [BodyHistorySample; HISTORY_TICKS],
    first_tick: u32,
    latest_tick: u32,
}

impl Default for BodyHistory {
    fn default() -> Self {
        Self {
            ring: [BodyHistorySample::default(); HISTORY_TICKS],
            first_tick: u32::MAX,
            latest_tick: u32::MAX,
        }
    }
}

/// Fixed per-slot history for sixteen human/bot Body slots. The server uses
/// the same resource; there is no test-only recording path.
#[derive(Default)]
pub struct HitboxHistory {
    bodies: [BodyHistory; BODY_SLOTS],
}

impl HitboxHistory {
    /// Store one body's complete fixed-size sample. The caller supplies the
    /// actual cache geometry computed by `fill_body_hitboxes`; names are not
    /// duplicated in each ring sample.
    pub fn record(&mut self, slot: usize, sample: BodyHistorySample) {
        let Some(body) = self.bodies.get_mut(slot) else {
            return;
        };
        let tick = sample.tick;
        let living = sample.living;
        if !living {
            *body = BodyHistory::default();
            body.first_tick = tick;
            body.latest_tick = tick;
            let index = (tick % HISTORY_TICKS as u32) as usize;
            body.ring[index] = BodyHistorySample {
                tick,
                living: false,
                ..BodyHistorySample::default()
            };
            return;
        }

        // A respawn or a long absent interval starts a new contiguous ring.
        if body.latest_tick == u32::MAX || tick > body.latest_tick + 1 {
            *body = BodyHistory::default();
            body.first_tick = tick;
        }
        let index = (tick % HISTORY_TICKS as u32) as usize;
        body.ring[index] = sample;
        if body.latest_tick == u32::MAX {
            body.latest_tick = tick;
        }
        body.latest_tick = tick.max(body.latest_tick);
    }

    /// Interpolate at `target_tick`, including its sub-tick fraction. Absent,
    /// dead and out-of-ring samples return `None`; there is no extrapolation.
    pub fn pose_at(&self, slot: usize, target_tick: f32) -> Option<InterpolatedBody> {
        let body = self.bodies.get(slot)?;
        let target = f64::from(target_tick);
        if !target.is_finite() || target < 0.0 {
            return None;
        }
        let lower = target.floor() as u32;
        let upper = if (target - f64::from(lower)) == 0.0 {
            lower
        } else {
            lower.checked_add(1)?
        };
        if !(f64::from(body.first_tick)..=f64::from(body.latest_tick)).contains(&target)
            || body.latest_tick == u32::MAX
        {
            return None;
        }
        let low = sample_at(body, lower)?;
        let high = sample_at(body, upper)?;
        if !low.living || !high.living {
            return None;
        }
        let t = target - f64::from(lower);
        let capsules = std::array::from_fn(|i| HistoryCapsule {
            a: lerp3(low.capsules[i].a, high.capsules[i].a, t),
            b: lerp3(low.capsules[i].b, high.capsules[i].b, t),
            radius: low.capsules[i].radius + (high.capsules[i].radius - low.capsules[i].radius) * t,
        });
        let sphere = HistorySphere {
            center: lerp3(low.sphere.center, high.sphere.center, t),
            radius: low.sphere.radius + (high.sphere.radius - low.sphere.radius) * t,
        };
        Some(InterpolatedBody {
            lower_tick: lower,
            target_tick,
            capsules,
            sphere,
        })
    }

    /// True only when a living sample exists at this exact tick. This is used
    /// by diagnostics; ballistics uses `pose_at` for the actual fractional
    /// interpolation and excludes each projectile's own shooter separately.
    pub fn living_at(&self, slot: usize, tick: u32) -> bool {
        self.bodies
            .get(slot)
            .is_some_and(|body| sample_at(body, tick).is_some_and(|s| s.living))
    }
}

/// A pose between two integer samples; every field is fixed-size and Copy.
#[derive(Clone, Copy)]
pub struct InterpolatedBody {
    /// The lower stored tick used for interpolation.
    pub lower_tick: u32,
    /// The exact requested time, including its sub-tick fraction.
    pub target_tick: f32,
    /// Fifteen interpolated world-space capsules.
    pub capsules: [HistoryCapsule; HITBOX_COUNT],
    /// The interpolated bounding sphere.
    pub sphere: HistorySphere,
}

impl InterpolatedBody {
    /// Copy the pose into a cache warmed from the match's `Hitboxes`. The
    /// original names remain in 5.6 order; only fixed numeric buffers change.
    pub fn write_to(&self, boxes: &mut [Capsule]) {
        for (i, capsule) in boxes.iter_mut().enumerate() {
            let sample = self.capsules[i];
            capsule.a.clear();
            capsule.b.clear();
            capsule.a.extend_from_slice(&sample.a);
            capsule.b.extend_from_slice(&sample.b);
            capsule.radius = sample.radius;
        }
    }
}

fn sample_at(body: &BodyHistory, tick: u32) -> Option<&BodyHistorySample> {
    if body.latest_tick == u32::MAX || !(body.first_tick..=body.latest_tick).contains(&tick) {
        return None;
    }
    let sample = &body.ring[(tick % HISTORY_TICKS as u32) as usize];
    (sample.tick == tick).then_some(sample)
}

pub(crate) fn sample_from_boxes(tick: u32, living: bool, boxes: &[Capsule]) -> BodyHistorySample {
    let capsules = std::array::from_fn(|i| HistoryCapsule {
        a: [boxes[i].a[0], boxes[i].a[1], boxes[i].a[2]],
        b: [boxes[i].b[0], boxes[i].b[1], boxes[i].b[2]],
        radius: boxes[i].radius,
    });
    let mut min = [f64::MAX; 3];
    let mut max = [f64::MIN; 3];
    for capsule in &capsules {
        for axis in 0..3 {
            min[axis] = min[axis].min(capsule.a[axis]).min(capsule.b[axis]);
            max[axis] = max[axis].max(capsule.a[axis]).max(capsule.b[axis]);
        }
    }
    let center = [
        (min[0] + max[0]) / 2.0,
        (min[1] + max[1]) / 2.0,
        (min[2] + max[2]) / 2.0,
    ];
    let mut radius: f64 = 0.0;
    for capsule in &capsules {
        for endpoint in [capsule.a, capsule.b] {
            let delta = [
                endpoint[0] - center[0],
                endpoint[1] - center[1],
                endpoint[2] - center[2],
            ];
            let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt()
                + capsule.radius;
            radius = radius.max(distance);
        }
    }
    BodyHistorySample {
        tick,
        living,
        capsules,
        sphere: HistorySphere { center, radius },
    }
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Reusable named capsules for sixteen bodies. Startup warms each present
/// body once; hot ticks clear and refill its two numeric vectors in place.
#[derive(Resource, Default)]
pub struct HitboxCache {
    bodies: [CachedBody; BODY_SLOTS],
}

struct CachedBody {
    boxes: [Capsule; HITBOX_COUNT],
    ready: bool,
}

impl Default for CachedBody {
    fn default() -> Self {
        Self {
            boxes: [const {
                Capsule {
                    name: String::new(),
                    a: Vec::new(),
                    b: Vec::new(),
                    radius: 0.0,
                }
            }; HITBOX_COUNT],
            ready: false,
        }
    }
}

impl CachedBody {
    fn new(hb: &Hitboxes) -> Option<Self> {
        if hb.stand.len() != HITBOX_COUNT || hb.crouch.len() != HITBOX_COUNT {
            return None;
        }
        Some(Self {
            boxes: std::array::from_fn(|i| Capsule {
                name: hb.stand[i].name.clone(),
                a: Vec::with_capacity(2),
                b: Vec::with_capacity(2),
                radius: 0.0,
            }),
            ready: true,
        })
    }
}

impl HitboxCache {
    /// Get one body's reusable capsules after initialising its names from the
    /// real match data. No heap allocation occurs in `fill_body_hitboxes`.
    pub fn capsules(&self, slot: usize) -> Option<&[Capsule]> {
        Some(&self.bodies.get(slot)?.boxes[..HITBOX_COUNT])
    }

    pub fn boxes_mut(&mut self, slot: usize, hb: &Hitboxes) -> Option<&mut [Capsule]> {
        if slot >= BODY_SLOTS {
            return None;
        }
        let body = self.bodies.get_mut(slot)?;
        if !body.ready {
            *body = CachedBody::new(hb)?;
        }
        Some(&mut body.boxes[..HITBOX_COUNT])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_living_samples_for_independent_body_slots() {
        let mut history = HitboxHistory::default();
        let boxes: [Capsule; HITBOX_COUNT] = std::array::from_fn(|_| Capsule {
            name: String::new(),
            a: [0.0; 3].to_vec(),
            b: [1.0; 3].to_vec(),
            radius: 1.0,
        });
        history.record(0, sample_from_boxes(1, true, &boxes));
        history.record(1, sample_from_boxes(2, true, &boxes));

        assert!(history.living_at(0, 1));
        assert!(history.living_at(1, 2));
        assert!(!history.living_at(0, 2));
        assert!(!history.living_at(1, 1));
        history.record(0, sample_from_boxes(2, true, &boxes));
        assert!(history.pose_at(0, 1.5).is_some());
        assert!(history.pose_at(1, 1.5).is_none());
    }

    #[test]
    fn interpolates_fractional_geometry_with_adjacent_samples() {
        let low: [Capsule; HITBOX_COUNT] = std::array::from_fn(|_| Capsule {
            name: String::new(),
            a: [0.0; 3].to_vec(),
            b: vec![2.0, 0.0, 0.0],
            radius: 1.0,
        });
        let high: [Capsule; HITBOX_COUNT] = std::array::from_fn(|_| Capsule {
            name: String::new(),
            a: vec![2.0, 0.0, 0.0],
            b: vec![4.0, 0.0, 0.0],
            radius: 1.0,
        });
        let mut history = HitboxHistory::default();
        history.record(0, sample_from_boxes(1, true, &low));
        history.record(0, sample_from_boxes(2, true, &high));

        let pose = history
            .pose_at(0, 1.5)
            .expect("adjacent living samples interpolate");
        assert_eq!(pose.lower_tick, 1);
        assert_eq!(pose.target_tick, 1.5);
        for capsule in &pose.capsules {
            assert_eq!(capsule.a, [1.0, 0.0, 0.0]);
            assert_eq!(capsule.b, [3.0, 0.0, 0.0]);
            assert_eq!(capsule.radius, 1.0);
        }
        assert_eq!(pose.sphere.center, [2.0, 0.0, 0.0]);
        assert_eq!(pose.sphere.radius, 2.0);
        assert!(history.pose_at(0, 2.5).is_none());
    }
}
