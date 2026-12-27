//! Every value copied from the spec tables in `docs/spec/12-maps.md` is
//! compared against the layout files, cell by cell (AGENTS.md rule).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ufg_core::data;

const SPEC: &str = include_str!("../../../docs/spec/12-maps.md");

/// Rows of one `<!-- table:name -->` markdown table, header and separator
/// removed, cells trimmed.
fn table(name: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut collecting = false;
    let mut header = true;
    for line in SPEC.lines() {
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
            _ => data::WARD_RON,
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

fn check_rooms(map: &str) {
    let layout = layout(map);
    let rows = table(&format!("{map}.rooms"));
    assert_eq!(rows.len(), layout.rooms.len(), "{map}.rooms row count");
    for (row, room) in rows.iter().zip(&layout.rooms) {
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

fn check_doors(map: &str) {
    let layout = layout(map);
    let rows = table(&format!("{map}.doors"));
    assert_eq!(rows.len(), layout.doors.len(), "{map}.doors row count");
    for (row, door) in rows.iter().zip(&layout.doors) {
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
        if row.len() > 8 {
            assert_eq!(Some(num(c(8))), door.cost, "{map}.doors {} cost", door.id);
        } else {
            assert_eq!(door.cost, None, "{map}.doors {} cost", door.id);
        }
    }
}

fn check_cover(map: &str) {
    let layout = layout(map);
    let rows = table(&format!("{map}.cover"));
    assert_eq!(rows.len(), layout.cover.len(), "{map}.cover row count");
    for (row, cover) in rows.iter().zip(&layout.cover) {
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

#[test]
fn depot_tables_match_spec() {
    check_rooms("depot");
    check_doors("depot");
    check_cover("depot");
}

#[test]
fn tower_tables_match_spec() {
    check_rooms("tower");
    check_doors("tower");
    check_cover("tower");
}

#[test]
fn ward_tables_match_spec() {
    check_rooms("ward");
    check_doors("ward");
    let layout = layout("ward");
    let entries = table("ward.entries");
    assert_eq!(
        entries.len(),
        layout.entries.len(),
        "ward.entries row count"
    );
    for (row, entry) in entries.iter().zip(&layout.entries) {
        assert_eq!(row[0], entry.id, "ward.entries row {}", row[0]);
        assert_eq!(row[1], entry.room, "ward.entries {} room", entry.id);
        assert_eq!(num(&row[2]), entry.x, "ward.entries {} x", entry.id);
        assert_eq!(num(&row[3]), entry.z, "ward.entries {} z", entry.id);
        assert_eq!(row[4], entry.kind, "ward.entries {} kind", entry.id);
    }
    let objects = table("ward.objects");
    assert_eq!(
        objects.len(),
        layout.objects.len(),
        "ward.objects row count"
    );
    for (row, object) in objects.iter().zip(&layout.objects) {
        assert_eq!(row[0], object.id, "ward.objects row {}", row[0]);
        assert_eq!(row[1], object.room, "ward.objects {} room", object.id);
        assert_eq!(num(&row[2]), object.x, "ward.objects {} x", object.id);
        assert_eq!(num(&row[3]), object.z, "ward.objects {} z", object.id);
        assert_eq!(row[4], object.kind, "ward.objects {} kind", object.id);
        let payload = if row[5].trim().is_empty() {
            None
        } else {
            Some(row[5].trim().to_owned())
        };
        assert_eq!(
            payload, object.payload,
            "ward.objects {} payload",
            object.id
        );
    }
}
