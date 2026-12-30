//! ufg_render — the two-camera structure of SPEC.md 6.1.
//!
//! Two cameras: a [`WorldCamera`] (`Camera3d`, `Hdr`, `Msaa::Off`) that
//! renders the world into an image, and a [`LensCamera`] (`Camera2d`) that
//! shows that image full-screen at window resolution through the lens
//! projection of SPEC.md 6.3 ([`LensMaterial`]). The image size is the
//! window size times [`RenderScale`], rounded up to an even number.
#![forbid(unsafe_code)]

use bevy::asset::embedded_asset;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Camera2d, Camera3d, Hdr, Projection, RenderTarget};
use bevy::image::Image;
use bevy::light::{DirectionalLight, GlobalAmbientLight};
use bevy::mesh::Mesh2d;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::{Msaa, Tonemapping};
use bevy::shape::Rectangle;
use bevy::sprite_render::{Material2dPlugin, MeshMaterial2d};
use bevy::window::PrimaryWindow;
use ufg_core::data::{CAMERA_RON, PLAYER_RON, Section, parse_file};
use ufg_sim::aim::{step_aim, step_look};

pub mod camera;
pub mod lens;
pub mod testscene;
pub mod visibility;

pub use camera::{CameraMotion, CameraSettings, ViewData, ViewPlayer};
pub use lens::{LensMaterial, LensUniformData};

/// The raw mouse counts of the frame that no tick has taken yet (bug #47,
/// SPEC.md 13.5): [`ufg::input`] adds every frame's motion to `counts` in
/// `RunFixedMainLoop`; the first tick of each frame takes the part of
/// `counts` that `taken` has not reached and the camera shows the part no
/// tick has taken, each count exactly once.
#[derive(Resource, Default)]
pub struct MousePending {
    /// Cumulative raw counts (pixels) since start, never reset.
    pub counts: [f64; 2],
    /// How many counts the ticks have taken, never reset.
    pub taken: [f64; 2],
    /// Whether a tick of this frame has already taken (set by
    /// [`accumulate_mouse`] once per frame).
    pub frame_taken: bool,
    /// Buttons pressed since the last tick, also when already released.
    pub pressed: u16,
    /// Crouch presses since the last tick.
    pub crouch: u32,
}

impl MousePending {
    /// The whole frame sum, and the mark that this frame is taken.
    pub fn take(&mut self) -> [f32; 2] {
        self.frame_taken = true;
        let out = [
            (self.counts[0] - self.taken[0]) as f32,
            (self.counts[1] - self.taken[1]) as f32,
        ];
        self.taken = self.counts;
        out
    }
}

/// Marks the world camera (SPEC.md 6.1): renders the world image.
#[derive(Component)]
pub struct WorldCamera;

/// Marks the lens camera (SPEC.md 6.1): shows the world image full-screen.
#[derive(Component)]
pub struct LensCamera;

/// Marks the full-screen quad that shows the world image through the lens
/// projection (SPEC.md 6.1, 6.3).
#[derive(Component)]
pub struct LensQuad;

/// The render scale (SPEC.md 6.1): the world image is `window × scale`,
/// rounded up to an even number. The quality levels in `data/quality.ron`
/// carry a `render_scale` per level; choosing one at first start is 6.2.
#[derive(Resource)]
pub struct RenderScale(pub f32);

impl Default for RenderScale {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The two-camera structure of SPEC.md 6.1: the world image, the world
/// camera that renders it and the lens camera that shows it.
#[derive(Default)]
pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "../shaders/lens.wesl");
        // SPEC 6.5 Temporary light table: the ambient light of the table is
        // the Bevy `GlobalAmbientLight` resource; the sun is spawned by
        // `setup_temporary_lights`. Until REN-07 there is no baked light.
        app.insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 1000.0,
            ..default()
        })
        .init_resource::<RenderScale>()
        .init_resource::<CameraSettings>()
        .init_resource::<ViewPlayer>()
        .init_resource::<CameraMotion>()
        .init_resource::<MousePending>()
        .init_resource::<ViewData>()
        .add_plugins(Material2dPlugin::<LensMaterial>::default())
        .add_systems(Startup, setup_temporary_lights)
        .add_systems(Startup, setup_two_cameras)
        .add_systems(Update, (load_view_data, place_view_camera).chain())
        .add_systems(
            Update,
            (sync_world_image, visibility::apply_room_visibility).chain(),
        );
    }
}

/// SPEC 6.5 Temporary light: one white directional sun of 1500 lux from
/// azimuth 210°, elevation 60° (1.12: azimuth 0 is north, −Z, clockwise),
/// casting no shadow maps here. The camera exposure stays at the Bevy
/// default; there is no auto exposure.
fn setup_temporary_lights(mut commands: Commands) {
    let azimuth = 210.0_f32.to_radians();
    let elevation = 60.0_f32.to_radians();
    // The direction the sun sits in, metres up.
    let source = Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        -azimuth.cos() * elevation.cos(),
    );
    // The light shines along its −Z; +Z must point at the sun.
    commands.spawn((
        DirectionalLight {
            color: Color::WHITE,
            illuminance: 1500.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_rotation(Quat::from_rotation_arc(Vec3::Z, source)),
        Visibility::default(),
        visibility::light_layers(),
    ));
}

/// Window size times [`RenderScale`], rounded up to an even number
/// (SPEC.md 6.1). At least 2 × 2.
pub fn world_size(resolution: UVec2, scale: f32) -> UVec2 {
    fn round_up_to_even(n: f32) -> u32 {
        let n = (n.ceil() as u32).max(2);
        n + (n % 2)
    }
    UVec2::new(
        round_up_to_even(resolution.x as f32 * scale),
        round_up_to_even(resolution.y as f32 * scale),
    )
}

fn create_world_image(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    // new_target_texture: zero-filled, usage TEXTURE_BINDING | COPY_DST |
    // RENDER_ATTACHMENT, MAIN_WORLD | RENDER_WORLD (bevy_image docs).
    images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ))
}

fn window_resolution(windows: &Query<&Window, With<PrimaryWindow>>) -> UVec2 {
    windows
        .single()
        .map(|window| window.resolution.physical_size())
        .unwrap_or(UVec2::splat(1280))
}

/// The window aspect ratio (width / height) as `f64` (SPEC.md 6.3).
fn aspect_of(res: UVec2) -> f64 {
    f64::from(res.x) / f64::from(res.y)
}

/// The full-screen quad scale for a window of `res` (SPEC.md 6.1): one world
/// unit is one pixel through the 2D camera.
fn quad_scale(res: UVec2) -> Vec3 {
    res.as_vec2().extend(1.0)
}

fn setup_two_cameras(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<LensMaterial>>,
    scale: Res<RenderScale>,
    settings: Res<CameraSettings>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let res = window_resolution(&windows);
    let image = create_world_image(&mut images, world_size(res, scale.0));
    // World camera: Camera3d, Hdr, Msaa::Off, renders into the image.
    commands.spawn((
        Camera3d::default(),
        Hdr,
        Msaa::Off,
        WorldCamera,
        RenderTarget::Image(image.clone().into()),
        // SPEC 6.5: AgX tone mapping; SPEC 6.7.5: the world camera uses
        // layer 0 only, so the shadow proxy is not drawn on top of it.
        Tonemapping::AgX,
        visibility::world_layers(),
    ));
    // Lens camera: Camera2d, no HDR, renders the window. Bug #48: it lives
    // on layer 2, so the gizmo lines of layer 0 are only drawn by the world
    // camera.
    commands.spawn((Camera2d, LensCamera, RenderLayers::layer(2)));
    // The full-screen quad that shows the world image through the lens
    // projection (SPEC.md 6.1, 6.3).
    let material = materials.add(LensMaterial {
        lens: lens::LensUniformData::new(aspect_of(res), f64::from(settings.fov_deg)),
        world_image: image.clone(),
    });
    commands.spawn((
        Mesh2d(meshes.add(Rectangle {
            half_size: Vec2::splat(0.5),
        })),
        MeshMaterial2d(material),
        Transform::from_scale(quad_scale(res)),
        LensQuad,
        RenderLayers::layer(2),
    ));
}

/// Keeps the world image, the quad, the lens uniforms and the angle of the
/// world camera at what the render scale, the window and the field of view
/// ask for (SPEC.md 6.1, 6.3). Recreates the
/// image when the size changes.
fn sync_world_image(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    (scale, settings): (Res<RenderScale>, Res<CameraSettings>),
    windows: Query<&Window, With<PrimaryWindow>>,
    mut world_cameras: Query<(Entity, &RenderTarget, &mut Projection), With<WorldCamera>>,
    mut quads: Query<(&MeshMaterial2d<LensMaterial>, &mut Transform), With<LensQuad>>,
    mut materials: ResMut<Assets<LensMaterial>>,
) {
    let res = window_resolution(&windows);
    let want = world_size(res, scale.0);
    let (Some((camera, target, mut projection)), Some((material, mut transform))) =
        (world_cameras.single_mut().ok(), quads.single_mut().ok())
    else {
        return;
    };
    // 6.3: the lens stretches the source image over the window, so the world
    // camera must see exactly the angle the lens expects.
    let uniform = lens::LensUniformData::new(aspect_of(res), f64::from(settings.fov_deg));
    if let Projection::Perspective(perspective) = &mut *projection {
        perspective.fov = 2.0 * uniform.half_y.atan();
    }
    let Some(current) = target.as_image() else {
        return;
    };
    let size_matches = images.get(current).is_some_and(|image| {
        image.texture_descriptor.size.width == want.x
            && image.texture_descriptor.size.height == want.y
    });
    if size_matches {
        transform.scale = quad_scale(res);
        if let Some(mut mat) = materials.get_mut(material) {
            mat.lens = uniform;
        }
        return;
    }
    let old = current.clone();
    let new = create_world_image(&mut images, want);
    commands
        .entity(camera)
        .insert(RenderTarget::Image(new.clone().into()));
    transform.scale = quad_scale(res);
    if let Some(mut mat) = materials.get_mut(material) {
        mat.lens = uniform;
        mat.world_image = new.clone();
    }
    images.remove(&old);
}

/// Parses `data/player.ron` and `data/camera.ron` once (SPEC.md 4.7).
/// `ViewData` stays empty until the parse succeeds; the placement system
/// skips while it is empty.
fn load_view_data(mut data: ResMut<ViewData>) {
    if data.ready {
        return;
    }
    let Ok(Section::Player(player)) = parse_file("player.ron", PLAYER_RON) else {
        return;
    };
    let Ok(Section::Camera(camera)) = parse_file("camera.ron", CAMERA_RON) else {
        return;
    };
    data.player = Some(player);
    data.camera = Some(camera);
    data.ready = true;
}

/// SPEC.md 4.7: place the world camera every rendered frame. Mouse input
/// not yet consumed by a tick is applied with `step_aim` here so the
/// movement shows in the same frame (4.7 step 2). The near and far planes
/// come from `data/camera.ron`.
pub fn place_view_camera(
    pending: Res<MousePending>,
    mut player: ResMut<ViewPlayer>,
    mut motion: ResMut<CameraMotion>,
    settings: Res<CameraSettings>,
    data: Res<ViewData>,
    time: Res<Time>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<WorldCamera>>,
) {
    let (Some(player_cfg), Some(camera_cfg)) = (&data.player, &data.camera) else {
        return;
    };
    let Ok((mut transform, mut projection)) = cameras.single_mut() else {
        return;
    };
    let dt = time.delta_secs();

    // 4.7 step 2: the counts no tick has taken yet through step_aim, same
    // frame. The view starts from the simulation in every frame.
    let counts = [
        pending.counts[0] - pending.taken[0],
        pending.counts[1] - pending.taken[1],
    ];
    let degrees = [
        counts[0] as f32 * camera::DEG_PER_COUNT * settings.sensitivity,
        -(counts[1] as f32) * camera::DEG_PER_COUNT * settings.sensitivity,
    ];
    let step = if player.armed { step_aim } else { step_look };
    player.aim = step(&player.aim, degrees, player.ads_t, dt, player_cfg);

    let placement = camera::view_placement(
        &mut player,
        &mut motion,
        player_cfg,
        camera_cfg,
        settings.camera_motion,
        dt,
    );
    transform.translation = placement.position;
    transform.rotation = placement.rotation;

    // 4.7: the near and far planes from the data.
    if let Projection::Perspective(perspective) = &mut *projection {
        perspective.near = camera_cfg.near_plane as f32;
        perspective.far = camera_cfg.far_plane as f32;
    }
}
