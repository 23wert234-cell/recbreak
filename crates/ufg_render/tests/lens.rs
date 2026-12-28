//! REN-02 (SPEC.md 6.3): the lens projection table, the world → window → world
//! round trip below 0.5 px, and the zoom field of view.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_render::lens::*;

/// 16:9 window, as in the table of SPEC.md 6.3.
const A_16_9: f64 = 16.0 / 9.0;

/// The table of SPEC.md 6.3 at 16:9: (F, A, vertical FOV°, horizontal FOV°).
const TABLE: [(f64, f64, f64, f64); 3] = [
    (85.0, 0.4462, 57.29, 88.32),
    (100.0, 0.5350, 72.63, 105.14),
    (110.0, 0.5973, 84.63, 116.58),
];

#[test]
fn lens_table_matches_spec() {
    for (f, a, vfov, hfov) in TABLE {
        let a_const = lens_a(f, A_16_9);
        let v = source_vertical_fov(A_16_9, a_const).to_degrees();
        let h = source_horizontal_fov(A_16_9, a_const).to_degrees();
        // Compare at the table's precision (A to 4 dp, FOV to 2 dp).
        let ra = (a_const * 1.0e4).round() / 1.0e4;
        let rv = (v * 1.0e2).round() / 1.0e2;
        let rh = (h * 1.0e2).round() / 1.0e2;
        assert!((ra - a).abs() < 1.0e-4, "F={f}: A {ra} != {a}");
        assert!((rv - vfov).abs() < 1.0e-2, "F={f}: vfov {rv} != {vfov}");
        assert!((rh - hfov).abs() < 1.0e-2, "F={f}: hfov {rh} != {hfov}");
    }
}

#[test]
fn round_trip_world_window_world_below_half_pixel() {
    // World image (source) at 1280×720; the window at the same size.
    let (w, h) = (1280.0, 720.0);
    let near = 1.0e-4;
    // Source uv points spanning the image, including the centre and edges.
    let points = [
        [0.5, 0.5],
        [0.0, 0.0],
        [1.0, 1.0],
        [0.25, 0.75],
        [0.9, 0.1],
        [0.5 + near, 0.5],
    ];
    for f in [85.0, 100.0, 110.0] {
        let a_const = lens_a(f, A_16_9);
        for src in points {
            let win = source_uv_to_window_uv(src, A_16_9, a_const, near);
            let back = window_uv_to_source_uv(win, A_16_9, a_const);
            // Error in source pixels (the world image resolution).
            let err_x = (back[0] - src[0]).abs() * w;
            let err_y = (back[1] - src[1]).abs() * h;
            assert!(
                err_x < 0.5 && err_y < 0.5,
                "F={f} src={src:?} → win={win:?} → back={back:?}: \
                 error ({err_x:.3}, {err_y:.3}) px >= 0.5"
            );
        }
    }
}

#[test]
fn iron_dot_zoom_narrows_fov() {
    // At ads_t = 0 the multiplier is 1, so F' = F.
    let f = iron_dot_zoom_f(100.0, 0.0, 1.25);
    assert!((f - 100.0).abs() < 1.0e-9, "ads_t=0: F' {f} != 100");
    // At ads_t = 1 the multiplier is 1.25, so F' < F (zoomed in).
    let f1 = iron_dot_zoom_f(100.0, 1.0, 1.25);
    assert!(f1 < 100.0, "ads_t=1: F' {f1} not < 100");
    // F' = 2·atan(tan(F/2)/1.25).
    let expected = 2.0
        * ((100.0f64.to_radians() / 2.0).tan() / 1.25)
            .atan()
            .to_degrees();
    assert!((f1 - expected).abs() < 1.0e-9, "F' {f1} != {expected}");
}

#[test]
fn scope_zoom_ramps_between_start_and_one() {
    // Below the start, no zoom: F' = F.
    let f0 = scope_zoom_f(100.0, 0.7, 4.0, 0.8);
    assert!((f0 - 100.0).abs() < 1.0e-9, "ads_t=0.7: F' {f0} != 100");
    // At ads_t = 1 the multiplier is the full scope value.
    let f1 = scope_zoom_f(100.0, 1.0, 4.0, 0.8);
    let expected = 2.0
        * ((100.0f64.to_radians() / 2.0).tan() / 4.0)
            .atan()
            .to_degrees();
    assert!((f1 - expected).abs() < 1.0e-9, "F' {f1} != {expected}");
    assert!(f1 < f0, "scope zoom did not narrow the FOV");
}

#[test]
fn projection_is_stereographic_not_linear() {
    // A rectilinear (linear) projection would map window uv proportionally to
    // source uv. The stereographic projection bends it: a point at 0.75 of the
    // window does not land at 0.75 of the source.
    let a_const = lens_a(100.0, A_16_9);
    let mid = window_uv_to_source_uv([0.75, 0.5], A_16_9, a_const);
    assert!(
        (mid[0] - 0.75).abs() > 1.0e-3,
        "window 0.75 mapped to source {} which should differ from 0.75",
        mid[0]
    );
    // The window corner maps to the source corner: the source image is sized to
    // exactly cover the window's field of view.
    let corner = window_uv_to_source_uv([1.0, 1.0], A_16_9, a_const);
    assert!(
        (corner[0] - 1.0).abs() < 1.0e-6 && (corner[1] - 1.0).abs() < 1.0e-6,
        "corner {corner:?} != (1, 1)"
    );
    // The centre maps to the centre.
    let centre = window_uv_to_source_uv([0.5, 0.5], A_16_9, a_const);
    assert!(
        (centre[0] - 0.5).abs() < 1.0e-9 && (centre[1] - 0.5).abs() < 1.0e-9,
        "centre {centre:?} != centre"
    );
}
