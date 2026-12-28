// SPEC.md 6.3 — the lens pass: rectilinear source, stereographic output.
// Every window pixel maps back to a source uv and samples the world image.
// The lens effects (REN-11) come after this projection.
import bevy_sprite_render::mesh2d::{
    vertex_output::VertexOutput,
    view_bindings::view,
};

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping;
@if(SRGB_OUTPUT)
import bevy_render::color_operations::linear_to_srgb;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab;

struct LensUniformData {
    aspect: f32,
    a_const: f32,
    half_x: f32,
    half_y: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> lens: LensUniformData;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var world_image: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var world_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // SPEC.md 6.3 steps (1) and (2): window uv -> source uv.
    let s = sqrt(lens.aspect * lens.aspect + 1.0);
    let p = (in.uv * 2.0 - 1.0) * vec2<f32>(lens.aspect, 1.0) / s;
    let r2 = dot(p, p);
    let source = p * 2.0 * lens.a_const / (1.0 - lens.a_const * lens.a_const * r2);
    let uv = 0.5 + 0.5 * source / vec2<f32>(lens.half_x, lens.half_y);
    // Step (3): sample the world image, bilinear, clamped.
    var color = textureSample(world_image, world_sampler, uv);

@if(TONEMAP_IN_SHADER)
    color = tonemapping::tone_mapping(color, view.color_grading);
@if(SRGB_OUTPUT)
    color = vec4(linear_to_srgb(color.rgb), color.a);
@if(OKLAB_OUTPUT)
    color = vec4(linear_rgb_to_oklab(color.rgb), color.a);

    return color;
}