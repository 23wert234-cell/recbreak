//! The weapon in the hands and the effects of a shot on screen (SPEC.md 4.6,
//! 6.3, 6.8, 7.4).
//!
//! The simulation decides everything; this module only draws it. The weapon
//! points along [`MatchSim::barrel_deg`], so the sight shows where the next
//! shot goes. The models are simple boxes until ART-05 replaces them.
//!
//! Every effect comes from a pool that is filled at start: firing spawns no
//! entity and creates no pipeline (6.8). When a pool is used up, its oldest
//! effect is taken.
#![forbid(unsafe_code)]

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use ufg_core::data::Weapon;
use ufg_sim::aim::AimState;
use ufg_sim::dmg::is_dead;
use ufg_sim::grenade::{GRENADE_RADIUS_M, SMOKE_RADIUS_M, smoke_radius};
use ufg_sim::hitbox::body_hitboxes;
use ufg_sim::inventory::{GRENADE_FLASH, GRENADE_FRAG, GRENADE_NONE, GRENADE_SMOKE};
use ufg_sim::movement::{MotorState, cast_ray};
use ufg_sim::plugin::MatchSim;
use ufg_sim::projectile::Hit;
use ufg_sim::weapon::{Action, Held};

use crate::camera::{self, CameraMotion, ViewData, ViewPlayer};
use crate::effects;
use crate::viewmodel::{self, HIP_POSITION, MUZZLE_BELOW_PIVOT_M, Sight};
use crate::{WorldCamera, place_view_camera};

/// The model index of the knife and of the first grenade; the guns come
/// first, in the order of `weapons.ron`.
const KNIFE_MODEL: usize = 10;
const GRENADE_MODEL: usize = 11;

/// Pool sizes: soft quads, chips and sparks, bullet holes, casings (6.8:
/// 24 at once), tracers, grenades in the air, smoke clouds.
const SOFT_POOL: usize = 160;
const CHIP_POOL: usize = 128;
const HOLE_POOL: usize = 64;
const TRACER_POOL: usize = 8;
const GRENADE_POOL: usize = 4;
const CLOUD_POOL: usize = 2;
const QUADS_PER_CLOUD: usize = 48;

/// Dust quads per impact. 6.8 lists 14 at factor 1.0; REN-12 brings the
/// factor, until then every level draws this many.
const DUST_PER_IMPACT: usize = 6;

/// Adds the drawn weapon and the shot effects.
pub struct WeaponViewPlugin;

impl Plugin for WeaponViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShotEvents>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    place_view_weapon,
                    play_shots,
                    step_effects,
                    draw_grenades,
                    draw_dummy,
                    draw_overlays,
                )
                    .chain()
                    .after(place_view_camera)
                    .run_if(resource_exists::<Fx>)
                    .run_if(resource_exists::<MatchSim>),
            );
    }
}

/// One impact of a projectile on the world.
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub point: Vec3,
    pub normal: Vec3,
    pub surface: u8,
    /// Target plates and door leaves move, so they keep no bullet hole.
    pub moving: bool,
}

/// What happened in the ticks since the last drawn frame.
#[derive(Resource, Default)]
pub struct ShotEvents {
    pub impacts: Vec<Impact>,
    pub bursts: Vec<(u8, Vec3)>,
}

/// Copies the hits and bursts of the tick. Runs in `FixedUpdate` after the
/// Projectiles set and before the mode takes the hits.
pub fn collect_shot_events(sim: Res<MatchSim>, mut events: ResMut<ShotEvents>) {
    for hit in &sim.hits {
        if let Hit::World {
            point,
            normal,
            surface,
            id,
        } = hit
            && events.impacts.len() < 64
        {
            // Only the door leaves and the target plates carry an id.
            let moving = id.is_some();
            events.impacts.push(Impact {
                point: Vec3::from(*point),
                normal: Vec3::from(*normal).normalize_or(Vec3::Y),
                surface: *surface,
                moving,
            });
        }
    }
    for b in &sim.grenade_bursts {
        if events.bursts.len() < 8 {
            events.bursts.push((b.kind, Vec3::from(b.pos)));
        }
    }
}

// ---------------------------------------------------------------- models

/// The colours of the model parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    Steel,
    Polymer,
    Wood,
    Sleeve,
    Glove,
    RedDot,
    Green,
    Grey,
}

const PAINTS: [(Paint, [f32; 3], f32, f32); 8] = [
    (Paint::Steel, [0.10, 0.10, 0.11], 0.45, 0.6),
    (Paint::Polymer, [0.17, 0.17, 0.16], 0.8, 0.0),
    (Paint::Wood, [0.36, 0.21, 0.11], 0.7, 0.0),
    (Paint::Sleeve, [0.20, 0.23, 0.16], 0.95, 0.0),
    (Paint::Glove, [0.09, 0.09, 0.09], 0.9, 0.0),
    (Paint::RedDot, [2.0, 0.0, 0.0], 1.0, 0.0),
    (Paint::Green, [0.20, 0.27, 0.13], 0.7, 0.0),
    (Paint::Grey, [0.55, 0.57, 0.58], 0.5, 0.3),
];

/// One box of a model, from `from` to `to` with the given width and height.
/// Metres; the origin is the bore under the rear sight, −Z is the barrel
/// and the sight line is at Y = [`MUZZLE_BELOW_PIVOT_M`].
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub from: Vec3,
    pub to: Vec3,
    pub width: f32,
    pub height: f32,
    pub paint: Paint,
}

fn part(from: [f32; 3], to: [f32; 3], width: f32, height: f32, paint: Paint) -> Part {
    Part {
        from: Vec3::from(from),
        to: Vec3::from(to),
        width,
        height,
        paint,
    }
}

/// The distance from the model origin to the muzzle, metres: `muzzle_m`
/// counts from the pivot (4.6), which is the eye while aiming.
pub fn muzzle_ahead_m(w: &Weapon) -> f32 {
    w.muzzle_m as f32 - viewmodel::aim_distance_m(w)
}

/// The sight a weapon is drawn with (5.1 "Sight choices"): the dot where it
/// fits, else the scope, else the iron sight.
pub fn drawn_sight(w: &Weapon) -> Sight {
    let has = |name: &str| w.sights.iter().any(|s| s == name);
    if has("dot") {
        Sight::Dot
    } else if has("scope 4x") {
        Sight::Scope4
    } else if has("scope 6x") {
        Sight::Scope6
    } else {
        Sight::Iron
    }
}

/// The sight of `sight` index 0 to 2 (1.12) on a weapon.
pub fn sight_of_gun(w: &Weapon, sight: u8) -> Sight {
    match sight {
        0 => Sight::Iron,
        1 => Sight::Dot,
        _ => match drawn_sight(w) {
            Sight::Scope6 => Sight::Scope6,
            _ => Sight::Scope4,
        },
    }
}

/// The boxes of a gun.
pub fn gun_parts(w: &Weapon) -> Vec<Part> {
    use Paint::{Polymer, RedDot, Steel, Wood};
    let eye = MUZZLE_BELOW_PIVOT_M;
    let front = -muzzle_ahead_m(w);
    let mut p = Vec::new();
    let sight = drawn_sight(w);
    if viewmodel::is_pistol(w) {
        let revolver = w.class == "Revolver" || w.id == "r357";
        p.push(part(
            [0.0, 0.0, 0.03],
            [0.0, 0.0, front],
            0.026,
            0.030,
            Steel,
        ));
        if revolver {
            p.push(part(
                [0.0, -0.008, 0.0],
                [0.0, -0.008, -0.045],
                0.040,
                0.040,
                Steel,
            ));
        } else {
            p.push(part(
                [0.0, -0.022, 0.02],
                [0.0, -0.022, front + 0.03],
                0.024,
                0.016,
                Polymer,
            ));
        }
        p.push(part(
            [0.0, -0.02, 0.0],
            [0.0, -0.12, 0.035],
            0.028,
            0.042,
            if revolver { Wood } else { Polymer },
        ));
    } else {
        let furniture = if matches!(w.id.as_str(), "ak762" | "sg12" | "bolt762") {
            Wood
        } else {
            Polymer
        };
        // Barrel, handguard, receiver, stock, grip.
        p.push(part(
            [0.0, 0.0, -0.10],
            [0.0, 0.0, front],
            0.018,
            0.018,
            Steel,
        ));
        p.push(part(
            [0.0, -0.006, -0.10],
            [0.0, -0.006, front * 0.68],
            0.042,
            0.044,
            furniture,
        ));
        p.push(part(
            [0.0, -0.016, 0.07],
            [0.0, -0.016, -0.10],
            0.034,
            0.056,
            Steel,
        ));
        p.push(part(
            [0.0, -0.050, 0.30],
            [0.0, -0.030, 0.07],
            0.030,
            0.050,
            furniture,
        ));
        p.push(part(
            [0.0, -0.04, 0.07],
            [0.0, -0.13, 0.11],
            0.028,
            0.038,
            furniture,
        ));
        match w.id.as_str() {
            "sg12" => p.push(part(
                [0.0, -0.026, -0.10],
                [0.0, -0.026, front + 0.04],
                0.022,
                0.022,
                Steel,
            )),
            "bolt762" => p.push(part(
                [0.0, 0.0, 0.06],
                [0.055, -0.012, 0.07],
                0.010,
                0.010,
                Steel,
            )),
            _ => p.push(part(
                [0.0, -0.04, -0.03],
                [0.0, -0.18, -0.06],
                0.022,
                0.055,
                Steel,
            )),
        }
    }
    match sight {
        Sight::Dot => {
            // A frame around the eye line with a red dot in the middle.
            p.push(part(
                [0.0, 0.017, 0.02],
                [0.0, 0.017, -0.03],
                0.030,
                0.010,
                Steel,
            ));
            for x in [-0.021, 0.021] {
                p.push(part([x, eye, 0.0], [x, eye, -0.02], 0.003, 0.044, Steel));
            }
            p.push(part(
                [0.0, eye + 0.022, 0.0],
                [0.0, eye + 0.022, -0.02],
                0.045,
                0.003,
                Steel,
            ));
            p.push(part(
                [0.0, eye, -0.01],
                [0.0, eye, -0.012],
                0.0026,
                0.0026,
                RedDot,
            ));
        }
        Sight::Iron => {
            for x in [-0.007, 0.007] {
                p.push(part(
                    [x, eye - 0.006, 0.005],
                    [x, eye - 0.006, 0.0],
                    0.006,
                    0.012,
                    Steel,
                ));
            }
            p.push(part(
                [0.0, 0.022, 0.005],
                [0.0, 0.022, 0.0],
                0.020,
                0.014,
                Steel,
            ));
            p.push(part(
                [0.0, eye * 0.5, front + 0.02],
                [0.0, eye * 0.5, front + 0.015],
                0.0035,
                eye,
                Steel,
            ));
        }
        Sight::Scope4 | Sight::Scope6 => {
            p.push(part(
                [0.0, eye, 0.05],
                [0.0, eye, -0.16],
                0.032,
                0.032,
                Steel,
            ));
            p.push(part(
                [0.0, eye, -0.16],
                [0.0, eye, -0.21],
                0.044,
                0.044,
                Steel,
            ));
            for z in [-0.01, -0.10] {
                p.push(part(
                    [0.0, 0.02, z],
                    [0.0, 0.02, z - 0.015],
                    0.020,
                    0.020,
                    Steel,
                ));
            }
        }
    }
    p
}

/// The hands and sleeves that hold a gun.
fn arm_parts(w: &Weapon) -> Vec<Part> {
    use Paint::{Glove, Sleeve};
    if viewmodel::is_pistol(w) {
        return vec![
            part(
                [0.0, -0.045, 0.02],
                [0.01, -0.12, 0.05],
                0.050,
                0.070,
                Glove,
            ),
            part(
                [-0.02, -0.06, 0.02],
                [-0.02, -0.12, 0.04],
                0.050,
                0.060,
                Glove,
            ),
            part(
                [0.02, -0.11, 0.06],
                [0.16, -0.32, 0.42],
                0.085,
                0.085,
                Sleeve,
            ),
            part(
                [-0.03, -0.11, 0.05],
                [-0.22, -0.32, 0.40],
                0.085,
                0.085,
                Sleeve,
            ),
        ];
    }
    let reach = -(muzzle_ahead_m(w) * 0.50).clamp(0.12, 0.26);
    vec![
        part(
            [0.0, -0.05, 0.075],
            [0.005, -0.12, 0.10],
            0.055,
            0.070,
            Glove,
        ),
        part(
            [0.02, -0.12, 0.11],
            [0.12, -0.34, 0.46],
            0.090,
            0.090,
            Sleeve,
        ),
        part(
            [-0.008, -0.045, reach - 0.045],
            [-0.008, -0.045, reach + 0.045],
            0.070,
            0.050,
            Glove,
        ),
        part(
            [-0.03, -0.075, reach + 0.03],
            [-0.24, -0.34, reach + 0.42],
            0.085,
            0.085,
            Sleeve,
        ),
    ]
}

fn knife_parts() -> Vec<Part> {
    use Paint::{Glove, Grey, Polymer, Sleeve};
    vec![
        part([0.0, 0.0, 0.03], [0.0, 0.0, -0.08], 0.022, 0.030, Polymer),
        part([0.0, 0.004, -0.08], [0.0, 0.004, -0.25], 0.004, 0.028, Grey),
        part(
            [0.0, -0.005, 0.03],
            [0.0, -0.005, -0.06],
            0.060,
            0.065,
            Glove,
        ),
        part(
            [0.02, -0.03, 0.05],
            [0.12, -0.26, 0.45],
            0.090,
            0.090,
            Sleeve,
        ),
    ]
}

fn grenade_paint(kind: u8) -> Paint {
    match kind {
        GRENADE_FRAG => Paint::Green,
        GRENADE_FLASH => Paint::Steel,
        _ => Paint::Grey,
    }
}

fn grenade_parts(kind: u8) -> Vec<Part> {
    use Paint::{Glove, Sleeve, Steel};
    vec![
        part(
            [0.0, -0.045, 0.0],
            [0.0, 0.045, 0.0],
            0.062,
            0.062,
            grenade_paint(kind),
        ),
        part([0.0, 0.045, 0.0], [0.0, 0.065, 0.0], 0.022, 0.030, Steel),
        part(
            [0.015, -0.055, 0.03],
            [0.015, 0.02, 0.03],
            0.075,
            0.060,
            Glove,
        ),
        part(
            [0.03, -0.05, 0.06],
            [0.12, -0.28, 0.46],
            0.090,
            0.090,
            Sleeve,
        ),
    ]
}

/// The materials and the unit cube every model shares.
#[derive(Resource, Clone)]
pub struct ModelAssets {
    cube: Handle<Mesh>,
    paints: Vec<Handle<StandardMaterial>>,
}

impl ModelAssets {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            cube: meshes.add(Mesh::from(Cuboid::from_length(1.0))),
            paints: PAINTS
                .iter()
                .map(|(paint, rgb, rough, metal)| {
                    let glow = *paint == Paint::RedDot;
                    materials.add(StandardMaterial {
                        base_color: if glow {
                            Color::LinearRgba(LinearRgba::rgb(rgb[0], rgb[1], rgb[2]))
                        } else {
                            Color::srgb(rgb[0], rgb[1], rgb[2])
                        },
                        perceptual_roughness: *rough,
                        metallic: *metal,
                        unlit: glow,
                        ..default()
                    })
                })
                .collect(),
        }
    }

    fn paint(&self, paint: Paint) -> Handle<StandardMaterial> {
        let i = PAINTS.iter().position(|(p, ..)| *p == paint).unwrap_or(0);
        self.paints[i].clone()
    }

    /// Spawns the boxes as children of a new entity.
    pub fn spawn(
        &self,
        commands: &mut Commands,
        name: String,
        at: Transform,
        parts: &[Part],
    ) -> Entity {
        let root = commands
            .spawn((Name::new(name), at, Visibility::Inherited))
            .id();
        for p in parts {
            let along = p.to - p.from;
            let up = if along.normalize_or_zero().y.abs() > 0.99 {
                Vec3::X
            } else {
                Vec3::Y
            };
            commands.spawn((
                Mesh3d(self.cube.clone()),
                MeshMaterial3d(self.paint(p.paint)),
                Transform::from_translation((p.from + p.to) * 0.5)
                    .looking_to(along, up)
                    .with_scale(Vec3::new(p.width, p.height, along.length())),
                ChildOf(root),
            ));
        }
        root
    }
}

// ----------------------------------------------------------------- pools

/// One pooled effect. It is idle while `life` is 0.
#[derive(Component, Clone, Copy, Default)]
struct Effect {
    vel: Vec3,
    age: f32,
    life: f32,
    /// Size over the life time.
    size: [Vec3; 2],
    /// Opacity over the life time; only the soft quads fade.
    alpha: [f32; 2],
    color: LinearRgba,
    gravity: bool,
    /// Slows down by `exp(−3·t)` (6.8).
    drag: bool,
    billboard: bool,
    /// Turns the long side along the flight.
    stretch: bool,
    /// The height it bounces on once (casings).
    floor: Option<f32>,
}

/// A pool: the next entity to use, round and round.
struct Pool {
    entities: Vec<Entity>,
    next: usize,
}

impl Pool {
    fn take(&mut self) -> Entity {
        let e = self.entities[self.next];
        self.next = (self.next + 1) % self.entities.len();
        e
    }
}

/// The pools and the state of the drawn weapon.
#[derive(Resource)]
struct Fx {
    soft: Pool,
    chips: Pool,
    holes: Pool,
    casings: Pool,
    tracers: Pool,
    spark: Handle<StandardMaterial>,
    surfaces: Vec<Handle<StandardMaterial>>,
    light: Entity,
    /// `WeaponState::shots` at the last frame.
    shots: u32,
    since_shot: f32,
    /// The drawn muzzle and barrel of this frame.
    muzzle: Vec3,
    barrel: Quat,
    rng: u32,
}

impl Fx {
    /// A cheap random number in 0..1; only for looks, never for the game.
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand()
    }

    /// A direction within `deg` of `dir`.
    fn cone(&mut self, dir: Vec3, deg: f32) -> Vec3 {
        let side = dir.any_orthonormal_vector();
        let tilt = Quat::from_axis_angle(side, (deg * self.rand().sqrt()).to_radians());
        let roll = Quat::from_axis_angle(dir, self.rand() * std::f32::consts::TAU);
        roll * (tilt * dir)
    }

    fn sphere(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.rand() * std::f32::consts::TAU;
        let r = (1.0 - z * z).sqrt();
        Vec3::new(r * a.cos(), z, r * a.sin())
    }
}

/// The model of one held item, by model index.
#[derive(Component)]
struct ViewModel(usize);
/// The sandbox dummy (1.14), drawn from its hitboxes.
#[derive(Component)]
struct DummyModel;
#[derive(Component)]
struct FlyingGrenade(usize);
#[derive(Component)]
struct CloudQuad {
    cloud: usize,
    /// The first quad of a cloud sets the material they share.
    first: bool,
    dir: Vec3,
}
#[derive(Component)]
struct FlashOverlay;
#[derive(Component)]
struct ScopeOverlay;

/// A square texture from an opacity function of (x, y) in −1..1.
fn mask_image(
    images: &mut Assets<Image>,
    n: u32,
    white: bool,
    f: impl Fn(f32, f32) -> f32,
) -> Handle<Image> {
    let c = if white { 255 } else { 0 };
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let to = |v: u32| (v as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let a = (f(to(x), to(y)).clamp(0.0, 1.0) * 255.0) as u8;
            data.extend_from_slice(&[c, c, c, a]);
        }
    }
    images.add(Image::new(
        Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// The tint of a surface as chips and dust show it (6.6).
fn surface_color(id: &str) -> [f32; 3] {
    match id {
        "brick" => [0.54, 0.29, 0.23],
        "drywall" | "tile" => [0.78, 0.77, 0.72],
        "wood" => [0.55, 0.39, 0.25],
        "metal" | "metal_sheet" => [0.45, 0.48, 0.50],
        "glass" => [0.70, 0.80, 0.82],
        "dirt" => [0.36, 0.29, 0.21],
        "flesh" => [0.35, 0.03, 0.03],
        _ => [0.55, 0.55, 0.53],
    }
}

/// Fills the pools and builds the models once. Without a renderer (tests)
/// there are no asset stores and nothing is drawn.
fn setup(
    mut commands: Commands,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    images: Option<ResMut<Assets<Image>>>,
    sim: Option<Res<MatchSim>>,
) {
    let (Some(mut meshes), Some(mut materials), Some(mut images), Some(sim)) =
        (meshes, materials, images, sim)
    else {
        return;
    };
    let models = ModelAssets::new(&mut meshes, &mut materials);
    let add_model = |commands: &mut Commands, index: usize, parts: &[Part]| {
        let e = models.spawn(
            commands,
            format!("view_{index}"),
            Transform::default(),
            parts,
        );
        commands
            .entity(e)
            .insert((ViewModel(index), Visibility::Hidden));
    };
    for (i, w) in sim.data.weapons.iter().enumerate().take(KNIFE_MODEL) {
        let mut parts = gun_parts(w);
        parts.extend(arm_parts(w));
        add_model(&mut commands, i, &parts);
    }
    add_model(&mut commands, KNIFE_MODEL, &knife_parts());
    for kind in [GRENADE_FRAG, GRENADE_FLASH, GRENADE_SMOKE] {
        add_model(
            &mut commands,
            GRENADE_MODEL + usize::from(kind),
            &grenade_parts(kind),
        );
    }

    // 1.14: the dummy is drawn as its own hitboxes (5.6), so what is seen
    // is what can be hit.
    let body: Vec<Part> = body_hitboxes(
        &MotorState::new([0.0; 3], 100.0),
        &AimState::default(),
        &sim.data.hitboxes,
    )
    .iter()
    .filter(|c| c.a.len() == 3 && c.b.len() == 3)
    .map(|c| {
        let at = |v: &[f64]| Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32);
        let r = c.radius as f32;
        let (a, b) = (at(&c.a), at(&c.b));
        let along = (b - a).normalize_or(Vec3::Y) * r * 0.8;
        Part {
            from: a - along,
            to: b + along,
            width: r * 1.8,
            height: r * 1.8,
            paint: if c.name == "head" {
                Paint::Grey
            } else {
                Paint::Sleeve
            },
        }
    })
    .collect();
    let dummy = models.spawn(&mut commands, "dummy".into(), Transform::default(), &body);
    commands
        .entity(dummy)
        .insert((DummyModel, Visibility::Hidden));

    // 6.8 `particle_soft`: white, opacity (1 − r)².
    let soft = mask_image(&mut images, 64, true, |x, y| {
        (1.0 - (x * x + y * y).sqrt()).max(0.0).powi(2)
    });
    let quad = meshes.add(Mesh::from(Rectangle::new(1.0, 1.0)));
    let disc = meshes.add(Mesh::from(Circle::new(0.5)));
    let glow = |materials: &mut Assets<StandardMaterial>, rgb: [f32; 3]| {
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::rgb(rgb[0], rgb[1], rgb[2])),
            unlit: true,
            ..default()
        })
    };
    // 6.8: `#FFC070` and `#FFD9A0`, emissive ×10.
    let spark = glow(&mut materials, [10.0, 5.3, 1.6]);
    let tracer = glow(&mut materials, [10.0, 6.9, 3.5]);
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(0xB0, 0x8D, 0x57),
        perceptual_roughness: 0.4,
        metallic: 0.5,
        ..default()
    });
    let hole = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.02, 0.02),
        unlit: true,
        depth_bias: 50.0,
        ..default()
    });
    let surfaces: Vec<_> = sim
        .data
        .surfaces
        .iter()
        .map(|s| {
            let c = surface_color(&s.id);
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: 0.9,
                ..default()
            })
        })
        .collect();
    let mut soft_material = || {
        materials.add(StandardMaterial {
            base_color: Color::NONE,
            base_color_texture: Some(soft.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })
    };
    let mut fill =
        |n: usize, mesh: &Handle<Mesh>, material: &mut dyn FnMut() -> Handle<StandardMaterial>| {
            Pool {
                entities: (0..n)
                    .map(|_| {
                        commands
                            .spawn((
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(material()),
                                Transform::default(),
                                Visibility::Hidden,
                                Effect::default(),
                            ))
                            .id()
                    })
                    .collect(),
                next: 0,
            }
        };
    let soft_pool = fill(SOFT_POOL, &quad, &mut soft_material);
    let chips = fill(CHIP_POOL, &models.cube, &mut || spark.clone());
    let holes = fill(HOLE_POOL, &disc, &mut || hole.clone());
    let casings = fill(effects::CASING_POOL_CAP, &models.cube, &mut || {
        brass.clone()
    });
    let tracers = fill(TRACER_POOL, &models.cube, &mut || tracer.clone());

    let ball = meshes.add(Mesh::from(Sphere::new(GRENADE_RADIUS_M)));
    for i in 0..GRENADE_POOL {
        commands.spawn((
            FlyingGrenade(i),
            Mesh3d(ball.clone()),
            MeshMaterial3d(models.paint(Paint::Green)),
            Transform::default(),
            Visibility::Hidden,
        ));
    }
    for cloud in 0..CLOUD_POOL {
        let material = soft_material();
        for i in 0..QUADS_PER_CLOUD {
            // Evenly over the sphere: the golden angle spiral.
            let y = 1.0 - (i as f32 + 0.5) / QUADS_PER_CLOUD as f32 * 2.0;
            let a = i as f32 * 2.399_963;
            let r = (1.0 - y * y).sqrt();
            let depth = 0.35 + 0.65 * ((i * 7 % 10) as f32 / 9.0);
            commands.spawn((
                CloudQuad {
                    cloud,
                    first: i == 0,
                    dir: Vec3::new(r * a.cos(), y, r * a.sin()) * depth,
                },
                Mesh3d(quad.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Visibility::Hidden,
            ));
        }
    }
    let light = commands
        .spawn((
            PointLight {
                color: Color::srgb(1.0, 0.78, 0.54),
                intensity: 0.0,
                range: 12.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
        ))
        .id();

    // 5.8 flash: white over the whole window. 6.3 scope: black outside a
    // circle of 0.46 × height, with a fine cross.
    let full = Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    let ring = mask_image(&mut images, 1024, false, |x, y| {
        let line = 0.0022;
        if x.abs() < line || y.abs() < line {
            return 1.0;
        }
        ((x * x + y * y).sqrt() - 0.92) * 200.0
    });
    let side = || {
        (
            Node {
                flex_grow: 1.0,
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        )
    };
    let scope = commands
        .spawn((
            full.clone(),
            ScopeOverlay,
            GlobalZIndex(-2),
            Visibility::Hidden,
        ))
        .id();
    commands.spawn((side(), ChildOf(scope)));
    commands.spawn((
        ImageNode::new(ring),
        Node {
            height: Val::Vh(100.0),
            width: Val::Vh(100.0),
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(scope),
    ));
    commands.spawn((side(), ChildOf(scope)));
    commands.spawn((
        full,
        FlashOverlay,
        BackgroundColor(Color::NONE),
        GlobalZIndex(-1),
    ));

    commands.insert_resource(Fx {
        soft: soft_pool,
        chips,
        holes,
        casings,
        tracers,
        spark,
        surfaces,
        light,
        shots: sim.weapon.shots,
        since_shot: 10.0,
        muzzle: Vec3::ZERO,
        barrel: Quat::IDENTITY,
        rng: 0x9E37_79B9,
    });
    commands.insert_resource(models);
}

// --------------------------------------------------------------- weapon

/// The model of the held item; `None` when the hands are empty.
fn held_model(sim: &MatchSim) -> Option<usize> {
    let grenade = |slot: usize| match sim.inv.grenades[slot] {
        GRENADE_NONE => None,
        kind => Some(GRENADE_MODEL + usize::from(kind)),
    };
    match sim.weapon.held {
        Held::Primary => Some(usize::from(sim.inv.guns[0].weapon)),
        Held::Secondary => Some(usize::from(sim.inv.guns[1].weapon)),
        Held::Knife => Some(KNIFE_MODEL),
        Held::GrenadeA => grenade(0),
        Held::GrenadeB => grenade(1),
    }
}

/// How far the weapon is lowered, 0 to 1: put away, drawn, reloaded.
pub fn lowered(action: Action, progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    let t = match action {
        Action::Holster => p,
        Action::Draw => 1.0 - p,
        Action::Reloading => (p * 6.0).min((1.0 - p) * 6.0).min(1.0) * 0.45,
        Action::MagCheck => (p * 5.0).min((1.0 - p) * 5.0).min(1.0) * 0.25,
        _ => 0.0,
    };
    viewmodel::smoothstep(t)
}

/// The rotation of a barrel direction (4.6 convention, degrees).
fn rotation_of(deg: [f32; 2]) -> Quat {
    Quat::from_rotation_y(-deg[0].to_radians()) * Quat::from_rotation_x(deg[1].to_radians())
}

/// 4.6 and 7.4: the weapon at the camera, along the barrel direction.
fn place_view_weapon(
    time: Res<Time>,
    sim: Res<MatchSim>,
    view: Res<ViewPlayer>,
    motion: Res<CameraMotion>,
    mut fx: ResMut<Fx>,
    cameras: Query<&Transform, (With<WorldCamera>, Without<ViewModel>)>,
    mut models: Query<(&ViewModel, &mut Transform, &mut Visibility)>,
) {
    let Ok(eye) = cameras.single() else {
        return;
    };
    fx.since_shot += time.delta_secs();
    if sim.weapon.shots != fx.shots {
        fx.since_shot = 0.0;
    }
    let gun = match sim.weapon.held {
        Held::Primary => sim.data.weapons.get(usize::from(sim.inv.guns[0].weapon)),
        Held::Secondary => sim.data.weapons.get(usize::from(sim.inv.guns[1].weapon)),
        _ => None,
    };
    let deg = if gun.is_some() {
        sim.barrel_deg(&view.aim)
    } else {
        [view.aim.view_yaw_deg, view.aim.view_pitch_deg]
    };
    // The lean rolls the weapon with the camera.
    let lean = (sim.cfg.lean.camera_roll_deg as f32) * view.motor.lean;
    let barrel = rotation_of(deg) * Quat::from_rotation_z(-lean.to_radians());

    let progress = sim.tick.saturating_sub(sim.weapon.action_start) as f32
        / f32::from(sim.weapon.action_ticks.max(1));
    let low = lowered(sim.weapon.action, progress);
    let calm = 1.0 + (viewmodel::AIM_MOTION_MULTIPLIER - 1.0) * view.ads_t;
    let speed = Vec2::new(view.motor.vel[0], view.motor.vel[2]).length() / 2.6;
    let step = viewmodel::STEP_MOTION_M * speed.min(2.0) * calm;
    let (sin, cos) = motion.step_phase.sin_cos();

    // The hip part follows the view, the aiming part the barrel, so the
    // sight line goes through the eye while aiming.
    let aimed = viewmodel::smoothstep(view.ads_t);
    let distance = gun.map_or(0.0, viewmodel::aim_distance_m);
    let mut offset = Vec3::from(HIP_POSITION) * (1.0 - aimed);
    offset += Vec3::new(sin * step, -cos.abs() * step - 0.24 * low, 0.0);
    let mut along = Vec3::new(0.0, -MUZZLE_BELOW_PIVOT_M, -distance) * aimed;
    along.z += viewmodel::kick_offset_m(view.ads_t, fx.since_shot);
    if sim.weapon.action == Action::Melee {
        along.z -= 0.28 * (progress.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
    }
    let at = eye.translation + eye.rotation * offset + barrel * along;
    // 4.6: the weapon near the wall moves back along the barrel by the
    // blocked length and tilts up while it is over the limit.
    let retracted = sim.wall.retracted_m;
    let tilt = (sim.cfg.free_aim.wall_tilt_deg as f32) * sim.wall.tilt_t;
    let at = at + barrel * Vec3::Z * retracted;
    let turned = barrel
        * Quat::from_rotation_x((-40.0 * low).to_radians())
        * Quat::from_rotation_x(tilt.to_radians());

    fx.barrel = barrel;
    fx.muzzle = at + turned * Vec3::NEG_Z * gun.map_or(0.0, muzzle_ahead_m);

    // Through a scope the weapon would fill the picture (6.3).
    let scoped = matches!(view.sight, Some(Sight::Scope4 | Sight::Scope6))
        && viewmodel::scope_mask(view.ads_t) > 0.0;
    let shown = held_model(&sim).filter(|_| !view.dead && !scoped);
    for (model, mut tf, mut vis) in &mut models {
        let want = if shown == Some(model.0) {
            *tf = Transform::from_translation(at).with_rotation(turned);
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        vis.set_if_neq(want);
    }
}

// -------------------------------------------------------------- effects

/// Plays the effects of the shots, impacts and bursts since the last frame.
fn play_shots(
    sim: Res<MatchSim>,
    data: Res<ViewData>,
    view: Res<ViewPlayer>,
    mut motion: ResMut<CameraMotion>,
    mut fx: ResMut<Fx>,
    mut events: ResMut<ShotEvents>,
    mut pooled: Query<(
        &mut Effect,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let fx = &mut *fx;
    let mut put =
        |e: Entity, at: Vec3, effect: Effect, paint: Option<&Handle<StandardMaterial>>| {
            if let Ok((mut slot, mut tf, mut material)) = pooled.get_mut(e) {
                *slot = effect;
                tf.translation = at;
                if let Some(paint) = paint
                    && material.0 != *paint
                {
                    material.0 = paint.clone();
                }
            }
        };
    let feet = view.motor.pos[1];

    let fired = sim.weapon.shots != fx.shots;
    fx.shots = sim.weapon.shots;
    let gun = match sim.weapon.held {
        Held::Primary => Some(sim.inv.guns[0].weapon),
        Held::Secondary => Some(sim.inv.guns[1].weapon),
        _ => None,
    };
    if fired && let Some(w) = gun.and_then(|g| sim.data.weapons.get(usize::from(g))) {
        if let Some(cam) = &data.camera {
            camera::push_shot(&mut motion, w.kick_pitch_deg as f32, cam);
        }
        let (muzzle, barrel) = (fx.muzzle, fx.barrel);
        let forward = barrel * Vec3::NEG_Z;
        let flash = effects::spec_life("muzzle_flash").unwrap_or(0.035);
        let size = fx.range(0.16, 0.26);
        put(
            fx.soft.take(),
            muzzle + forward * 0.05,
            Effect {
                life: flash,
                size: [Vec3::splat(size * 1.6), Vec3::splat(size * 2.0)],
                alpha: [1.0, 0.7],
                color: LinearRgba::rgb(20.0, 11.5, 5.0),
                billboard: true,
                ..default()
            },
            None,
        );
        for _ in 0..2 {
            let vel = fx.cone(forward, 10.0) * fx.range(0.5, 1.5) + Vec3::Y * 0.4;
            put(
                fx.soft.take(),
                muzzle,
                Effect {
                    vel,
                    life: effects::spec_life("muzzle_smoke").unwrap_or(0.9),
                    size: [Vec3::splat(0.05), Vec3::splat(0.35)],
                    alpha: [0.25, 0.0],
                    color: LinearRgba::rgb(0.43, 0.43, 0.43),
                    drag: true,
                    billboard: true,
                    ..default()
                },
                None,
            );
        }
        // The casing, to the right of the receiver.
        if w.id != "r357" {
            let ahead = muzzle_ahead_m(w);
            let right = barrel * Vec3::X;
            let dir = (right + Vec3::Y * 0.36).normalize();
            let vel = fx.cone(dir, 10.0) * fx.range(2.0, 3.0) + Vec3::from(view.motor.vel);
            let size = match w.id.as_str() {
                "p9" | "p45" => Vec3::new(0.010, 0.010, 0.020),
                "sg12" => Vec3::new(0.020, 0.020, 0.065),
                _ => Vec3::new(0.010, 0.010, 0.045),
            };
            put(
                fx.casings.take(),
                muzzle - forward * ahead + right * 0.03,
                Effect {
                    vel,
                    life: effects::spec_life("casing").unwrap_or(3.0),
                    size: [size, size],
                    gravity: true,
                    stretch: true,
                    floor: Some(feet + size.x * 0.5),
                    ..default()
                },
                None,
            );
        }
        // 6.8: a tracer every 4th shot, from 6 m in front of the muzzle.
        if effects::tracer_shot(&w.id, u64::from(sim.weapon.shots)) {
            const REACH_M: f32 = 120.0;
            const START_M: f32 = 6.0;
            let free = cast_ray(&sim.world, muzzle.into(), (forward * REACH_M).into())
                .map_or(REACH_M, |h| h.fraction * REACH_M);
            if free > START_M + 1.5 {
                let speed = w.muzzle_speed as f32;
                put(
                    fx.tracers.take(),
                    muzzle + forward * START_M,
                    Effect {
                        vel: forward * speed,
                        life: (free - START_M) / speed,
                        size: [Vec3::new(0.02, 0.02, 1.5); 2],
                        stretch: true,
                        ..default()
                    },
                    None,
                );
            }
        }
    }

    for hit in events.impacts.drain(..) {
        let surface = usize::from(hit.surface);
        let (id, effect) = sim
            .data
            .surfaces
            .get(surface)
            .map_or(("concrete", "dust_grey"), |s| {
                (s.id.as_str(), s.impact_effect.as_str())
            });
        let c = surface_color(id);
        let tint = Color::srgb(c[0], c[1], c[2]).to_linear();
        if !hit.moving {
            let size = fx.range(0.016, 0.024);
            let e = fx.holes.take();
            put(
                e,
                hit.point + hit.normal * 0.0015,
                Effect {
                    // The hole stays until the pool needs it again.
                    life: f32::MAX,
                    size: [Vec3::splat(size); 2],
                    vel: hit.normal,
                    ..default()
                },
                None,
            );
        }
        let chips = match effect {
            "sparks" => 10,
            "chips_white" | "splinters" | "dirt" | "glass" => 8,
            _ => 3,
        };
        for _ in 0..chips {
            let sparks = effect == "sparks";
            let (deg, slow, fast) = if sparks {
                (50.0, 4.0, 9.0)
            } else {
                (45.0, 2.0, 5.0)
            };
            let vel = fx.cone(hit.normal, deg) * fx.range(slow, fast);
            let size = if sparks {
                [Vec3::new(0.004, 0.004, 0.05), Vec3::new(0.002, 0.002, 0.03)]
            } else {
                let s = fx.range(0.008, 0.020);
                [Vec3::splat(s); 2]
            };
            let paint = if sparks {
                Some(&fx.spark)
            } else {
                fx.surfaces.get(surface)
            };
            let paint = paint.cloned();
            put(
                fx.chips.take(),
                hit.point + hit.normal * 0.01,
                Effect {
                    vel,
                    life: if sparks { 0.25 } else { 0.8 },
                    size,
                    gravity: true,
                    stretch: sparks,
                    ..default()
                },
                paint.as_ref(),
            );
        }
        for _ in 0..DUST_PER_IMPACT {
            let vel = fx.cone(hit.normal, 35.0) * fx.range(1.5, 3.0);
            put(
                fx.soft.take(),
                hit.point + hit.normal * 0.02,
                Effect {
                    vel,
                    life: effects::spec_life("dust_grey").unwrap_or(1.2),
                    size: [Vec3::splat(0.08), Vec3::splat(0.60)],
                    alpha: [0.5, 0.0],
                    color: tint,
                    drag: true,
                    billboard: true,
                    ..default()
                },
                None,
            );
        }
    }

    for (kind, at) in events.bursts.drain(..) {
        if kind == GRENADE_SMOKE {
            continue; // The cloud is drawn from the simulation.
        }
        let frag = kind == GRENADE_FRAG;
        let from_eye = at.distance(Vec3::from(view.motor.pos));
        if let Some(cam) = data.camera.as_ref().filter(|_| frag) {
            camera::push_explosion(&mut motion, from_eye, cam);
        }
        put(
            fx.soft.take(),
            at + Vec3::Y * 0.1,
            Effect {
                life: if frag { 0.12 } else { 0.2 },
                size: if frag {
                    [Vec3::splat(2.0), Vec3::splat(5.0)]
                } else {
                    [Vec3::splat(1.0), Vec3::splat(3.0)]
                },
                alpha: [1.0, 0.0],
                color: if frag {
                    LinearRgba::rgb(20.0, 11.0, 4.0)
                } else {
                    LinearRgba::rgb(50.0, 50.0, 50.0)
                },
                billboard: true,
                ..default()
            },
            None,
        );
        for _ in 0..if frag { 30 } else { 10 } {
            let dir = fx.sphere();
            let vel = dir.with_y(dir.y.abs())
                * if frag {
                    fx.range(8.0, 20.0)
                } else {
                    fx.range(3.0, 6.0)
                };
            let spark = fx.spark.clone();
            put(
                fx.chips.take(),
                at,
                Effect {
                    vel,
                    life: 0.7,
                    size: [Vec3::new(0.008, 0.008, 0.12), Vec3::new(0.003, 0.003, 0.06)],
                    gravity: true,
                    stretch: true,
                    ..default()
                },
                Some(&spark),
            );
        }
        for _ in 0..if frag { 40 } else { 0 } {
            let dir = fx.sphere();
            let vel = dir.with_y(dir.y.abs()) * fx.range(2.0, 8.0);
            put(
                fx.soft.take(),
                at,
                Effect {
                    vel,
                    life: 3.0,
                    size: [Vec3::splat(0.5), Vec3::splat(3.0)],
                    alpha: [0.7, 0.0],
                    color: LinearRgba::rgb(0.25, 0.23, 0.19),
                    drag: true,
                    billboard: true,
                    ..default()
                },
                None,
            );
        }
    }
}

/// Moves, turns, sizes and fades every active effect, and the muzzle light.
fn step_effects(
    time: Res<Time>,
    fx: Res<Fx>,
    cameras: Query<&Transform, (With<WorldCamera>, Without<Effect>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut pooled: Query<
        (
            &mut Effect,
            &mut Transform,
            &mut Visibility,
            &MeshMaterial3d<StandardMaterial>,
        ),
        Without<PointLight>,
    >,
    mut lights: Query<(&mut PointLight, &mut Transform), Without<WorldCamera>>,
) {
    let Ok(eye) = cameras.single() else {
        return;
    };
    let dt = time.delta_secs();
    for (mut e, mut tf, mut vis, material) in &mut pooled {
        if e.life <= 0.0 {
            continue;
        }
        // An effect shows for at least one frame.
        if e.age >= e.life {
            e.life = 0.0;
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let hole = e.life == f32::MAX;
        if hole && e.age > 0.0 {
            continue;
        }
        let t = (e.age / e.life).clamp(0.0, 1.0);
        if hole {
            tf.rotation = Quat::from_rotation_arc(Vec3::Z, e.vel);
        } else if e.age > 0.0 {
            if e.gravity {
                e.vel.y -= 9.81 * dt;
            }
            if e.drag {
                e.vel *= (-3.0 * dt).exp();
            }
            tf.translation += e.vel * dt;
            if let Some(floor) = e.floor
                && tf.translation.y < floor
            {
                tf.translation.y = floor;
                e.vel = if e.vel.y < -0.8 {
                    Vec3::new(e.vel.x * 0.5, -e.vel.y * 0.35, e.vel.z * 0.5)
                } else {
                    Vec3::ZERO
                };
            }
        }
        if e.billboard {
            tf.rotation = eye.rotation;
        } else if e.stretch
            && let Ok(dir) = Dir3::new(e.vel)
        {
            tf.rotation = Quat::from_rotation_arc(Vec3::Z, *dir);
        }
        tf.scale = e.size[0].lerp(e.size[1], t);
        if e.billboard
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            let alpha = e.alpha[0] + (e.alpha[1] - e.alpha[0]) * t;
            m.base_color = Color::LinearRgba(e.color.with_alpha(alpha));
        }
        vis.set_if_neq(Visibility::Visible);
        e.age += dt.max(1.0e-4);
    }
    if let Ok((mut light, mut tf)) = lights.get_mut(fx.light) {
        let on = fx.since_shot < effects::spec_life("muzzle_flash").unwrap_or(0.035);
        let want = if on { 60_000.0 } else { 0.0 };
        if light.intensity != want {
            light.intensity = want;
        }
        if on {
            tf.translation = fx.muzzle;
        }
    }
}

type OnlyWorldCamera = (
    With<WorldCamera>,
    Without<FlyingGrenade>,
    Without<CloudQuad>,
);

/// The grenades in the air and the smoke clouds of the simulation (5.8).
fn draw_grenades(
    sim: Res<MatchSim>,
    models: Res<ModelAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<&Transform, OnlyWorldCamera>,
    mut flying: Query<
        (
            &FlyingGrenade,
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        Without<CloudQuad>,
    >,
    mut quads: Query<(
        &CloudQuad,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
) {
    for (slot, mut tf, mut vis, mut material) in &mut flying {
        let Some(g) = sim.grenades.get(slot.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // The position is the lowest point of the grenade.
        tf.translation = Vec3::from(g.pos) + Vec3::Y * GRENADE_RADIUS_M;
        let paint = models.paint(grenade_paint(g.kind));
        if material.0 != paint {
            material.0 = paint;
        }
        vis.set_if_neq(Visibility::Visible);
    }
    let Ok(eye) = cameras.single() else {
        return;
    };
    for (quad, mut tf, mut vis, material) in &mut quads {
        // The newest clouds, when there are more than the pool draws.
        let first = sim.clouds.len().saturating_sub(CLOUD_POOL);
        let Some(cloud) = sim.clouds.get(first + quad.cloud) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let size = smoke_radius(cloud) / SMOKE_RADIUS_M;
        // The quads reach the edge of the sphere, not beyond it.
        let width = 3.6 * size.max(0.05);
        tf.translation = Vec3::from(cloud.pos) + quad.dir * (SMOKE_RADIUS_M * 0.75 * size);
        tf.rotation = eye.rotation;
        tf.scale = Vec3::splat(width);
        if quad.first
            && let Some(mut m) = materials.get_mut(&material.0)
        {
            m.base_color = Color::LinearRgba(LinearRgba::new(0.55, 0.55, 0.55, 0.95));
        }
        vis.set_if_neq(Visibility::Visible);
    }
}

/// 1.14: the dummy stands on its spawn point and lies there while dead.
fn draw_dummy(
    sim: Res<MatchSim>,
    mut models: Query<(&mut Transform, &mut Visibility), With<DummyModel>>,
) {
    for (mut tf, mut vis) in &mut models {
        let Some(dummy) = &sim.dummy else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let mut turn = Quat::from_rotation_y(-sim.dummy_yaw_deg.to_radians());
        let mut at = Vec3::from(dummy.pos);
        if is_dead(&sim.health[1]) {
            turn *= Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            at.y += 0.15;
        }
        *tf = Transform::from_translation(at).with_rotation(turn);
        vis.set_if_neq(Visibility::Visible);
    }
}

/// The white of a flash grenade: full for the first 35 %, then fading (5.8).
pub fn flash_alpha(strength: f32, ticks_left: u32) -> f32 {
    let total = 4.5 * strength * 64.0;
    if total <= 0.0 {
        return 0.0;
    }
    (ticks_left as f32 / total / 0.65).clamp(0.0, 1.0)
}

/// The scope mask (6.3) and the flash (5.8) over the picture.
fn draw_overlays(
    sim: Res<MatchSim>,
    view: Res<ViewPlayer>,
    mut flash: Query<&mut BackgroundColor, With<FlashOverlay>>,
    mut scope: Query<&mut Visibility, With<ScopeOverlay>>,
) {
    let alpha = sim.flash.map_or(0.0, |(strength, until)| {
        flash_alpha(strength, until.saturating_sub(sim.tick))
    });
    for mut color in &mut flash {
        color.set_if_neq(BackgroundColor(Color::srgba(1.0, 1.0, 1.0, alpha)));
    }
    let scoped = !view.dead
        && matches!(view.sight, Some(Sight::Scope4 | Sight::Scope6))
        && viewmodel::scope_mask(view.ads_t) > 0.0;
    for mut vis in &mut scope {
        vis.set_if_neq(if scoped {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
}
