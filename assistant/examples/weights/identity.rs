//! Comparison of public tier observations to the complete current game pool.
//! Keep hybrid stats associated with their own ranges, even if lines are reordered.
use anyhow::{Context, Result, ensure};
use pob2_optimizer::craft::planner::{Modifier, ranges};
use regex::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq)]
pub struct Identity {
    kind: String,
    groups: Vec<String>,
    tier: u32,
    level: u32,
    name: String,
    effects: Vec<String>,
}

#[derive(Deserialize)]
pub struct Tier {
    pub tier: u32,
    pub name: String,
    pub ilvl: u32,
    pub weight: u32,
    pub values: Vec<[f64; 2]>,
}

fn normalized(line: &str, values: &[[f64; 2]]) -> Result<String> {
    ensure!(
        line.matches('#').count() == values.len(),
        "Unmatched values in {line}"
    );
    let mut result = line.to_lowercase();
    for &[a, b] in values {
        ensure!(a.is_finite() && b.is_finite());
        result.push_str(&format!(" {}..{}", a.min(b), a.max(b)));
    }
    Ok(result)
}
impl Identity {
    pub fn from_game(m: &Modifier) -> Result<Self> {
        static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|-?\d+(?:\.\d+)?").unwrap()
        });
        // Both singular descriptions below have a fixed value of one in mods.json.
        // Never apply a general singular/plural or numeric substitution.
        let text = match (m.id.as_str(), m.effect.as_str()) {
            ("WarcryEmpowerments1", "Warcries Empower an additional Attack") => {
                "Warcries Empower 1 additional Attacks"
            }
            ("GrenadeSkillAdditionalCooldownUse1", s)
                if s.eq_ignore_ascii_case("Grenade Skills have +1 Cooldown Use") =>
            {
                "Grenade Skills have +1 Cooldown Uses"
            }
            _ => &m.effect,
        };
        let mut effects = vec![];
        for line in text.lines() {
            let values = ranges(line)
                .into_iter()
                .map(|r| [r.low, r.high])
                .collect::<Vec<_>>();
            effects.push(normalized(&NUMBER.replace_all(line, "#"), &values)?);
        }
        let mut groups = m.groups.clone();
        effects.sort();
        groups.sort();
        Ok(Self {
            kind: m.side.label().to_lowercase(),
            groups,
            tier: m.tier,
            level: m.level,
            name: m.name.clone(),
            effects,
        })
    }
    pub fn from_observation(
        id: &str,
        kind: &str,
        groups: &[String],
        lines: &[String],
        t: &Tier,
    ) -> Result<Self> {
        let mut effects = vec![];
        let mut remaining = t.values.as_slice();
        for line in lines {
            let (values, rest) = remaining
                .split_at_checked(line.matches('#').count())
                .context("Missing tier values")?;
            effects.push(normalized(line, values)?);
            remaining = rest;
        }
        ensure!(remaining.is_empty(), "Unbound tier values");
        let mut groups = groups.to_owned();
        effects.sort();
        groups.sort();
        // The source splits the singular and plural bolt wording. The game has
        // one AdditionalAmmo family, with +2 (level 82) above +1 (level 55).
        let tier = if id == "suffix-loads-an-additional-bolt"
            && groups == ["AdditionalAmmo"]
            && t.name == "of Shelling"
            && t.tier == 1
            && t.ilvl == 55
            && lines == ["Loads an additional bolt"]
        {
            2
        } else {
            t.tier
        };
        Ok(Self {
            kind: kind.into(),
            groups,
            tier,
            level: t.ilvl,
            name: t.name.clone(),
            effects,
        })
    }
}
