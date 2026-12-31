//! 12.5 `range` — the training mode rules: targets, weapon racks, the
//! grenade pit and the tutorial prompts (13.3). Pure simulation logic;
//! the plugin in `lib.rs` drives it from the tick.
#![forbid(unsafe_code)]

use ufg_core::data::layout::{Layout, Target};
use ufg_sim::inventory::{GRENADE_FRAG, GRENADE_NONE, GRENADE_SMOKE, Inventory};

/// 12.5: a target is an upright box 0.5 × 1.7 × 0.02 m (X, Y, Z).
pub const TARGET_SIZE_M: [f32; 3] = [0.5, 1.7, 0.02];
/// 12.5: falls backwards in 0.25 s, rises 0.5 s after 2 s. At 64 ticks/s.
pub const FALL_TICKS: u32 = 16;
pub const RISE_DELAY_TICKS: u32 = 128;
pub const RISE_TICKS: u32 = 32;
/// 12.5: the moving target goes from X 2 to X 10 at 1.5 m/s.
pub const MOVE_SPEED_MPS: f64 = 1.5;
pub const TICK_S: f64 = 1.0 / 64.0;
/// 12.5: a pick-up returns after 5 s.
pub const PIT_RETURN_TICKS: u32 = 320;
/// 12.5: `USE` within 1.2 m and 40° of the view direction.
pub const RACK_REACH_M: f32 = 1.2;
pub const RACK_CONE_DEG: f32 = 40.0;
/// 12.5: racks on the west wall at X 0.15, Y 1.3, item `i` at Z 1 + i / 3.
pub const RACK_X_M: f32 = 0.15;
pub const RACK_Y_M: f32 = 1.3;
/// 12.5: pick-ups lie on `pit_east` at these positions.
pub const PIT_PICKUPS: [(&str, f32, f32, f32); 3] = [
    ("frag", 5.1, 1.0, 9.0),
    ("flash", 5.1, 1.0, 10.0),
    ("smoke", 5.1, 1.0, 11.0),
];

/// The life of a target (12.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Up,
    Falling,
    Down,
    Rising,
}

/// One target plate. `x` is the centre of the 0.5 m wide box.
#[derive(Debug, Clone)]
pub struct TargetSim {
    pub id: String,
    pub x: f64,
    pub z: f64,
    pub phase: Phase,
    /// Ticks spent in the current phase.
    pub phase_ticks: u32,
    /// The moving target's track: from this `x` to `move_to` and back.
    pub move_from: Option<f64>,
    pub move_to: Option<f64>,
    pub speed: f64,
    /// +1 towards `move_to`, −1 back. Only for moving targets.
    pub move_dir: i32,
}

/// The targets of the map, from the layout (12.5 table `range.targets`).
pub fn targets_from_layout(layout: &Layout) -> Vec<TargetSim> {
    layout
        .targets
        .iter()
        .map(|t: &Target| TargetSim {
            id: t.id.clone(),
            x: t.x,
            z: t.z,
            phase: Phase::Up,
            phase_ticks: 0,
            move_from: t.x_to.map(|_| t.x),
            move_to: t.x_to,
            speed: t.speed,
            move_dir: 1,
        })
        .collect()
}

/// 12.5: a projectile hit knocks an upright target down. The hit does not
/// stop the projectile's normal surface rules (the caller keeps it). A
/// target that is already down has no collider, so the hit misses.
pub fn hit_target(targets: &mut [TargetSim], id: &str) -> bool {
    for t in targets.iter_mut() {
        if t.id == id && t.phase == Phase::Up {
            t.phase = Phase::Falling;
            t.phase_ticks = 0;
            return true;
        }
    }
    false
}

/// One simulation tick of every target: the fall, the 2 s wait, the rise
/// and the moving track. The moving target moves also while down (12.5).
pub fn step_targets(targets: &mut [TargetSim]) {
    for t in targets.iter_mut() {
        match t.phase {
            Phase::Up => {}
            Phase::Falling => {
                t.phase_ticks += 1;
                if t.phase_ticks >= FALL_TICKS {
                    t.phase = Phase::Down;
                    t.phase_ticks = 0;
                }
            }
            Phase::Down => {
                t.phase_ticks += 1;
                if t.phase_ticks >= RISE_DELAY_TICKS {
                    t.phase = Phase::Rising;
                    t.phase_ticks = 0;
                }
            }
            Phase::Rising => {
                t.phase_ticks += 1;
                if t.phase_ticks >= RISE_TICKS {
                    t.phase = Phase::Up;
                    t.phase_ticks = 0;
                }
            }
        }
        if let (Some(from), Some(to)) = (t.move_from, t.move_to) {
            let step = t.speed * TICK_S;
            t.x += f64::from(t.move_dir) * step;
            if t.x >= to {
                t.x = to;
                t.move_dir = -1;
            } else if t.x <= from {
                t.x = from;
                t.move_dir = 1;
            }
        }
    }
}

/// The tilt of the plate in degrees: 0 while up, 0..90 while falling, 90
/// while down, 90..0 while rising. The plate rotates backwards around its
/// lower edge (12.5), so the render turns it about the X axis.
pub fn fall_angle_deg(t: &TargetSim) -> f32 {
    match t.phase {
        Phase::Up => 0.0,
        Phase::Falling => (90.0 * f64::from(t.phase_ticks) / f64::from(FALL_TICKS)) as f32,
        Phase::Down => 90.0,
        Phase::Rising => (90.0 * (1.0 - f64::from(t.phase_ticks) / f64::from(RISE_TICKS))) as f32,
    }
}

/// A weapon rack item (12.5): weapon index `i` at Z `1 + i / 3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RackItem {
    pub weapon_index: usize,
    pub pos: [f32; 3],
}

/// The ten rack items, weapon indexes 0 to 9 (12.5).
pub fn rack_items() -> Vec<RackItem> {
    (0..10_usize)
        .map(|i| RackItem {
            weapon_index: i,
            pos: [RACK_X_M, RACK_Y_M, 1.0 + i as f32 / 3.0],
        })
        .collect()
}

/// 12.5: `USE` within 1.2 m and 40° of the view direction. `camera` is the
/// eye position, `view` the unit view direction.
pub fn within_reach(camera: [f32; 3], view: [f32; 3], pos: [f32; 3]) -> bool {
    let d = [pos[0] - camera[0], pos[1] - camera[1], pos[2] - camera[2]];
    let dist2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if dist2 > RACK_REACH_M * RACK_REACH_M {
        return false;
    }
    let dist = dist2.sqrt();
    if dist < 1.0e-6 {
        return true;
    }
    let dot = (d[0] * view[0] + d[1] * view[1] + d[2] * view[2]) / dist;
    dot >= RACK_CONE_DEG.to_radians().cos()
}

/// A grenade pit pick-up (12.5): one of the three kinds at its position,
/// available until it returns 5 s after `USE`.
#[derive(Debug, Clone)]
pub struct PitPickup {
    pub kind: u8,
    pub pos: [f32; 3],
    pub available: bool,
    pub return_tick: u32,
}

/// The three pit pick-ups (12.5).
pub fn pit_pickups() -> Vec<PitPickup> {
    PIT_PICKUPS
        .iter()
        .map(|&(name, x, y, z)| PitPickup {
            kind: match name {
                "frag" => GRENADE_FRAG,
                "flash" => 1,
                _ => GRENADE_SMOKE,
            },
            pos: [x, y, z],
            available: true,
            return_tick: 0,
        })
        .collect()
}

/// 12.5: the pick-up returns after 5 s.
pub fn step_pit(pickups: &mut [PitPickup], tick: u32) {
    for p in pickups.iter_mut() {
        if !p.available && tick >= p.return_tick {
            p.available = true;
        }
    }
}

/// 12.5: `USE` puts one into a free grenade slot, otherwise into slot A.
/// Returns the slot used, or `None` when the pick-up is not available.
pub fn pit_take(pickups: &mut [PitPickup], inv: &mut Inventory, tick: u32) -> Option<usize> {
    let free = inv
        .grenades
        .iter()
        .position(|g| *g == GRENADE_NONE)
        .unwrap_or(0);
    let taken = pickups.iter_mut().find(|p| p.available)?;
    taken.available = false;
    taken.return_tick = tick + PIT_RETURN_TICKS;
    inv.grenades[free] = taken.kind;
    Some(free)
}

/// 13.3: the tutorial prompts, in order. One at a time; each finishes when
/// its action was done. Drawing is UI-06 (13.3); this is the tracker.
pub const PROMPTS: [&str; 15] = [
    "look",
    "walk",
    "sprint",
    "crouch",
    "lean left",
    "lean right",
    "vault the block",
    "pick a rifle",
    "aim",
    "hit the 14 m target",
    "reload",
    "check the magazine",
    "change the fire mode",
    "throw a grenade into the pit",
    "stab a target",
];

/// One action the player can do, reported by the plugin each tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialEvent {
    Look,
    Walk,
    Sprint,
    Crouch,
    LeanLeft,
    LeanRight,
    Vault,
    Rifle,
    Aim,
    Hit14,
    Reload,
    MagCheck,
    FireMode,
    GrenadePit,
    Stab,
}

/// The tutorial state (13.3): the index of the current prompt; finished
/// once every prompt was done.
#[derive(Debug, Clone)]
pub struct Tutorial {
    pub index: usize,
    pub finished: bool,
}

impl Tutorial {
    pub fn new() -> Self {
        Self {
            index: 0,
            finished: false,
        }
    }

    /// The prompt shown now, or `None` when finished. One at a time
    /// (13.3): only the current prompt can finish.
    pub fn current(&self) -> Option<&'static str> {
        if self.finished {
            None
        } else {
            PROMPTS.get(self.index).copied()
        }
    }

    /// Feed the events of one tick. Each event completes at most the
    /// current prompt; the next prompt waits for its own event.
    pub fn feed(&mut self, events: &[TutorialEvent]) {
        for e in events {
            if self.finished {
                return;
            }
            if matches!(PROMPTS[self.index], _) && event_matches(self.index, *e) {
                self.index += 1;
                if self.index >= PROMPTS.len() {
                    self.finished = true;
                }
            }
        }
    }
}

impl Default for Tutorial {
    fn default() -> Self {
        Self::new()
    }
}

fn event_matches(index: usize, e: TutorialEvent) -> bool {
    matches!(
        (index, e),
        (0, TutorialEvent::Look)
            | (1, TutorialEvent::Walk)
            | (2, TutorialEvent::Sprint)
            | (3, TutorialEvent::Crouch)
            | (4, TutorialEvent::LeanLeft)
            | (5, TutorialEvent::LeanRight)
            | (6, TutorialEvent::Vault)
            | (7, TutorialEvent::Rifle)
            | (8, TutorialEvent::Aim)
            | (9, TutorialEvent::Hit14)
            | (10, TutorialEvent::Reload)
            | (11, TutorialEvent::MagCheck)
            | (12, TutorialEvent::FireMode)
            | (13, TutorialEvent::GrenadePit)
            | (14, TutorialEvent::Stab)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ufg_core::data::layout::Markers;
    use ufg_sim::inventory::GRENADE_FLASH;

    fn layout_with_targets() -> Layout {
        // The 12.5 table `range.targets`, verbatim.
        Layout {
            id: "range".to_owned(),
            rooms: Vec::new(),
            doors: Vec::new(),
            flights: Vec::new(),
            platforms: Vec::new(),
            holes: Vec::new(),
            railings: Vec::new(),
            openings: Vec::new(),
            cover: Vec::new(),
            solids: Vec::new(),
            entries: Vec::new(),
            objects: Vec::new(),
            targets: vec![
                Target {
                    id: "s14a".into(),
                    x: 3.0,
                    z: 14.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s14b".into(),
                    x: 6.0,
                    z: 14.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s14c".into(),
                    x: 9.0,
                    z: 14.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s29a".into(),
                    x: 3.0,
                    z: 29.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s29b".into(),
                    x: 6.0,
                    z: 29.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s29c".into(),
                    x: 9.0,
                    z: 29.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s54a".into(),
                    x: 3.0,
                    z: 54.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s54b".into(),
                    x: 6.0,
                    z: 54.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "s54c".into(),
                    x: 9.0,
                    z: 54.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "p1".into(),
                    x: 2.0,
                    z: 20.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "p2".into(),
                    x: 4.5,
                    z: 20.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "p3".into(),
                    x: 7.0,
                    z: 20.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "p4".into(),
                    x: 9.5,
                    z: 20.0,
                    x_to: None,
                    speed: 0.0,
                },
                Target {
                    id: "m34".into(),
                    x: 2.0,
                    z: 34.0,
                    x_to: Some(10.0),
                    speed: 1.5,
                },
            ],
            markers: Markers {
                bomb_attack_spawn: None,
                bomb_defence_spawn: None,
                bomb_site_a: None,
                bomb_site_b: None,
                tdm_team_a: None,
                tdm_team_b: None,
                zombies_start: None,
                player_spawn: None,
            },
        }
    }

    #[test]
    fn targets_match_the_spec_table() {
        let targets = targets_from_layout(&layout_with_targets());
        let expected: [(&str, f64, f64, Option<f64>, f64); 14] = [
            ("s14a", 3.0, 14.0, None, 0.0),
            ("s14b", 6.0, 14.0, None, 0.0),
            ("s14c", 9.0, 14.0, None, 0.0),
            ("s29a", 3.0, 29.0, None, 0.0),
            ("s29b", 6.0, 29.0, None, 0.0),
            ("s29c", 9.0, 29.0, None, 0.0),
            ("s54a", 3.0, 54.0, None, 0.0),
            ("s54b", 6.0, 54.0, None, 0.0),
            ("s54c", 9.0, 54.0, None, 0.0),
            ("p1", 2.0, 20.0, None, 0.0),
            ("p2", 4.5, 20.0, None, 0.0),
            ("p3", 7.0, 20.0, None, 0.0),
            ("p4", 9.5, 20.0, None, 0.0),
            ("m34", 2.0, 34.0, Some(10.0), 1.5),
        ];
        assert_eq!(targets.len(), expected.len());
        for (t, (id, x, z, to, speed)) in targets.iter().zip(expected) {
            assert_eq!(t.id, id);
            assert_eq!(t.x, x);
            assert_eq!(t.z, z);
            assert_eq!(t.move_to, to);
            assert_eq!(t.speed, speed);
        }
    }

    #[test]
    fn target_falls_in_a_quarter_second_and_rises_after_two() {
        let mut targets = vec![TargetSim {
            id: "s14b".into(),
            x: 6.0,
            z: 14.0,
            phase: Phase::Up,
            phase_ticks: 0,
            move_from: None,
            move_to: None,
            speed: 0.0,
            move_dir: 1,
        }];
        assert!(hit_target(&mut targets, "s14b"));
        assert_eq!(targets[0].phase, Phase::Falling);
        // A second hit while down does nothing (no collider).
        assert!(!hit_target(&mut targets, "s14b"));
        for _ in 0..FALL_TICKS {
            step_targets(&mut targets);
        }
        assert_eq!(targets[0].phase, Phase::Down);
        assert_eq!(fall_angle_deg(&targets[0]), 90.0);
        // 2 s down, then 0.5 s up.
        for _ in 0..RISE_DELAY_TICKS {
            step_targets(&mut targets);
        }
        assert_eq!(targets[0].phase, Phase::Rising);
        for _ in 0..RISE_TICKS {
            step_targets(&mut targets);
        }
        assert_eq!(targets[0].phase, Phase::Up);
        assert_eq!(fall_angle_deg(&targets[0]), 0.0);
    }

    #[test]
    fn moving_target_goes_between_two_and_ten_while_down() {
        let mut targets = targets_from_layout(&layout_with_targets());
        let m34 = targets.iter().position(|t| t.id == "m34").unwrap();
        assert_eq!(targets[m34].x, 2.0);
        step_targets(&mut targets);
        let step = MOVE_SPEED_MPS * TICK_S;
        assert!((targets[m34].x - (2.0 + step)).abs() < 1.0e-9);
        // Knock it down; it still moves (12.5).
        hit_target(&mut targets, "m34");
        let x_down = targets[m34].x;
        for _ in 0..FALL_TICKS + 1 {
            step_targets(&mut targets);
        }
        assert_eq!(targets[m34].phase, Phase::Down);
        assert!((targets[m34].x - x_down).abs() > step * 0.9);
        // Run to the far end and back.
        let mut guard = 0_u32;
        while targets[m34].move_dir == 1 && guard < 100_000 {
            step_targets(&mut targets);
            guard += 1;
        }
        assert_eq!(targets[m34].move_dir, -1);
        assert_eq!(targets[m34].x, 10.0);
    }

    #[test]
    fn rack_items_match_the_spec_positions() {
        let items = rack_items();
        assert_eq!(items.len(), 10);
        for (i, item) in items.iter().enumerate() {
            assert_eq!(item.weapon_index, i);
            assert!((item.pos[0] - RACK_X_M).abs() < 1.0e-6);
            assert!((item.pos[1] - RACK_Y_M).abs() < 1.0e-6);
            assert!((item.pos[2] - (1.0 + i as f32 / 3.0)).abs() < 1.0e-6);
        }
    }

    #[test]
    fn reach_is_1_2_metres_and_40_degrees() {
        let cam = [0.0, 1.3, 2.0];
        let view = [0.0, 0.0, -1.0];
        assert!(within_reach(cam, view, [0.15, 1.3, 1.0]));
        // 1.21 m away: out.
        assert!(!within_reach(cam, view, [0.15, 1.3, 3.21]));
        // 41° off axis at 1 m: out; 39°: in.
        let off41 = [
            41.0f32.to_radians().sin(),
            1.3,
            2.0 - 41.0f32.to_radians().cos(),
        ];
        assert!(!within_reach(cam, view, off41));
        let off39 = [
            39.0f32.to_radians().sin(),
            1.3,
            2.0 - 39.0f32.to_radians().cos(),
        ];
        assert!(within_reach(cam, view, off39));
    }

    #[test]
    fn pit_pickups_take_a_free_slot_and_return_in_five_seconds() {
        let mut inv = Inventory {
            guns: [
                ufg_sim::inventory::gun_at_spawn(0, 1, &load()).unwrap(),
                ufg_sim::inventory::gun_at_spawn(7, 1, &load()).unwrap(),
            ],
            grenades: [GRENADE_FRAG, GRENADE_NONE],
        };
        let mut pickups = pit_pickups();
        assert_eq!(pit_take(&mut pickups, &mut inv, 0), Some(1));
        assert_eq!(inv.grenades[1], GRENADE_FRAG); // the first free slot takes the first pick-up
        assert!(!pickups[0].available);
        assert!(pickups[1].available);
        step_pit(&mut pickups, 319);
        assert!(!pickups[0].available);
        step_pit(&mut pickups, 320);
        assert!(pickups[0].available);
        // Both slots full: slot A.
        inv.grenades = [GRENADE_FRAG, GRENADE_FLASH];
        assert_eq!(pit_take(&mut pickups, &mut inv, 400), Some(0));
        assert_eq!(inv.grenades[0], GRENADE_FRAG);
    }

    #[test]
    fn tutorial_advances_one_prompt_at_a_time() {
        let mut tut = Tutorial::new();
        assert_eq!(tut.current(), Some("look"));
        tut.feed(&[TutorialEvent::Look]);
        assert_eq!(tut.index, 1);
        assert_eq!(tut.current(), Some("walk"));
        for (i, e) in [
            TutorialEvent::Walk,
            TutorialEvent::Sprint,
            TutorialEvent::Crouch,
            TutorialEvent::LeanLeft,
            TutorialEvent::LeanRight,
            TutorialEvent::Vault,
            TutorialEvent::Rifle,
            TutorialEvent::Aim,
            TutorialEvent::Hit14,
            TutorialEvent::Reload,
            TutorialEvent::MagCheck,
            TutorialEvent::FireMode,
            TutorialEvent::GrenadePit,
            TutorialEvent::Stab,
        ]
        .iter()
        .enumerate()
        {
            tut.feed(&[*e]);
            assert_eq!(tut.index, i + 2);
        }
        assert!(tut.finished);
        assert_eq!(tut.current(), None);
    }

    fn load() -> ufg_core::data::AllData {
        ufg_core::data::load_all().unwrap_or_else(|e| panic!("data: {e}"))
    }
}
