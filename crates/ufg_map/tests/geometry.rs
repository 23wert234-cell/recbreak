//! BUG-21 — geometry build and check (SPEC.md 12.8). The counts table
//! is read from the spec file itself (AGENTS.md rule).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use ufg_map::geometry::{Geometry, build, check};
use ufg_map::mapbin::Part;

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn counts_row(map: &str) -> [usize; 11] {
    let spec = fs::read_to_string(
        workspace_root()
            .join("docs")
            .join("spec")
            .join("12-maps.md"),
    )
    .expect("read 12-maps.md");
    let line = spec
        .lines()
        .find(|l| l.starts_with(&format!("| {map} |")) && l.matches('|').count() == 13)
        .unwrap_or_else(|| panic!("counts row for {map}"));
    line.split('|')
        .skip(2)
        .take(11)
        .map(|c| c.trim().parse().expect("count"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("11 columns")
}

fn part_counts(g: &Geometry) -> [usize; 9] {
    let mut counts = [0usize; 9];
    for s in &g.solids {
        let i = match s.part {
            Part::Floor => 0,
            Part::Ceiling => 1,
            Part::Wall => 2,
            Part::Opening => 3,
            Part::Stair => 4,
            Part::Platform => 5,
            Part::Railing => 6,
            Part::Cover => 7,
            Part::Extra => 8,
            Part::Prop => unreachable!("no prop solids in greybox"),
        };
        counts[i] += 1;
    }
    counts
}

#[test]
fn counts_match_the_spec_table() {
    for id in ["depot", "tower", "ward", "range", "testbox"] {
        let layout = ufg_map::load(id).unwrap();
        let g = build(&layout).expect("build");
        let row = counts_row(id);
        let counts = part_counts(&g);
        let want: [usize; 9] = row[..9].try_into().unwrap();
        assert_eq!(counts, want, "{id} solid counts vs spec");
        assert_eq!(g.portals.len(), row[9], "{id} portals");
        assert_eq!(
            g.doors.iter().filter(|d| d.leaf).count(),
            row[10],
            "{id} leaf doors"
        );
    }
}

#[test]
fn check_finds_no_violations() {
    for id in ["depot", "tower", "ward", "range", "testbox"] {
        let layout = ufg_map::load(id).unwrap();
        let g = build(&layout).unwrap();
        let errors = check(&layout, &g);
        assert!(errors.is_empty(), "{id}: {errors:?}");
    }
}

#[test]
fn a_removed_wall_breaks_the_seal() {
    let layout = ufg_map::load("depot").unwrap();
    let mut g = build(&layout).unwrap();
    let idx = g
        .solids
        .iter()
        .position(|s| s.part == Part::Wall)
        .expect("a wall");
    g.solids.remove(idx);
    let errors = check(&layout, &g);
    assert!(
        errors.iter().any(|e| e.contains("not sealed")),
        "{errors:?}"
    );
}

#[test]
fn a_box_in_a_door_blocks_it() {
    let layout = ufg_map::load("depot").unwrap();
    let mut g = build(&layout).unwrap();
    let d = layout.doors.iter().find(|d| d.a != d.b).unwrap();
    let at = d.at as f32;
    let y = d.y as f32;
    let (lo, hi) = match d.axis.as_str() {
        "x" => (
            [d.wall as f32 - 0.1, y, at - 0.1],
            [d.wall as f32 + 0.1, y + 0.5, at + 0.1],
        ),
        _ => (
            [at - 0.1, y, d.wall as f32 - 0.1],
            [at + 0.1, y + 0.5, d.wall as f32 + 0.1],
        ),
    };
    g.solids.push(ufg_map::mapbin::Solid {
        shape: ufg_map::mapbin::Shape::Box { min: lo, max: hi },
        surface: 0,
        layer: ufg_map::mapbin::Layer::World,
        part: Part::Extra,
        room: 0,
    });
    let errors = check(&layout, &g);
    assert!(
        errors
            .iter()
            .any(|e| e.contains(&format!("door {} is blocked", d.id))),
        "{errors:?}"
    );
}

#[test]
fn building_without_holes_blocks_the_stairs() {
    let layout = ufg_map::load("depot").unwrap();
    let mut bare = ufg_core::data::Layout {
        holes: Vec::new(),
        ..layout.clone()
    };
    bare.id = layout.id.clone();
    let g = build(&bare).unwrap();
    let errors = check(&bare, &g);
    assert!(
        errors.iter().any(|e| e.contains("stairs are not free")),
        "{errors:?}"
    );
}

/// No wall, floor or ceiling has a gap: just behind every point of a room's
/// six sides is a solid, except in door openings, openings and slab holes.
/// Joining columns once lost all cells but the last one.
#[test]
fn rooms_are_closed() {
    let mut gaps: Vec<String> = Vec::new();
    for id in ["depot", "tower", "ward", "range", "testbox"] {
        let layout = ufg_map::load(id).unwrap();
        let g = build(&layout).unwrap();
        let solid_at = |p: [f64; 3], own: Option<usize>| {
            g.solids
                .iter()
                .filter(|s| own.is_none_or(|r| r == s.room as usize))
                .any(|s| match &s.shape {
                    ufg_map::mapbin::Shape::Box { min, max } => (0..3)
                        .all(|i| p[i] as f32 > min[i] - 0.001 && (p[i] as f32) < max[i] + 0.001),
                    _ => false,
                })
        };
        for (ri, r) in layout.rooms.iter().enumerate() {
            let range = [r.x, r.y, r.z];
            for axis in 0..3 {
                let (u, v) = [(2, 1), (0, 2), (0, 1)][axis];
                for (plane, out) in [(range[axis][0], -1.0), (range[axis][1], 1.0)] {
                    let mut a = range[u][0] + 0.15;
                    while a < range[u][1] {
                        let mut b = range[v][0] + 0.15;
                        while b < range[v][1] {
                            let mut p = [0.0; 3];
                            (p[u], p[v]) = (a, b);
                            // A wall is 0.1 m inside (shared) or 0.3 m outside.
                            let closed = [-0.05, 0.05].iter().any(|d| {
                                p[axis] = plane + out * d;
                                // Walls must be the room's own: the neighbour
                                // has only its own half.
                                solid_at(p, (axis != 1).then_some(ri))
                            });
                            let hole = if axis == 1 {
                                layout.holes.iter().any(|h| {
                                    (h.below == r.id || h.room == r.id)
                                        && p[0] > h.x[0]
                                        && p[0] < h.x[1]
                                        && p[2] > h.z[0]
                                        && p[2] < h.z[1]
                                })
                            } else {
                                layout.doors.iter().any(|d| {
                                    let on = if d.axis == "x" { 0 } else { 2 };
                                    on == axis
                                        && (d.wall - plane).abs() < 0.001
                                        && (a - d.at).abs() < d.width / 2.0
                                        && b > d.y
                                        && b < d.y + ufg_map::door_height(d.width)
                                })
                            };
                            if !closed && !hole && gaps.len() < 12 {
                                gaps.push(format!("{id} {} at {p:.2?}", r.id));
                            }
                            b += 0.3;
                        }
                        a += 0.3;
                    }
                }
            }
        }
    }
    assert!(gaps.is_empty(), "gaps:\n{}", gaps.join("\n"));
}
