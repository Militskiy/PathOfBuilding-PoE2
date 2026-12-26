use super::{
    Book, Eligibility, Goals, Item, Line, Proof, REVISION, RULES, Resources, library, proof,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default, Clone, Debug)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.0.load(Ordering::Relaxed),
            "Crafting check cancelled. No plan is certified."
        );
        Ok(())
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    pub goals: Goals,
    pub resources: Resources,
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub league: String,
    pub fingerprint: String,
    pub rules: &'static str,
    pub pob_revision: &'static str,
    pub item: Item,
    pub request: Request,
    pub protected: Vec<Line>,
    pub eligibility: Vec<Eligibility>,
    pub conflicts: Vec<String>,
    pub warnings: Vec<String>,
    pub finished: bool,
    pub proof: Proof,
    pub methods: Vec<super::Recipe>,
    pub quotes: std::collections::BTreeMap<String, super::Quote>,
    pub pricing_warning: Option<String>,
}
impl Report {
    pub fn markdown(&self) -> String {
        let item = &self.item;
        let mut out = format!(
            "# Crafting · {}\n\n{} · Item level {} · {} · {}% quality\n\n",
            item.base,
            self.league,
            item.item_level,
            item.rarity.label(),
            item.quality
        );
        for effect in &item.implicits {
            let _ = writeln!(out, "- Implicit · {}", effect.replace('\n', " · "));
        }
        for socket in &item.sockets {
            let _ = writeln!(out, "- Socket · {socket}");
        }
        for l in &item.affixes {
            let m = &l.modifier;
            let _ = writeln!(
                out,
                "- {} · {} · {:?} · {} · {}",
                m.label(),
                m.id,
                self.request.goals.intent(l),
                l.effect().replace('\n', " & "),
                m.groups.join(" / ")
            );
        }
        out.push_str("\n## Targets\n\n");
        for e in &self.eligibility {
            let _ = writeln!(
                out,
                "- {} · {}{}",
                if e.met {
                    "Met"
                } else if e.allowed {
                    "Open"
                } else {
                    "Blocked"
                },
                e.name,
                e.min_level
                    .map(|n| format!(" · requires ilvl {n}"))
                    .unwrap_or_default()
            );
        }
        for issue in self.conflicts.iter().chain(&self.warnings) {
            let _ = writeln!(out, "- Review · {issue}");
        }
        self.proof_text(&mut out);
        let _ = writeln!(
            out,
            "\nRules {} · PoB2 {} · item {}",
            self.rules, self.pob_revision, self.fingerprint
        );
        out
    }
}
pub fn analyze(
    home: &Path,
    league: &str,
    item: &Item,
    request: &Request,
    cancel: &Cancel,
) -> Result<Report> {
    cancel.check()?;
    crate::trade::league(league)?;
    item.validate()?;
    let goals = &request.goals;
    goals.validate(item)?;
    let mut warnings = item.restrictions.clone();
    if let Err(e) = library().check_catalog(home) {
        warnings.push(e.to_string())
    }
    let eligibility = goals.eligibility(item);
    let conflicts = goals.conflicts(item);
    let finished = conflicts.is_empty() && warnings.is_empty() && goals.met(item);
    let protected = goals.protected(item);
    let fingerprint = item.fingerprint();
    let book = Book::read(
        home,
        league,
        &request.resources,
        crate::storage::now(),
        cancel,
    )?;
    let proof = proof::prove(item, request, &book, &warnings, &conflicts, cancel)?;
    cancel.check()?;
    Ok(Report {
        league: league.into(),
        item: item.clone(),
        fingerprint,
        rules: RULES,
        pob_revision: REVISION,
        request: request.clone(),
        protected,
        eligibility,
        conflicts,
        warnings,
        finished,
        proof,
        methods: super::ingredients(item, goals),
        quotes: book.quotes,
        pricing_warning: book.warning,
    })
}

impl Report {
    fn proof_text(&self, out: &mut String) {
        let proof = &self.proof;
        let _ = writeln!(
            out,
            "\n## {}\n\n{}\n\n{}\n\nBound {} actions · {} states · {} choices · shopping budget {}",
            proof.status.label(),
            proof.note(),
            proof.scope,
            proof.bound,
            proof.visited,
            proof.considered,
            self.request.resources.shown_cap()
        );
        if self.request.resources.example {
            out.push_str("\nIllustrative prices only. No market data or availability claim.\n");
        }
        if let Some(w) = &self.pricing_warning {
            let _ = writeln!(out, "- {w}");
        }
        if let Some(plan) = &proof.selected {
            let _ = writeln!(out, "\nWorst path · {}\n", plan.worst.detail());
            for (index, path) in plan.paths.iter().enumerate() {
                if plan.paths.len() > 1 {
                    let _ = writeln!(out, "\n### Branch {} · {}\n", index + 1, path.cost.detail());
                }
                for (i, s) in path.instructions.iter().enumerate() {
                    let r = &s.rule;
                    let _ = writeln!(
                        out,
                        "{}. 1 × {} · {} · running {}\n   - {}\n   - {} · check {}\n   - {} · {}\n",
                        i + 1,
                        r.material,
                        s.price.consumed,
                        s.cumulative,
                        r.requires,
                        r.effect,
                        path.observed[i],
                        r.check,
                        r.source
                    );
                }
                for (g, v) in self.request.goals.targets.iter().zip(&path.stats) {
                    if let Some(r) = v {
                        let _ = writeln!(out, "- {} · result {}", g.label(&self.item), r);
                    }
                }
                for row in &path.cost.lines {
                    let _ = writeln!(
                        out,
                        "- {} · use {} · buy {} · {}",
                        row.name,
                        row.quantity,
                        row.purchase,
                        row.quote.as_ref().map_or_else(
                            || "price unknown".into(),
                            |q| format!("{} ex each · {}", q.ex, q.label())
                        )
                    );
                }
                if let Some(q) = &path.cost.conversion {
                    let _ = writeln!(out, "- 1 div = {} ex · {}", q.ex, q.label());
                }
            }
        }
        for a in &proof.alternatives {
            let _ = writeln!(
                out,
                "- Alternative starting with {} · {} steps · {}",
                a.first,
                a.steps,
                a.worst.detail()
            );
        }
        for w in &proof.witness {
            let _ = writeln!(out, "- Failed candidate · {w}");
        }
        if !self.request.resources.excluded.is_empty() {
            let _ = writeln!(
                out,
                "- Excluded · {}",
                self.request
                    .resources
                    .excluded
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
}
