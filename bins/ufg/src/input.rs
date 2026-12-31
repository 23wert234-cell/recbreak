//! PLR-01 — input collection (SPEC.md 3.2, 13.4, 13.5).
//!
//! Bindings from 13.5, toggle options resolved on the client before the
//! struct is built (3.2), and the rounding remainder of `look_dx/dy`
//! carried into the next tick (3.2).
#![forbid(unsafe_code)]

use bevy::input::mouse::{AccumulatedMouseMotion, MouseMotion};
use bevy::prelude::*;
use ufg_core::input::{Buttons, PlayerInput};

/// SPEC.md 13.4: degrees = counts × 0.022 × sensitivity.
pub const DEGREES_PER_COUNT: f32 = 0.022;
/// The unit of `look_dx/dy`: 0.005 degrees (3.2).
pub const UNIT_DEG: f32 = 0.005;
/// Units per raw count at sensitivity 1.0: 0.022 / 0.005.
pub const UNITS_PER_COUNT: f32 = DEGREES_PER_COUNT / UNIT_DEG;

/// One tick of raw device state, before quantisation.
#[derive(Clone, Copy, Debug, Default)]
pub struct RawInput {
    /// Movement from WASD: right positive, forward positive.
    pub move_x: i8,
    pub move_y: i8,
    /// Raw mouse counts this tick (pixels).
    pub mouse_counts: [f32; 2],
    /// Level state of the held keys and buttons (3.2: level, not edges).
    pub held: Buttons,
    /// Weapon select key this tick: 0 none, 1..=5 per 3.2.
    pub select: u8,
    /// A press edge of the crouch key this tick (3.2: toggles resolve
    /// on the client before the struct is built).
    pub crouch_pressed: bool,
}

/// Client-side input state across ticks: the mouse remainder and the
/// resolved toggles (3.2, 13.4).
#[derive(Clone, Debug, Default, Resource)]
pub struct InputCollector {
    rem_x: f32,
    rem_y: f32,
    /// Crouch default is toggle (13.4), resolved here.
    crouch_on: bool,
}

impl InputCollector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Quantise `counts` units of sensitivity into `look` units, carry
    /// the remainder (3.2), round half away from zero (1.12), clamp to
    /// `i16`.
    fn quantise(counts: f32, rem: &mut f32) -> i16 {
        let value = counts * UNITS_PER_COUNT + *rem;
        let units = if value >= 0.0 {
            (value + 0.5).floor()
        } else {
            (value - 0.5).ceil()
        };
        *rem = value - units;
        units.clamp(i16::MIN as f32, i16::MAX as f32) as i16
    }

    /// Build this tick's [`PlayerInput`] from the raw state. `sensitivity`
    /// is the 13.4 mouse sensitivity (default 5.0).
    pub fn collect(&mut self, raw: &RawInput, sensitivity: f32) -> PlayerInput {
        let mut input = PlayerInput {
            move_x: raw.move_x.clamp(-127, 127),
            move_y: raw.move_y.clamp(-127, 127),
            look_dx: Self::quantise(raw.mouse_counts[0] * sensitivity, &mut self.rem_x),
            look_dy: Self::quantise(raw.mouse_counts[1] * sensitivity, &mut self.rem_y),
            buttons: raw.held,
            select: raw.select,
        };
        // Crouch is a toggle (13.4): the press edge flips the resolved
        // state, and the bit follows it.
        if raw.crouch_pressed {
            self.crouch_on = !self.crouch_on;
        }
        if self.crouch_on {
            input.buttons.set(Buttons::CROUCH);
        } else {
            input.buttons.clear(Buttons::CROUCH);
        }
        input
    }
}

/// The keyboard and mouse bindings of SPEC.md 13.5, as (key, action)
/// pairs. The test compares every row with the spec table.
pub const KEY_BINDINGS: &[(&str, &str)] = &[
    ("KeyW", "move forward"),
    ("KeyA", "move left"),
    ("KeyS", "move back"),
    ("KeyD", "move right"),
    ("ShiftLeft", "sprint"),
    ("AltLeft", "slow walk"),
    ("ControlLeft", "crouch"),
    ("Space", "jump"),
    ("KeyQ", "lean left"),
    ("KeyE", "lean right"),
    ("KeyR", "reload"),
    ("KeyT", "magazine check"),
    ("KeyF", "use"),
    ("KeyV", "melee"),
    ("KeyB", "fire mode"),
    ("KeyL", "flashlight"),
    ("Digit1", "primary"),
    ("Digit2", "secondary"),
    ("Digit3", "knife"),
    ("Digit4", "grenade A"),
    ("Digit5", "grenade B"),
];

/// The mouse buttons of SPEC.md 13.5: left fires, right aims.
pub const MOUSE_BINDINGS: &[(&str, &str)] = &[("Left", "fire"), ("Right", "aim")];

/// The `Buttons` bit each held key or button sets (3.2, 13.5).
pub fn held_bit(action: &str) -> Option<u16> {
    Some(match action {
        "fire" => Buttons::FIRE,
        "aim" => Buttons::ADS,
        "sprint" => Buttons::SPRINT,
        "slow walk" => Buttons::WALK,
        "crouch" => Buttons::CROUCH,
        "jump" => Buttons::JUMP,
        "lean left" => Buttons::LEAN_L,
        "lean right" => Buttons::LEAN_R,
        "reload" => Buttons::RELOAD,
        "magazine check" => Buttons::MAG_CHECK,
        "use" => Buttons::USE,
        "melee" => Buttons::MELEE,
        "fire mode" => Buttons::FIRE_MODE,
        "flashlight" => Buttons::LIGHT,
        _ => return None,
    })
}

/// The [`KeyCode`] of a binding name; `None` for names without a key.
fn key_code(key: &str) -> Option<KeyCode> {
    Some(match key {
        "KeyW" => KeyCode::KeyW,
        "KeyA" => KeyCode::KeyA,
        "KeyS" => KeyCode::KeyS,
        "KeyD" => KeyCode::KeyD,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "AltLeft" => KeyCode::AltLeft,
        "ControlLeft" => KeyCode::ControlLeft,
        "Space" => KeyCode::Space,
        "KeyQ" => KeyCode::KeyQ,
        "KeyE" => KeyCode::KeyE,
        "KeyR" => KeyCode::KeyR,
        "KeyT" => KeyCode::KeyT,
        "KeyF" => KeyCode::KeyF,
        "KeyV" => KeyCode::KeyV,
        "KeyB" => KeyCode::KeyB,
        "KeyL" => KeyCode::KeyL,
        "Digit1" => KeyCode::Digit1,
        "Digit2" => KeyCode::Digit2,
        "Digit3" => KeyCode::Digit3,
        "Digit4" => KeyCode::Digit4,
        "Digit5" => KeyCode::Digit5,
        _ => return None,
    })
}

/// Build the [`RawInput`] from Bevy input. Mouse counts are the sum of
/// this frame's motion deltas (bug #47: the counts arrive once per frame,
/// through [`MousePending`]); keys and buttons are read as level state.
pub fn read_raw_input(
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    motion_delta: Vec2,
) -> RawInput {
    let mut raw = RawInput::default();
    // 4.2: the axes are a 127-scale; opposite keys cancel (bug #47).
    if keys.pressed(KeyCode::KeyD) {
        raw.move_x += 127;
    }
    if keys.pressed(KeyCode::KeyA) {
        raw.move_x -= 127;
    }
    if keys.pressed(KeyCode::KeyW) {
        raw.move_y += 127;
    }
    if keys.pressed(KeyCode::KeyS) {
        raw.move_y -= 127;
    }
    if mouse.pressed(MouseButton::Left) {
        raw.held.set(Buttons::FIRE);
    }
    if mouse.pressed(MouseButton::Right) {
        raw.held.set(Buttons::ADS);
    }
    for (key, action) in KEY_BINDINGS {
        let (Some(code), Some(bit)) = (key_code(key), held_bit(action)) else {
            continue;
        };
        if keys.pressed(code) {
            raw.held.set(bit);
        }
    }
    // Weapon select (3.2): keys 1..=5 choose the slot.
    for (index, key) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.pressed(key) {
            raw.select = index as u8 + 1;
        }
    }
    raw.crouch_pressed = keys.just_pressed(KeyCode::ControlLeft);
    raw.mouse_counts = [motion_delta.x, motion_delta.y];
    raw
}

/// The current [`PlayerInput`], refreshed every tick.
#[derive(Resource, Default)]
pub struct CurrentInput(pub PlayerInput);

/// Adds this frame's mouse motion to the frame sum once per frame, before
/// the frame's fixed ticks (bug #47: `RunFixedMainLoop`, before the fixed
/// main loop). [`AccumulatedMouseMotion`] holds the frame's summed deltas
/// (bevy's input plugin updates it in `PreUpdate`). The counts the ticks
/// have not taken yet stay in [`MousePending`] for the camera to show.
pub fn accumulate_mouse(
    accumulated: Res<AccumulatedMouseMotion>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pending: ResMut<ufg_render::MousePending>,
) {
    for (key, action) in KEY_BINDINGS {
        if let (Some(code), Some(bit)) = (key_code(key), held_bit(action))
            && keys.just_pressed(code)
        {
            pending.pressed |= bit;
        }
    }
    if mouse.just_pressed(MouseButton::Left) {
        pending.pressed |= Buttons::FIRE;
    }
    if mouse.just_pressed(MouseButton::Right) {
        pending.pressed |= Buttons::ADS;
    }
    pending.crouch += u32::from(keys.just_pressed(KeyCode::ControlLeft));
    pending.frame_taken = false;
    pending.counts[0] += f64::from(accumulated.delta.x);
    pending.counts[1] += f64::from(accumulated.delta.y);
}

/// Collect input every tick (3.2): keys, mouse buttons and the frame's
/// mouse counts into [`CurrentInput`]. The first tick of a frame takes the
/// whole frame sum; the other ticks of the frame get zero (bug #47), and
/// the crouch edge fires on the first tick only.
pub fn collect_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut collector: ResMut<InputCollector>,
    mut current: ResMut<CurrentInput>,
    mut pending: ResMut<ufg_render::MousePending>,
    settings: Res<ufg_render::CameraSettings>,
    view: Option<Res<ufg_render::ViewPlayer>>,
) {
    let first = !pending.frame_taken;
    let counts = if first { pending.take() } else { [0.0, 0.0] };
    let mut raw = read_raw_input(&keys, &mouse, Vec2::ZERO);
    raw.mouse_counts = counts;
    raw.held.set(std::mem::take(&mut pending.pressed));
    raw.crouch_pressed = std::mem::take(&mut pending.crouch) % 2 == 1;
    let sensitivity = view.map_or(settings.sensitivity, |view| {
        ufg_render::camera::look_sensitivity(&settings, &view)
    });
    current.0 = collector.collect(&raw, sensitivity);
}

/// 13.7: while the console is open the game sees no keys; crouch stays.
pub fn neutral_input(
    mut current: ResMut<CurrentInput>,
    mut pending: ResMut<ufg_render::MousePending>,
) {
    let crouched = current.0.buttons.has(Buttons::CROUCH);
    current.0 = PlayerInput::default();
    if crouched {
        current.0.buttons.set(Buttons::CROUCH);
    }
    pending.taken = pending.counts;
    pending.pressed = 0;
    pending.crouch = 0;
}

/// Install input collection into the app (PLR-01). 13.7: while the console
/// is open, no input reaches the game — the collection is skipped. 1.6/4.2
/// (bug #47): the mouse counts are summed once per frame before the fixed
/// ticks and collected per tick, so the input does not depend on the frame
/// rate.
pub fn install_input(app: &mut App) -> &mut App {
    app.init_resource::<InputCollector>()
        .init_resource::<CurrentInput>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<ufg_render::MousePending>()
        .init_resource::<ufg_render::CameraSettings>()
        .add_message::<MouseMotion>()
        .add_systems(
            RunFixedMainLoop,
            accumulate_mouse
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(crate::console::game_input_allowed),
        )
        .add_systems(
            FixedPreUpdate,
            (
                collect_input.run_if(crate::console::game_input_allowed),
                neutral_input.run_if(not(crate::console::game_input_allowed)),
            ),
        );
    app
}
