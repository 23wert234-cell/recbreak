//! SPEC.md 5.6 — hitboxes: the function and the data. Task DMG-01.
//!
//! 15.7: every expected value comes from the spec table of 5.6, parsed
//! from `docs/spec/05-combat.md`; the tests use the same functions and
//! data as the game (`body_hitboxes`, `load_all`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data::Hitboxes;
use ufg_sim::aim::AimState;
use ufg_sim::hitbox::body_hitboxes;
use ufg_sim::movement::MotorState;

const SPEC: &str = include_str!("../../../docs/spec/05-combat.md");

fn hitboxes() -> Hitboxes {
    ufg_core::data::load_all().expect("load_all").hitboxes
}

/// One row of the 5.6 table: name, standing a/b, crouched a/b, radius.
struct Row {
    name: &'static str,
    stand_a: [f64; 3],
    stand_b: [f64; 3],
    crouch_a: [f64; 3],
    crouch_b: [f64; 3],
    radius: f64,
}

fn parse_point(cell: &str) -> [f64; 3] {
    let inner = cell.trim().trim_start_matches('(').trim_end_matches(')');
    let mut parts = inner.split(',').map(|p| {
        p.trim()
            .replace('\u{2212}', "-")
            .parse::<f64>()
            .expect("number in spec table")
    });
    [
        parts.next().expect("x"),
        parts.next().expect("y"),
        parts.next().expect("z"),
    ]
}

/// The ten rows of the 5.6 table, parsed from the spec text.
fn spec_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut in_section = false;
    let mut header = true;
    for line in SPEC.lines() {
        if line.starts_with("## 5.6") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if !line.starts_with('|') {
            if !rows.is_empty() {
                break;
            }
            continue;
        }
        if header {
            header = false;
            continue;
        }
        if line.replace(['|', '-', ' ', ':'], "").is_empty() {
            continue; // separator row
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').collect();
        assert_eq!(cells.len(), 4, "row has 4 cells: {line}");
        let names = [
            "head",
            "neck",
            "chest",
            "abdomen",
            "pelvis",
            "upper_arm_r",
            "forearm_r",
            "thigh_r",
            "calf_r",
            "foot_r",
        ];
        let idx = rows.len();
        rows.push(Row {
            name: names[idx],
            stand_a: parse_point(cells[1].split('–').next().expect("a")),
            stand_b: parse_point(cells[1].split('–').nth(1).expect("b")),
            crouch_a: parse_point(cells[2].split('–').next().expect("a")),
            crouch_b: parse_point(cells[2].split('–').nth(1).expect("b")),
            radius: cells[3].trim().parse().expect("radius"),
        });
    }
    assert_eq!(rows.len(), 10, "the 5.6 table has 10 rows");
    rows
}

/// A neutral motor and aim: yaw 0, pitch 0, no lean, no stance.
fn neutral(pos: [f32; 3]) -> (MotorState, AimState) {
    (
        MotorState::new(pos, 100.0),
        AimState {
            view_yaw_deg: 0.0,
            view_pitch_deg: 0.0,
            off_yaw_deg: 0.0,
            off_pitch_deg: 0.0,
        },
    )
}

fn close(a: [f64; 3], b: &[f64], eps: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= eps)
}

/// The done-when of 16-tasks: the capsules match the table in both
/// poses. Every value of the 5.6 table is compared, cell by cell, in
/// the stand and crouch poses at yaw 0, pitch 0, no lean. The left side
/// mirrors X.
#[test]
fn capsules_match_the_table_in_both_poses() {
    let hb = hitboxes();
    let rows = spec_rows();
    for stance_t in [0.0f32, 1.0] {
        let (mut motor, aim) = neutral([0.0, 0.0, 0.0]);
        motor.stance_t = stance_t;
        let out = body_hitboxes(&motor, &aim, &hb);
        assert_eq!(out.len(), 15);

        // File order: the ten table rows, each with its mirror on the
        // left (5.6: "Left-side capsules mirror X"). Index 0–4 are the
        // single capsules; from 5 on, odd indices are the left capsule
        // (X mirrored) and even indices the right one from the table.
        for (i, cap) in out.iter().enumerate() {
            let (row, sign): (&Row, f64) = if i < 5 {
                (&rows[i], 1.0)
            } else {
                (&rows[5 + (i - 5) / 2], if i % 2 == 1 { -1.0 } else { 1.0 })
            };
            let (a, b) = if stance_t == 0.0 {
                (&row.stand_a, &row.stand_b)
            } else {
                (&row.crouch_a, &row.crouch_b)
            };
            let ea = [sign * a[0], a[1], a[2]];
            let eb = [sign * b[0], b[1], b[2]];
            assert_eq!(
                cap.name,
                expected_name(row.name, i % 2 == 1 && i >= 5),
                "capsule {i}"
            );
            assert!(
                close([cap.a[0], cap.a[1], cap.a[2]], &ea, 1e-9),
                "capsule {} a {:?} != {:?}",
                cap.name,
                cap.a,
                ea
            );
            assert!(
                close([cap.b[0], cap.b[1], cap.b[2]], &eb, 1e-9),
                "capsule {} b {:?} != {:?}",
                cap.name,
                cap.b,
                eb
            );
            assert!(
                (cap.radius - row.radius).abs() <= 1e-9,
                "capsule {} radius {}",
                cap.name,
                cap.radius
            );
        }
    }
}

fn expected_name(table_name: &str, is_left: bool) -> String {
    if is_left {
        format!("{}_l", &table_name[..table_name.len() - 2])
    } else {
        table_name.to_string()
    }
}

/// 5.6 step 2: neck, head, chest and arms rotate around the pelvis
/// centre by 0.6 × view pitch, limited to ±40°; the other capsules do
/// not move.
#[test]
fn pitch_rotates_around_the_pelvis_centre() {
    let hb = hitboxes();
    let (motor, mut aim) = neutral([0.0, 0.0, 0.0]);
    aim.view_pitch_deg = 50.0; // 0.6 × 50 = 30°, inside the limit
    let out = body_hitboxes(&motor, &aim, &hb);

    // The pelvis centre of the standing pose: (0, 0.92, 0). The head a
    // point (0, 1.62, −0.04) is 0.70 above and 0.04 behind it; a 30°
    // rotation gives (0, 0.92 + 0.70·cos30 + 0.04·sin30, 0.70·sin30 −
    // 0.04·cos30).
    let t = (30f64).to_radians();
    let expect_a = [
        0.0,
        0.92 + 0.70 * t.cos() + 0.04 * t.sin(),
        0.70 * t.sin() - 0.04 * t.cos(),
    ];
    let head = out.iter().find(|c| c.name == "head").expect("head");
    assert!(
        close([head.a[0], head.a[1], head.a[2]], &expect_a, 1e-6),
        "head a {:?} != {:?}",
        head.a,
        expect_a
    );

    // The abdomen (index 3) is not rotated: (0, 1.02, 0) – (0, 1.10, 0).
    let abdomen = out.iter().find(|c| c.name == "abdomen").expect("abdomen");
    assert!(close(
        [abdomen.a[0], abdomen.a[1], abdomen.a[2]],
        &[0.0, 1.02, 0.0],
        1e-9
    ));

    // The limit: 100° of view pitch gives 40°, not 60°.
    aim.view_pitch_deg = 100.0;
    let out = body_hitboxes(&motor, &aim, &hb);
    let t = (40f64).to_radians();
    let expect_a = [
        0.0,
        0.92 + 0.70 * t.cos() + 0.04 * t.sin(),
        0.70 * t.sin() - 0.04 * t.cos(),
    ];
    let head = out.iter().find(|c| c.name == "head").expect("head");
    assert!(
        close([head.a[0], head.a[1], head.a[2]], &expect_a, 1e-6),
        "head a {:?} != {:?}",
        head.a,
        expect_a
    );
}

/// 5.6 step 3: lean shifts chest and arms 0.16 m, neck 0.24 m, head
/// 0.32 m at full lean, along X (1.12: lean to the right is positive).
#[test]
fn lean_shifts_the_upper_capsules() {
    let hb = hitboxes();
    let (mut motor, aim) = neutral([0.0, 0.0, 0.0]);
    motor.lean = 1.0;
    let out = body_hitboxes(&motor, &aim, &hb);

    // Each capsule shifts by its spec value from its own X: chest and
    // arms 0.16, neck 0.24, head 0.32 (5.6 step 3). The table lists the
    // right capsules; the left ones mirror X.
    let rows = spec_rows();
    for (name, row, left, shift) in [
        ("head", 0usize, false, 0.32f64),
        ("neck", 1, false, 0.24),
        ("chest", 2, false, 0.16),
        ("upper_arm_l", 5, true, 0.16),
        ("upper_arm_r", 5, false, 0.16),
        ("forearm_l", 6, true, 0.16),
        ("forearm_r", 6, false, 0.16),
    ] {
        let base = rows[row].stand_a[0] * if left { -1.0 } else { 1.0 };
        let cap = out.iter().find(|c| c.name == name).expect(name);
        assert!(
            (cap.a[0] - (base + shift)).abs() <= 1e-9,
            "{name} a[0] {} != {}",
            cap.a[0],
            base + shift
        );
    }
    // The abdomen, pelvis and legs do not shift.
    for name in [
        "abdomen", "pelvis", "thigh_l", "thigh_r", "calf_l", "calf_r", "foot_l", "foot_r",
    ] {
        let cap = out.iter().find(|c| c.name == name).expect(name);
        let base = hb.stand.iter().find(|c| c.name == name).expect(name).a[0];
        assert!((cap.a[0] - base).abs() <= 1e-9, "{name} moved");
    }

    // Full left lean mirrors the shift.
    motor.lean = -1.0;
    let out = body_hitboxes(&motor, &aim, &hb);
    let head = out.iter().find(|c| c.name == "head").expect("head");
    assert!((head.a[0] + 0.32).abs() <= 1e-9);
}

/// 5.6 step 4: rotate by view yaw (1.12: `Quat::from_rotation_y(-yaw)`)
/// and add the body position. At yaw 90 the body faces east (+X) and
/// its right side points south (+Z).
#[test]
fn yaw_and_position_move_the_body() {
    let hb = hitboxes();
    let (motor, mut aim) = neutral([10.0, 0.0, 20.0]);
    aim.view_yaw_deg = 90.0;
    let out = body_hitboxes(&motor, &aim, &hb);

    // upper_arm_r a (0.21, 1.40, 0): right = south at yaw 90, so the
    // point moves to (10, 1.40, 20 + 0.21).
    let arm = out.iter().find(|c| c.name == "upper_arm_r").expect("arm");
    assert!(
        close([arm.a[0], arm.a[1], arm.a[2]], &[10.0, 1.40, 20.21], 1e-9),
        "arm a {:?}",
        arm.a
    );

    // head a (0, 1.62, −0.04): −0.04 behind becomes +0.04 east.
    let head = out.iter().find(|c| c.name == "head").expect("head");
    assert!(
        close(
            [head.a[0], head.a[1], head.a[2]],
            &[10.04, 1.62, 20.0],
            1e-9
        ),
        "head a {:?}",
        head.a
    );
}
