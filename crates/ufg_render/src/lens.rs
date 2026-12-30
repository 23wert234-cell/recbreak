//! Lens pass (SPEC.md 6.3): rectilinear source to stereographic output.
//!
//! The world camera renders the world into a rectilinear image. The lens pass
//! maps that image onto the window with a stereographic projection, so the
//! image bends around the edges of the screen. This module holds the pure
//! projection math; [`LensMaterial`] runs it on the GPU.
#![forbid(unsafe_code)]

use bevy::asset::{Asset, AssetPath, embedded_path};
use bevy::math::FloatOrd;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite_render::Material2d;
use std::hash::{Hash, Hasher};

/// The default field of view on screen (SPEC.md 6.3, `data/lens.ron`
/// `default_fov_deg`). Zoom (REN-11) changes it per weapon.
pub const DEFAULT_FOV_DEG: f32 = 100.0;

/// Lens constant `a_const = tan(F/4) · sqrt(a² + 1) / a`.
///
/// `f_deg` is the horizontal field of view on screen in degrees, `aspect` the
/// window aspect ratio (width / height).
pub fn lens_a(f_deg: f64, aspect: f64) -> f64 {
    (f_deg.to_radians() / 4.0).tan() * (aspect * aspect + 1.0).sqrt() / aspect
}

/// Source half extents `X = T·a/sqrt(a²+1)`, `Y = T/sqrt(a²+1)`, with
/// `T = 2A/(1 − a_const²)`. These are the half widths of the source image in
/// stereographic units; the world camera's field of view follows from them.
pub fn source_half_extents(aspect: f64, a_const: f64) -> (f64, f64, f64) {
    let t = 2.0 * a_const / (1.0 - a_const * a_const);
    let s = (aspect * aspect + 1.0).sqrt();
    (t * aspect / s, t / s, t)
}

/// Vertical field of view of the source (world camera), `2 · atan(Y)`, radians.
pub fn source_vertical_fov(aspect: f64, a_const: f64) -> f64 {
    2.0 * source_half_extents(aspect, a_const).1.atan()
}

/// Horizontal field of view of the source (world camera), `2 · atan(X)`, radians.
pub fn source_horizontal_fov(aspect: f64, a_const: f64) -> f64 {
    2.0 * source_half_extents(aspect, a_const).0.atan()
}

/// Maps a window pixel's `uv` (0..1) to the source `uv` (0..1) it samples, the
/// per-pixel step of SPEC.md 6.3: `p = (uv·2 − 1)·(a, 1)/sqrt(a² + 1)`,
/// `s = p·2A/(1 − a_const²·r²)`, `uv' = 0.5 + 0.5·s/(X, Y)`.
pub fn window_uv_to_source_uv(uv: [f64; 2], aspect: f64, a_const: f64) -> [f64; 2] {
    let s = (aspect * aspect + 1.0).sqrt();
    let px = (uv[0] * 2.0 - 1.0) * aspect / s;
    let py = (uv[1] * 2.0 - 1.0) / s;
    let r2 = px * px + py * py;
    let sc = 2.0 * a_const / (1.0 - a_const * a_const * r2);
    let (x, y, _) = source_half_extents(aspect, a_const);
    [0.5 + 0.5 * (px * sc) / x, 0.5 + 0.5 * (py * sc) / y]
}

/// Inverse of [`window_uv_to_source_uv`]: maps a source `uv` (0..1) to the
/// window `uv` it appears at, through the marker projection
/// `q = |s|`, `r = (sqrt(1 + q²) − 1)/(q·a_const)`, `p = s/q·r` and the linear
/// `p ↔ uv` scaling. `near` guards the centre (`q < near`: `p = s/(2A)`).
pub fn source_uv_to_window_uv(
    source_uv: [f64; 2],
    aspect: f64,
    a_const: f64,
    near: f64,
) -> [f64; 2] {
    let (x, y, _) = source_half_extents(aspect, a_const);
    let sx = (source_uv[0] - 0.5) * 2.0 * x;
    let sy = (source_uv[1] - 0.5) * 2.0 * y;
    let q = (sx * sx + sy * sy).sqrt();
    let (px, py) = if q < near {
        (sx / (2.0 * a_const), sy / (2.0 * a_const))
    } else {
        let r = ((1.0 + q * q).sqrt() - 1.0) / (q * a_const);
        (sx / q * r, sy / q * r)
    };
    let s = (aspect * aspect + 1.0).sqrt();
    [0.5 + 0.5 * px * s / aspect, 0.5 + 0.5 * py * s]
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

/// The projection constants the lens shader needs for one window size
/// (SPEC.md 6.3): the window aspect, `a_const` and the source half extents.
#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct LensUniformData {
    pub aspect: f32,
    pub a_const: f32,
    pub half_x: f32,
    pub half_y: f32,
}

// `f32` has no `Eq`/`Hash`; the material key compares and hashes the values
// through `FloatOrd` (the convention bevy materials use).
impl Eq for LensUniformData {}
impl PartialEq for LensUniformData {
    fn eq(&self, other: &Self) -> bool {
        FloatOrd(self.aspect) == FloatOrd(other.aspect)
            && FloatOrd(self.a_const) == FloatOrd(other.a_const)
            && FloatOrd(self.half_x) == FloatOrd(other.half_x)
            && FloatOrd(self.half_y) == FloatOrd(other.half_y)
    }
}
impl Hash for LensUniformData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        FloatOrd(self.aspect).hash(state);
        FloatOrd(self.a_const).hash(state);
        FloatOrd(self.half_x).hash(state);
        FloatOrd(self.half_y).hash(state);
    }
}

impl LensUniformData {
    /// Builds the uniforms for a window of the given aspect ratio and
    /// the horizontal field of view on screen `f_deg` (SPEC.md 6.3).
    pub fn new(aspect: f64, f_deg: f64) -> Self {
        let a_const = lens_a(f_deg, aspect);
        let (half_x, half_y, _t) = source_half_extents(aspect, a_const);
        Self {
            aspect: aspect as f32,
            a_const: a_const as f32,
            half_x: half_x as f32,
            half_y: half_y as f32,
        }
    }
}

/// The lens material (SPEC.md 6.3): draws the world image through the
/// stereographic projection. The shader is `lens.wesl`, embedded with the
/// render plugin.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct LensMaterial {
    #[uniform(0)]
    pub lens: LensUniformData,
    #[texture(1)]
    #[sampler(2)]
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
