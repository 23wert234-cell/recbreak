#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Bug #50: `xtask check-picture` must fail on pictures that show nothing.
//! The three pictures the issue names: only the clear colour, only one other
//! colour, and a picture with real content.
use std::path::Path;

type Pixel = [u8; 3];

const CLEAR: Pixel = [0x0B, 0x0D, 0x0C];

fn write_png(path: &Path, pixels: &[Vec<Pixel>]) {
    let mut img = image::RgbImage::new(pixels[0].len() as u32, pixels.len() as u32);
    for (y, row) in pixels.iter().enumerate() {
        for (x, p) in row.iter().enumerate() {
            img.put_pixel(x as u32, y as u32, image::Rgb(*p));
        }
    }
    img.save_with_format(path, image::ImageFormat::Png).unwrap();
}

fn flat(pixel: Pixel, size: usize) -> Vec<Vec<Pixel>> {
    vec![vec![pixel; size]; size]
}

#[test]
fn only_the_clear_colour_fails() {
    // Bug #58: the clear colour counts as empty; 100 % empty fails.
    let dir = std::env::temp_dir().join("bug50-clear");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("clear.png");
    write_png(&path, &flat(CLEAR, 10));
    let report = xtask::check_picture::check(&path).unwrap_err();
    assert!(report.contains("empty"), "{report}");
}

#[test]
fn tone_mapped_background_counts_as_empty() {
    // Bug #58: the tone-mapped background #030404 is empty too. 4 % empty
    // fails, 2 % passes.
    let dir = std::env::temp_dir().join("bug58-empty");
    std::fs::create_dir_all(&dir).unwrap();
    let four = dir.join("four.png");
    let mut pixels = flat([128, 128, 128], 10);
    pixels[0][..4].fill([3, 4, 4]);
    write_png(&four, &pixels);
    let report = xtask::check_picture::check(&four).unwrap_err();
    assert!(report.contains("empty"), "{report}");
    let two = dir.join("two.png");
    let mut pixels = flat([128, 128, 128], 10);
    pixels[0][0] = [3, 4, 4];
    pixels[0][1] = [3, 4, 4];
    pixels[1][0] = [200, 200, 200];
    pixels[1][1] = [200, 200, 200];
    pixels[1][2] = [200, 200, 200];
    write_png(&two, &pixels);
    let report = xtask::check_picture::check(&two).unwrap();
    assert!(report.contains("ok"), "{report}");
}

#[test]
fn one_other_colour_fails() {
    let dir = std::env::temp_dir().join("bug50-one");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("one.png");
    write_png(&path, &flat([200, 50, 50], 10));
    let report = xtask::check_picture::check(&path).unwrap_err();
    assert!(report.contains("differ"), "{report}");
}

#[test]
fn a_picture_with_content_passes() {
    // 50 % grey, 47 % light grey, 3 % clear colour, as the issue names them.
    let dir = std::env::temp_dir().join("bug50-content");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("content.png");
    let mut pixels = flat([128, 128, 128], 10);
    for row in pixels.iter_mut().take(7) {
        row[4..].fill([200, 200, 200]);
    }
    pixels[8][4] = CLEAR;
    pixels[8][5] = CLEAR;
    pixels[9][9] = CLEAR;
    write_png(&path, &pixels);
    let report = xtask::check_picture::check(&path).unwrap();
    assert!(report.contains("ok"), "{report}");
}
