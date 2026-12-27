//! SPEC.md 2.3 — data files, embedding, validation and DATA_HASH.
//!
//! Every gameplay file in `data/` is embedded with `include_str!` so the
//! binaries carry it. `load_all()` parses and validates every file and stops
//! the program on the first problem: a [`DataError`] names the file, the line
//! and the rule. [`data_hash`] returns `DATA_HASH`, the blake3 hash of all
//! gameplay files (2.3), excluding the presentation-only files (quality,
//! lens, materials, anims, sounds, strings).
use serde::Deserialize;

/// A validation failure: which file, which line, which rule.
#[derive(Debug, thiserror::Error)]
#[error("{}:{}: {}", file, line, rule)]
pub struct DataError {
    pub file: String,
    pub line: usize,
    pub rule: String,
}

impl DataError {
    fn new(file: &str, text: &str, needle: &str, rule: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            line: line_of(text, needle),
            rule: rule.into(),
        }
    }
}

/// 1-based line of the first line containing `needle`, 0 when absent.
fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|l| l.contains(needle))
        .map_or(0, |i| i + 1)
}

fn parse<T: for<'de> Deserialize<'de>>(file: &str, text: &str) -> Result<T, DataError> {
    ron::from_str(text).map_err(|e| DataError {
        file: file.to_owned(),
        line: e.span.start.line,
        rule: format!("parse error: {}", e.code),
    })
}

fn require(
    file: &str,
    text: &str,
    cond: bool,
    needle: impl AsRef<str>,
    rule: &str,
) -> Result<(), DataError> {
    if cond {
        Ok(())
    } else {
        Err(DataError::new(file, text, needle.as_ref(), rule))
    }
}

fn positive(
    file: &str,
    text: &str,
    value: f64,
    needle: String,
    rule: &str,
) -> Result<(), DataError> {
    require(file, text, value > 0.0, &needle, rule)
}

fn non_negative(
    file: &str,
    text: &str,
    value: f64,
    needle: String,
    rule: &str,
) -> Result<(), DataError> {
    require(file, text, value >= 0.0, &needle, rule)
}

fn unit_interval(
    file: &str,
    text: &str,
    value: f64,
    needle: String,
    rule: &str,
) -> Result<(), DataError> {
    require(file, text, (0.0..=1.0).contains(&value), &needle, rule)
}

fn unique_ids(file: &str, text: &str, ids: &[&str]) -> Result<(), DataError> {
    let mut sorted: Vec<&str> = ids.to_vec();
    sorted.sort_unstable();
    let dup = sorted.windows(2).any(|w| w[0] == w[1]);
    let needle = ids
        .first()
        .map_or(String::new(), |id| format!("id: \"{}\"", id));
    require(file, text, !dup, &needle, "ids must be unique")
}

// ---------------------------------------------------------------- embedded files

pub const PLAYER_RON: &str = include_str!("../../../data/player.ron");
pub const CAMERA_RON: &str = include_str!("../../../data/camera.ron");
pub const WEAPONS_RON: &str = include_str!("../../../data/weapons.ron");
pub const SURFACES_RON: &str = include_str!("../../../data/surfaces.ron");
pub const GRENADES_RON: &str = include_str!("../../../data/grenades.ron");
pub const HITBOXES_RON: &str = include_str!("../../../data/hitboxes.ron");
pub const QUALITY_RON: &str = include_str!("../../../data/quality.ron");
pub const LENS_RON: &str = include_str!("../../../data/lens.ron");
pub const MATERIALS_RON: &str = include_str!("../../../data/materials.ron");
pub const ANIMS_RON: &str = include_str!("../../../data/anims.ron");
pub const SOUNDS_RON: &str = include_str!("../../../data/sounds.ron");
pub const BOTS_RON: &str = include_str!("../../../data/bots.ron");
pub const MODES_RON: &str = include_str!("../../../data/modes.ron");
pub const ZOMBIES_RON: &str = include_str!("../../../data/zombies.ron");
pub const DEPOT_RON: &str = include_str!("../../../data/maps/depot.layout.ron");
pub const TOWER_RON: &str = include_str!("../../../data/maps/tower.layout.ron");
pub const WARD_RON: &str = include_str!("../../../data/maps/ward.layout.ron");
pub const RANGE_RON: &str = include_str!("../../../data/maps/range.layout.ron");
pub const TESTBOX_RON: &str = include_str!("../../../data/maps/testbox.layout.ron");

/// Gameplay files (2.3), name and embedded text, sorted by name. Excludes the
/// presentation-only files (quality, lens, materials, anims, sounds, strings).
pub const GAMEPLAY_FILES: [(&str, &str); 14] = [
    ("bots.ron", BOTS_RON),
    ("camera.ron", CAMERA_RON),
    ("grenades.ron", GRENADES_RON),
    ("hitboxes.ron", HITBOXES_RON),
    ("maps/depot.layout.ron", DEPOT_RON),
    ("maps/range.layout.ron", RANGE_RON),
    ("maps/testbox.layout.ron", TESTBOX_RON),
    ("maps/tower.layout.ron", TOWER_RON),
    ("maps/ward.layout.ron", WARD_RON),
    ("modes.ron", MODES_RON),
    ("player.ron", PLAYER_RON),
    ("surfaces.ron", SURFACES_RON),
    ("weapons.ron", WEAPONS_RON),
    ("zombies.ron", ZOMBIES_RON),
];

/// `DATA_HASH` (2.3): blake3 over all gameplay files. Excludes quality, lens,
/// materials, anims, sounds and strings — changing them does not change the
/// hash.
pub fn data_hash() -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    let mut files: Vec<(&str, &str)> = GAMEPLAY_FILES.to_vec();
    files.sort_unstable();
    for (name, text) in files {
        hasher.update(name.as_bytes());
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    }
    *hasher.finalize().as_bytes()
}

// ---------------------------------------------------------------- player

#[derive(Deserialize)]
pub struct PlayerBody {
    pub capsule_radius: f64,
    pub height_stand: f64,
    pub height_crouch: f64,
    pub camera_height_stand: f64,
    pub camera_height_crouch: f64,
    pub camera_forward_offset: f64,
    pub collision_layers: Vec<String>,
    pub body_block_grace_s: f64,
}

#[derive(Deserialize)]
pub struct PlayerMovement {
    pub walk: f64,
    pub slow_walk: f64,
    pub crouch: f64,
    pub sprint: f64,
    pub strafe_factor: f64,
    pub backward_factor: f64,
    pub aiming_factor: f64,
    pub weapon_mass_factor_per_kg: f64,
    pub weapon_mass_reference_kg: f64,
    pub ground_acceleration: f64,
    pub ground_braking: f64,
    pub air_acceleration: f64,
    pub gravity: f64,
    pub jump_speed: f64,
    pub terminal_fall_speed: f64,
    pub step_height: f64,
    pub max_walkable_slope_deg: f64,
    pub ground_snap_distance: f64,
    pub stance_time: f64,
    pub ground_check_depth: f64,
    pub grounded_max_vertical_speed: f64,
    pub skin_width: f64,
    pub move_iterations: u32,
    pub sprint_fire_delay: f64,
    pub fall_damage_threshold: f64,
    pub fall_damage_per_m: f64,
}

#[derive(Deserialize)]
pub struct PlayerStamina {
    pub max: f64,
    pub sprint_cost_per_s: f64,
    pub jump_cost: f64,
    pub vault_cost: f64,
    pub recovery_per_s: f64,
    pub recovery_delay: f64,
    pub start_sprinting_min: f64,
    pub stop_sprinting_at: f64,
}

#[derive(Deserialize)]
pub struct PlayerLean {
    pub full_lean_time: f64,
    pub camera_offset_sideways: f64,
    pub camera_offset_down: f64,
    pub camera_roll_deg: f64,
    pub wall_cast_radius: f64,
}

#[derive(Deserialize)]
pub struct PlayerVault {
    pub detection_ahead: f64,
    pub detection_height_min: f64,
    pub detection_height_max: f64,
    pub obstacle_height_min: f64,
    pub obstacle_height_max: f64,
    pub depth_to_vault: f64,
    pub duration_vault: f64,
    pub duration_climb: f64,
    pub arc_point_above_top: f64,
    pub exit_speed: f64,
}

#[derive(Deserialize)]
pub struct PlayerFreeAim {
    pub offset_limit_hip: Vec<f64>,
    pub offset_limit_aiming: Vec<f64>,
    pub view_follow_rate_hip: f64,
    pub view_follow_rate_aiming: f64,
    pub view_pitch_limit: f64,
    pub barrel_pitch_limit: f64,
    pub sway_amplitude_hip: f64,
    pub sway_amplitude_aiming: f64,
    pub sway_frequencies: Vec<f64>,
    pub sway_crouch_still_multiplier: f64,
    pub sway_stamina_threshold: f64,
    pub wall_check_radius: f64,
    pub wall_retraction_max: f64,
    pub wall_tilt_deg: f64,
    pub wall_tilt_time: f64,
}

#[derive(Deserialize)]
pub struct Player {
    pub body: PlayerBody,
    pub movement: PlayerMovement,
    pub stamina: PlayerStamina,
    pub lean: PlayerLean,
    pub vault: PlayerVault,
    pub free_aim: PlayerFreeAim,
}

fn validate_player(file: &str, text: &str, p: &Player) -> Result<(), DataError> {
    positive(
        file,
        text,
        p.body.capsule_radius,
        format!("capsule_radius: {}", p.body.capsule_radius),
        "capsule_radius must be positive",
    )?;
    require(
        file,
        text,
        p.body.height_crouch < p.body.height_stand,
        format!("height_crouch: {}", p.body.height_crouch),
        "crouch height must be below stand height",
    )?;
    for (name, value) in [
        ("walk", p.movement.walk),
        ("slow_walk", p.movement.slow_walk),
        ("crouch", p.movement.crouch),
        ("sprint", p.movement.sprint),
        ("gravity", p.movement.gravity),
        ("jump_speed", p.movement.jump_speed),
    ] {
        positive(
            file,
            text,
            value,
            format!("{}: {}", name, value),
            &format!("movement.{} must be positive", name),
        )?;
    }
    require(
        file,
        text,
        p.movement.sprint > p.movement.walk,
        format!("sprint: {}", p.movement.sprint),
        "sprint must be faster than walk",
    )?;
    positive(
        file,
        text,
        p.stamina.max,
        format!("max: {}", p.stamina.max),
        "stamina max must be positive",
    )?;
    for (name, value) in [
        ("full_lean_time", p.lean.full_lean_time),
        ("camera_roll_deg", p.lean.camera_roll_deg),
        ("duration_vault", p.vault.duration_vault),
        ("duration_climb", p.vault.duration_climb),
        ("view_pitch_limit", p.free_aim.view_pitch_limit),
        ("wall_tilt_deg", p.free_aim.wall_tilt_deg),
    ] {
        positive(
            file,
            text,
            value,
            format!("{}: {}", name, value),
            &format!("{} must be positive", name),
        )?;
    }
    require(
        file,
        text,
        p.free_aim.view_pitch_limit <= 90.0,
        format!("view_pitch_limit: {}", p.free_aim.view_pitch_limit),
        "view_pitch_limit must be at most 90",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- camera

#[derive(Deserialize)]
pub struct Camera {
    pub near_plane: f64,
    pub far_plane: f64,
    pub ads_motion_multiplier: f64,
    pub steps: CameraSteps,
    pub breathing: CameraBreathing,
    pub turn_lag: CameraTurnLag,
    pub mount_wobble: CameraMountWobble,
    pub shot: CameraShot,
    pub landing: CameraLanding,
    pub explosion: CameraExplosion,
    pub hit: CameraHit,
    pub death: CameraDeath,
}

#[derive(Deserialize)]
pub struct CameraSteps {
    pub cycle_distance: f64,
    pub vertical_amplitude: f64,
    pub sideways_amplitude: f64,
    pub roll_deg: f64,
    pub pitch_deg: f64,
    pub speed_limit: f64,
    pub sprint_multiplier: f64,
    pub sprint_extra_yaw_deg: f64,
}

#[derive(Deserialize)]
pub struct CameraBreathing {
    pub pitch_deg: f64,
    pub frequency_hz: f64,
    pub tired_pitch_deg: f64,
    pub tired_frequency_hz: f64,
}

#[derive(Deserialize)]
pub struct CameraTurnLag {
    pub omega: f64,
    pub max_lag_deg: f64,
}

#[derive(Deserialize)]
pub struct CameraMountWobble {
    pub omega: f64,
    pub zeta: f64,
    pub max_deg: f64,
    pub max_mm: f64,
}

#[derive(Deserialize)]
pub struct CameraShot {
    pub pitch_deg_per_s: f64,
    pub roll_deg_per_s: f64,
    pub kick_divisor_deg: f64,
}

#[derive(Deserialize)]
pub struct CameraLanding {
    pub mm_per_m_per_s: f64,
    pub deg_per_m_per_s: f64,
}

#[derive(Deserialize)]
pub struct CameraExplosion {
    pub deg_per_s: f64,
    pub radius: f64,
}

#[derive(Deserialize)]
pub struct CameraHit {
    pub deg_per_s: f64,
}

#[derive(Deserialize)]
pub struct CameraDeath {
    pub box_cm: Vec<f64>,
    pub mass_kg: f64,
}

fn validate_camera(file: &str, text: &str, c: &Camera) -> Result<(), DataError> {
    positive(
        file,
        text,
        c.near_plane,
        format!("near_plane: {}", c.near_plane),
        "near_plane must be positive",
    )?;
    require(
        file,
        text,
        c.far_plane > c.near_plane,
        format!("far_plane: {}", c.far_plane),
        "far_plane must be beyond the near plane",
    )?;
    non_negative(
        file,
        text,
        c.ads_motion_multiplier,
        format!("ads_motion_multiplier: {}", c.ads_motion_multiplier),
        "ads_motion_multiplier must be non-negative",
    )?;
    positive(
        file,
        text,
        c.steps.cycle_distance,
        format!("cycle_distance: {}", c.steps.cycle_distance),
        "step cycle distance must be positive",
    )?;
    positive(
        file,
        text,
        c.mount_wobble.zeta,
        format!("zeta: {}", c.mount_wobble.zeta),
        "wobble damping must be positive",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- weapons

#[derive(Deserialize)]
pub struct Weapon {
    pub id: String,
    pub name: String,
    pub class: String,
    pub mass_kg: f64,
    pub length_m: f64,
    pub rate_rpm: f64,
    pub modes: Vec<String>,
    pub magazine: i32,
    pub spare_mags: i32,
    pub muzzle_speed: f64,
    pub drag_k: f64,
    pub damage: f64,
    pub pellets: Option<i32>,
    pub penetration: f64,
    pub cone_aiming_deg: f64,
    pub cone_hip_deg: f64,
    pub aim_time: f64,
    pub kick_pitch_deg: f64,
    pub kick_yaw_deg: f64,
    pub climb_share: f64,
    pub draw_s: f64,
    pub holster_s: f64,
    pub sights: Vec<String>,
    pub reload_kept: Option<f64>,
    pub reload_empty: Option<f64>,
    pub reload_mag_out: Option<f64>,
    pub reload_mag_in: Option<f64>,
    pub reload_method: String,
    pub reload_shell_start: Option<f64>,
    pub reload_shell_each: Option<f64>,
    pub reload_shell_end: Option<f64>,
    pub reload_shell_pump: Option<f64>,
    pub reload_shell_in: Option<f64>,
}

fn validate_weapons(file: &str, text: &str, weapons: &[Weapon]) -> Result<(), DataError> {
    let ids: Vec<&str> = weapons.iter().map(|w| w.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    for w in weapons {
        require(
            file,
            text,
            w.magazine > 0,
            format!("id: \"{}\"", w.id),
            "magazine must be positive",
        )?;
        non_negative(
            file,
            text,
            w.spare_mags as f64,
            format!("id: \"{}\"", w.id),
            "spare mags must be non-negative",
        )?;
        positive(
            file,
            text,
            w.rate_rpm,
            format!("rate_rpm: {}", w.rate_rpm),
            "rate of fire must be positive",
        )?;
        positive(
            file,
            text,
            w.damage,
            format!("damage: {}", w.damage),
            "damage must be positive",
        )?;
        positive(
            file,
            text,
            w.penetration,
            format!("penetration: {}", w.penetration),
            "penetration must be positive",
        )?;
        positive(
            file,
            text,
            w.muzzle_speed,
            format!("muzzle_speed: {}", w.muzzle_speed),
            "muzzle speed must be positive",
        )?;
        positive(
            file,
            text,
            w.mass_kg,
            format!("mass_kg: {}", w.mass_kg),
            "mass must be positive",
        )?;
        non_negative(
            file,
            text,
            w.cone_aiming_deg,
            format!("cone_aiming_deg: {}", w.cone_aiming_deg),
            "aiming cone must be non-negative",
        )?;
        non_negative(
            file,
            text,
            w.cone_hip_deg,
            format!("cone_hip_deg: {}", w.cone_hip_deg),
            "hip cone must be non-negative",
        )?;
        require(
            file,
            text,
            !w.modes.is_empty(),
            format!("id: \"{}\"", w.id),
            "every weapon needs at least one fire mode",
        )?;
        unit_interval(
            file,
            text,
            w.climb_share,
            format!("climb_share: {}", w.climb_share),
            "climb share must be within 0..=1",
        )?;
        if let Some(pellets) = w.pellets {
            positive(
                file,
                text,
                pellets as f64,
                format!("pellets: {}", pellets),
                "pellets must be positive",
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- surfaces

#[derive(Deserialize)]
pub struct Surface {
    pub id: String,
    pub resistance_per_mm: f64,
    pub deviation_deg: f64,
    pub impact_effect: String,
    pub footstep: Option<String>,
    pub step_loudness_factor: Option<f64>,
    pub reverb_absorption: Option<f64>,
}

fn validate_surfaces(file: &str, text: &str, surfaces: &[Surface]) -> Result<(), DataError> {
    let ids: Vec<&str> = surfaces.iter().map(|s| s.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    for s in surfaces {
        non_negative(
            file,
            text,
            s.resistance_per_mm,
            format!("resistance_per_mm: {}", s.resistance_per_mm),
            "resistance must be non-negative",
        )?;
        require(
            file,
            text,
            (0.0..=90.0).contains(&s.deviation_deg),
            format!("deviation_deg: {}", s.deviation_deg),
            "deviation must be within 0..=90 degrees",
        )?;
        if let Some(f) = s.step_loudness_factor {
            positive(
                file,
                text,
                f,
                format!("step_loudness_factor: {}", f),
                "step loudness factor must be positive",
            )?;
        }
        if let Some(a) = s.reverb_absorption {
            unit_interval(
                file,
                text,
                a,
                format!("reverb_absorption: {}", a),
                "reverb absorption must be within 0..=1",
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- grenades

#[derive(Deserialize)]
pub struct Grenade {
    pub id: String,
    pub fuse_s: f64,
    pub damage: Option<f64>,
    pub damage_radius: Option<f64>,
    pub damage_falloff_radius: Option<f64>,
    pub blindness_radius: Option<f64>,
    pub smoke_radius: Option<f64>,
    pub smoke_grow_s: Option<f64>,
    pub smoke_last_s: Option<f64>,
    pub smoke_fade_s: Option<f64>,
}

#[derive(Deserialize)]
pub struct GrenadeThrow {
    pub speed: f64,
    pub up_deg: f64,
    pub underhand_speed: f64,
    pub ready_s: f64,
    pub release_s: f64,
}

#[derive(Deserialize)]
pub struct GrenadePhysics {
    pub radius: f64,
    pub integration_hz: f64,
    pub restitution: f64,
    pub tangential_keep_per_bounce: f64,
    pub stop_below_speed: f64,
}

#[derive(Deserialize)]
pub struct GrenadeFlash {
    pub strength_formula_constant: f64,
    pub facing_near_deg: f64,
    pub facing_near_value: f64,
    pub facing_far_deg: f64,
    pub facing_far_value: f64,
    pub facing_beyond_value: f64,
    pub duration_s: f64,
    pub full_white_fraction: f64,
    pub sound_db: f64,
}

#[derive(Deserialize)]
pub struct Grenades {
    pub grenades: Vec<Grenade>,
    pub throw: GrenadeThrow,
    pub physics: GrenadePhysics,
    pub flash: GrenadeFlash,
}

fn validate_grenades(file: &str, text: &str, g: &Grenades) -> Result<(), DataError> {
    let ids: Vec<&str> = g.grenades.iter().map(|x| x.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    for x in &g.grenades {
        positive(
            file,
            text,
            x.fuse_s,
            format!("id: \"{}\"", x.id),
            "fuse must be positive",
        )?;
    }
    positive(
        file,
        text,
        g.throw.speed,
        format!("speed: {}", g.throw.speed),
        "throw speed must be positive",
    )?;
    positive(
        file,
        text,
        g.physics.integration_hz,
        format!("integration_hz: {}", g.physics.integration_hz),
        "integration rate must be positive",
    )?;
    unit_interval(
        file,
        text,
        g.physics.restitution,
        format!("restitution: {}", g.physics.restitution),
        "restitution must be within 0..=1",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- hitboxes

#[derive(Deserialize)]
pub struct Capsule {
    pub name: String,
    pub a: Vec<f64>,
    pub b: Vec<f64>,
    pub radius: f64,
}

#[derive(Deserialize)]
pub struct Zone {
    pub name: String,
    pub factor: f64,
}

#[derive(Deserialize)]
pub struct BodyPenetration {
    pub chest_abdomen_pelvis: f64,
    pub other: f64,
}

#[derive(Deserialize)]
pub struct Hitboxes {
    pub stand: Vec<Capsule>,
    pub crouch: Vec<Capsule>,
    pub zones: Vec<Zone>,
    pub body_penetration_mm: BodyPenetration,
}

fn validate_hitboxes(file: &str, text: &str, h: &Hitboxes) -> Result<(), DataError> {
    for (pose, capsules) in [("stand", &h.stand), ("crouch", &h.crouch)] {
        require(
            file,
            text,
            capsules.len() == 15,
            format!("{}: [", pose),
            "each pose must have 15 capsules",
        )?;
        let names: Vec<&str> = capsules.iter().map(|c| c.name.as_str()).collect();
        unique_ids(file, text, &names)?;
        for c in capsules {
            positive(
                file,
                text,
                c.radius,
                format!("name: \"{}\"", c.name),
                "capsule radius must be positive",
            )?;
        }
    }
    for z in &h.zones {
        positive(
            file,
            text,
            z.factor,
            format!("name: \"{}\"", z.name),
            "zone factor must be positive",
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- quality

#[derive(Deserialize)]
pub struct DynamicResolution {
    pub on: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Deserialize)]
pub struct ReflectionProbes {
    pub count: u32,
    pub filtering: Option<String>,
}

#[derive(Deserialize)]
pub struct SunShadow {
    pub size: u32,
    pub cascades: u32,
    pub extent: f64,
}

#[derive(Deserialize)]
pub struct FlashlightShadows {
    pub count: u32,
    pub size: Option<u32>,
}

#[derive(Deserialize)]
pub struct Bloom {
    pub on: bool,
    pub mips: Option<u32>,
}

#[derive(Deserialize)]
pub struct GpuBudget {
    pub shadows_prepass: Option<f64>,
    pub world: f64,
    pub characters: f64,
    pub transparent: f64,
    pub anti_aliasing: f64,
    pub exposure_bloom_tonemapping: f64,
    pub lens_output: f64,
    pub ui: f64,
}

#[derive(Deserialize)]
pub struct CpuBudget {
    pub client_main: f64,
    pub render_thread: f64,
    pub server_tick: f64,
    pub audio_block: f64,
}

#[derive(Deserialize)]
pub struct QualityLevel {
    pub id: String,
    pub render_scale: f64,
    pub dynamic_resolution: DynamicResolution,
    pub world_material: String,
    pub texture_directory: u32,
    pub anisotropic_filtering: u32,
    pub lightmap_files: String,
    pub lightmap_filtering: String,
    pub normal_maps: bool,
    pub reflection_probes: ReflectionProbes,
    pub probe_volume_characters: String,
    pub sun_shadow_on_characters: bool,
    pub sun_shadow_map: Option<SunShadow>,
    pub shadow_filter: Option<String>,
    pub flashlight_shadows: FlashlightShadows,
    pub muzzle_flash_lights: u32,
    pub anti_aliasing: String,
    pub ambient_occlusion: String,
    pub bloom: Bloom,
    pub motion_blur: bool,
    pub lens_effects: Vec<String>,
    pub particle_count_factor: f64,
    pub bullet_holes: u32,
    pub ragdolls: u32,
    pub lod_distances: Vec<f64>,
    pub max_frame_latency: u32,
    pub gpu_memory_gb: f64,
    pub frame_budget_ms: f64,
    pub gpu_budget_ms: Option<GpuBudget>,
    pub cpu_budget_ms: Option<CpuBudget>,
}

fn validate_quality(file: &str, text: &str, levels: &[QualityLevel]) -> Result<(), DataError> {
    let ids: Vec<&str> = levels.iter().map(|l| l.id.as_str()).collect();
    let expected = ["very_low", "low", "medium", "high", "ultra"];
    require(
        file,
        text,
        ids == expected,
        format!("id: \"{}\"", ids[0]),
        "quality levels must be very_low, low, medium, high, ultra in order",
    )?;
    for l in levels {
        require(
            file,
            text,
            (0.5..=1.5).contains(&l.render_scale),
            format!("id: \"{}\"", l.id),
            "render_scale must be within 0.5..=1.5",
        )?;
        require(
            file,
            text,
            l.texture_directory > 0,
            format!("id: \"{}\"", l.id),
            "texture directory must be positive",
        )?;
        require(
            file,
            text,
            l.anisotropic_filtering >= 1,
            format!("id: \"{}\"", l.id),
            "anisotropic filtering must be at least 1",
        )?;
        require(
            file,
            text,
            l.lod_distances.len() == 2 && l.lod_distances[0] < l.lod_distances[1],
            format!("id: \"{}\"", l.id),
            "lod distances must be two increasing values",
        )?;
        positive(
            file,
            text,
            l.gpu_memory_gb,
            format!("gpu_memory_gb: {}", l.gpu_memory_gb),
            "gpu memory budget must be positive",
        )?;
        if let (Some(min), Some(max)) = (l.dynamic_resolution.min, l.dynamic_resolution.max) {
            require(
                file,
                text,
                min <= max,
                format!("id: \"{}\"", l.id),
                "dynamic resolution max must be at least min",
            )?;
        }
        if let Some(b) = &l.gpu_budget_ms {
            for (name, value) in [
                ("world", b.world),
                ("characters", b.characters),
                ("transparent", b.transparent),
                ("anti_aliasing", b.anti_aliasing),
                ("exposure_bloom_tonemapping", b.exposure_bloom_tonemapping),
                ("lens_output", b.lens_output),
                ("ui", b.ui),
            ] {
                positive(
                    file,
                    text,
                    value,
                    format!("{}: {}", name, value),
                    &format!("gpu budget {} must be positive", name),
                )?;
            }
        }
        if let Some(c) = &l.cpu_budget_ms {
            for (name, value) in [
                ("client_main", c.client_main),
                ("render_thread", c.render_thread),
                ("server_tick", c.server_tick),
                ("audio_block", c.audio_block),
            ] {
                positive(
                    file,
                    text,
                    value,
                    format!("{}: {}", name, value),
                    &format!("cpu budget {} must be positive", name),
                )?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- lens

#[derive(Deserialize)]
pub struct Lens {
    pub default_fov_deg: f64,
    pub fov_min_deg: f64,
    pub fov_max_deg: f64,
    pub colour_fringe_offset: f64,
    pub sharpening: LensSharpening,
    pub chroma_blocks: u32,
    pub grain: LensGrain,
    pub dark_crush: LensDarkCrush,
    pub vignette: LensVignette,
    pub zoom: LensZoom,
    pub marker_near_threshold: f64,
}

#[derive(Deserialize)]
pub struct LensSharpening {
    pub neighbour_pixels: f64,
    pub amount: f64,
    pub limit: f64,
}

#[derive(Deserialize)]
pub struct LensGrain {
    pub amplitude: f64,
    pub luma_factor: f64,
    pub texture_size: u32,
    pub offset_hz: f64,
}

#[derive(Deserialize)]
pub struct LensDarkCrush {
    pub amount: f64,
    pub divisor: f64,
}

#[derive(Deserialize)]
pub struct LensVignette {
    pub amount: f64,
    pub start: f64,
    pub end: f64,
}

#[derive(Deserialize)]
pub struct LensZoom {
    pub iron_dot_multiplier: f64,
    pub scope_4x: f64,
    pub scope_6x: f64,
    pub scope_fov_ads_start: f64,
    pub scope_mask_ads_start: f64,
}

fn validate_lens(file: &str, text: &str, l: &Lens) -> Result<(), DataError> {
    require(
        file,
        text,
        l.fov_min_deg <= l.default_fov_deg && l.default_fov_deg <= l.fov_max_deg,
        format!("default_fov_deg: {}", l.default_fov_deg),
        "default fov must be within the fov range",
    )?;
    positive(
        file,
        text,
        l.fov_min_deg,
        format!("fov_min_deg: {}", l.fov_min_deg),
        "fov range must be positive",
    )?;
    require(
        file,
        text,
        l.chroma_blocks > 0,
        format!("chroma_blocks: {}", l.chroma_blocks),
        "chroma blocks must be positive",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- materials

#[derive(Deserialize)]
pub struct Material {
    pub id: String,
    pub texture_set: Option<String>,
    pub surface_id: Option<String>,
    pub tint: Vec<f64>,
    pub roughness_factor: f64,
    pub cutout: bool,
    pub double_sided: bool,
    pub emissive_strength: f64,
    pub lightmap_exposure: Option<f64>,
    pub block_divisor: Option<f64>,
    pub block_tint_variation: Option<f64>,
    pub opacity: Option<f64>,
    pub offset_above_surface: Option<f64>,
    pub variants_per_effect: Option<u32>,
}

fn validate_materials(file: &str, text: &str, materials: &[Material]) -> Result<(), DataError> {
    let ids: Vec<&str> = materials.iter().map(|m| m.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    for m in materials {
        non_negative(
            file,
            text,
            m.roughness_factor,
            format!("roughness_factor: {}", m.roughness_factor),
            "roughness factor must be non-negative",
        )?;
        non_negative(
            file,
            text,
            m.emissive_strength,
            format!("emissive_strength: {}", m.emissive_strength),
            "emissive strength must be non-negative",
        )?;
        if let Some(o) = m.opacity {
            unit_interval(
                file,
                text,
                o,
                format!("opacity: {}", o),
                "opacity must be within 0..=1",
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- animation

#[derive(Deserialize)]
pub struct ClipEvent(pub String, pub f64);

#[derive(Deserialize)]
pub struct BodyClip {
    pub id: String,
    pub length_s: f64,
    #[serde(rename = "loop")]
    pub looping: bool,
    pub additive: Option<bool>,
    pub events: Vec<ClipEvent>,
}

#[derive(Deserialize)]
pub struct WeaponActions {
    pub draw_events: Vec<ClipEvent>,
    pub holster_events: Vec<ClipEvent>,
    pub reload_events: Vec<String>,
    pub panicked_fumble: f64,
    pub mag_check_events: Vec<ClipEvent>,
    pub fire_cycle_events: Vec<ClipEvent>,
    pub shell_insert_events: Vec<ClipEvent>,
    pub melee_events: Vec<ClipEvent>,
    pub throw_events: Vec<ClipEvent>,
    pub click_events: Vec<ClipEvent>,
}

#[derive(Deserialize)]
pub struct ZombieClip {
    pub id: String,
    pub length_s: f64,
    #[serde(rename = "loop")]
    pub looping: bool,
}

#[derive(Deserialize)]
pub struct Anims {
    pub skeleton: String,
    pub fps: f64,
    pub body_clips: Vec<BodyClip>,
    pub weapon_actions: WeaponActions,
    pub zombie_clips: Vec<ZombieClip>,
    pub characters: Vec<String>,
}

fn validate_anims(file: &str, text: &str, a: &Anims) -> Result<(), DataError> {
    require(
        file,
        text,
        a.fps == 30.0,
        format!("fps: {}", a.fps),
        "animation clips are 30 fps",
    )?;
    for c in a
        .body_clips
        .iter()
        .map(|c| (c.length_s, c.events.as_slice()))
        .chain(a.zombie_clips.iter().map(|c| (c.length_s, [].as_slice())))
    {
        positive(
            file,
            text,
            c.0,
            format!("length_s: {}", c.0),
            "clip length must be positive",
        )?;
        for e in c.1 {
            unit_interval(
                file,
                text,
                e.1,
                format!("length_s: {}", c.0),
                "event fraction must be within 0..=1",
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- sounds

#[derive(Deserialize)]
pub struct SoundLayers {
    pub body: SoundFade,
    pub mech: SoundMech,
    pub tail_variants: u32,
    pub distant: SoundFade,
    pub variations_per_layer: u32,
    pub pitch_variation: f64,
}

#[derive(Deserialize)]
pub struct SoundFade {
    pub fade_start_m: f64,
    pub fade_end_m: f64,
}

#[derive(Deserialize)]
pub struct SoundMech {
    pub range_m: f64,
}

#[derive(Deserialize)]
pub struct Loudness {
    pub event: String,
    pub db: f64,
    pub bot_radius_m: Option<f64>,
}

#[derive(Deserialize)]
pub struct EventGroup {
    pub group: String,
    pub ids: Vec<String>,
    pub variations: u32,
}

#[derive(Deserialize)]
pub struct Wind {
    #[serde(rename = "loop")]
    pub looping: bool,
    pub silent_below_deg_per_s: f64,
    pub full_at_deg_per_s: f64,
}

#[derive(Deserialize)]
pub struct Sounds {
    pub layers: SoundLayers,
    pub loudness: Vec<Loudness>,
    pub events: Vec<EventGroup>,
    pub wind: Wind,
    pub crack_speed_threshold: f64,
}

fn validate_sounds(file: &str, text: &str, s: &Sounds) -> Result<(), DataError> {
    require(
        file,
        text,
        s.layers.tail_variants >= 1,
        format!("tail_variants: {}", s.layers.tail_variants),
        "tail variants must be at least 1",
    )?;
    require(
        file,
        text,
        s.layers.variations_per_layer >= 1,
        format!("variations_per_layer: {}", s.layers.variations_per_layer),
        "variations per layer must be at least 1",
    )?;
    for f in [&s.layers.body, &s.layers.distant] {
        require(
            file,
            text,
            f.fade_start_m < f.fade_end_m,
            format!("fade_start_m: {}", f.fade_start_m),
            "fade end must be beyond fade start",
        )?;
    }
    for l in &s.loudness {
        if let Some(r) = l.bot_radius_m {
            positive(
                file,
                text,
                r,
                format!("event: \"{}\"", l.event),
                "bot hearing radius must be positive",
            )?;
        }
    }
    for g in &s.events {
        require(
            file,
            text,
            g.variations >= 1,
            format!("group: \"{}\"", g.group),
            "event group needs at least one variation",
        )?;
        require(
            file,
            text,
            !g.ids.is_empty(),
            format!("group: \"{}\"", g.group),
            "event group needs at least one id",
        )?;
    }
    require(
        file,
        text,
        s.wind.silent_below_deg_per_s < s.wind.full_at_deg_per_s,
        format!("silent_below_deg_per_s: {}", s.wind.silent_below_deg_per_s),
        "wind full speed must be beyond the silent speed",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- bots

#[derive(Deserialize)]
pub struct BotDifficulty {
    pub id: String,
    pub reaction_ms: f64,
    pub reaction_sd_fraction: f64,
    pub reaction_min_fraction: f64,
    pub sigma_start_deg: f64,
    pub sigma_min_deg: f64,
    pub settle_s: f64,
    pub max_turn_deg_per_s: f64,
    pub detect: f64,
    pub hearing: f64,
    pub head: f64,
    pub grenade: f64,
    pub prefire: f64,
    pub lean_and_corner: bool,
    pub take_cover: String,
}

#[derive(Deserialize)]
pub struct ModeWeight {
    pub mode: String,
    pub weight: f64,
}

#[derive(Deserialize)]
pub struct WeaponWeight {
    pub weapon: String,
    pub weight: f64,
}

#[derive(Deserialize)]
pub struct Bots {
    pub difficulty: Vec<BotDifficulty>,
    pub mixed_weights: Vec<f64>,
    pub default_level: String,
    pub objective_weights: Vec<ModeWeight>,
    pub primary_weights: Vec<WeaponWeight>,
    pub names: Vec<String>,
    pub bot_fill_range: [i32; 2],
}

fn validate_bots(file: &str, text: &str, b: &Bots) -> Result<(), DataError> {
    require(
        file,
        text,
        b.difficulty.len() == 4,
        format!("id: \"{}\"", b.difficulty[0].id),
        "there must be four bot difficulty levels",
    )?;
    let ids: Vec<&str> = b.difficulty.iter().map(|d| d.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    require(
        file,
        text,
        ids.contains(&b.default_level.as_str()),
        format!("default_level: \"{}\"", b.default_level),
        "default_level must be one of the difficulty ids",
    )?;
    let sum: f64 = b.mixed_weights.iter().sum();
    require(
        file,
        text,
        (sum - 100.0).abs() < 1e-9,
        format!("mixed_weights: [{}]", b.mixed_weights[0]),
        "mixed weights must sum to 100",
    )?;
    for d in &b.difficulty {
        unit_interval(
            file,
            text,
            d.head,
            format!("id: \"{}\"", d.id),
            "head chance must be within 0..=1",
        )?;
        unit_interval(
            file,
            text,
            d.grenade,
            format!("id: \"{}\"", d.id),
            "grenade chance must be within 0..=1",
        )?;
        unit_interval(
            file,
            text,
            d.prefire,
            format!("id: \"{}\"", d.id),
            "prefire chance must be within 0..=1",
        )?;
        positive(
            file,
            text,
            d.reaction_ms,
            format!("reaction_ms: {}", d.reaction_ms),
            "reaction time must be positive",
        )?;
    }
    require(
        file,
        text,
        b.names.len() == 64,
        "names: [",
        "there must be 64 bot names",
    )?;
    let mut sorted = b.names.clone();
    sorted.sort();
    let dup = sorted.windows(2).any(|w| w[0] == w[1]);
    require(file, text, !dup, "names: [", "bot names must be unique")?;
    require(
        file,
        text,
        b.bot_fill_range[0] <= b.bot_fill_range[1],
        format!(
            "bot_fill_range: [{}, {}]",
            b.bot_fill_range[0], b.bot_fill_range[1]
        ),
        "bot fill range must not be inverted",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- modes

#[derive(Deserialize)]
pub struct Mode {
    pub id: String,
    pub teams: u32,
    pub default_players: u32,
    pub max_players: u32,
    pub win_kills: Option<u32>,
    pub win_level: Option<u32>,
    pub win_rounds: Option<u32>,
    pub time_limit_s: Option<f64>,
    pub round_time_s: Option<f64>,
    pub respawn_s: Option<f64>,
    pub spawn_protection_s: f64,
    pub loadout: String,
    pub friendly_fire: Option<bool>,
    pub regeneration: bool,
}

#[derive(Deserialize)]
pub struct ModesPhases {
    pub waiting_extra_s: f64,
    pub freeze_start_s: f64,
    pub freeze_bomb_s: f64,
    pub freeze_bomb_first_last_round_s: f64,
    pub round_end_s: f64,
    pub match_end_s: f64,
}

#[derive(Deserialize)]
pub struct ModesDraw {
    pub tdm_equal_score_at_limit: String,
    pub ffa_gun_winner: String,
}

#[derive(Deserialize)]
pub struct ModesSpawn {
    pub tdm_swap_min_enemies: u32,
    pub tdm_swap_cooldown_s: f64,
    pub score_distance_cap_m: f64,
    pub recent_use_window_s: f64,
    pub random_jitter_max: f64,
}

#[derive(Deserialize)]
pub struct GunGameLevel {
    pub level: u32,
    pub weapon: String,
    pub kills: u32,
}

#[derive(Deserialize)]
pub struct GunGame {
    pub knife_kill_moves_attacker_up: bool,
    pub knife_kill_moves_victim_down_min: u32,
    pub new_weapon_delay_s: f64,
}

#[derive(Deserialize)]
pub struct BombBeep {
    pub above_remaining_s: Option<f64>,
    pub interval_s: f64,
}

#[derive(Deserialize)]
pub struct Bomb {
    pub attack_rounds: [u32; 2],
    pub defence_rounds: [u32; 2],
    pub deciding_round: u32,
    pub first_to_rounds: u32,
    pub bomb_drop_hold_s: f64,
    pub bomb_pickup_radius_m: f64,
    pub plant_hold_s: f64,
    pub fuse_s: f64,
    pub defuse_hold_s: f64,
    pub defuse_radius_m: f64,
    pub explosion_damage: f64,
    pub explosion_radius: f64,
    pub explosion_falloff_radius: f64,
    pub beeps: Vec<BombBeep>,
    pub dead_player_switch: String,
}

#[derive(Deserialize)]
pub struct Scoring {
    pub kill: u32,
    pub own_death: u32,
    pub suicide_kill_penalty: u32,
    pub team_kill_penalty: u32,
}

#[derive(Deserialize)]
pub struct Modes {
    pub modes: Vec<Mode>,
    pub phases: ModesPhases,
    pub draw: ModesDraw,
    pub spawn: ModesSpawn,
    pub gun_game_levels: Vec<GunGameLevel>,
    pub gun_game: GunGame,
    pub bomb: Bomb,
    pub scoring: Scoring,
    pub join_during_live_respawn: bool,
    pub no_human_reset_s: f64,
}

fn validate_modes(file: &str, text: &str, m: &Modes) -> Result<(), DataError> {
    let ids: Vec<&str> = m.modes.iter().map(|x| x.id.as_str()).collect();
    let expected = ["tdm", "ffa", "gun", "bomb"];
    require(
        file,
        text,
        ids == expected,
        format!("id: \"{}\"", ids[0]),
        "modes must be tdm, ffa, gun and bomb in order",
    )?;
    for x in &m.modes {
        require(
            file,
            text,
            x.default_players <= x.max_players,
            format!("id: \"{}\"", x.id),
            "default players must be within the player cap",
        )?;
        non_negative(
            file,
            text,
            x.spawn_protection_s,
            format!("spawn_protection_s: {}", x.spawn_protection_s),
            "spawn protection must be non-negative",
        )?;
        match x.id.as_str() {
            "tdm" | "ffa" => require(
                file,
                text,
                x.win_kills.unwrap_or(0) > 0,
                format!("id: \"{}\"", x.id),
                "kill modes need a positive win_kills",
            )?,
            "gun" => require(
                file,
                text,
                x.win_level.unwrap_or(0) > 0,
                format!("id: \"{}\"", x.id),
                "gun game needs a positive win_level",
            )?,
            _ => require(
                file,
                text,
                x.win_rounds.unwrap_or(0) > 0,
                format!("id: \"{}\"", x.id),
                "bomb needs a positive win_rounds",
            )?,
        }
    }
    require(
        file,
        text,
        m.gun_game_levels.len() == 11,
        "gun_game_levels: [",
        "gun game must have 11 levels",
    )?;
    for (i, l) in m.gun_game_levels.iter().enumerate() {
        require(
            file,
            text,
            l.level as usize == i + 1,
            format!("level: {}", l.level),
            "gun game levels must be numbered 1..=11 in order",
        )?;
        require(
            file,
            text,
            l.kills > 0,
            format!("level: {}", l.level),
            "kills per level must be positive",
        )?;
    }
    positive(
        file,
        text,
        m.bomb.fuse_s,
        format!("fuse_s: {}", m.bomb.fuse_s),
        "bomb fuse must be positive",
    )?;
    positive(
        file,
        text,
        m.bomb.plant_hold_s,
        format!("plant_hold_s: {}", m.bomb.plant_hold_s),
        "plant hold must be positive",
    )?;
    positive(
        file,
        text,
        m.bomb.defuse_hold_s,
        format!("defuse_hold_s: {}", m.bomb.defuse_hold_s),
        "defuse hold must be positive",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- zombies

#[derive(Deserialize)]
pub struct ZombiesMatch {
    pub players_min: u32,
    pub players_max: u32,
    pub all_on_team: String,
    pub bot_fill_default: u32,
    pub bot_fill_max: u32,
    pub break_between_rounds_s: f64,
    pub first_round_delay_s: f64,
    pub dead_return_weapon: String,
    pub dead_return_points_floor: f64,
}

#[derive(Deserialize)]
pub struct ZombiesWaves {
    pub enemies_base: f64,
    pub enemies_linear: f64,
    pub enemies_quadratic: f64,
    pub enemies_player_factor_base: f64,
    pub enemies_player_factor_per_player: f64,
    pub alive_at_once_base: f64,
    pub alive_at_once_per_round: f64,
    pub alive_at_once_per_player: f64,
    pub alive_at_once_max: f64,
    pub spawn_interval_base_s: f64,
    pub spawn_interval_decay: f64,
    pub spawn_interval_min_s: f64,
    pub health_base: f64,
    pub health_per_round: f64,
    pub health_late_base: f64,
    pub health_late_growth: f64,
    pub health_late_max: f64,
    pub brute_every_rounds: u32,
    pub brute_count_fraction: f64,
    pub brute_health_multiplier: f64,
    pub despawn_distance_m: f64,
    pub despawn_time_s: f64,
    pub spawn_exclusion_radius_m: f64,
}

#[derive(Deserialize)]
pub struct Share {
    pub max_round: Option<u32>,
    pub share: f64,
}

#[derive(Deserialize)]
pub struct ZombieKind {
    pub id: String,
    pub speed: f64,
    pub charge_speed: Option<f64>,
    pub shares: Option<Vec<Share>>,
}

#[derive(Deserialize)]
pub struct ZombieCapsule {
    pub radius: f64,
    pub height: f64,
}

#[derive(Deserialize)]
pub struct ZombieBehaviour {
    pub decisions_every_ticks: u32,
    pub attack_range_m: f64,
    pub attack_front_deg: f64,
    pub attack_hit_delay_s: f64,
    pub attack_hit_range_m: f64,
    pub attack_next_s: f64,
    pub stagger_duration_s: f64,
    pub stagger_health_fraction: f64,
    pub stagger_cooldown_s: f64,
    pub target_change_closer_fraction: f64,
    pub retarget_move_m: f64,
    pub body_removed_s: f64,
    pub capsule: ZombieCapsule,
    pub head_sphere_radius: f64,
    pub head_factor: f64,
    pub body_capsule_radius: f64,
    pub body_factor: f64,
}

#[derive(Deserialize)]
pub struct ZombieDamage {
    pub walker: f64,
    pub jogger: f64,
    pub sprinter: f64,
    pub brute: f64,
}

#[derive(Deserialize)]
pub struct BruteCharge {
    pub from_m: f64,
    pub to_m: f64,
    pub duration_s: f64,
    pub knockback_m: f64,
}

#[derive(Deserialize)]
pub struct BruteSlam {
    pub range_m: f64,
    pub damage: f64,
    pub radius_m: f64,
}

#[derive(Deserialize)]
pub struct ZombieMelee {
    pub knife: f64,
    pub butt: f64,
}

#[derive(Deserialize)]
pub struct ZombiePoints {
    pub start: f64,
    pub hit_not_kill: f64,
    pub kill_body: f64,
    pub kill_head: f64,
    pub kill_melee: f64,
    pub kill_explosion: f64,
    pub brute_kill_killer: f64,
    pub brute_kill_others: f64,
    pub board_placed: f64,
    pub board_placed_per_round_max: f64,
    pub revive: f64,
    pub own_down_fraction: f64,
}

#[derive(Deserialize)]
pub struct WallWeaponPrice {
    pub weapon: String,
    pub price: f64,
}

#[derive(Deserialize)]
pub struct ZombiePurchases {
    pub wall_weapons: Vec<WallWeaponPrice>,
    pub ammo_at_carried_fraction: f64,
    pub ammo_crate: f64,
    pub ammo_crate_improved: f64,
    pub medical_station: f64,
    pub medical_station_max_health: f64,
    pub workbench: f64,
    pub workbench_damage_multiplier: f64,
    pub workbench_magazine_bonus: f64,
    pub power_switch_hold_s: f64,
    pub window_board_hold_s: f64,
    pub window_boards_max: u32,
    pub prompt_radius_m: f64,
    pub prompt_front_deg: f64,
}

#[derive(Deserialize)]
pub struct ZombieInventory {
    pub firearms_max: u32,
    pub start_weapon: String,
    pub start_spares: u32,
    pub start_grenades: u32,
}

#[derive(Deserialize)]
pub struct ZombieDown {
    pub bleed_out_s: f64,
    pub revive_hold_s: f64,
    pub revive_radius_m: f64,
    pub revive_health: f64,
    pub self_revive_s: f64,
    pub downed_p9_rounds: u32,
}

#[derive(Deserialize)]
pub struct Zombies {
    #[serde(rename = "match")]
    pub match_rules: ZombiesMatch,
    pub waves: ZombiesWaves,
    pub kinds: Vec<ZombieKind>,
    pub behaviour: ZombieBehaviour,
    pub damage: ZombieDamage,
    pub brute_charge: BruteCharge,
    pub brute_slam: BruteSlam,
    pub melee: ZombieMelee,
    pub points: ZombiePoints,
    pub purchases: ZombiePurchases,
    pub inventory: ZombieInventory,
    pub grenades_per_round: u32,
    pub grenades_max: u32,
    pub down: ZombieDown,
}

fn validate_zombies(file: &str, text: &str, z: &Zombies) -> Result<(), DataError> {
    require(
        file,
        text,
        z.match_rules.players_min <= z.match_rules.players_max,
        format!("players_min: {}", z.match_rules.players_min),
        "player range must not be inverted",
    )?;
    require(
        file,
        text,
        z.match_rules.bot_fill_default <= z.match_rules.bot_fill_max,
        format!("bot_fill_default: {}", z.match_rules.bot_fill_default),
        "bot fill default must be within the fill max",
    )?;
    for k in &z.kinds {
        positive(
            file,
            text,
            k.speed,
            format!("speed: {}", k.speed),
            "kind speed must be positive",
        )?;
        if let Some(shares) = &k.shares {
            for s in shares {
                unit_interval(
                    file,
                    text,
                    s.share,
                    format!("id: \"{}\"", k.id),
                    "share must be within 0..=1",
                )?;
            }
        }
    }
    // SPEC.md 11.2: the share table is per round — each round column across the
    // selectable kinds must sum to 1 (brutes are extra, not selected by shares).
    {
        let mut column_sums: Vec<f64> = Vec::new();
        for k in &z.kinds {
            if let Some(shares) = &k.shares {
                for (i, s) in shares.iter().enumerate() {
                    while column_sums.len() <= i {
                        column_sums.push(0.0);
                    }
                    column_sums[i] += s.share;
                }
            }
        }
        for (i, sum) in column_sums.iter().enumerate() {
            require(
                file,
                text,
                (sum - 1.0).abs() < 1e-9,
                format!("share column {}", i + 1),
                "each round's kind shares must sum to 1",
            )?;
        }
    }
    for (name, value) in [
        ("walker", z.damage.walker),
        ("jogger", z.damage.jogger),
        ("sprinter", z.damage.sprinter),
        ("brute", z.damage.brute),
    ] {
        positive(
            file,
            text,
            value,
            format!("{}: {}", name, value),
            &format!("damage.{} must be positive", name),
        )?;
    }
    require(
        file,
        text,
        z.brute_charge.from_m < z.brute_charge.to_m,
        format!("from_m: {}", z.brute_charge.from_m),
        "charge range must not be inverted",
    )?;
    for w in &z.purchases.wall_weapons {
        positive(
            file,
            text,
            w.price,
            format!("price: {}", w.price),
            "wall weapon price must be positive",
        )?;
    }
    positive(
        file,
        text,
        z.down.revive_health,
        format!("revive_health: {}", z.down.revive_health),
        "revive health must be positive",
    )?;
    Ok(())
}

// ---------------------------------------------------------------- map layouts

#[derive(Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub x: Vec<f64>,
    pub z: Vec<f64>,
    pub y: Vec<f64>,
    pub floor: String,
    pub wall: String,
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
pub struct Door {
    pub id: String,
    pub a: String,
    pub b: String,
    pub axis: String,
    pub wall: f64,
    pub at: f64,
    pub y: f64,
    pub width: f64,
    pub kind: String,
    pub cost: Option<f64>,
}

#[derive(Deserialize)]
pub struct Cover {
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    pub prop: String,
}

#[derive(Deserialize)]
pub struct Platform {
    pub room: String,
    pub kind: String,
    pub material: String,
    pub thickness: Option<f64>,
    pub steps: Option<u32>,
    pub x: Vec<f64>,
    pub z: Vec<f64>,
    pub y: ron::Value,
    pub foot_z: Option<f64>,
    pub head_z: Option<f64>,
    pub notes: Option<String>,
}

#[derive(Deserialize)]
pub struct Stair {
    pub room: String,
    pub material: String,
    pub lower_x: Vec<f64>,
    pub lower_z: Vec<f64>,
    pub lower_steps: u32,
    pub landing_y: f64,
    pub landing_z: Vec<f64>,
    pub upper_x: Vec<f64>,
    pub upper_z: Vec<f64>,
    pub upper_steps: u32,
    pub slab_y: f64,
    pub slab_z: Vec<f64>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub id: String,
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub kind: String,
}

#[derive(Deserialize)]
pub struct GameObject {
    pub id: String,
    pub room: String,
    pub x: f64,
    pub z: f64,
    pub kind: String,
    pub payload: Option<String>,
}

#[derive(Deserialize)]
pub struct Backstop {
    pub z: f64,
    pub material: String,
    pub thickness: f64,
}

#[derive(Deserialize)]
pub struct RangeSpawn {
    pub pos: Vec<f64>,
    pub yaw_toward: String,
}

#[derive(Deserialize)]
pub struct WeaponRacks {
    pub wall: String,
    pub z: Vec<f64>,
    pub every_weapon: bool,
    pub infinite_spares: bool,
}

#[derive(Deserialize)]
pub struct StaticTargets {
    pub size: Vec<f64>,
    pub zs: Vec<f64>,
    pub xs: Vec<f64>,
    pub rise_after_s: f64,
}

#[derive(Deserialize)]
pub struct MovingTarget {
    pub z: f64,
    pub x_range: Vec<f64>,
    pub speed: f64,
}

#[derive(Deserialize)]
pub struct PenetrationWall {
    pub z: f64,
    pub xs: Vec<f64>,
    pub materials: Vec<String>,
    pub target_behind_m: f64,
}

#[derive(Deserialize)]
pub struct GrenadePit {
    pub x: Vec<f64>,
    pub z: Vec<f64>,
    pub wall_height: f64,
    pub respawn_s: f64,
    pub one_of_each: bool,
}

#[derive(Deserialize)]
pub struct Tutorial {
    pub vault_block: VaultBlock,
}

#[derive(Deserialize)]
pub struct VaultBlock {
    pub material: String,
    pub size: Vec<f64>,
    pub x: f64,
    pub z: f64,
}

#[derive(Deserialize)]
pub struct SurfacePanels {
    pub thickness_mm: f64,
    pub one_of_every: bool,
}

#[derive(Deserialize)]
pub struct Layout {
    pub id: String,
    pub rooms: Vec<Room>,
    pub doors: Vec<Door>,
    #[serde(default)]
    pub cover: Vec<Cover>,
    #[serde(default)]
    pub platforms: Vec<Platform>,
    #[serde(default)]
    pub stairs: Vec<Stair>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub objects: Vec<GameObject>,
    pub facade: Option<ron::Value>,
    pub markers: Option<ron::Value>,
    pub backstop: Option<Backstop>,
    pub spawn: Option<RangeSpawn>,
    pub weapon_racks: Option<WeaponRacks>,
    pub static_targets: Option<StaticTargets>,
    pub moving_target: Option<MovingTarget>,
    pub penetration_wall: Option<PenetrationWall>,
    pub grenade_pit: Option<GrenadePit>,
    pub tutorial: Option<Tutorial>,
    pub ramps_deg: Option<Vec<f64>>,
    pub steps_m: Option<Vec<f64>>,
    pub vault_blocks_m: Option<Vec<f64>>,
    pub door_types: Option<Vec<String>>,
    pub surface_panels: Option<SurfacePanels>,
    pub two_storey_stair: Option<bool>,
}

fn validate_layout(file: &str, text: &str, l: &Layout) -> Result<(), DataError> {
    require(
        file,
        text,
        !l.rooms.is_empty(),
        format!("id: \"{}\"", l.id),
        "a layout needs at least one room",
    )?;
    let ids: Vec<&str> = l.rooms.iter().map(|r| r.id.as_str()).collect();
    unique_ids(file, text, &ids)?;
    for r in &l.rooms {
        require(
            file,
            text,
            r.x[0] < r.x[1] && r.z[0] < r.z[1],
            format!("id: \"{}\"", r.id),
            "room bounds must not be inverted",
        )?;
        require(
            file,
            text,
            r.y[0] < r.y[1],
            format!("id: \"{}\"", r.id),
            "room height range must not be inverted",
        )?;
    }
    for d in &l.doors {
        require(
            file,
            text,
            ids.contains(&d.a.as_str()),
            format!("id: \"{}\"", d.id),
            "door endpoint a must be a room",
        )?;
        require(
            file,
            text,
            ids.contains(&d.b.as_str()),
            format!("id: \"{}\"", d.id),
            "door endpoint b must be a room",
        )?;
        require(
            file,
            text,
            d.a != d.b,
            format!("id: \"{}\"", d.id),
            "a door must connect two different rooms",
        )?;
        positive(
            file,
            text,
            d.width,
            format!("width: {}", d.width),
            "door width must be positive",
        )?;
        if let Some(cost) = d.cost {
            non_negative(
                file,
                text,
                cost,
                format!("cost: {}", cost),
                "door cost must be non-negative",
            )?;
        }
    }
    for c in &l.cover {
        require(
            file,
            text,
            ids.contains(&c.room.as_str()),
            format!("prop: \"{}\"", c.prop),
            "cover must sit in a room",
        )?;
        require(
            file,
            text,
            c.w > 0.0 && c.d > 0.0 && c.h > 0.0,
            format!("prop: \"{}\"", c.prop),
            "cover dimensions must be positive",
        )?;
    }
    for p in &l.platforms {
        require(
            file,
            text,
            ids.contains(&p.room.as_str()),
            format!("room: \"{}\"", p.room),
            "platform must sit in a room",
        )?;
    }
    for s in &l.stairs {
        require(
            file,
            text,
            ids.contains(&s.room.as_str()),
            format!("room: \"{}\"", s.room),
            "stair must sit in a room",
        )?;
    }
    for e in l
        .entries
        .iter()
        .map(|e| &e.room)
        .chain(l.objects.iter().map(|o| &o.room))
    {
        require(
            file,
            text,
            ids.contains(&e.as_str()),
            format!("\"{}\"", e),
            "reference must name a room",
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- aggregate load

/// Every data file, parsed and validated (2.3).
pub struct AllData {
    pub player: Player,
    pub camera: Camera,
    pub weapons: Vec<Weapon>,
    pub surfaces: Vec<Surface>,
    pub grenades: Grenades,
    pub hitboxes: Hitboxes,
    pub quality: Vec<QualityLevel>,
    pub lens: Lens,
    pub materials: Vec<Material>,
    pub anims: Anims,
    pub sounds: Sounds,
    pub bots: Bots,
    pub modes: Modes,
    pub zombies: Zombies,
    pub maps: Vec<Layout>,
}

/// One parsed data file. Returned by [`parse_file`].
pub enum Section {
    Player(Player),
    Camera(Camera),
    Weapons(Vec<Weapon>),
    Surfaces(Vec<Surface>),
    Grenades(Grenades),
    Hitboxes(Hitboxes),
    Quality(Vec<QualityLevel>),
    Lens(Lens),
    Materials(Vec<Material>),
    Anims(Anims),
    Sounds(Sounds),
    Bots(Bots),
    Modes(Modes),
    Zombies(Zombies),
    Layout(Layout),
}

/// Parse and validate one file. Used by [`load_all`] and by tests that inject
/// broken ranges.
pub fn parse_file(name: &str, text: &str) -> Result<Section, DataError> {
    match name {
        "player.ron" => {
            let v: Player = parse(name, text)?;
            validate_player(name, text, &v)?;
            Ok(Section::Player(v))
        }
        "camera.ron" => {
            let v: Camera = parse(name, text)?;
            validate_camera(name, text, &v)?;
            Ok(Section::Camera(v))
        }
        "weapons.ron" => {
            let v: Vec<Weapon> = parse(name, text)?;
            validate_weapons(name, text, &v)?;
            Ok(Section::Weapons(v))
        }
        "surfaces.ron" => {
            let v: Vec<Surface> = parse(name, text)?;
            validate_surfaces(name, text, &v)?;
            Ok(Section::Surfaces(v))
        }
        "grenades.ron" => {
            let v: Grenades = parse(name, text)?;
            validate_grenades(name, text, &v)?;
            Ok(Section::Grenades(v))
        }
        "hitboxes.ron" => {
            let v: Hitboxes = parse(name, text)?;
            validate_hitboxes(name, text, &v)?;
            Ok(Section::Hitboxes(v))
        }
        "quality.ron" => {
            let v: Vec<QualityLevel> = parse(name, text)?;
            validate_quality(name, text, &v)?;
            Ok(Section::Quality(v))
        }
        "lens.ron" => {
            let v: Lens = parse(name, text)?;
            validate_lens(name, text, &v)?;
            Ok(Section::Lens(v))
        }
        "materials.ron" => {
            let v: Vec<Material> = parse(name, text)?;
            validate_materials(name, text, &v)?;
            Ok(Section::Materials(v))
        }
        "anims.ron" => {
            let v: Anims = parse(name, text)?;
            validate_anims(name, text, &v)?;
            Ok(Section::Anims(v))
        }
        "sounds.ron" => {
            let v: Sounds = parse(name, text)?;
            validate_sounds(name, text, &v)?;
            Ok(Section::Sounds(v))
        }
        "bots.ron" => {
            let v: Bots = parse(name, text)?;
            validate_bots(name, text, &v)?;
            Ok(Section::Bots(v))
        }
        "modes.ron" => {
            let v: Modes = parse(name, text)?;
            validate_modes(name, text, &v)?;
            Ok(Section::Modes(v))
        }
        "zombies.ron" => {
            let v: Zombies = parse(name, text)?;
            validate_zombies(name, text, &v)?;
            Ok(Section::Zombies(v))
        }
        "depot" | "tower" | "ward" | "range" | "testbox" => {
            let v: Layout = parse(name, text)?;
            validate_layout(name, text, &v)?;
            Ok(Section::Layout(v))
        }
        other => Err(DataError {
            file: "data".to_string(),
            line: 0,
            rule: format!("unknown data file \"{}\"", other),
        }),
    }
}

fn expect_player(s: Section) -> Player {
    match s {
        Section::Player(v) => v,
        _ => unreachable!("wrong section"),
    }
}

/// Parse and validate every data file, then check the cross-file rules. Stops
/// the program on the first problem.
pub fn load_all() -> Result<AllData, DataError> {
    let player = expect_player(parse_file("player.ron", PLAYER_RON)?);
    let camera = match parse_file("camera.ron", CAMERA_RON)? {
        Section::Camera(v) => v,
        _ => unreachable!("wrong section"),
    };
    let weapons = match parse_file("weapons.ron", WEAPONS_RON)? {
        Section::Weapons(v) => v,
        _ => unreachable!("wrong section"),
    };
    let surfaces = match parse_file("surfaces.ron", SURFACES_RON)? {
        Section::Surfaces(v) => v,
        _ => unreachable!("wrong section"),
    };
    let grenades = match parse_file("grenades.ron", GRENADES_RON)? {
        Section::Grenades(v) => v,
        _ => unreachable!("wrong section"),
    };
    let hitboxes = match parse_file("hitboxes.ron", HITBOXES_RON)? {
        Section::Hitboxes(v) => v,
        _ => unreachable!("wrong section"),
    };
    let quality = match parse_file("quality.ron", QUALITY_RON)? {
        Section::Quality(v) => v,
        _ => unreachable!("wrong section"),
    };
    let lens = match parse_file("lens.ron", LENS_RON)? {
        Section::Lens(v) => v,
        _ => unreachable!("wrong section"),
    };
    let materials = match parse_file("materials.ron", MATERIALS_RON)? {
        Section::Materials(v) => v,
        _ => unreachable!("wrong section"),
    };
    let anims = match parse_file("anims.ron", ANIMS_RON)? {
        Section::Anims(v) => v,
        _ => unreachable!("wrong section"),
    };
    let sounds = match parse_file("sounds.ron", SOUNDS_RON)? {
        Section::Sounds(v) => v,
        _ => unreachable!("wrong section"),
    };
    let bots = match parse_file("bots.ron", BOTS_RON)? {
        Section::Bots(v) => v,
        _ => unreachable!("wrong section"),
    };
    let modes = match parse_file("modes.ron", MODES_RON)? {
        Section::Modes(v) => v,
        _ => unreachable!("wrong section"),
    };
    let zombies = match parse_file("zombies.ron", ZOMBIES_RON)? {
        Section::Zombies(v) => v,
        _ => unreachable!("wrong section"),
    };
    let map_files = [
        ("depot", DEPOT_RON),
        ("tower", TOWER_RON),
        ("ward", WARD_RON),
        ("range", RANGE_RON),
        ("testbox", TESTBOX_RON),
    ];
    let mut maps = Vec::new();
    for (name, text) in map_files {
        let layout = match parse_file(name, text)? {
            Section::Layout(v) => v,
            _ => unreachable!("wrong section"),
        };
        maps.push(layout);
    }

    // Cross-file rules.
    let weapon_ids: Vec<&str> = weapons.iter().map(|w| w.id.as_str()).collect();
    for l in &modes.gun_game_levels {
        require(
            "modes.ron",
            MODES_RON,
            weapon_ids.contains(&l.weapon.as_str()) || l.weapon == "knife",
            format!("weapon: \"{}\"", l.weapon),
            "gun game weapons must be weapons.ron ids or knife",
        )?;
    }
    for w in &bots.primary_weights {
        require(
            "bots.ron",
            BOTS_RON,
            weapon_ids.contains(&w.weapon.as_str()),
            format!("weapon: \"{}\"", w.weapon),
            "bot primary weapons must be weapons.ron ids",
        )?;
    }
    for w in &zombies.purchases.wall_weapons {
        require(
            "zombies.ron",
            ZOMBIES_RON,
            weapon_ids.contains(&w.weapon.as_str()),
            format!("weapon: \"{}\"", w.weapon),
            "wall weapons must be weapons.ron ids",
        )?;
    }
    let _ = &surfaces;

    Ok(AllData {
        player,
        camera,
        weapons,
        surfaces,
        grenades,
        hitboxes,
        quality,
        lens,
        materials,
        anims,
        sounds,
        bots,
        modes,
        zombies,
        maps,
    })
}
