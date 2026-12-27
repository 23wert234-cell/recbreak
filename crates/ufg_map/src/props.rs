//! SPEC.md 12.8 — cover props map to a surface. An unknown prop is an
//! error at geometry build.
#![forbid(unsafe_code)]

/// The prop table of SPEC.md 12.8: prop id -> surface id.
pub const PROPS: &[(&str, &str)] = &[
    ("crate_stack", "wood"),
    ("crate_small", "wood"),
    ("pallet", "wood"),
    ("desk_pair", "wood"),
    ("nurse_desk", "wood"),
    ("reception_desk", "wood"),
    ("lathe", "metal"),
    ("milling_machine", "metal"),
    ("rail_wagon", "metal"),
    ("boiler", "metal"),
    ("pump_block", "metal"),
    ("generator", "metal"),
    ("shelf", "metal_sheet"),
    ("locker_row", "metal_sheet"),
    ("van_shell", "metal_sheet"),
    ("paint_rack", "metal_sheet"),
    ("fuse_cabinet", "metal_sheet"),
    ("container", "metal_sheet"),
    ("gurney", "metal_sheet"),
    ("operating_table", "metal_sheet"),
    ("toilet_stalls", "plastic"),
    ("bench_row", "plastic"),
    ("barrier", "concrete"),
    ("brick_pallet", "brick"),
    ("cement_bags", "dirt"),
    ("partition", "drywall"),
    ("water_tank", "metal_sheet"),
    ("hospital_bed", "fabric"),
];

/// SPEC.md 12.8 — the surface of a prop; unknown props are an error.
pub fn surface_of(prop: &str) -> Result<&'static str, String> {
    PROPS
        .iter()
        .find(|(p, _)| *p == prop)
        .map(|(_, s)| *s)
        .ok_or_else(|| format!("cover prop {prop:?} is not in the prop table (SPEC.md 12.8)"))
}
