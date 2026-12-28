//! ufg_render — the two-camera structure of SPEC.md 6.1.
//!
//! Two cameras: a [`WorldCamera`] (`Camera3d`, `Hdr`, `Msaa::Off`) that
//! renders the world into an image, and a [`LensCamera`] (`Camera2d`) that
//! shows that image full-screen at window resolution. The image size is the
//! window size times [`RenderScale`], rounded up to an even number.
#![forbid(unsafe_code)]

use bevy::camera::{Camera2d, Camera3d, Hdr, RenderTarget};
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::Msaa;
use bevy::sprite::Sprite;
use bevy::window::PrimaryWindow;

pub mod testscene;

/// Marks the world camera (SPEC.md 6.1): renders the world image.
#[derive(Component)]
pub struct WorldCamera;

/// Marks the lens camera (SPEC.md 6.1): shows the world image full-screen.
#[derive(Component)]
pub struct LensCamera;

/// Marks the full-screen quad that shows the world image (SPEC.md 6.1).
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
        app.init_resource::<RenderScale>()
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

fn setup_two_cameras(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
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
    // The full-screen quad that shows the world image at window resolution.
    commands.spawn((
        Sprite {
            image: image.clone(),
            color: Color::srgb(1.0, 1.0, 1.0),
            custom_size: Some(res.as_vec2()),
            ..default()
        },
        LensQuad,
    ));
}

/// Keeps the world image and the quad at the size the render scale and the
/// window ask for (SPEC.md 6.1). Recreates the image when the size changes.
fn sync_world_image(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    scale: Res<RenderScale>,
    windows: Query<&Window, With<PrimaryWindow>>,
    world_cameras: Query<(Entity, &RenderTarget), With<WorldCamera>>,
    mut quads: Query<(&mut Sprite, &Transform), With<LensQuad>>,
) {
    let res = window_resolution(&windows);
    let want = world_size(res, scale.0);
    let (Some((camera, target)), Some((mut quad, _))) =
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
        quad.custom_size = Some(res.as_vec2());
        return;
    }
    let old = current.clone();
    let new = create_world_image(&mut images, want);
    commands
        .entity(camera)
        .insert(RenderTarget::Image(new.clone().into()));
    quad.image = new.clone();
    quad.custom_size = Some(res.as_vec2());
    images.remove(&old);
}
