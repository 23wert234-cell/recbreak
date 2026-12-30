# 06 — Rendering

Crate: `ufg_render`. Data: `quality.ron`, `lens.ron`, `materials.ron`. Tasks: `REN-*`.

## 6.1 Structure of a frame

Two cameras. The world is rendered at internal resolution with a normal projection into an image; the lens pass bends that image onto the window and adds the camera effects; the UI is drawn on top at window resolution.

| Order | Camera | Pass | Levels |
|---|---|---|---|
| 1 | `WorldCamera` | Shadow maps | M, H, U |
| 2 | | Depth, normal and motion vector prepass | M (depth, motion), H, U (all) |
| 3 | | Ambient occlusion (`ScreenSpaceAmbientOcclusion`) | H, U |
| 4 | | Opaque and alpha-masked geometry, front to back | all |
| 5 | | Skybox | all |
| 6 | | Transparent: blob shadows, bullet holes, glass, particles, smoke | all |
| 7 | | Temporal anti-aliasing | M, H, U |
| 8 | | Motion blur | H, U |
| 9 | | Auto exposure, bloom | all; bloom from L |
| 10 | | Tone mapping `AgX` | all |
| 11 | | `Fxaa` | VL, L |
| 12 | `LensCamera` | Lens pass (6.3), window resolution | all |
| 13 | | UI | all |

| Setting | Decision |
|---|---|
| `WorldCamera` | `Camera3d`, `Hdr`, `Msaa::Off`, forward rendering, `RenderTarget::Image` |
| World image | `Rgba8UnormSrgb`, size = window size × render scale, rounded up to even numbers |
| `LensCamera` | `Camera2d`, `Msaa::Off`, no HDR, one full-screen quad with `LensMaterial` (`Material2d`) |
| Pipelined rendering | On |
| GPU choice | High-performance adapter; overridden by the setting `adapter` |
| Backend | Setting `renderer`: `auto`, `vulkan`, `dx12`. `auto` = Vulkan, then DirectX 12 |
| Bindless textures | Used when available. Everything works without them. |

## 6.2 Quality levels

`quality.ron` holds one record per level. The player can select a level or change single values, which shows the level as "Custom".

| Setting | Very Low | Low | Medium | High | Ultra |
|---|---|---|---|---|---|
| Render scale | 0.60 | 0.80 | 1.00 | 1.00 | 1.00 |
| Dynamic resolution (range) | on (0.50–0.70) | on (0.60–0.90) | off (0.70–1.00) | off | off |
| World material | `WorldLite` | `StandardMaterial` | `StandardMaterial` | `StandardMaterial` | `StandardMaterial` |
| Texture directory | 512 | 1024 | 2048 | 2048 | 2048 |
| Anisotropic filtering | 1 | 2 | 8 | 16 | 16 |
| Lightmap files | half | full | full | full | full |
| Lightmap filtering | bilinear | bilinear | bilinear | bicubic | bicubic |
| Normal maps | off | on | on | on | on |
| Reflection probes | off | nearest 1 | nearest 4 | nearest 8 | nearest 8 |
| Probe volume for characters | `full` | `full` | `indirect` | `indirect` | `indirect` |
| Real-time sun on characters | off | off | on | on | on |
| Sun shadow map | — | — | 1024, 1 cascade, 25 m | 2048, 2 cascades, 50 m | 4096, 3 cascades, 70 m |
| Shadow filter | — | — | `Hardware2x2` | `Gaussian` | `Temporal` |
| Flashlight shadows (lights) | 0 | 0 | 1 at 512 | 2 at 1024 | 4 at 1024 |
| Muzzle flash lights at once | 2 | 4 | 6 | 8 | 8 |
| Anti-aliasing | FXAA low | FXAA high | TAA | TAA | TAA |
| Ambient occlusion | off | off | off | medium | high |
| Bloom | off | on, 4 mips | on, 6 mips | on, 7 mips | on, 7 mips |
| Motion blur | off | off | off | on | on |
| Lens effects | distortion, vignette, grain | + colour fringe | + sharpening, chroma blocks | all | all |
| Particle count factor | 0.35 | 0.60 | 1.00 | 1.00 | 1.50 |
| Bullet holes | 64 | 128 | 256 | 512 | 512 |
| Ragdolls at once | 2 | 4 | 8 | 12 | 16 |
| Character LOD distances (1, 2) | 4 m, 12 m | 8 m, 20 m | 14 m, 35 m | 20 m, 50 m | 30 m, 70 m |
| Maximum frame latency | 2 | 2 | 1 | 1 | 1 |
| GPU memory limit | 0.7 GB | 1.2 GB | 3.0 GB | 4.0 GB | 6.0 GB |

| Name in the table | Bevy value |
|---|---|
| FXAA low / high | `Fxaa` with `edge_threshold` and `edge_threshold_min` = `Sensitivity::Low` / `Sensitivity::High` |
| TAA | `TemporalAntiAliasing` |
| Ambient occlusion medium / high | `ScreenSpaceAmbientOcclusionQualityLevel::Medium` / `High` |
| Shadow filter | `ShadowFilteringMethod` with this name |
| Bloom, n mips | `Bloom::max_mip_dimension` = 2^(n+1), so 32, 128, 256 for 4, 6, 7 mips |

### Choosing the level at first start

1. Integrated GPU: start at Very Low if the adapter name contains `UHD Graphics` or `HD Graphics`, otherwise at Low. Discrete GPU: start at Medium.
2. Render the scene `bench_short` (3 s, chapter 15) hidden behind the loading screen.
3. Mean GPU time below 50 % of the level's budget: go up one level and repeat. Above 100 %: go down one level and stop.
4. At most 3 runs. Save the result. The settings screen has a button "Detect again".

### Dynamic resolution

Every 0.5 s: if the GPU time of the last 30 frames averages above 95 % of the budget, lower the scale by 0.05; below 75 %, raise it by 0.05; stay inside the range. GPU time comes from timestamp queries; without them, from the frame time with the CPU time subtracted. Budget = frame limit, or 33.3 ms at Very Low and 16.6 ms at the other levels.

### Applying changes

Render scale, effects, shadows, lights and lens values change immediately. Texture directory, lightmap files and world material reload the current map's GPU assets behind a loading screen. Renderer and adapter need a restart.

## 6.3 Lens pass

One fragment shader, `lens.wesl`. Projection: rectilinear source to stereographic output.

| Symbol | Definition |
|---|---|
| `a` | Window aspect ratio |
| `F` | Horizontal field of view on screen. Setting 85° to 110°, default 100° |
| `A` | `tan(F/4) · sqrt(a² + 1) / a` |
| `T` | `2A / (1 − A²)` |
| Source half extents | `X = T · a / sqrt(a² + 1)`, `Y = T / sqrt(a² + 1)` |
| Vertical field of view of `WorldCamera` | `2 · atan(Y)`, aspect `a`. Set every frame from the same values as the lens uniform; Bevy's default of 45° makes the picture 1.8 times too big |

Per pixel, with `uv` in 0..1:

1. `p = (uv·2 − 1) · (a, 1) / sqrt(a² + 1)`, `r² = dot(p, p)`
2. `s(A') = p · 2A' / (1 − A'²·r²)`; source `uv' = 0.5 + 0.5 · s / (X, Y)`
3. Sample the world image with bilinear filtering, clamped to the edge.

| Values at 16:9 | F = 85° | F = 100° | F = 110° |
|---|---|---|---|
| `A` | 0.4462 | 0.5350 | 0.5973 |
| Vertical field of view of the source | 57.29° | 72.63° | 84.63° |
| Horizontal field of view of the source | 88.32° | 105.14° | 116.58° |

Effects, applied in this order. `flags` in the uniform switches each one.

| Effect | Formula |
|---|---|
| Colour fringe | Red sampled with `A' = A·(1 − 0.004)`, green with `A`, blue with `A·(1 + 0.004)`; `uv'` clamped |
| Sharpening | 4 neighbours at 1.25 source pixels: `c += 0.35 · (c − mean)`, limited to ±0.08 |
| Chroma blocks | Cb and Cr (BT.709) are taken from the centre of each 4×4 output pixel block |
| Grain | `c += g · 0.045 · (1 − 0.7·luma)`; `g` in −1..1 from a 128×128 blue-noise texture, offset by a new random vector 30 times per second, one texel per output pixel |
| Dark crush | `c = max(c − 0.012, 0) / 0.988` |
| Vignette | `c ·= 1 − 0.55 · smoothstep(0.55, 1.05, r)` |
| Damage edge, low-health desaturation, flash white, fade | Uniform values set by gameplay (5.7, 5.8) |

The setting `lens_strength` (0 to 1, default 1) scales fringe, sharpening, chroma blocks, grain, crush and vignette. Distortion is always on.

| Zoom | Field of view used for `F` |
|---|---|
| Iron and dot | `F' = 2·atan(tan(F/2) / lerp(1, 1.25, ads_t))` |
| Scope | Same with 4.0 or 6.0, applied from `ads_t = 0.8` to 1.0; a scope mask texture is drawn in the lens pass from `ads_t = 0.9`. No second scene render. |

Projection from a world position to the window, used by on-screen markers: transform with the `WorldCamera` matrix to source coordinates `s`, then `q = |s|`, `r = (sqrt(1 + q²) − 1) / (q · A)`, `p = s / q · r`. For `q < 0.0001`: `p = s / (2A)`. Points behind the camera are not drawn.

REN-01 shows the world image unchanged in `LensCamera`; REN-02 adds the projection; REN-11 adds the effects.

## 6.4 Sensor

| Value | Number |
|---|---|
| Exposure | Bevy `AutoExposure` |
| Range | −4 to +6 stops relative to EV100 7 |
| Speed | Brighten 1.2 stops/s, darken 2.6 stops/s |
| Histogram filter | 0.20 to 0.95 |
| Metering mask | Radial: 1.0 at the centre to 0.3 at the corners |
| Effect | Windows burn out when seen from dark rooms, dark rooms open up in about 2 s |
| Bloom | Intensity 0.12, threshold 1.0 above exposed white |
| Motion blur | `shutter_angle` 0.35, `samples` 2 |
| White balance | Fixed per map: 5200 K (`depot`, `tower`), 4300 K (`ward`) |

## 6.5 Lighting

| Light | On static world | On characters, weapons, dynamic props |
|---|---|---|
| Map lamps | Lightmap | Irradiance volume |
| Sun, VL and L | Lightmap | Irradiance volume `full` |
| Sun, M to U | Lightmap | Directional light with shadows, `affects_lightmapped_mesh_diffuse = false`, plus volume `indirect` |
| Sky | Lightmap | Irradiance volume |
| Muzzle flash | Point light | Point light |
| Flashlight | Spot light | Spot light |
| Explosion | Point light, 0.12 s | Point light |

**Until REN-07 there is no baked light.** The client then uses exactly this, at every quality level:

| Temporary light | Value |
|---|---|
| `GlobalAmbientLight` | White, brightness 1000 |
| One `DirectionalLight` | White, illuminance 1500, no shadows, shining from azimuth 210° and elevation 60° |
| Camera exposure | Bevy default (`Exposure::default()`), no auto exposure |
| Tone mapping | `AgX` |

REN-07 removes these lights in every map that has baked files.

| Dynamic light | Value |
|---|---|
| Muzzle flash | 35 ms, 40 000 lm, 3000 K, range 12 m, no shadow; `smg9`, `p9`, `p45` 60 % of that |
| Explosion | 400 000 lm, range 25 m, no shadow |
| Flashlight | 900 lm, 6000 K, inner angle 11°, outer 21°, range 25 m; attached to `s_light` |
| Priority when over the limit | Own lights first, then by distance to the camera |

Characters cast a blob shadow on the ground at every level: a quad of 0.9 m with a radial texture, multiplied, opacity 0.55, fading out at 0.8 m above the ground, aligned to the ground normal.

## 6.6 Materials

| Material | Used for | Implementation |
|---|---|---|
| `WorldLite` | All lightmapped surfaces at VL | Custom `Material`: `bc · (lightmap · exposure + Σ dynamic light diffuse) + emission`. No normal map, no specular. Uses `bevy_pbr::lightmap::lightmap`. Dynamic lights come from its own uniform array of 2 point and 2 spot lights. |
| `StandardMaterial` | World at L to U; characters, weapons and props at all levels | Bevy PBR with `lightmap_exposure` 683.0 |
| `FaceMosaic` | Face shell of other players | Unlit. Pixel blocks of `max(2, head height in pixels / 7)`; colour = skin tone varied ±12 % by a hash of the block, multiplied by the irradiance at the head |
| `Particle` | All particles | Unlit texture atlas × irradiance at the emitter |
| `Glass` | Panes | Alpha blend, 0.15 opacity, reflection probe from L |
| `BulletHole` | Bullet holes | Alpha-blended quad 1 mm above the surface, atlas with 4 variants per impact effect |

`materials.ron` maps a material ID to: texture set, surface ID, tint, roughness factor, `cutout`, `double_sided`, `emissive_strength`. The client creates either material type from the same record.

```rust
pub struct MaterialDef {
    pub id: String, pub surface: String, pub tint: [u8; 3], pub roughness: f32, pub metallic: f32,
    pub cutout: bool, pub double_sided: bool, pub emissive_strength: f32,
}
```

The texture set has the name of the ID. The client loads `cooked/tex/<size>/<id>_bc.ktx2` (2.7); if this file is missing, `cooked/tex/<id>_bc.png`, which `xtask placeholders` writes as a white and grey checker. The texture is multiplied by `tint`.

`materials.ron` starts with one material per surface. The `ART-*` tasks add the final ones. `WorldLite`, `StandardMaterial` and the other names of the table above are shader types, not entries of this file.

<!-- table:materials -->
| ID | Surface | Tint | Roughness | Metallic |
|---|---|---|---|---|
| concrete_plain | concrete | #8C8C88 | 0.90 | 0 |
| brick_plain | brick | #8A4B3A | 0.90 | 0 |
| drywall_plain | drywall | #C9C4B8 | 0.95 | 0 |
| tile_plain | tile | #B9C7BE | 0.40 | 0 |
| wood_plain | wood | #8B6440 | 0.80 | 0 |
| metal_sheet_plain | metal_sheet | #6E7B80 | 0.50 | 1 |
| metal_plain | metal | #5A5F63 | 0.45 | 1 |
| glass_plain | glass | #A8C4C8 | 0.10 | 0 |
| plastic_plain | plastic | #4A5A66 | 0.60 | 0 |
| carpet_plain | carpet | #5B4A52 | 1.00 | 0 |
| fabric_plain | fabric | #7C7A6A | 1.00 | 0 |
| dirt_plain | dirt | #5C4A36 | 1.00 | 0 |
| flesh_plain | flesh | #A05A50 | 0.70 | 0 |

## 6.7 Visibility

1. Find the camera's room from its position; keep the last room if outside all rooms.
2. Portal traversal every frame, on the CPU: start with the full view rectangle of `WorldCamera`. For each portal of the current room that faces the camera, intersect the bounding rectangle of its screen projection with the current rectangle. If the result is not empty, the room behind it is visible; continue there with the smaller rectangle, at most 8 portals deep. A portal that crosses the near plane or is within 0.5 m of the camera counts as filling the current rectangle. Closed leaf doors stop the traversal.
3. Rooms that were not reached get `Visibility::Hidden` on their root entity. Characters, props and particles in these rooms are hidden too.
4. Bevy frustum culling handles the rest. GPU occlusion culling stays off.
5. Room meshes carry `NotShadowCaster`. One low-polygon `shadow_proxy` mesh per map (walls, slabs, stairs, and cover above 1.0 m, built by the cooker from the layout) casts the static shadows. It is on render layer 1; the sun and flashlights use layers 0 and 1, `WorldCamera` uses layer 0. Characters and dynamic props cast shadows on layer 0; hidden ones do not.

The cooked PVS (12.1) is used for the content limits in 2.8, for bot sight (9.4) and for spawn checks, not for drawing.

## 6.8 Effects

Particles use `bevy_hanabi` with fixed-capacity effects, spawned from pools at start. Counts are for factor 1.0.

| ID | Trigger | Particles | Life | Notes |
|---|---|---|---|---|
| `muzzle_flash` | Shot | 1 quad, 3 variants | 35 ms | At `s_muzzle`, random roll |
| `muzzle_smoke` | Shot | 6 | 0.9 s | Rises 0.4 m/s |
| `tracer` | Every 4th shot of `ar556`, `ak762`, `dmr762` | 1 stretched quad | Flight time | 2 cm wide, starts 6 m from the muzzle |
| `casing` | Shot (at action opening) | 1 mesh, CPU simulated | 3 s | 24 at once; bounces once on the floor plane |
| `dust_grey`, `dust_red`, `dust_white` | Impact | 14 | 1.2 s | Along the normal |
| `chips_white`, `splinters`, `dirt`, `glass` | Impact | 10 | 0.8 s | With gravity |
| `sparks` | Impact on metal | 12 | 0.25 s | Stretched |
| `blood` | Hit on a body | 12 | 0.6 s | Plus a wall splat if a surface is within 2 m behind |
| `frag` | Explosion | 60 dust, 30 sparks, 1 flash | 3 s | |
| `smoke_grenade` | Smoke | 48 soft quads | 17 s | Covers the 4.5 m sphere completely at every level; factor does not apply |
| `flash_pop` | Flash | 1 quad, 10 sparks | 0.2 s | |
| `ambient_dust` | Always, in the camera room | 60 | 8 s | Off at VL |

Shape and motion. Sizes in metres, "a → b" over the life time, colours sRGB. "Surface" = tint of the hit surface (6.6). All particles without "gravity" are slowed by `exp(−3·t)`.

| ID | Size | Start speed m/s | Direction | Colour, opacity | Gravity |
|---|---|---|---|---|---|
| `muzzle_flash` | 0.18 | 0 | — | `#FFC68A`, 1, emissive ×20 | no |
| `muzzle_smoke` | 0.05 → 0.25 | 0.5 to 1.5 | Barrel ±10° | `#B0B0B0`, 0.25 → 0 | no |
| `tracer` | 0.02 × 1.5 | Projectile | Flight | `#FFD9A0`, 1, emissive ×10 | no |
| `casing` | Cylinder 0.010 × 0.045; pistols 0.010 × 0.020; `sg12` 0.020 × 0.065 | 2.0 to 3.0 | `s_eject` +X, 20° up, ±10° | `#B08D57`, 1 | yes |
| `dust_*` | 0.04 → 0.30 | 1.5 to 3.0 | Normal ±35° | Surface, 0.5 → 0 | no |
| `chips_white`, `splinters`, `dirt`, `glass` | 0.008 to 0.020 | 2.0 to 5.0 | Normal ±45° | Surface, 1 | yes |
| `sparks` | 0.004 × 0.05 | 4.0 to 9.0 | Normal ±50° | `#FFC070`, 1 → 0, emissive ×10 | yes |
| `blood` | 0.01 → 0.06 | 1.0 to 3.0 | Along the shot ±30° | `#5A0808`, 0.8 → 0 | yes |
| `frag` dust | 0.30 → 2.00 | 2.0 to 8.0 | Sphere | `#8A8378`, 0.7 → 0 | no |
| `frag` sparks | 0.006 × 0.10 | 8.0 to 20.0 | Sphere | `#FFC070`, 1 → 0, emissive ×10 | yes |
| `smoke_grenade` | 2.2 → 3.0 | 0.2 | Sphere | `#C8C8C8`, 0.95 | no |
| `flash_pop` | 0.40, sparks 0.004 × 0.05 | 0, sparks 3.0 to 6.0 | Sphere | `#FFFFFF`, 1, emissive ×50 | sparks |
| `ambient_dust` | 0.003 | 0.05 | Random | `#FFFFFF`, 0.3 | no |

`xtask placeholders` generates the textures: `particle_soft` (64 × 64, white, opacity `(1 − r)²`), `particle_hard` (white disc), `blob_shadow` (black, opacity `(1 − r²)²`), `bullet_hole_<effect>_<0 to 3>` (64 × 64, dark disc of radius 8 pixels with a random rim, seed = variant), `scope_mask` (1024 × 1024, black outside a circle of 0.46 × height). They are final for 1.0 unless an `ART-*` task replaces them.

The setting "Blood" (on, off) removes `blood` and splats.

## 6.9 Pipeline warm-up

During `Boot` a hidden scene renders one instance of every combination of material, mesh layout and lighting feature used at the selected level. `Boot` ends when `PipelineCache::waiting_pipelines()` is empty for 10 frames. The driver pipeline cache is saved to the data directory. No pipeline may be created during `InMatch`; the benchmark reports violations.

## 6.10 GPU time budgets in milliseconds

| Part | VL (UHD 620) | L (Iris Xe / Vega 8) | M (RX 580) |
|---|---|---|---|
| Shadows and prepass | — | — | 2.6 |
| World | 11.0 | 5.2 | 4.2 |
| Characters, weapon | 5.0 | 2.4 | 1.6 |
| Transparent, particles | 3.0 | 1.4 | 1.2 |
| Anti-aliasing | 0.8 | 0.6 | 0.9 |
| Exposure, bloom, tone mapping | 1.5 | 1.2 | 1.0 |
| Lens pass and output | 3.0 | 1.4 | 0.8 |
| UI | 0.7 | 0.3 | 0.2 |
| **Sum** | **25.0** | **12.5** | **12.5** |
| Frame budget | 33.3 | 16.6 | 16.6 |

High and Ultra are measured only by their total frame time.

## 6.11 CPU time budgets in milliseconds

Offline match with 9 bots on the reference CPU of each level.

| Part | VL (i5-8250U) | L | M |
|---|---|---|---|
| Client main thread per frame | 7.0 | 5.0 | 3.5 |
| Render thread per frame | 7.0 | 5.0 | 3.5 |
| Embedded server per tick, average | 4.0 | 3.0 | 2.5 |
| Audio thread per 10 ms block | 2.0 | 1.5 | 1.0 |
