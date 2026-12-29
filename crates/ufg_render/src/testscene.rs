//! The test scene of SPEC.md 6.1's image test: a cube with a checker
//! texture. Used by the smoke test and by the image tests so both go
//! through the same code (SPEC.md 15.7).
#![forbid(unsafe_code)]

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::shape::Cuboid;

/// Checker size in pixels (64 × 64).
pub const CHECKER_SIZE: u32 = 64;
/// Checker cell size in pixels (8).
pub const CHECKER_CELL: u32 = 8;
/// Checker light cell, sRGB 8-bit.
pub const CHECKER_LIGHT: [u8; 3] = [255, 255, 255];
/// Checker dark cell, sRGB 8-bit.
pub const CHECKER_DARK: [u8; 3] = [0, 0, 0];

/// The checker texture: `CHECKER_SIZE × CHECKER_SIZE`, cells of
/// `CHECKER_CELL` pixels, cell (0, 0) light.
pub fn checker_image(images: &mut Assets<Image>) -> Handle<Image> {
    let mut data = vec![0; (CHECKER_SIZE * CHECKER_SIZE * 4) as usize];
    for y in 0..CHECKER_SIZE {
        for x in 0..CHECKER_SIZE {
            let cell = ((x / CHECKER_CELL) + (y / CHECKER_CELL)) % 2;
            let color = if cell == 0 {
                CHECKER_LIGHT
            } else {
                CHECKER_DARK
            };
            let i = ((y * CHECKER_SIZE + x) * 4) as usize;
            data[i] = color[0];
            data[i + 1] = color[1];
            data[i + 2] = color[2];
            data[i + 3] = 255;
        }
    }
    let image = Image::new(
        Extent3d {
            width: CHECKER_SIZE,
            height: CHECKER_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    images.add(image)
}

/// The test cube: 1 m straight ahead at the player's eye height
/// (`camera_height_stand` 1.62 m, SPEC 4.3), checker texture as emissive
/// so the pixels do not depend on lights. The emissive is boosted and
/// `emissive_exposure_weight` is 0 so the checker stays high-contrast
/// through the AgX tone mapping at every render scale. The view camera
/// (SPEC 4.7) sits at the eye height and sees the cube centred; the face
/// centre maps to checker cell (4, 4) — light.
pub fn spawn_test_scene(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let texture = checker_image(images);
    commands.spawn((
        Name::new("test_cube"),
        Mesh3d(meshes.add(Cuboid {
            half_size: Vec3::splat(0.5),
        })),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.0, 0.0, 0.0),
            emissive: LinearRgba::new(2.0, 2.0, 2.0, 1.0),
            emissive_texture: Some(texture),
            emissive_exposure_weight: 0.0,
            ..default()
        })),
        Transform::from_xyz(0.0, 1.62, -2.0),
    ));
}
