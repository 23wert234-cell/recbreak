//! REN-02 (SPEC.md 6.3): the field of view table, the world → window → world
//! round trip below 0.5 px, and the zoom field of view.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_render::lens::*;

/// 16:9 window, as in the table of SPEC.md 6.3.
const A_16_9: f64 = 16.0 / 9.0;

const SPEC: &str = include_str!("../../../docs/spec/06-rendering.md");

/// The row "Vertical field of view" of the 16:9 table, from the spec itself.
#[test]
fn field_of_view_table_matches_spec() {
    let row = SPEC
        .lines()
        .skip_while(|l| !l.starts_with("| Values at 16:9 |"))
        .find(|l| l.starts_with("| Vertical field of view"))
        .unwrap();
    let values: Vec<f64> = row
        .split('|')
        .skip(2)
        .filter_map(|c| c.trim().trim_end_matches('°').parse().ok())
        .collect();
    assert_eq!(values.len(), 3, "{row}");
    for (f, want) in [80.0, 106.0, 120.0].into_iter().zip(values) {
        let v = vertical_fov(f, A_16_9).to_degrees();
        assert!((v - want).abs() < 0.006, "F={f}: {v} != {want}");
    }
}

#[test]
fn round_trip_world_window_world_below_half_pixel() {
    for f in [80.0, 106.0, 120.0] {
        for uv in [[0.5, 0.5], [0.0, 0.0], [1.0, 1.0], [0.25, 0.75], [0.9, 0.1]] {
            let p = window_uv_to_camera(uv, f, A_16_9);
            let far = [p[0] * 7.0, p[1] * 7.0, p[2] * 7.0];
            let back = camera_to_window_uv(far, f, A_16_9).unwrap();
            assert!(
                (back[0] - uv[0]).abs() * 1280.0 < 0.5,
                "F={f} {uv:?} {back:?}"
            );
            assert!(
                (back[1] - uv[1]).abs() * 720.0 < 0.5,
                "F={f} {uv:?} {back:?}"
            );
        }
        assert_eq!(camera_to_window_uv([0.0, 0.0, 1.0], f, A_16_9), None);
        // A point above the middle is in the upper half of the window.
        assert!(camera_to_window_uv([0.0, 0.2, -1.0], f, A_16_9).unwrap()[1] < 0.5);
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
