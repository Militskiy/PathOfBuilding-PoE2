//! Expose the checked subset and the reason a tempting alternative is excluded.
//! A catalog entry, compatible item class or known price alone cannot prove a craft.
use super::{Bill, Book, Goals, Item, Method, Progress, Recipe, alias, library, one, recipe};
use serde::Serialize;
use std::collections::BTreeMap;

pub const EVIDENCE: &str = "https://github.com/S-Borkowski/ExilePact2/blob/4b288edff92b11f6c2934fe3356b05451aca98a3/docs/crafting-helper/crafting-mechanics.md";

#[derive(Clone, Debug, Serialize)]
pub struct Coverage {
    pub patch: String,
    pub inventory: BTreeMap<String, usize>,
    pub missing_mappings: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub mechanics: Vec<Mechanic>,
    pub source: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub name: String,
    pub tier: u32,
    pub modifier: String,
    pub effect: String,
    pub fits_requested_tier: bool,
    pub blocked: Option<String>,
    pub price: Bill,
}

#[derive(Clone, Debug, Serialize)]
pub struct Mechanic {
    pub name: &'static str,
    pub scope: &'static str,
    pub reason: &'static str,
    pub inputs: Vec<&'static str>,
    pub bill: Option<Bill>,
}

impl Coverage {
    pub fn summary(&self) -> String {
        let totals = self
            .inventory
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(" · ");
        format!("RePoE {} · {totals}", self.patch)
    }
    pub(super) fn check(
        item: &Item,
        goals: &Goals,
        methods: &[Recipe],
        progress: &Progress,
        book: &Book,
    ) -> Self {
        let data = library();
        let mut inventory = BTreeMap::new();
        let mut missing_mappings = vec![];
        for (kind, name) in data.materials.values() {
            *inventory.entry(kind.clone()).or_default() += 1;
            if kind == "Essence" && !data.essences.contains_key(name) {
                missing_mappings.push(name.clone());
            }
        }
        let mut candidates = vec![];
        for method in methods.iter().filter(|v| v.method == Method::Promote) {
            let Some(m) = method
                .modifier
                .as_ref()
                .and_then(|id| data.modifier(&item.base, id).ok())
            else {
                continue;
            };
            if !recipe::is_promotion(&method.material) {
                continue;
            }
            let mut matching = goals
                .hard()
                .filter(|g| !g.total && alias(&g.family) == m.family)
                .peekable();
            if matching.peek().is_none() {
                continue;
            }
            candidates.push(Candidate {
                name: method.material.clone(),
                tier: m.tier,
                modifier: m.id.clone(),
                effect: m.effect.replace('\n', " & "),
                fits_requested_tier: matching.all(|g| g.tier.is_none_or(|t| t == m.tier)),
                blocked: method.blocked.clone(),
                price: book.price(&one(&method.material)),
            });
        }
        candidates.sort_by_key(|v| v.tier);
        let mut mechanics = Vec::new();
        let mut add = |name, scope, reason, inputs: &[&'static str]| {
            let counts = inputs.iter().map(|n| (n.to_string(), 1)).collect();
            let bill = (!inputs.is_empty()).then(|| book.price(&counts));
            mechanics.push(Mechanic {
                name,
                scope,
                reason,
                inputs: inputs.to_vec(),
                bill,
            });
        };
        add(
            "Alchemy and side Omens",
            "Excluded",
            "A four-modifier Rare result can miss required groups. A side count cannot force an individual modifier or tier.",
            &["Orb of Alchemy"],
        );
        add(
            "Perfect Essences, replacement Essences and Alloys",
            "Excluded",
            "A random removal can take a keeper. Crystallisation restricts the side only. A guaranteed incoming effect can belong to a different group or tier.",
            &[],
        );
        add(
            "Transmutation and Augmentation",
            "Ordinary pool",
            "Magic starts with one prefix and one suffix slot before base modifiers. Higher grades raise the level floor and can still miss a requested tier. Only the failed opening permits a different base.",
            &[],
        );
        add(
            "Regal and Exalted Orbs",
            "Ordinary pool",
            "Coronation or Exaltation restricts the addition side. Compare eligible tiers and prices per grade. A full side stays closed.",
            &[],
        );
        add(
            "Greater, Homogenising and Catalysing Omens",
            "Unverified",
            "Adding two random modifiers can fill a reserved slot. Type interactions and Catalyst weighting require separate pools. No estimates for these combinations.",
            &[],
        );
        add(
            "Side Annulment",
            "Check highlight",
            "Only the sole removable line on the chosen side is eligible for this recovery. Ordinary Annulment alone can remove a keeper. Greater Annulment removes two.",
            &[],
        );
        add(
            "Whittling with Chaos",
            "Check highlight",
            "Only use for a uniquely lowest eligible modifier level. Check the replacement on either open side. Stop on a tie. Combining with Erasure has simulator evidence only.",
            &[],
        );
        add(
            "Fracturing Orb",
            if progress.can_fracture {
                "Optional"
            } else {
                "Unavailable here"
            },
            "Requires four or five accepted fracturable lines here. Any one may become permanent. The planner makes no assumption about which line.",
            &[super::FRACTURE],
        );
        add(
            "Upgrading Forgemark",
            if item.item_level > 35 {
                "Above ilvl 35"
            } else {
                "Unverified"
            },
            "The upgrading variant has an item-level ceiling of 35. A normal Forgemark can permanently lock an unwanted reroll. Forgemarks and Bloodmarks are outside the proof.",
            &[],
        );
        add(
            "Hinekora’s Lock",
            "Preview only",
            "Inspect ordinary Annulment without applying it. Stop unless it removes just the missed line. Modifying the item clears this preview.",
            &[super::LOCK],
        );
        add(
            "Divine Orb",
            "Requires consent",
            "Rerolls numeric values within their tiers. Cannot upgrade a tier. Do not risk protected values or apply an unwanted preview.",
            &[super::DIVINE],
        );
        if item.spec.tags.iter().any(|t| t == "weapon") || item.spec.class == "Quiver" {
            let scope = if progress.can_desecrate {
                "Optional"
            } else {
                "Requires five keepers"
            };
            add(
                "Preserved Jawbone",
                scope,
                "Use only on a Rare weapon or quiver with one free slot and no mark. Inspect the Well. The offer distribution is unknown.",
                &["Preserved Jawbone"],
            );
            add(
                "Ancient Jawbone",
                if item.item_level < 40 {
                    "Below ilvl 40"
                } else {
                    scope
                },
                "Minimum modifier level 40 in this route. Offer probabilities and special pools are unverified. Necromancy cannot force a specific tier.",
                &["Ancient Jawbone"],
            );
            add(
                "Abyssal Echoes",
                "Once per reveal",
                "Reroll the offers once. No outcome is presumed.",
                &[super::ECHO],
            );
            add(
                "Light and Annulment",
                "Check mark",
                "Clear only a uniquely marked desecrated miss. Stop if the mark or highlight is missing.",
                &[super::LIGHT, super::ANNUL],
            );
        }
        add(
            "Chance, Vaal and destructive finishes",
            "Excluded",
            "Destruction, corruption, replacement or a permanent loss of crafting options would violate this plan.",
            &[],
        );
        add(
            "Quality, sockets and other augments",
            "Partial",
            "Quality is preserved. Only reviewed fixed armour effects can contribute to a total. A socket insert never counts as an explicit affix.",
            &[],
        );
        Self {
            patch: data.version.clone(),
            inventory,
            missing_mappings,
            candidates,
            mechanics,
            source: EVIDENCE,
        }
    }
}
impl Candidate {
    pub fn label(&self) -> String {
        let tier = if self.fits_requested_tier {
            "Tier matches · check required values"
        } else {
            "Misses the requested tier"
        };
        format!("{} · T{} · {} · {tier}", self.name, self.tier, self.effect)
    }
}
