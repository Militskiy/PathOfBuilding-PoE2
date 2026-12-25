//! Offline processing of one supplied file. No screen capture, image persistence
//! or implicit network fetch. Only accepted findings affect player data.
use super::{Review, grid};
use crate::{
    input::{self, Batch, Entry},
    item,
};
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, ImageReader, Limits, imageops::FilterType};
use serde_json::json;
use std::path::Path;

pub(super) fn load(path: &Path, bound: u32) -> Result<DynamicImage> {
    let file = std::fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 64 * 1024 * 1024,
        "Select an image up to 64 MiB"
    );
    let mut image = ImageReader::new(std::io::BufReader::new(file)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(bound);
    limits.max_image_height = Some(bound);
    limits.max_alloc = Some(256 * 1024 * 1024);
    image.limits(limits);
    let image = image
        .decode()
        .context("Unreadable or oversized PNG, JPEG or WebP")?;
    ensure!(
        image.width() > 0 && image.height() > 0 && image.width() * image.height() <= 32_000_000,
        "Choose an image up to 32 megapixels"
    );
    Ok(image)
}

pub fn scan(
    home: &Path,
    path: &Path,
    layout: &str,
    crop: Option<&[u32]>,
) -> Result<(Batch, Review)> {
    let mut image = load(path, 12000)?;
    if let Some(rect) = crop {
        let &[x, y, w, h] = rect else {
            anyhow::bail!("Supply X Y WIDTH HEIGHT")
        };
        ensure!(
            w > 0
                && h > 0
                && x.saturating_add(w) <= image.width()
                && y.saturating_add(h) <= image.height(),
            "Supply a crop within the image"
        );
        image = image.crop_imm(x, y, w, h);
    }
    let dims = [image.width(), image.height()];
    let layout = if layout == "auto" {
        grid::SIZES
            .iter()
            .find(|(_, d)| *d == dims)
            .map_or("text", |(l, _)| *l)
    } else {
        layout
    };
    if layout == "text" {
        let lines = read_lines(image)?;
        let batch = text_entries(&lines);
        return Ok((batch,Review{layout:Some(layout.into()),lines_seen:lines.len(),
            note:"Only labeled counts and visible English item tooltips can be recognized. Verify each row before accepting.".into(),..Default::default()}));
    }
    let (_, size) = grid::SIZES
        .iter()
        .find(|(l, _)| *l == layout)
        .context("Unknown tab layout")?;
    let [w, h] = *size;
    let ratio = f64::from(image.width() * h) / f64::from(image.height() * w);
    ensure!(
        (ratio - 1.0).abs() <= 0.035,
        "Crop to the {layout} panel. Expected proportions {w} x {h}"
    );
    let image = image.resize_exact(w, h, FilterType::Triangle).into_rgb8();
    let inset = if layout == "essences" { 28 } else { 32 };
    let mut batch = Batch::default();
    let mut info=Review{layout:Some(layout.into()),reference_size:Some(*size),
        note:"Review every visible count. Blank, unreadable and unsupported cells leave previous balances unchanged.".into(),..Default::default()};
    let mut icons = None;
    for (x, y, mut name) in grid::positions(layout) {
        let cell = image::imageops::crop_imm(&image, x - inset, y - inset, inset + 31, inset - 5)
            .to_image();
        let n = match grid::counter(&cell) {
            grid::Read::Empty => continue,
            grid::Read::Uncertain => {
                info.uncertain
                    .push(json!({"center":[x,y],"name":name,"reason":"unreadable counter"}));
                continue;
            }
            grid::Read::Number(n) => n,
        };
        if name.is_empty() {
            let templates = icons.get_or_insert_with(|| grid::templates(home));
            let Some(label) = grid::identify(templates, &image, x, y) else {
                info.uncertain.push(
                    json!({"center":[x,y],"quantity":n,"reason":"unidentified flexible slot"}),
                );
                continue;
            };
            name = label;
        }
        let code = item::currency(&name)?;
        info.positions.insert(batch.entries.len(), ([x, y], name));
        batch.entries.push(Entry::Currency {
            code,
            quantity: Some(n),
        });
    }
    Ok((batch, info))
}

pub fn text_entries(lines: &[String]) -> Batch {
    let mut batch = Batch::default();
    for line in lines {
        let text = line
            .to_ascii_lowercase()
            .replace([' ', '\t'], "")
            .replace('’', "'")
            .replace("0rb", "orb");
        for (name, code) in item::currencies() {
            let label = name.to_ascii_lowercase().replace(' ', "");
            let amount = text
                .strip_prefix(&label)
                .map(|s| s.strip_prefix([':', 'x', '×']).unwrap_or(s))
                .or_else(|| {
                    text.strip_suffix(&label)
                        .map(|s| s.strip_suffix(['x', '×']).unwrap_or(s))
                });
            if let Some(quantity) = amount.and_then(|s| input::quantity(s).ok()) {
                batch.entries.push(Entry::Currency {
                    code: code.clone(),
                    quantity: Some(quantity),
                });
                break;
            }
        }
    }
    for (i, line) in lines.iter().enumerate() {
        let text = line.trim().to_ascii_lowercase();
        let Some(rarity) = text
            .strip_prefix("rarity")
            .map(|s| s.trim_start_matches([' ', ':']))
        else {
            continue;
        };
        let Some(kind) = ["Rare", "Unique", "Normal", "Magic"]
            .into_iter()
            .find(|k| k.eq_ignore_ascii_case(rarity))
        else {
            continue;
        };
        let mut block = String::new();
        if let Some(class) = i
            .checked_sub(1)
            .map(|j| lines[j].trim())
            .filter(|s| s.starts_with("Item Class: "))
        {
            block.push_str(class);
            block.push('\n');
        }
        block.push_str(&format!("Rarity: {kind}"));
        for other in lines.iter().skip(i + 1).take(44) {
            let clean = other.trim();
            let lower = clean.to_ascii_lowercase();
            if clean.is_empty()
                || lower.starts_with("rarity")
                || lower.starts_with("item class")
                || clean.contains('@')
                || clean.contains("://")
                || clean.starts_with("Note:")
            {
                break;
            }
            block.push('\n');
            block.push_str(clean);
        }
        if let Some(entry @ Entry::Item { .. }) = Entry::parse(&block, false)
            && matches!(&entry,Entry::Item{item,..} if !item::slots(&item.kind).is_empty())
        {
            batch.entries.push(entry)
        }
    }
    batch
}

#[cfg(windows)]
fn read_lines(image: DynamicImage) -> Result<Vec<String>> {
    use windows::{
        Globalization::Language,
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Security::Cryptography::CryptographicBuffer,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        core::HSTRING,
    };
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: constructed once on the initializing thread and never moved across threads.
            unsafe { RoUninitialize() }
        }
    }
    // SAFETY: guard balances the successful call even on early return.
    let _guard = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map(|_| Guard)?;
    let language = Language::CreateLanguage(&HSTRING::from("en-US"))?;
    let engine = OcrEngine::TryCreateFromLanguage(&language)
        .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
        .context("Install English OCR in Windows language settings or supply item text")?;
    let max = OcrEngine::MaxImageDimension()?;
    ensure!(
        image.width().max(image.height()) <= max,
        "Crop below the Windows OCR dimension limit of {max} pixels"
    );
    let image = image.into_luma8();
    let buf = CryptographicBuffer::CreateFromByteArray(image.as_raw())?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buf,
        BitmapPixelFormat::Gray8,
        image.width() as i32,
        image.height() as i32,
    )?;
    let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
    let mut result = vec![];
    for line in lines {
        result.push(line.Text()?.to_string_lossy());
    }
    Ok(result)
}
#[cfg(not(windows))]
fn read_lines(_: DynamicImage) -> Result<Vec<String>> {
    anyhow::bail!("Supply item text or a supported tab layout outside Windows")
}
