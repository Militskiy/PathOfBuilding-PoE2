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
    pub rehearsal: Option<super::Settings>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub league: String,
    pub fingerprint: String,
    pub rules: &'static str,
    pub catalog_sha256: &'static str,
    pub pob_revision: &'static str,
    pub item: Item,
    pub request: Request,
    pub protected: Vec<Line>,
    pub eligibility: Vec<Eligibility>,
    pub conditions: Vec<super::Condition>,
    pub conflicts: Vec<String>,
    pub warnings: Vec<String>,
    pub finished: bool,
    pub proof: Proof,
    pub progress: super::Progress,
    pub odds: super::OddsReport,
    pub rehearsal: Option<super::Rehearsal>,
    pub rehearsal_issue: Option<String>,
    pub methods: Vec<super::Recipe>,
    pub coverage: super::Coverage,
    pub comparison: Option<super::BuildComparison>,
    pub quotes: std::collections::BTreeMap<String, super::Quote>,
    pub pricing_warning: Option<String>,
    pub starting_value: super::Money,
}
// Treat unverified text as one inert line even in HTML-capable Markdown readers.
fn literal(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' | '\r' => out.push_str(" · "),
            '\\' | '&' | '<' | '>' | '[' | ']' | '*' | '_' | '!' | '#' | '|' | '\u{60}' | ':' => {
                let _ = write!(out, "&#{};", c as u32);
            }
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => (),
            _ if c.is_control() => (),
            _ => out.push(c),
        }
    }
    out
}
impl Report {
    pub fn markdown(&self) -> String {
        let item = &self.item;
        let mut out = format!(
            "# Crafting · {}\n\n{} · Item level {} · {} · {}% quality\n\n",
            item.base,
            literal(&self.league),
            item.item_level,
            item.rarity.label(),
            item.quality
        );
        for intrinsic in &item.spec.hidden {
            let _ = writeln!(out, "- {}", intrinsic.label());
        }
        for effect in &item.implicits {
            let _ = writeln!(out, "- Implicit · {}", literal(effect));
        }
        for effect in &item.enchants {
            let _ = writeln!(out, "- Enchantment · {}", literal(effect));
        }
        for socket in &item.sockets {
            let _ = writeln!(out, "- Socket · {socket}");
        }
        for l in &item.affixes {
            let m = &l.modifier;
            let _ = writeln!(
                out,
                "- {} · T{} {} · {} · {:?}{} · {} · {}",
                m.side.label(),
                m.tier,
                m.name,
                l.effect().replace('\n', " & "),
                self.request.goals.intent(l),
                if l.fractured {
                    " · Fractured"
                } else if l.marked {
                    " · Desecrated"
                } else {
                    ""
                },
                m.id,
                m.groups.join(" / ")
            );
        }
        out.push_str("\n## Targets\n\n");
        if self.conditions.is_empty() && self.eligibility.is_empty() {
            out.push_str("No targets selected.\n");
        }
        for c in &self.conditions {
            let _ = writeln!(
                out,
                "- {} · Required · {}",
                if c.met { "Met" } else { "Open" },
                c.name
            );
        }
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
            let _ = writeln!(out, "- Review · {}", literal(issue));
        }
        self.proof_text(&mut out);
        self.progress_text(&mut out);
        self.odds_text(&mut out);
        self.rehearsal_text(&mut out);
        self.comparison_text(&mut out);
        self.coverage_text(&mut out);
        let _ = writeln!(
            out,
            "\nRules {} · PoB2 {} · item {}",
            self.rules, self.pob_revision, self.fingerprint
        );
        let _ = writeln!(out, "Catalog SHA-256 · {}", self.catalog_sha256);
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
    let mut rehearsal = None;
    let mut rehearsal_issue = None;
    if let Some(settings) = request.rehearsal {
        match super::simulation::rehearse(
            item,
            &effective,
            &proof,
            &progress.state,
            &book,
            settings,
            cancel,
        ) {
            Ok(v) => rehearsal = Some(v),
            Err(e) => rehearsal_issue = Some(e.to_string()),
        }
    }
    cancel.check()?;
    let methods = super::ingredients(item, goals);
    let coverage = super::Coverage::check(item, goals, &methods, &progress, &book);
    Ok(Report {
        comparison: None,
        coverage,
        odds,
        rehearsal,
        rehearsal_issue,
        league: league.into(),
        item: item.clone(),
        fingerprint,
        rules: RULES,
        catalog_sha256: super::CATALOG_REVISION,
        pob_revision: REVISION,
        request: request.clone(),
        protected,
        eligibility,
        conditions: goals.conditions(item),
        conflicts,
        warnings,
        finished,
        proof,
        progress,
        methods,
        starting_value: book.totals(effective.resources.starting_ex),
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
        let _ = writeln!(
            out,
            "\nStarting item · {} · manual opportunity value excluded from spend",
            self.starting_value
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
                let _ = writeln!(
                    out,
                    "\n{} {}. [Class table]({}) [Game data page]({})",
                    e.note(),
                    e.detail(),
                    e.source,
                    e.page
                );
                if let Some(url) = e.overrides_url {
                    let _ = writeln!(out, "[Community replacements and patch changes]({url})");
                }
                if let Some(alt) = e.alternative {
                    let _ = writeln!(out, "[Alternative]({alt})");
                }
            }
            if !v.side_options.is_empty() {
                out.push_str("\n### Side choices for one addition\n\n");
                for opt in &v.side_options {
                    let _ = writeln!(out, "- {} · {}", opt.name(), opt.detail());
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

impl Report {
    fn rehearsal_text(&self, out: &mut String) {
        if let Some(message) = &self.rehearsal_issue {
            let _ = writeln!(out, "\n## Rehearsal unavailable\n\n{message}");
        }
        let Some(v) = &self.rehearsal else { return };
        let s = &v.settings;
        let _ = writeln!(
            out,
            "\n## Rehearsal · {} paths per model\n\n{} · seed {} · {} actions · {} · {} · {} states\n\nRemaining shopping budget · {}\n\n{}\n",
            super::TRIALS,
            if s.five {
                "Five keepers"
            } else {
                "All required targets"
            },
            s.seed,
            s.limit,
            self.request.strategy.grade.label(),
            self.request.strategy.aim.label(),
            v.states,
            self.progress.remaining.shown_cap(),
            v.policy
        );
        let _ = writeln!(out, "\n{}\n", v.evidence.note());
        if let Some(q) = self.quotes.get(super::DIVINE) {
            let _ = writeln!(out, "1 div = {} ex · {}", q.ex, q.label());
        }
        for (title, m) in [
            ("Primary estimate", Some(&v.primary)),
            ("Alternative weights", v.alternate.as_ref()),
        ] {
            let Some(m) = m else { continue };
            let _ = writeln!(out, "\n### {title}\n\n{}\n\n{}\n", m.label(), m.usage());
            for (reason, n) in &m.reasons {
                let _ = writeln!(
                    out,
                    "- {} · {n} ({:.2}%)",
                    reason.label(),
                    *n as f64 * 100. / m.trials as f64
                );
            }
            for (label, d) in m.spending() {
                let _ = writeln!(
                    out,
                    "\n{label} through stopping · mean {} · median {} · P90 {} · max {}",
                    d.mean, d.median, d.p90, d.maximum
                );
            }
            for (label, names) in [("Missing prices", &m.unpriced), ("Stale prices", &m.stale)] {
                if !names.is_empty() {
                    let _ = writeln!(
                        out,
                        "\n{label} · {}",
                        names.iter().cloned().collect::<Vec<_>>().join(", ")
                    );
                }
            }
            let _ = writeln!(out, "\n{}\n\nAverage materials per path\n", m.completion());
            for (name, use_) in &m.resources {
                let quote = use_.quote.as_ref().map_or_else(
                    || "unknown".into(),
                    |q| format!("{} ex each · {}", q.ex, q.label()),
                );
                let _ = writeln!(
                    out,
                    "- {name} · used {:.4} · buy {:.4} · {quote}",
                    use_.mean_used, use_.mean_buy
                );
            }
        }
        out.push_str("\nSampling intervals cover random draws only. Community weights and rules may differ in game. No expenses were recorded.\n");
    }
}

impl Report {
    fn coverage_text(&self, out: &mut String) {
        let audit = &self.coverage;
        let _ = writeln!(
            out,
            "\n## Method coverage\n\n{}\n\nUnmapped Essences · {}\n",
            audit.summary(),
            audit.missing_mappings.join(", ")
        );
        if !audit.candidates.is_empty() {
            out.push_str("### Essence tiers for requested groups\n\n");
            for candidate in &audit.candidates {
                let _ = writeln!(
                    out,
                    "- {} · {} · {}",
                    candidate.label(),
                    candidate
                        .blocked
                        .as_deref()
                        .unwrap_or("Eligible Magic promotion"),
                    candidate.price.detail()
                );
            }
        }
        let _ = writeln!(
            out,
            "\n### Interactions and exclusions\n\n[Mechanic evidence]({}) · also checked against RePoE material descriptions and PoB2 Essence.lua.\n",
            audit.source
        );
        for mechanic in &audit.mechanics {
            let _ = writeln!(
                out,
                "- {} · {} · {}",
                mechanic.name, mechanic.scope, mechanic.reason
            );
            if let Some(bill) = &mechanic.bill {
                let _ = writeln!(
                    out,
                    "  - {} · {}",
                    mechanic.inputs.join(" + "),
                    bill.detail()
                );
            }
        }
    }
}

impl Report {
    fn comparison_text(&self, out: &mut String) {
        let Some(c) = &self.comparison else { return };
        let _ = writeln!(
            out,
            "\n## PoB2 comparison · {}\n\n{} · engine {} · branch {} · saved revision {}\n\nLow and high rolls are examples. They do not bound every character statistic.\n",
            c.basis,
            c.engine_version,
            c.engine_digest,
            c.branch + 1,
            c.character_revision
        );
        for warning in &c.warnings {
            let _ = writeln!(out, "- {}", literal(warning));
        }
        for row in &c.rows {
            let _ = writeln!(out, "\n### {} · {}\n", row.slot, row.endpoint);
            if let Some(reason) = &row.unavailable {
                let _ = writeln!(out, "Unavailable · {}", literal(reason));
                continue;
            }
            for (name, stats) in [
                ("Socket-free swap", &row.socket_free),
                ("New sockets only", &row.socket_effect),
                ("Equipped to finished", &row.equipped_to_finished),
            ] {
                let _ = writeln!(out, "- {name} · {}", super::Impact::deltas(stats));
            }
            for warning in &row.warnings {
                let _ = writeln!(out, "- {}", literal(warning));
            }
        }
    }
}
