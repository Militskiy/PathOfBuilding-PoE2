use super::{Base, Modifier, Side, alias, library};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(
    Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default, PartialOrd, Ord, Hash,
)]
pub enum Rarity {
    #[default]
    Normal,
    Magic,
    Rare,
}
impl Rarity {
    pub fn capacity(self) -> usize {
        match self {
            Self::Normal => 0,
            Self::Magic => 1,
            Self::Rare => 3,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal · white",
            Self::Magic => "Magic · blue",
            Self::Rare => "Rare · yellow",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Interval {
    pub low: f64,
    pub high: f64,
}
impl Interval {
    pub fn point(n: f64) -> Self {
        Self { low: n, high: n }
    }
    pub fn contains(self, x: f64) -> bool {
        x >= self.low && x <= self.high && x.is_finite()
    }
    pub fn fixed(self) -> bool {
        self.low == self.high
    }
}
pub(super) static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|-?\d+(?:\.\d+)?").unwrap()
});

pub fn ranges(effect: &str) -> Vec<Interval> {
    TOKEN
        .captures_iter(effect)
        .map(|c| {
            if let Some(a) = c.get(1) {
                let v = a.as_str().parse::<f64>().unwrap();
                let b = c[2].parse::<f64>().unwrap();
                Interval {
                    low: v.min(b),
                    high: v.max(b),
                }
            } else {
                Interval::point(c[0].parse().unwrap())
            }
        })
        .collect()
}
pub fn render(effect: &str, values: &[f64]) -> Result<String> {
    let spans = ranges(effect);
    ensure!(
        spans.len() == values.len(),
        "Enter every numeric component of the modifier, including fixed values"
    );
    let mut result = String::new();
    let mut index = 0;
    for ((m, r), v) in TOKEN.find_iter(effect).zip(spans).zip(values) {
        ensure!(r.contains(*v), "Value {v} is outside {}–{}", r.low, r.high);
        let places = m
            .as_str()
            .trim_matches(['(', ')'])
            .split('-')
            .filter_map(|s| s.split_once('.').map(|(_, b)| b.len()))
            .max()
            .unwrap_or_default();
        let text = format!("{v:.places$}");
        ensure!(
            text.parse::<f64>()? == *v,
            "Too many decimal places for this roll"
        );
        result.push_str(&effect[index..m.start()]);
        result.push_str(&v.to_string());
        index = m.end()
    }
    result.push_str(&effect[index..]);
    Ok(result)
}
pub(super) fn values(text: &str) -> Vec<f64> {
    TOKEN
        .find_iter(text)
        .filter_map(|m| m.as_str().parse().ok())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Line {
    pub modifier: Modifier,
    pub rolls: Option<Vec<f64>>,
    pub fractured: bool,
    pub marked: bool,
}
impl Line {
    pub fn new(m: &Modifier, rolls: Option<Vec<f64>>) -> Result<Self> {
        let spans = ranges(&m.effect);
        let rolls = rolls.or_else(|| {
            spans
                .iter()
                .all(|r| r.fixed())
                .then(|| spans.into_iter().map(|r| r.low).collect())
        });
        if let Some(v) = &rolls {
            render(&m.effect, v)?;
        }
        Ok(Self {
            modifier: m.clone(),
            rolls,
            fractured: false,
            marked: false,
        })
    }
    pub fn effect(&self) -> String {
        self.rolls
            .as_ref()
            .and_then(|v| render(&self.modifier.effect, v).ok())
            .unwrap_or_else(|| self.modifier.effect.clone())
    }
    pub fn bounds(&self, index: usize) -> Option<Interval> {
        match &self.rolls {
            Some(v) => v.get(index).copied().map(Interval::point),
            None => ranges(&self.modifier.effect).get(index).copied(),
        }
    }
    pub fn same_roll(&self, other: &Line) -> bool {
        self.modifier.id == other.modifier.id && self.rolls == other.rolls
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub base: String,
    pub spec: Base,
    pub item_level: u32,
    pub rarity: Rarity,
    pub quality: u32,
    pub implicits: Vec<String>,
    pub enchants: Vec<String>,
    pub sockets: Vec<String>,
    pub affixes: Vec<Line>,
    pub restrictions: Vec<String>,
}
impl Item {
    pub fn fingerprint(&self) -> String {
        let mut input = self.clone();
        input
            .affixes
            .sort_by(|x, y| x.modifier.id.cmp(&y.modifier.id));
        crate::item::hash(&serde_json::to_string(&input).expect("serializable item"))
    }
    pub fn pool(&self) -> &'static [Modifier] {
        library().pool(&self.base).unwrap_or_default()
    }
    pub fn count(&self, side: Side) -> usize {
        self.affixes
            .iter()
            .filter(|l| l.modifier.side == side)
            .count()
    }
    /// Fixed RePoE implicit IDs checked against the allowed modifier count
    /// tooltip. A normal item cannot have explicit affixes. A penalty can
    /// reduce a Magic side to zero, never to a negative number.
    pub fn capacity_at(&self, rarity: Rarity, side: Side) -> usize {
        if rarity == Rarity::Normal {
            return 0;
        }
        let mut delta = 0isize;
        for id in &self.spec.implicit_ids {
            let (prefix, suffix) = match id.as_str() {
                "RingImplicitPrefixSuffixAllowed1" | "AmuletImplicitPrefixSuffixAllowed1" => {
                    (1, -1)
                }
                "RingImplicitPrefixSuffixAllowed2" | "AmuletImplicitPrefixSuffixAllowed2" => {
                    (-1, 1)
                }
                "RingImplicitPrefixSuffixAllowed3" | "AmuletImplicitPrefixSuffixAllowed3" => {
                    (2, -2)
                }
                "RingImplicitPrefixSuffixAllowed4" | "AmuletImplicitPrefixSuffixAllowed4" => {
                    (-2, 2)
                }
                "AmuletImplicitPrefixSuffixAllowed5" | "AmuletImplicitPrefixSuffixAllowed7" => {
                    (-1, 0)
                }
                "AmuletImplicitPrefixSuffixAllowed6" | "AmuletImplicitPrefixSuffixAllowed8" => {
                    (0, -1)
                }
                "AmuletImplicitPrefixSuffixAllowed9" => (-1, -1),
                _ => continue,
            };
            delta += if side == Side::Prefix { prefix } else { suffix };
        }
        rarity.capacity().saturating_add_signed(delta)
    }
    pub fn capacity(&self, side: Side) -> usize {
        self.capacity_at(self.rarity, side)
    }
    pub fn full(&self) -> bool {
        self.open(Side::Prefix) == 0 && self.open(Side::Suffix) == 0
    }
    pub fn open(&self, side: Side) -> usize {
        self.capacity(side).saturating_sub(self.count(side))
    }
    pub fn line(&self, family: &str) -> Option<&Line> {
        self.affixes
            .iter()
            .find(|l| l.modifier.family == alias(family))
    }
    pub fn blocked(&self, m: &Modifier) -> bool {
        self.affixes.iter().any(|a| m.conflicts(&a.modifier))
    }
    pub fn fractured(&self) -> bool {
        self.affixes.iter().any(|a| a.fractured)
    }
    pub fn marked(&self) -> bool {
        self.affixes.iter().any(|a| a.marked)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=100).contains(&self.item_level),
            "An item level from 1 to 100 is required"
        );
        let lib = library();
        ensure!(
            lib.bases.get(&self.base) == Some(&self.spec),
            "The catalog no longer matches this base"
        );
        ensure!(
            self.quality <= 30,
            "Unsupported quality. Check special crafting effects"
        );
        ensure!(self.sockets.len() <= 6, "Too many sockets");
        for side in [Side::Prefix, Side::Suffix] {
            ensure!(
                self.count(side) <= self.capacity(side),
                "Too many {}es for this base and rarity. Maximum {}.",
                side.label(),
                self.capacity(side)
            );
        }
        ensure!(
            self.affixes.iter().filter(|l| l.fractured).count() <= 1,
            "Multiple fractured modifiers are unsupported"
        );
        ensure!(
            self.affixes.iter().filter(|l| l.marked).count() <= 1,
            "Multiple desecrated modifiers require review"
        );
        for (i, line) in self.affixes.iter().enumerate() {
            let m = &line.modifier;
            ensure!(lib.modifier(&self.base, &m.id)? == m, "Stale modifier data");
            ensure!(
                m.level <= self.item_level,
                "{} T{} needs item level {}. Check the source of this modifier.",
                m.family,
                m.tier,
                m.level
            );
            ensure!(
                !self.affixes[..i].iter().any(|a| a.modifier.conflicts(m)),
                "Conflicting modifier group on {}",
                m.name
            );
            ensure!(
                !(line.fractured && line.marked),
                "A mark on a fractured line cannot be removed safely"
            );
            if let Some(values) = &line.rolls {
                render(&m.effect, values)?;
            }
        }
        Ok(())
    }
    pub fn check_ready(&self) -> Result<()> {
        library().check_revision()?;
        self.validate()?;
        ensure!(
            !self.base.starts_with("[DNT"),
            "This catalog entry is a placeholder or unused."
        );
        ensure!(
            self.spec.hidden.iter().all(|v| v.display_only()),
            "Unverified hidden base effect."
        );
        ensure!(
            self.restrictions.is_empty(),
            "{}",
            self.restrictions.join(" · ")
        );
        Ok(())
    }
    pub fn insert(&mut self, line: Line) -> Result<()> {
        self.affixes.push(line);
        if let Err(e) = self.validate() {
            self.affixes.pop();
            return Err(e);
        }
        Ok(())
    }
    pub fn remove(&mut self, id: &str) -> Result<Line> {
        let pos = self
            .affixes
            .iter()
            .position(|l| l.modifier.id == id)
            .context("This modifier is no longer present")?;
        ensure!(
            !self.affixes[pos].fractured,
            "Cannot remove a fractured modifier"
        );
        Ok(self.affixes.remove(pos))
    }
    /// Export only the reviewed item fields. Never include player, account or listing identifiers.
    pub fn as_json(&self) -> Result<String> {
        self.check_ready()?;
        self.editor_json()
    }
    /// Preserve unresolved lines in the local editor without storing unrelated fields.
    pub fn editor_json(&self) -> Result<String> {
        self.validate()?;
        let side = |s| {
            self.affixes.iter().filter(|m|m.modifier.side==s)
            .map(|l|(l.modifier.family.clone(),serde_json::json!({"id":l.modifier.id,"rolls":l.rolls,"fractured":l.fractured,"marked":l.marked})))
            .collect::<serde_json::Map<String,serde_json::Value>>()
        };
        Ok(serde_json::to_string_pretty(&serde_json::json!({
            "version":1,"base":self.base,"itemLevel":self.item_level,"rarity":self.rarity,"quality":self.quality,
            "sockets":self.sockets,"implicits":self.implicits,"enchants":self.enchants,"prefixes":side(Side::Prefix),"suffixes":side(Side::Suffix),
        }))?)
    }
}

impl std::fmt::Display for Interval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.fixed() {
            write!(f, "{}", self.low)
        } else {
            write!(f, "{}–{}", self.low, self.high)
        }
    }
}
