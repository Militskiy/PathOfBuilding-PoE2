//! Slot-local choices are independent of budget. Expand current gear first,
//! then accepted owned copies, then the active offers for that slot.
use super::{
    Options,
    inventory::{Candidate, Inventory},
    materials::{Sockets, Supply},
};
use crate::{
    build::Layout,
    item::{self, Item, Stats},
    money::Amounts,
    plans, profiles,
    runes::{self, Book},
    snapshots::Snapshot,
    stash::Balances,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub struct Choice {
    pub id: Option<String>,
    pub key: Option<String>,
    pub price: Amounts,
    pub text: Option<String>,
    pub stats: Stats,
    pub base: Stats,
    pub unique: Option<Value>,
    pub names: Vec<String>,
    pub used: Balances,
    pub lost: Vec<String>,
}
#[derive(Debug)]
pub struct Group {
    pub slot: String,
    pub choices: Vec<Choice>,
    pub owned: usize,
}
#[derive(Default)]
pub struct Groups {
    pub all: Vec<Group>,
    pub sockets: BTreeMap<String, Value>,
    pub truncated: BTreeSet<String>,
    pub protected: usize,
}
/// Mixed-radix iteration streams each product and supports a caller-imposed
/// bound without allocating every combination.
#[derive(Clone)]
pub struct Product {
    pos: Vec<usize>,
    bounds: Vec<usize>,
    done: bool,
}
impl Product {
    pub fn new(bounds: Vec<usize>) -> Self {
        Self {
            done: bounds.contains(&0),
            pos: vec![0; bounds.len()],
            bounds,
        }
    }
}
impl Iterator for Product {
    type Item = Vec<usize>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let current = self.pos.clone();
        for (i, n) in self.pos.iter_mut().enumerate().rev() {
            *n += 1;
            if *n < self.bounds[i] {
                return Some(current);
            }
            *n = 0;
        }
        self.done = true;
        Some(current)
    }
}
fn protected(cfg: &Sockets, value: &str) -> bool {
    cfg.protect.iter().any(|k| k.eq_ignore_ascii_case(value))
}
struct Generator<'a> {
    cfg: &'a Sockets,
    book: &'a Book,
    supply: &'a Supply,
    slot: &'a str,
    limit: Option<usize>,
}
fn choice(
    entry: Option<&Candidate>,
    item: Option<&Item>,
    book: &Book,
    slot: &str,
    sockets: bool,
) -> Choice {
    let mut out = Choice::default();
    if let Some(e) = entry {
        out.id = Some(e.id.clone());
        out.key = Some(e.key.clone());
        out.price = e.price.clone();
    }
    if let Some(i) = item {
        out.base = i.stats.clone();
        if entry.is_none() && i.rarity == "Unique" {
            out.unique = Some(
                json!({"name":i.name,"effects":i.rolls.iter().map(|r|&r.line).collect::<Vec<_>>()}),
            )
        }
        if sockets {
            let kind = runes::kind(i, slot);
            out.names = book.layout(i, &kind).names;
            out.stats = book.rolls(i, &kind);
            if entry.is_some() {
                out.text = Some(i.raw.clone());
            }
        } else {
            out.stats = i.stats.clone();
            if entry.is_some() {
                out.text = Some(item::without_sockets(&i.raw));
            }
        }
    }
    out
}
impl Generator<'_> {
    fn expand(
        &self,
        choices: &mut Vec<Choice>,
        item: &Item,
        entry: Option<&Candidate>,
    ) -> Result<bool> {
        let kind = runes::kind(item, self.slot);
        let layout = self.book.layout(item, &kind);
        if layout.locked.is_some() {
            return Ok(false);
        }
        let available = self
            .supply
            .choices
            .iter()
            .filter_map(|k| self.book.by_code.get(k))
            .filter(|r| r.lines(&kind).is_some())
            .collect::<Vec<_>>();
        if available.is_empty() {
            return Ok(false);
        }
        let mut old = layout.names.clone();
        if self.cfg.add_sockets {
            old.resize(layout.capacity, "None".into());
        }
        let options = old
            .iter()
            .map(|name| {
                let mut list = vec![name.as_str()];
                if name == "None" || self.cfg.replace_runes && !protected(self.cfg, name) {
                    list.extend(
                        available
                            .iter()
                            .filter(|r| r.name != *name)
                            .map(|r| r.name.as_str()),
                    );
                }
                list
            })
            .collect::<Vec<_>>();
        let mut original = layout.names.clone();
        original.sort();
        let mut seen = BTreeSet::from([original]);
        for indexes in Product::new(options.iter().map(Vec::len).collect()) {
            let mut names = indexes
                .iter()
                .enumerate()
                .map(|(i, k)| options[i][*k].to_owned())
                .collect::<Vec<_>>();
            while names.len() > layout.names.len() && names.last().is_some_and(|s| s == "None") {
                names.pop();
            }
            if names[layout.names.len()..].iter().any(|s| s == "None") {
                continue;
            }
            let mut key = names.clone();
            key.sort();
            if seen.contains(&key) {
                continue;
            }
            let mut used = Balances::new();
            let mut lost = vec![];
            for (prev, next) in old.iter().zip(&names) {
                if prev != next {
                    *used.entry(item::currency(next)?).or_default() += 1;
                    if prev != "None" {
                        lost.push(prev.clone());
                    }
                }
            }
            if lost
                .iter()
                .any(|name| item::currency(name).is_ok_and(|k| used.contains_key(&k)))
            {
                continue;
            }
            if names.len() > layout.names.len() {
                used.insert(
                    "artificer".into(),
                    (names.len() - layout.names.len()) as u64,
                );
            }
            if self.limit.is_some_and(|n| choices.len() >= n) {
                return Ok(true);
            }
            seen.insert(key);
            let modified = self.book.render(item, &kind, &names)?;
            let mut next = choice(entry, Some(&modified), self.book, self.slot, true);
            next.text = Some(modified.raw);
            next.used = used;
            next.lost = lost;
            choices.push(next);
        }
        Ok(false)
    }
}
impl Groups {
    pub fn new(
        s: &Snapshot,
        layout: &Layout,
        slots: &[String],
        pool: &mut Inventory,
        book: &Book,
        supply: &Supply,
        opt: &Options,
    ) -> Result<Self> {
        let mut out = Self::default();
        let mut all = slots.to_vec();
        let mut rune_slots = vec![];
        if let Some(cfg) = &opt.sockets {
            rune_slots = if cfg.rune_slots.is_empty() {
                slots.to_vec()
            } else {
                cfg.rune_slots.clone()
            };
            plans::check_slots(s, &rune_slots)?;
            for k in &rune_slots {
                if !all.contains(k) {
                    all.push(k.clone());
                }
            }
        }
        for slot in all {
            let current = layout.slot(&slot).map(|v| Item::parse(v)).transpose()?;
            let equipped = choice(None, current.as_ref(), book, &slot, opt.sockets.is_some());
            let mut fixed = false;
            let mut keep_item = false;
            if let Some(cfg) = &opt.sockets {
                fixed = protected(cfg, &slot)
                    || current.as_ref().is_some_and(|i| protected(cfg, &i.name));
                keep_item = fixed
                    || equipped
                        .names
                        .iter()
                        .any(|n| n != "None" && protected(cfg, n));
                let meta = if let Some(i) = &current {
                    let slots = book.layout(i, &runes::kind(i, &slot));
                    json!({"occupied":slots.names,"capacity":slots.capacity,"locked":if fixed{Some("Protected")}else{slots.locked}})
                } else {
                    json!({"occupied":[],"capacity":0,"locked":"Empty slot"})
                };
                out.sockets.insert(slot.clone(), meta);
            }
            let mut choices = vec![equipped];
            let generator = opt
                .sockets
                .as_ref()
                .filter(|_| !fixed && rune_slots.contains(&slot))
                .map(|cfg| Generator {
                    cfg,
                    book,
                    supply,
                    slot: &slot,
                    limit: (!opt.exhaustive).then_some(opt.combination_limit),
                });
            if let (Some(g), Some(i)) = (&generator, &current)
                && g.expand(&mut choices, i, None)?
            {
                out.truncated.insert(slot.clone());
            }
            for e in pool.entries.iter().filter(|e| e.slots.contains(&slot)) {
                if keep_item {
                    out.protected += 1;
                    continue;
                }
                if opt.sockets.is_some()
                    && e.item.item_level.is_none()
                    && !e.item.raw.contains("Implicits: ")
                {
                    pool.unavailable.insert(
                        e.id.clone(),
                        "Missing item level and implicit section".into(),
                    );
                    continue;
                }
                choices.push(choice(
                    Some(e),
                    Some(&e.item),
                    book,
                    &slot,
                    opt.sockets.is_some(),
                ));
                if let Some(g) = &generator
                    && g.expand(&mut choices, &e.item, Some(e))?
                {
                    out.truncated.insert(slot.clone());
                }
            }
            ensure!(profiles::active(&slot, layout), "Inactive slot");
            let owned = choices.iter().take_while(|c| c.price.is_empty()).count();
            out.all.push(Group {
                slot,
                choices,
                owned,
            });
        }
        Ok(out)
    }
    pub fn possible(&self) -> usize {
        self.all
            .iter()
            .fold(1usize, |a, g| a.saturating_mul(g.choices.len()))
    }
    pub fn indexes(&self) -> impl Iterator<Item = Vec<usize>> + '_ {
        // Partition by the first slot using a paid listing, with the entirely
        // owned product first. Each tuple appears exactly once.
        (0..=self.all.len()).flat_map(move |pass| {
            let pivot = pass.checked_sub(1);
            let bounds = self
                .all
                .iter()
                .enumerate()
                .map(|(i, g)| match pivot {
                    None => g.owned,
                    Some(n) if i < n => g.owned,
                    Some(n) if i == n => g.choices.len() - g.owned,
                    _ => g.choices.len(),
                })
                .collect();
            Product::new(bounds).map(move |mut row| {
                if let Some(n) = pivot {
                    row[n] += self.all[n].owned;
                }
                row
            })
        })
    }
    pub fn selected<'a>(
        &'a self,
        indices: &'a [usize],
    ) -> impl Iterator<Item = (&'a str, &'a Choice)> + 'a {
        self.all
            .iter()
            .zip(indices)
            .map(|(g, i)| (g.slot.as_str(), &g.choices[*i]))
    }
}
