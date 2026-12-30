//! Lens pass (SPEC.md 6.3): shows the world image on the window.
//!
//! The picture is flat like in other shooters: straight lines stay straight.
//! The world camera has the field of view of the setting, and the lens pass
//! only scales its image to the window. The effects of REN-11 go into this
//! pass. This module holds the pure projection math.
#![forbid(unsafe_code)]

use bevy::asset::{Asset, AssetPath, embedded_path};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::sprite_render::Material2d;

/// The default horizontal field of view on screen (SPEC.md 6.3,
/// `data/lens.ron` `default_fov_deg`). Zoom (REN-11) changes it per weapon.
pub const DEFAULT_FOV_DEG: f32 = 106.0;

/// Vertical field of view of the world camera in radians,
/// `2 · atan(tan(F/2) / a)`. `f_deg` is the horizontal field of view on
/// screen in degrees, `aspect` the window aspect ratio (width / height).
pub fn vertical_fov(f_deg: f64, aspect: f64) -> f64 {
    2.0 * ((f_deg.to_radians() / 2.0).tan() / aspect).atan()
}

/// Where a point in camera space (right, up, back) is on the window, uv in
/// 0..1 from the top left. `None` behind the camera. Used by markers.
pub fn camera_to_window_uv(point: [f64; 3], f_deg: f64, aspect: f64) -> Option<[f64; 2]> {
    let depth = -point[2];
    if depth <= 0.0 {
        return None;
    }
    let t = (f_deg.to_radians() / 2.0).tan();
    Some([
        0.5 + 0.5 * point[0] / depth / t,
        0.5 - 0.5 * point[1] / depth * aspect / t,
    ])
}

/// Inverse of [`camera_to_window_uv`]: the point at depth 1 m.
pub fn window_uv_to_camera(uv: [f64; 2], f_deg: f64, aspect: f64) -> [f64; 3] {
    let t = (f_deg.to_radians() / 2.0).tan();
    [
        (uv[0] - 0.5) * 2.0 * t,
        (0.5 - uv[1]) * 2.0 * t / aspect,
        -1.0,
    ]
}

/// Zoomed field of view `F' = 2·atan(tan(F/2) / multiplier)` in degrees.
/// Iron and dot use `multiplier = lerp(1, iron_dot_multiplier, ads_t)`.
pub fn iron_dot_zoom_f(f_deg: f64, ads_t: f64, iron_dot_multiplier: f64) -> f64 {
    let t = ads_t.clamp(0.0, 1.0);
    let multiplier = 1.0 + (iron_dot_multiplier - 1.0) * t;
    2.0 * ((f_deg.to_radians() / 2.0).tan() / multiplier)
        .atan()
        .to_degrees()
}

/// Scope zoom: `multiplier` ramps from 1 to `scope_mult` over
/// `ads_t ∈ [start, 1]`, stays 1 below `start`. Returns `F'` in degrees.
pub fn scope_zoom_f(f_deg: f64, ads_t: f64, scope_mult: f64, start: f64) -> f64 {
    let t = if ads_t <= start {
        0.0
    } else {
        ((ads_t - start) / (1.0 - start)).clamp(0.0, 1.0)
    };
    let multiplier = 1.0 + (scope_mult - 1.0) * t;
    2.0 * ((f_deg.to_radians() / 2.0).tan() / multiplier)
        .atan()
        .to_degrees()
}

/// The lens material (SPEC.md 6.3): draws the world image over the window.
/// The shader is `lens.wesl`, embedded with the render plugin.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct LensMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub world_image: Handle<Image>,
}

impl Material2d for LensMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("../shaders/lens.wesl"))
                .with_source("embedded"),
        )
    }
}
