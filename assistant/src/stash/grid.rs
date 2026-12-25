//! Fixed tabs use stack counters only. Coordinates and 3 x 4 white-pixel
//! density samples follow the assistant's offline screenshot fixtures.
use image::{GenericImageView, RgbImage, imageops::FilterType};
use std::path::Path;

pub const SIZES: [(&str, [u32; 2]); 3] = [
    ("currency", [867, 962]),
    ("runes", [856, 856]),
    ("essences", [832, 884]),
];
pub fn positions(layout: &str) -> Vec<(u32, u32, String)> {
    let mut out = vec![];
    match layout {
        "currency" => {
            for (r, orb) in [
                "Orb of Transmutation",
                "Orb of Augmentation",
                "Regal Orb",
                "Exalted Orb",
                "Chaos Orb",
            ]
            .iter()
            .enumerate()
            {
                for (c, tier) in ["", "Greater ", "Perfect "].iter().enumerate() {
                    out.push((
                        74 + 81 * c as u32,
                        168 + 90 * r as u32,
                        format!("{tier}{orb}"),
                    ));
                }
            }
            for (x, y, label) in [
                (344, 168, "Orb of Alchemy"),
                (434, 168, "Vaal Orb"),
                (524, 168, "Orb of Annulment"),
                (344, 258, "Orb of Chance"),
                (434, 258, "Fracturing Orb"),
                (524, 258, "Divine Orb"),
                (388, 348, "Mirror of Kalandra"),
                (479, 348, "Hinekora's Lock"),
                (633, 168, "Lesser Jeweller's Orb"),
                (713, 168, "Greater Jeweller's Orb"),
                (794, 168, "Perfect Jeweller's Orb"),
                (794, 258, "Artificer's Orb"),
                (614, 374, "Arcanist's Etcher"),
                (704, 374, "Armourer's Scrap"),
                (794, 374, "Blacksmith's Whetstone"),
                (704, 465, "Glassblower's Bauble"),
                (794, 465, "Gemcutter's Prism"),
                (794, 581, "Scroll of Wisdom"),
                (300, 698, "Transmutation Shard"),
                (390, 698, "Regal Shard"),
                (480, 698, "Chance Shard"),
                (570, 698, "Artificer's Shard"),
            ] {
                out.push((x, y, label.into()));
            }
            for y in [799, 880] {
                for col in 0..7 {
                    out.push((191 + col * 81, y, String::new()));
                }
            }
        }
        "runes" => {
            for (i, family) in [
                "Desert",
                "Glacial",
                "Storm",
                "Iron",
                "Body",
                "Mind",
                "Rebirth",
                "Inspiration",
                "Stone",
                "Robust",
                "Adept",
                "Resolve",
            ]
            .iter()
            .enumerate()
            {
                for (j, tier) in ["Lesser ", "", "Greater "].iter().enumerate() {
                    out.push((
                        62 + 280 * (i as u32 % 3) + j as u32 * 81,
                        130 + 90 * (i as u32 / 3),
                        format!("{tier}{family} Rune"),
                    ));
                }
            }
        }
        "essences" => {
            for (x, names) in [
                (
                    71,
                    &[
                        "the Body",
                        "the Mind",
                        "Enhancement",
                        "Flames",
                        "Insulation",
                        "Ice",
                        "Thawing",
                        "Electricity",
                        "Grounding",
                        "Ruin",
                    ][..],
                ),
                (
                    551,
                    &[
                        "Command",
                        "Abrasion",
                        "Sorcery",
                        "Haste",
                        "Alacrity",
                        "Seeking",
                        "Battle",
                        "the Infinite",
                        "Opulence",
                    ][..],
                ),
            ] {
                for (row, family) in names.iter().enumerate() {
                    for (i, tier) in ["Lesser ", "", "Greater ", "Perfect "].iter().enumerate() {
                        out.push((
                            x + 73 * i as u32,
                            99 + row as u32 * 81,
                            format!("{tier}Essence of {family}"),
                        ));
                    }
                }
            }
        }
        _ => {}
    }
    out
}

const DIGITS: [[u8; 14]; 10] = [
    [11, 13, 41, 64, 46, 55, 0, 67, 61, 0, 59, 59, 36, 41],
    [4, 13, 54, 65, 100, 0, 50, 100, 0, 50, 100, 0, 50, 100],
    [8, 13, 65, 51, 54, 0, 18, 65, 6, 58, 12, 83, 69, 62],
    [8, 15, 57, 46, 53, 0, 54, 36, 0, 18, 92, 33, 46, 36],
    [9, 15, 0, 56, 33, 31, 47, 33, 76, 69, 69, 0, 33, 33],
    [8, 15, 58, 53, 33, 52, 53, 25, 0, 18, 83, 33, 56, 36],
    [10, 15, 21, 57, 29, 63, 25, 20, 80, 3, 77, 41, 32, 55],
    [8, 15, 53, 59, 83, 0, 48, 18, 18, 58, 0, 59, 6, 0],
    [9, 15, 40, 53, 58, 49, 49, 27, 40, 40, 71, 58, 27, 58],
    [10, 15, 41, 51, 44, 84, 0, 80, 29, 41, 67, 35, 44, 27],
];

fn digit(pixels: &[(u32, u32)], left: u32, top: u32, w: u32, h: u32) -> Option<u64> {
    let mut data = [0.0_f64; 14];
    data[0] = f64::from(w);
    data[1] = f64::from(h);
    for &(x, y) in pixels {
        // An integer lattice with twelve subpixels per pixel makes the area
        // weighting exact even for e.g. a 4 x 13 digit.
        for sx in (x - left) * 3..(x - left + 1) * 3 {
            for sy in (y - top) * 4..(y - top + 1) * 4 {
                data[2 + (3 * (sy / h) + sx / w) as usize] += 100.0 / f64::from(w * h);
            }
        }
    }
    DIGITS
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let error: f64 = row
                .iter()
                .zip(data)
                .enumerate()
                .map(|(j, (&a, b))| ((f64::from(a) - b) * if j < 2 { 9.0 } else { 1.0 }).powi(2))
                .sum();
            (error, i)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(e, _)| *e <= 14.0 * 13.0 * 13.0)
        .map(|(_, i)| i as u64)
}

pub enum Read {
    Empty,
    Uncertain,
    Number(u64),
}
pub fn counter(cell: &RgbImage) -> Read {
    let (w, h) = cell.dimensions();
    let mut white: Vec<_> = cell
        .pixels()
        .map(|p| p.0.iter().all(|n| *n > 175))
        .collect();
    if white.iter().filter(|v| **v).count() <= 15 {
        return Read::Empty;
    }
    let take = |map: &mut [bool], x: u32, y: u32| std::mem::take(&mut map[(y * w + x) as usize]);
    let mut amount = 0;
    let mut end = 2;
    for x in 0..w {
        for y in 0..h {
            if !take(&mut white, x, y) {
                continue;
            }
            let mut work = vec![(x, y)];
            let mut part = vec![];
            let (mut top, mut right, mut bottom) = (y, x, y);
            while let Some((a, b)) = work.pop() {
                part.push((a, b));
                top = top.min(b);
                right = right.max(a);
                bottom = bottom.max(b);
                for i in a.saturating_sub(1)..=(a + 1).min(w - 1) {
                    for j in b.saturating_sub(1)..=(b + 1).min(h - 1) {
                        if take(&mut white, i, j) {
                            work.push((i, j))
                        }
                    }
                }
            }
            let width = right - x + 1;
            let height = bottom - top + 1;
            if !(1..=9).contains(&top)
                || !(11..=17).contains(&height)
                || !(3..=13).contains(&width)
                || part.len() < 19
            {
                // A clipped stroke or merged glyph next to the number can
                // represent a leading, middle or trailing digit. Keep it
                // unknown instead of reporting only the recognizable prefix.
                let near = x <= end + if amount == 0 { 7 } else { 4 };
                if near && top <= 12 && bottom >= 4 && part.len() >= 4 {
                    return Read::Uncertain;
                }
                continue;
            }
            // Never silently shorten an uncertain multi-digit count.
            if x < end || x > end + if amount == 0 { 7 } else { 4 } {
                return Read::Uncertain;
            }
            let Some(d) = digit(&part, x, top, width, height) else {
                return Read::Uncertain;
            };
            if amount == 0 && d == 0 {
                return Read::Uncertain;
            }
            amount = amount * 10 + d;
            end = x + width;
        }
    }
    if amount > 0 {
        Read::Number(amount)
    } else {
        Read::Uncertain
    }
}

pub struct Icon {
    key: String,
    centered: Vec<f32>,
}
pub fn templates(home: &Path) -> Vec<Icon> {
    let Ok(paths) = std::fs::read_dir(home.join("cv_refs")) else {
        return vec![];
    };
    paths
        .flatten()
        .filter_map(|file| {
            let path = file.path();
            if !matches!(path.extension()?.to_str()?, "webp" | "png")
                || !file.file_type().ok()?.is_file()
            {
                return None;
            }
            let key = path.file_stem()?.to_str()?.to_owned();
            crate::item::currency(&key).ok()?;
            let image = super::vision::load(&path, 1024)
                .ok()?
                .resize_exact(72, 72, FilterType::Triangle)
                .into_rgba8();
            let mut centered = Vec::with_capacity(72 * 72 * 3);
            let mut sum = [0_f32; 3];
            for p in image.pixels() {
                for (i, s) in sum.iter_mut().enumerate() {
                    let n = f32::from(p.0[i]) * f32::from(p.0[3]) / 255.0;
                    *s += n;
                    centered.push(n);
                }
            }
            let mut energy = 0.;
            for (i, n) in centered.iter_mut().enumerate() {
                *n -= sum[i % 3] / 5184.;
                energy += *n * *n;
            }
            if energy <= 1. {
                return None;
            }
            let scale = energy.sqrt().recip();
            for n in &mut centered {
                *n *= scale;
            }
            Some(Icon { key, centered })
        })
        .take(512)
        .collect()
}
pub fn identify(templates: &[Icon], image: &RgbImage, x: u32, y: u32) -> Option<String> {
    if templates.is_empty() {
        return None;
    }
    let mut best = vec![0_f32; templates.len()];
    let mut values = Vec::with_capacity(72 * 72 * 3);
    for dx in 0..=6 {
        for dy in 0..=6 {
            values.clear();
            let (mut sums, mut energy) = ([0_f32; 3], 0.);
            for (_, _, p) in image.view(x - 39 + dx, y - 39 + dy, 72, 72).pixels() {
                for (i, s) in sums.iter_mut().enumerate() {
                    let v = f32::from(p.0[i]);
                    *s += v;
                    values.push(v);
                    energy += v * v;
                }
            }
            let var = energy - sums.iter().map(|s| s * s / 5184.).sum::<f32>();
            if var <= 1. {
                continue;
            }
            for (score, t) in best.iter_mut().zip(templates) {
                let dot = values
                    .iter()
                    .zip(&t.centered)
                    .map(|(a, b)| a * b)
                    .sum::<f32>();
                *score = score.max(dot / var.sqrt());
            }
        }
    }
    let (id, score) = best.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    (*score >= 0.60
        && best
            .iter()
            .enumerate()
            .all(|(i, s)| i == id || score - s >= 0.05))
    .then(|| templates[id].key.clone())
}
