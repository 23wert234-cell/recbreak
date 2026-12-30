//! `xtask check-picture` (SPEC.md 15.4, bug #50, bug #58): a picture of the
//! running game must show something. The check fails when
//! - more than 5 % of the pixels are empty: all three channels 16 or less,
//!   so the clear colour `#0B0D0C` and the tone-mapped background `#030404`
//!   both count as empty,
//! - or fewer than 3 % of the pixels differ by more than 16 in one channel
//!   from the most common colour.
use std::collections::BTreeMap;
use std::path::Path;

/// A pixel is empty when every channel is 16 or less (bug #58).
const EMPTY_CHANNEL_MAX: u32 = 16;
const MAX_EMPTY_PERCENT: f64 = 5.0;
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

    let empty = pixels
        .iter()
        .filter(|p| (0..3).all(|i| p[i] <= EMPTY_CHANNEL_MAX))
        .count();
    let empty_percent = 100.0 * empty as f64 / pixels.len() as f64;
    if empty_percent > MAX_EMPTY_PERCENT {
        return Err(format!(
            "{empty_percent:.1} % of the pixels are empty \
             (at most {MAX_EMPTY_PERCENT:.0} % may be)"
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
        "ok: {empty_percent:.1} % empty, {different_percent:.1} % differ"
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
