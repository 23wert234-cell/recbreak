//! ufg_render — the two-camera structure of SPEC.md 6.1.
//!
//! Two cameras: a [`WorldCamera`] (`Camera3d`, `Hdr`, `Msaa::Off`) that
//! renders the world into an image, and a [`LensCamera`] (`Camera2d`) that
//! shows that image full-screen at window resolution through the lens
//! projection of SPEC.md 6.3 ([`LensMaterial`]). The image size is the
//! window size times [`RenderScale`], rounded up to an even number.
#![forbid(unsafe_code)]

use bevy::asset::embedded_asset;
use bevy::camera::{Camera2d, Camera3d, Hdr, RenderTarget};
use bevy::image::Image;
use bevy::mesh::Mesh2d;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::Msaa;
use bevy::shape::Rectangle;
use bevy::sprite_render::{Material2dPlugin, MeshMaterial2d};
use bevy::window::PrimaryWindow;

pub mod lens;
pub mod testscene;

pub use lens::{LensMaterial, LensUniformData};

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
        app.init_resource::<RenderScale>()
            .add_plugins(Material2dPlugin::<LensMaterial>::default())
            .add_systems(Startup, setup_two_cameras)
            .add_systems(Update, sync_world_image);
    }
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
    ));
    // Lens camera: Camera2d, no HDR, renders the window.
    commands.spawn((Camera2d, LensCamera));
    // The full-screen quad that shows the world image through the lens
    // projection (SPEC.md 6.1, 6.3).
    let material = materials.add(LensMaterial {
        lens: lens::LensUniformData::new(aspect_of(res)),
        world_image: image.clone(),
    });
    commands.spawn((
        Mesh2d(meshes.add(Rectangle {
            half_size: Vec2::splat(0.5),
        })),
        MeshMaterial2d(material),
        Transform::from_scale(quad_scale(res)),
        LensQuad,
    ));
}

/// Keeps the world image, the quad and the lens uniforms at the size the
/// render scale and the window ask for (SPEC.md 6.1, 6.3). Recreates the
/// image when the size changes.
fn sync_world_image(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    scale: Res<RenderScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
    world_cameras: Query<(Entity, &RenderTarget), With<WorldCamera>>,
    mut quads: Query<(&MeshMaterial2d<LensMaterial>, &mut Transform), With<LensQuad>>,
    mut materials: ResMut<Assets<LensMaterial>>,
) {
    let res = window_resolution(&windows);
    let want = world_size(res, scale.0);
    let (Some((camera, target)), Some((material, mut transform))) =
        (world_cameras.single().ok(), quads.single_mut().ok())
    else {
        return;
    };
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
            mat.lens = lens::LensUniformData::new(aspect_of(res));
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
        mat.lens = lens::LensUniformData::new(aspect_of(res));
        mat.world_image = new.clone();
    }
    images.remove(&old);
}
