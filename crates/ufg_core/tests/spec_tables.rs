//! Every value copied from the spec tables in `docs/spec/12-maps.md` is
//! compared against the layout files, cell by cell (AGENTS.md rule).
//! Every one of the twelve 12.8 lists of every map is checked: the lists
//! with a spec table cell by cell, the lists without one must be empty.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data;

const SPEC: &str = include_str!("../../../docs/spec/12-maps.md");
const SPEC_RENDER: &str = include_str!("../../../docs/spec/06-rendering.md");
const SPEC_ASSETS: &str = include_str!("../../../docs/spec/02-assets.md");

/// The twelve layout lists of SPEC.md 12.8.
const LISTS: [&str; 12] = [
    "rooms",
    "doors",
    "flights",
    "platforms",
    "holes",
    "railings",
    "openings",
    "cover",
    "solids",
    "entries",
    "objects",
    "targets",
];

/// Rows of one `<!-- table:name -->` markdown table, header and separator
/// removed, cells trimmed.
fn table(name: &str) -> Vec<Vec<String>> {
    table_in(SPEC, name)
}

fn table_in(spec: &str, name: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut collecting = false;
    let mut header = true;
    for line in spec.lines() {
        if line.starts_with("<!-- table:") {
            collecting = line == format!("<!-- table:{name} -->");
            header = true;
            continue;
        }
        if !collecting {
            continue;
        }
        if !line.starts_with('|') {
            collecting = false;
            continue;
        }
        if header {
            header = false;
            continue;
        }
        if line.replace(['|', '-', ' ', ':'], "").is_empty() {
            continue; // separator row
        }
        rows.push(
            line.trim_matches('|')
                .split('|')
                .map(|c| c.trim().to_owned())
                .collect(),
        );
    }
    rows
}

fn num(s: &str) -> f64 {
    s.trim()
        .parse()
        .unwrap_or_else(|e| panic!("spec number {s:?}: {e}"))
}

fn range(s: &str) -> Vec<f64> {
    s.split(',').map(num).collect()
}

fn tags(s: &str) -> Vec<String> {
    if s.trim().is_empty() {
        Vec::new()
    } else {
        s.split(',').map(|t| t.trim().to_owned()).collect()
    }
}

fn layout(map: &str) -> data::Layout {
    match data::parse_file(
        map,
        match map {
            "depot" => data::DEPOT_RON,
            "tower" => data::TOWER_RON,
            "ward" => data::WARD_RON,
            "range" => data::RANGE_RON,
            _ => data::TESTBOX_RON,
        },
    ) {
        Ok(data::Section::Layout(l)) => l,
        Ok(other) => panic!(
            "{map}: expected Layout, got {:?}",
            core::mem::discriminant(&other)
        ),
        Err(e) => panic!("{map}: {e}"),
    }
}

/// Length of every 12.8 list of one layout.
fn lengths(l: &data::Layout) -> [usize; 12] {
    [
        l.rooms.len(),
        l.doors.len(),
        l.flights.len(),
        l.platforms.len(),
        l.holes.len(),
        l.railings.len(),
        l.openings.len(),
        l.cover.len(),
        l.solids.len(),
        l.entries.len(),
        l.objects.len(),
        l.targets.len(),
    ]
}

fn check_rooms(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.rooms"));
    assert_eq!(rows.len(), l.rooms.len(), "{map}.rooms row count");
    for (row, room) in rows.iter().zip(&l.rooms) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), room.id, "{map}.rooms row {}", c(0));
        assert_eq!(c(1), room.name, "{map}.rooms {} name", room.id);
        assert_eq!(range(c(2)), room.x, "{map}.rooms {} x", room.id);
        assert_eq!(range(c(3)), room.z, "{map}.rooms {} z", room.id);
        assert_eq!(range(c(4)), room.y, "{map}.rooms {} y", room.id);
        assert_eq!(c(5), room.floor, "{map}.rooms {} material", room.id);
        assert_eq!(c(6), room.wall, "{map}.rooms {} wall", room.id);
        assert_eq!(tags(c(7)), room.tags, "{map}.rooms {} tags", room.id);
    }
}

fn check_doors(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.doors"));
    assert_eq!(rows.len(), l.doors.len(), "{map}.doors row count");
    for (row, door) in rows.iter().zip(&l.doors) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), door.id, "{map}.doors row {}", c(0));
        assert_eq!(c(1), door.a, "{map}.doors {} a", door.id);
        assert_eq!(c(2), door.b, "{map}.doors {} b", door.id);
        let mut axis = c(3).split('=');
        let (axis_name, wall) = (axis.next().unwrap(), axis.next().unwrap());
        assert_eq!(axis_name, door.axis, "{map}.doors {} axis", door.id);
        assert_eq!(num(wall), door.wall, "{map}.doors {} wall", door.id);
        assert_eq!(num(c(4)), door.at, "{map}.doors {} at", door.id);
        assert_eq!(num(c(5)), door.y, "{map}.doors {} y", door.id);
        assert_eq!(num(c(6)), door.width, "{map}.doors {} width", door.id);
        assert_eq!(c(7), door.kind, "{map}.doors {} type", door.id);
        // The Cost column exists on ward only; every other table implies 0.
        let cost = if row.len() > 8 { num(c(8)) } else { 0.0 };
        assert_eq!(f64::from(door.cost), cost, "{map}.doors {} cost", door.id);
    }
}

fn check_flights(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.flights"));
    assert_eq!(rows.len(), l.flights.len(), "{map}.flights row count");
    for (row, f) in rows.iter().zip(&l.flights) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), f.room, "{map}.flights room {}", c(0));
        assert_eq!(range(c(1)), f.x, "{map}.flights {} x", f.room);
        assert_eq!(range(c(2)), f.z, "{map}.flights {} z", f.room);
        assert_eq!(range(c(3)), f.y, "{map}.flights {} y", f.room);
        assert_eq!(num(c(4)) as u32, f.steps, "{map}.flights {} steps", f.room);
        assert_eq!(c(5), f.rises, "{map}.flights {} rises", f.room);
        assert_eq!(c(6), f.surface, "{map}.flights {} surface", f.room);
    }
}

fn check_platforms(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.platforms"));
    assert_eq!(rows.len(), l.platforms.len(), "{map}.platforms row count");
    for (row, p) in rows.iter().zip(&l.platforms) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), p.room, "{map}.platforms room {}", c(0));
        assert_eq!(range(c(1)), p.x, "{map}.platforms {} x", p.name);
        assert_eq!(range(c(2)), p.z, "{map}.platforms {} z", p.name);
        assert_eq!(num(c(3)), p.top, "{map}.platforms {} top", p.name);
        assert_eq!(
            num(c(4)),
            p.thickness,
            "{map}.platforms {} thickness",
            p.name
        );
        assert_eq!(c(5), p.surface, "{map}.platforms {} surface", p.name);
        assert_eq!(c(6), p.name, "{map}.platforms row {}", c(6));
    }
}

fn check_holes(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.holes"));
    assert_eq!(rows.len(), l.holes.len(), "{map}.holes row count");
    for (row, h) in rows.iter().zip(&l.holes) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), h.room, "{map}.holes room {}", c(0));
        assert_eq!(c(1), h.below, "{map}.holes {} below", h.room);
        assert_eq!(range(c(2)), h.x, "{map}.holes {} x", h.room);
        assert_eq!(range(c(3)), h.z, "{map}.holes {} z", h.room);
    }
}

fn check_railings(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.railings"));
    assert_eq!(rows.len(), l.railings.len(), "{map}.railings row count");
    for (row, r) in rows.iter().zip(&l.railings) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), r.room, "{map}.railings room {}", c(0));
        assert_eq!(range(c(1)), r.x, "{map}.railings {} x", r.room);
        assert_eq!(range(c(2)), r.z, "{map}.railings {} z", r.room);
        assert_eq!(num(c(3)), r.y, "{map}.railings {} bottom y", r.room);
        assert_eq!(c(4), r.surface, "{map}.railings {} surface", r.room);
    }
}

fn check_openings(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.openings"));
    assert_eq!(rows.len(), l.openings.len(), "{map}.openings row count");
    for (row, o) in rows.iter().zip(&l.openings) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), o.room, "{map}.openings room {}", c(0));
        assert_eq!(c(1), o.side, "{map}.openings {} side", o.room);
        let centres: Vec<f64> = range(c(2));
        assert_eq!(centres, o.at, "{map}.openings {} centres", o.room);
        assert_eq!(num(c(3)), o.width, "{map}.openings {} width", o.room);
        assert_eq!(range(c(4)), o.y, "{map}.openings {} y", o.room);
    }
}

fn check_cover(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.cover"));
    assert_eq!(rows.len(), l.cover.len(), "{map}.cover row count");
    for (row, cover) in rows.iter().zip(&l.cover) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), cover.room, "{map}.cover {} room", cover.room);
        assert_eq!(num(c(1)), cover.x, "{map}.cover {} x", cover.room);
        assert_eq!(num(c(2)), cover.z, "{map}.cover {} z", cover.room);
        assert_eq!(num(c(3)), cover.w, "{map}.cover {} w", cover.room);
        assert_eq!(num(c(4)), cover.d, "{map}.cover {} d", cover.room);
        assert_eq!(num(c(5)), cover.h, "{map}.cover {} h", cover.room);
        assert_eq!(c(6), cover.prop, "{map}.cover {} prop", cover.room);
    }
}

fn check_solids(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.solids"));
    assert_eq!(rows.len(), l.solids.len(), "{map}.solids row count");
    for (row, s) in rows.iter().zip(&l.solids) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), s.id, "{map}.solids row {}", c(0));
        assert_eq!(c(1), s.shape, "{map}.solids {} shape", s.id);
        assert_eq!(range(c(2)), s.x, "{map}.solids {} x", s.id);
        assert_eq!(range(c(3)), s.z, "{map}.solids {} z", s.id);
        assert_eq!(range(c(4)), s.y, "{map}.solids {} y", s.id);
        assert_eq!(c(5), s.surface, "{map}.solids {} surface", s.id);
        let high = if c(6).is_empty() {
            None
        } else {
            Some(c(6).to_owned())
        };
        assert_eq!(high, s.high, "{map}.solids {} high side", s.id);
    }
}

fn check_entries(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.entries"));
    assert_eq!(rows.len(), l.entries.len(), "{map}.entries row count");
    for (row, entry) in rows.iter().zip(&l.entries) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), entry.id, "{map}.entries row {}", c(0));
        assert_eq!(c(1), entry.room, "{map}.entries {} room", entry.id);
        assert_eq!(num(c(2)), entry.x, "{map}.entries {} x", entry.id);
        assert_eq!(num(c(3)), entry.z, "{map}.entries {} z", entry.id);
        assert_eq!(c(4), entry.kind, "{map}.entries {} kind", entry.id);
    }
}

fn check_objects(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.objects"));
    assert_eq!(rows.len(), l.objects.len(), "{map}.objects row count");
    for (row, object) in rows.iter().zip(&l.objects) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), object.id, "{map}.objects row {}", c(0));
        assert_eq!(c(1), object.room, "{map}.objects {} room", object.id);
        assert_eq!(num(c(2)), object.x, "{map}.objects {} x", object.id);
        assert_eq!(num(c(3)), object.z, "{map}.objects {} z", object.id);
        assert_eq!(c(4), object.kind, "{map}.objects {} kind", object.id);
        assert_eq!(c(5), object.payload, "{map}.objects {} payload", object.id);
    }
}

fn check_targets(map: &str, l: &data::Layout) {
    let rows = table(&format!("{map}.targets"));
    assert_eq!(rows.len(), l.targets.len(), "{map}.targets row count");
    for (row, t) in rows.iter().zip(&l.targets) {
        let c = |i: usize| row[i].as_str();
        assert_eq!(c(0), t.id, "{map}.targets row {}", c(0));
        assert_eq!(num(c(1)), t.x, "{map}.targets {} x", t.id);
        assert_eq!(num(c(2)), t.z, "{map}.targets {} z", t.id);
        let to = if c(3).is_empty() {
            None
        } else {
            Some(num(c(3)))
        };
        assert_eq!(to, t.x_to, "{map}.targets {} moves to", t.id);
        let speed = if c(4).is_empty() { 0.0 } else { num(c(4)) };
        assert_eq!(speed, t.speed, "{map}.targets {} speed", t.id);
    }
}

/// Every list with a spec table is checked cell by cell; every list
/// without one must be empty.
fn check_all_lists(map: &str) {
    let l = layout(map);
    let lens = lengths(&l);
    for (i, name) in LISTS.iter().enumerate() {
        let rows = table(&format!("{map}.{name}"));
        if rows.is_empty() {
            assert_eq!(
                lens[i], 0,
                "{map}.{name} has no spec table and must be empty"
            );
        }
    }
    if !table(&format!("{map}.rooms")).is_empty() {
        check_rooms(map, &l);
    }
    if !table(&format!("{map}.doors")).is_empty() {
        check_doors(map, &l);
    }
    if !table(&format!("{map}.flights")).is_empty() {
        check_flights(map, &l);
    }
    if !table(&format!("{map}.platforms")).is_empty() {
        check_platforms(map, &l);
    }
    if !table(&format!("{map}.holes")).is_empty() {
        check_holes(map, &l);
    }
    if !table(&format!("{map}.railings")).is_empty() {
        check_railings(map, &l);
    }
    if !table(&format!("{map}.openings")).is_empty() {
        check_openings(map, &l);
    }
    if !table(&format!("{map}.cover")).is_empty() {
        check_cover(map, &l);
    }
    if !table(&format!("{map}.solids")).is_empty() {
        check_solids(map, &l);
    }
    if !table(&format!("{map}.entries")).is_empty() {
        check_entries(map, &l);
    }
    if !table(&format!("{map}.objects")).is_empty() {
        check_objects(map, &l);
    }
    if !table(&format!("{map}.targets")).is_empty() {
        check_targets(map, &l);
    }
}

#[test]
fn depot_tables_match_spec() {
    check_all_lists("depot");
}

#[test]
fn tower_tables_match_spec() {
    check_all_lists("tower");
}

#[test]
fn ward_tables_match_spec() {
    check_all_lists("ward");
}

#[test]
fn range_tables_match_spec() {
    check_all_lists("range");
}

#[test]
fn testbox_tables_match_spec() {
    check_all_lists("testbox");
}

/// The value of one `| Marker | Value |` spec row.
fn marker_row(section: &str, marker: &str) -> String {
    let mut in_section = false;
    for line in SPEC.lines() {
        if line.starts_with("## 12.") {
            in_section = line.contains(section);
            continue;
        }
        if in_section && line.starts_with(&format!("| {marker} |")) {
            return line
                .trim_matches('|')
                .split('|')
                .nth(1)
                .unwrap()
                .trim()
                .to_owned();
        }
    }
    panic!("spec row {marker:?} not found in section {section:?}");
}

/// The room id of a spec cell: the first alphanumeric token that
/// contains a digit ("Room D01", "Team B D13", "T12").
fn room_of(value: &str) -> &str {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|w| w.chars().any(|c: char| c.is_ascii_digit()))
        .unwrap_or_else(|| panic!("no room in {value:?}"))
}

#[test]
fn mode_markers_match_the_spec() {
    // 12.2 depot.
    let depot = layout("depot");
    let m = &depot.markers;
    assert_eq!(
        m.bomb_attack_spawn.as_deref(),
        Some(room_of(&marker_row("12.2", "Bomb attackers spawn")))
    );
    assert_eq!(
        m.bomb_defence_spawn.as_deref(),
        Some(room_of(&marker_row("12.2", "Bomb defenders spawn")))
    );
    assert_eq!(
        m.tdm_team_a.as_deref(),
        Some(room_of(&marker_row("12.2", "TDM spawn sets")))
    );
    assert_eq!(
        m.tdm_team_b.as_deref(),
        Some(room_of(
            marker_row("12.2", "TDM spawn sets")
                .split(';')
                .next()
                .unwrap()
                .split(',')
                .nth(1)
                .unwrap()
        ))
    );
    // 12.3 tower.
    let tower = layout("tower");
    let m = &tower.markers;
    assert_eq!(
        m.bomb_attack_spawn.as_deref(),
        Some(room_of(&marker_row("12.3", "Bomb attackers spawn")))
    );
    assert_eq!(
        m.bomb_defence_spawn.as_deref(),
        Some(room_of(&marker_row("12.3", "Bomb defenders spawn")))
    );
    assert_eq!(
        m.tdm_team_a.as_deref(),
        Some(room_of(&marker_row("12.3", "TDM spawn sets")))
    );
    // 12.4 ward: the `start` tagged room is the zombie start room.
    let ward = layout("ward");
    let start = ward
        .rooms
        .iter()
        .find(|r| r.tags.contains(&"start".to_owned()))
        .expect("ward has a start room")
        .id
        .clone();
    assert_eq!(ward.markers.zombies_start.as_deref(), Some(start.as_str()));
    // 12.5 range: "The player spawns at (6, 0, 4) with yaw 180°".
    let line = SPEC
        .lines()
        .find(|l| l.contains("player spawns at"))
        .expect("range spawn line");
    let nums: Vec<f64> = line
        .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .filter_map(|w| w.parse::<f64>().ok())
        .collect();
    let range = layout("range");
    let ps = range
        .markers
        .player_spawn
        .expect("range has a player spawn");
    assert_eq!(ps.pos, [nums[0], nums[1], nums[2]], "spawn position");
    assert_eq!(ps.yaw, nums[3], "spawn yaw");
    // 12.6 testbox has no markers.
    let testbox = layout("testbox");
    assert!(testbox.markers.bomb_attack_spawn.is_none());
    assert!(testbox.markers.zombies_start.is_none());
    assert!(testbox.markers.player_spawn.is_none());
}

/// Plant volumes are given as "X 31..39, Z 1..9" in the spec.
#[test]
fn plant_volumes_match_the_spec() {
    let parse = |value: &str| -> [f64; 4] {
        let x = value
            .split("X ")
            .nth(1)
            .unwrap()
            .split(", Z ")
            .next()
            .unwrap();
        let mut xparts = x.split("..");
        let mut zparts = value.split("Z ").nth(1).unwrap().split("..");
        [
            xparts.next().unwrap().parse().unwrap(),
            xparts.next().unwrap().parse().unwrap(),
            zparts.next().unwrap().parse().unwrap(),
            zparts.next().unwrap().parse().unwrap(),
        ]
    };
    let depot = layout("depot");
    let a = depot.markers.bomb_site_a.expect("depot site A");
    assert_eq!(a.room, room_of(&marker_row("12.2", "Bomb site A")));
    assert_eq!(a.plant_volume, parse(&marker_row("12.2", "Bomb site A")));
    let b = depot.markers.bomb_site_b.expect("depot site B");
    assert_eq!(b.room, room_of(&marker_row("12.2", "Bomb site B")));
    assert_eq!(b.plant_volume, parse(&marker_row("12.2", "Bomb site B")));
    let tower = layout("tower");
    let a = tower.markers.bomb_site_a.expect("tower site A");
    assert_eq!(a.room, room_of(&marker_row("12.3", "Bomb site A")));
    assert_eq!(a.plant_volume, parse(&marker_row("12.3", "Bomb site A")));
    let b = tower.markers.bomb_site_b.expect("tower site B");
    assert_eq!(b.room, room_of(&marker_row("12.3", "Bomb site B")));
    assert_eq!(b.plant_volume, parse(&marker_row("12.3", "Bomb site B")));
}

/// Unknown fields are errors (SPEC.md 12.8: deny_unknown_fields).
#[test]
fn unknown_fields_are_errors() {
    let err = ron::from_str::<data::Layout>("(id: \"x\", rooms: [], doors: [], bogus: 1)")
        .err()
        .expect("unknown top-level field fails");
    assert!(err.to_string().contains("Unexpected field"), "{err}");
    let err = ron::from_str::<data::Layout>(
        "(id: \"x\", rooms: [(id: \"A\", name: \"A\", x: (0.0, 1.0), z: (0.0, 1.0), y: (0.0, 2.0), floor: \"concrete\", wall: \"brick\", tags: [], bogus: 2)])",
    )
    .err()
    .expect("unknown room field fails");
    assert!(err.to_string().contains("Unexpected field"), "{err}");
}

/// materials.ron matches the 6.6 `materials` table cell by cell, and
/// every surface of surfaces.ron has a `<surface>_plain` material (6.6).
#[test]
fn materials_match_the_spec_table() {
    let materials = match data::parse_file("materials.ron", data::MATERIALS_RON) {
        Ok(data::Section::Materials(m)) => m,
        Ok(other) => panic!(
            "expected Materials, got {:?}",
            core::mem::discriminant(&other)
        ),
        Err(e) => panic!("materials.ron: {e}"),
    };
    let rows = table_in(SPEC_RENDER, "materials");
    assert!(!rows.is_empty(), "the 6.6 materials table is empty");
    assert_eq!(materials.len(), rows.len(), "materials.ron row count");
    for row in rows {
        let m = materials
            .iter()
            .find(|m| m.id == row[0])
            .unwrap_or_else(|| panic!("no material {:?}", row[0]));
        assert_eq!(m.surface, row[1], "{} surface", row[0]);
        let hex = row[2].trim().trim_start_matches('#');
        let v = u32::from_str_radix(hex, 16).expect("hex tint");
        assert_eq!(
            m.tint,
            [(v >> 16) as u8, (v >> 8) as u8, v as u8],
            "{} tint",
            row[0]
        );
        assert_eq!(m.roughness, num(&row[3]) as f32, "{} roughness", row[0]);
        assert_eq!(m.metallic, num(&row[4]) as f32, "{} metallic", row[0]);
    }
    // One material per surface: every surface has `<surface>_plain`.
    let surfaces: Vec<data::Surface> = ron::from_str(data::SURFACES_RON).expect("surfaces.ron");
    for s in &surfaces {
        let id = format!("{}_plain", s.id);
        assert!(
            materials.iter().any(|m| m.id == id),
            "no material {id} for surface {}",
            s.id
        );
    }
}

/// The 2.3 table lists every file `load_all` reads. The `maps/<id>.layout.ron`
/// row is five files; `strings/en.ron` is loaded by `ufg_ui`, not by `load_all`.
#[test]
fn load_all_reads_every_file_of_the_2_3_table() {
    let mut files: Vec<String> = Vec::new();
    let mut in_table = false;
    for line in SPEC_ASSETS.lines() {
        if line.starts_with("## 2.3") {
            in_table = true;
            continue;
        }
        if in_table && line.starts_with("## ") {
            break;
        }
        if !in_table || !line.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect();
        if cells.len() < 2 {
            continue;
        }
        if cells[0] == "File"
            || cells
                .iter()
                .all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
        {
            continue; // header row and separator row
        }
        let name = cells[0].trim_matches('`').to_string();
        if name == "maps/<id>.layout.ron" {
            for id in ["depot", "tower", "ward", "range", "testbox"] {
                files.push(id.to_owned());
            }
        } else if name != "strings/en.ron" {
            files.push(name);
        }
    }
    let loaded: Vec<&str> = data::loaded_files().iter().map(|(n, _)| *n).collect();
    assert_eq!(loaded.len(), files.len());
    assert_eq!(loaded, files);
}
