//! `xtask check-picture` (SPEC.md 15.4, bug #50): a picture of the running
//! game must show something. The check fails when
//! - more than 5 % of the pixels are the clear colour `#0B0D0C`
//!   (each channel within 4 of `11, 13, 12`), or
//! - fewer than 3 % of the pixels differ by more than 16 in one channel from
//!   the most common colour.
use std::collections::BTreeMap;
use std::path::Path;

/// The clear colour, `#0B0D0C` (SPEC.md 1.8, `ufg::CLEAR_COLOR`).
const CLEAR: [u32; 3] = [11, 13, 12];
const CLEAR_TOLERANCE: u32 = 4;
const MAX_CLEAR_PERCENT: f64 = 5.0;
const MIN_DIFFERENT_PERCENT: f64 = 3.0;
const DIFFERENCE: u32 = 16;

/// Checks one picture file. `Ok` carries a one-line report, `Err` the reason
/// the picture fails.
pub fn check(path: &Path) -> Result<String, String> {
    let image = image::ImageReader::open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("cannot decode {}: {e}", path.display()))?
        .to_rgb8();
    let pixels: Vec<[u32; 3]> = image
        .pixels()
        .map(|p| [p[0] as u32, p[1] as u32, p[2] as u32])
        .collect();
    if pixels.is_empty() {
        return Err("picture is empty".into());
    }

    let clear = pixels
        .iter()
        .filter(|p| (0..3).all(|i| p[i].abs_diff(CLEAR[i]) <= CLEAR_TOLERANCE))
        .count();
    let clear_percent = 100.0 * clear as f64 / pixels.len() as f64;
    if clear_percent > MAX_CLEAR_PERCENT {
        return Err(format!(
            "only {clear_percent:.1} % of the pixels are not the clear colour \
             (at most {MAX_CLEAR_PERCENT:.0} % may be)"
        ));
    }

    let mode = mode_colour(&pixels);
    let different = pixels
        .iter()
        .filter(|p| p.iter().zip(mode).any(|(v, m)| v.abs_diff(m) > DIFFERENCE))
        .count();
    let different_percent = 100.0 * different as f64 / pixels.len() as f64;
    if different_percent < MIN_DIFFERENT_PERCENT {
        return Err(format!(
            "only {different_percent:.1} % of the pixels differ by more than \
             {DIFFERENCE} from the most common colour (at least \
             {MIN_DIFFERENT_PERCENT:.0} % must)"
        ));
    }

    Ok(format!(
        "ok: {clear_percent:.1} % clear colour, {different_percent:.1} % differ"
    ))
}

fn mode_colour(pixels: &[[u32; 3]]) -> [u32; 3] {
    let mut counts: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    for p in pixels {
        *counts.entry(*p).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map_or([0, 0, 0], |(colour, _)| colour)
}
