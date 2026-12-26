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
    pub strategy: super::Strategy,
    pub exalt: super::ExaltInput,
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
    pub progress: super::Progress,
    pub odds: super::OddsReport,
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
        self.progress_text(&mut out);
        self.odds_text(&mut out);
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
    analyze_in(
        home,
        league,
        item,
        request,
        cancel,
        &super::Journal::default(),
    )
}
pub fn analyze_in(
    home: &Path,
    league: &str,
    item: &Item,
    request: &Request,
    cancel: &Cancel,
    journal: &super::Journal,
) -> Result<Report> {
    cancel.check()?;
    ensure!(
        journal.matches(item, league),
        "A recorded session belongs to another item or league. Return to the recorded item first."
    );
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
    let mut effective = request.clone();
    effective.resources = journal.remaining(request);
    let book = Book::read(
        home,
        league,
        &effective.resources,
        crate::storage::now(),
        cancel,
    )?;
    let mut proof = proof::prove(item, &effective, &book, &warnings, &conflicts, cancel)?;
    let pending = journal.state.phase != super::Phase::Work || journal.state.miss.is_some();
    let finished = finished && !pending;
    if pending && proof.selected.is_some() {
        proof.status = super::Status::NoProof;
        proof.selected = None;
        proof.cheapest = false;
        proof.alternatives.clear();
        proof
            .witness
            .push("Resolve the current observed action before another plan.".into());
    }
    let progress = super::progress::plan(
        item,
        &effective,
        &proof,
        &book,
        journal,
        warnings.first(),
        cancel,
    )?;
    let odds = super::odds::estimate(item, &effective, &progress, &book, warnings.first());
    cancel.check()?;
    Ok(Report {
        odds,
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
        progress,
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

impl Report {
    fn progress_text(&self, out: &mut String) {
        let p = &self.progress;
        if let Some(step) = &p.next {
            let _ = writeln!(out, "\n## Next operation · {}\n", step.title);
            for (name, count) in &step.quantities {
                let _ = writeln!(out, "- {count} × {name}");
            }
            let _ = writeln!(
                out,
                "\n{}\n\n{}\n\n{}\n\n{}\n",
                step.instruction,
                step.check,
                step.miss,
                step.bill.detail()
            );
            if let Some(s) = &step.blocked {
                let _ = writeln!(out, "**Stop** · {s}");
            }
        } else if let Some(s) = &p.stop {
            let _ = writeln!(out, "\n{s}");
        }
        if self.request.strategy.risk && !p.list.is_empty() {
            out.push_str("\n## Conditional route\n\n");
            for (i, s) in p.list.iter().enumerate() {
                let _ = writeln!(out, "{}. {s}", i + 1);
            }
        }
        if !p.receipts.is_empty() {
            let _ = writeln!(
                out,
                "\n## Recorded materials\n\nUsed {} · purchases {}",
                p.consumed, p.purchased
            );
            for x in &p.receipts {
                let _ = writeln!(out, "- {} · {} · {}", x.title, x.result, x.bill.detail());
            }
        }
    }
}

impl Report {
    fn odds_text(&self, out: &mut String) {
        if let Some(message) = &self.odds.error {
            let _ = writeln!(out, "\nOdds unavailable · {message}");
        }
        if !self.odds.event.is_empty() {
            let _ = writeln!(out, "\n{}", self.odds.event);
        }
        for (title, v) in [
            ("Next operation estimates", &self.odds.current),
            ("Check one Exalted Orb", &self.odds.exalt),
        ] {
            let Some(v) = v else { continue };
            let _ = writeln!(
                out,
                "\n## {title}\n\n{} · ilvl {}",
                v.target.label(),
                v.level
            );
            if let Some(e) = &v.evidence {
                let _ = writeln!(out, "\n{} [Primary]({})", e.note(), e.source);
                if let Some(alt) = e.alternative {
                    let _ = writeln!(out, "[Alternative]({alt})");
                }
            }
            for row in &v.rows {
                let _ = writeln!(
                    out,
                    "\n### {} · minimum level {} · {} eligible tiers\n\n{}\n\n{}",
                    row.roll.name(),
                    row.floor,
                    row.entries.len(),
                    row.label(),
                    row.price.detail()
                );
                if let Some(m) = &row.mass {
                    let _ = writeln!(
                        out,
                        "- Relative mass · pool {} · family {} · tier {}",
                        m.pool, m.family, m.tier
                    );
                }
                if let Some(accepted) = row.selected_rate() {
                    let _ = writeln!(
                        out,
                        "- Any accepted modifier · {}",
                        super::percent(Some(accepted))
                    );
                }
            }
        }
    }
}
