//! Explicit input only. Reject non-item history at the boundary, before any storage or diagnostics.
use crate::item::{Item, currency};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

pub const MAX_RECORDS: usize = 2000;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Item {
        item: Box<Item>,
        #[serde(skip)]
        saved: Option<SavedId>,
    },
    Currency {
        code: String,
        quantity: Option<u64>,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct SavedId {
    pub owner: String,
    pub id: i64,
}
impl Entry {
    pub fn parse(raw: &str, history: bool) -> Option<Self> {
        let text = raw.trim_start_matches('\u{feff}').trim().replace('\r', "");
        if text.len() > 32768 || text.contains('\0') {
            return None;
        }
        let mut lines = text.lines();
        let mut first = lines.next()?;
        if let Some(name) = first.strip_prefix("Item Class: ") {
            if name.trim().is_empty() || name.len() > 100 {
                return None;
            }
            first = lines.next()?;
        }
        let rarity = first.strip_prefix("Rarity: ")?;
        if !matches!(
            rarity.to_ascii_lowercase().as_str(),
            "normal" | "magic" | "rare" | "unique" | "currency"
        ) {
            return None;
        }
        let name = lines.next()?.trim();
        if name.is_empty() || name.len() > 240 || lines.clone().any(|l| l.starts_with("Rarity: ")) {
            return None;
        }
        if history
            && !lines
                .clone()
                .any(|l| l.len() >= 6 && l.bytes().all(|b| b == b'-'))
        {
            return None;
        }
        if rarity.eq_ignore_ascii_case("Currency") {
            let amount = lines
                .find_map(|l| l.strip_prefix("Stack Size: "))?
                .split('/')
                .next()?
                .trim();
            let count = quantity(amount).ok()?;
            return Some(Self::Currency {
                code: currency(name).ok()?,
                quantity: Some(count),
            });
        }
        let item = Item::parse(&text).ok()?;
        if history
            && (item.kind.is_empty()
                || item.item_level.is_none() && !item.restricted("Unidentified")
                || text.contains('@')
                || text.contains("://")
                || text.lines().any(|l| {
                    l.starts_with("Note:") || l.chars().any(|c| c.is_control() && c != '\t')
                }))
        {
            return None;
        }
        Some(Self::Item {
            item: Box::new(item),
            saved: None,
        })
    }
}
pub fn quantity(amount: &str) -> Result<u64> {
    let groups: Vec<_> = amount.split(',').collect();
    ensure!(
        !amount.is_empty()
            && groups.iter().all(|s| s.bytes().all(|b| b.is_ascii_digit()))
            && (groups.len() == 1
                || ((1..=3).contains(&groups[0].len())
                    && groups[1..].iter().all(|s| s.len() == 3))),
        "Expected a non-negative whole number"
    );
    let n = groups.join("").parse::<u64>().context("Invalid quantity")?;
    ensure!(n <= 999_999_999_999, "Quantity too large");
    Ok(n)
}
#[derive(Debug, Default)]
pub struct Batch {
    pub entries: Vec<Entry>,
    pub skipped: usize,
    pub unavailable: usize,
}
impl Batch {
    pub fn filtered<'a>(records: impl IntoIterator<Item = &'a str>, history: bool) -> Self {
        let mut batch = Self::default();
        for r in records {
            if let Some(entry) = Entry::parse(r, history) {
                batch.entries.push(entry)
            } else {
                batch.skipped += 1
            }
        }
        batch
    }
    pub fn file(path: &Path) -> Result<Self> {
        Self::supplied(&read_text(path, 16 * 1024 * 1024)?)
    }
    pub fn supplied(text: &str) -> Result<Self> {
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.starts_with('[') {
            let rows: Vec<serde_json::Value> = serde_json::from_str(text)
                .map_err(|_| anyhow::anyhow!("Expected a list of item copies"))?;
            ensure!(rows.len() <= MAX_RECORDS, "Too many items in one batch");
            return Ok(Self::filtered(
                rows.iter()
                    .map(|r| r.get("text").unwrap_or(r).as_str().unwrap_or_default()),
                false,
            ));
        }
        let lines: Vec<&str> = text.lines().collect();
        let mut starts: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.starts_with("Rarity: "))
            .map(|(i, _)| {
                if i > 0 && lines[i - 1].starts_with("Item Class: ") {
                    i - 1
                } else {
                    i
                }
            })
            .collect();
        ensure!(starts.len() <= MAX_RECORDS, "Too many items in one batch");
        if starts.is_empty() && !text.is_empty() {
            bail!("Supply English item text or a JSON array of copies")
        }
        starts.push(lines.len());
        let mut batch = Self::default();
        for pair in starts.windows(2) {
            if let Some(v) = Entry::parse(&lines[pair[0]..pair[1]].join("\n"), false) {
                batch.entries.push(v)
            } else {
                batch.skipped += 1
            }
        }
        Ok(batch)
    }
}
pub fn read_text(path: &Path, max: u64) -> Result<String> {
    let mut s = String::new();
    std::fs::File::open(path)
        .context("Could not open supplied file")?
        .take(max + 1)
        .read_to_string(&mut s)
        .context("Expected UTF-8 input")?;
    ensure!(s.len() as u64 <= max, "Supplied file is too large");
    Ok(s.trim_start_matches('\u{feff}').to_owned())
}
pub trait HistoryReader {
    fn read_once(&mut self) -> Result<Batch>;
}
pub struct WindowsHistory;
#[cfg(windows)]
impl HistoryReader for WindowsHistory {
    fn read_once(&mut self) -> Result<Batch> {
        use windows::{
            ApplicationModel::DataTransfer::{
                Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats,
            },
            Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        };
        // This method runs on a dedicated worker thread. Release only this thread's initialization.
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe { RoUninitialize() }
            }
        }
        let _init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .map(|_| Guard)
            .context("Windows history needs a worker thread")?;
        let results = Clipboard::GetHistoryItemsAsync()?
            .join()
            .context("Windows history unavailable")?;
        ensure!(
            results.Status()? == ClipboardHistoryItemsResultStatus::Success,
            "Allow Windows clipboard history or supply an item file"
        );
        let text = StandardDataFormats::Text()?;
        let mut batch = Batch::default();
        for record in results.Items()? {
            let value = (|| -> windows::core::Result<Option<String>> {
                let view = record.Content()?;
                if !view.Contains(&text)? {
                    return Ok(None);
                }
                Ok(Some(view.GetTextAsync()?.join()?.to_string_lossy()))
            })();
            match value {
                Ok(Some(s)) => match Entry::parse(&s, true) {
                    Some(v) => batch.entries.push(v),
                    None => batch.skipped += 1,
                },
                Ok(None) => batch.skipped += 1,
                Err(_) => batch.unavailable += 1,
            }
        }
        Ok(batch)
    }
}
#[cfg(not(windows))]
impl HistoryReader for WindowsHistory {
    fn read_once(&mut self) -> Result<Batch> {
        bail!("Supply a file or saved batch outside Windows")
    }
}
