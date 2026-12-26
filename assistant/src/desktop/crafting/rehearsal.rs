//! Rehearsals are read-only and opt-in. A control change hides old results.
//! Only pressing Run requests a sample, even after repricing or recording.
use super::*;

fn results(ui: &mut Ui, title: &str, m: &p::Results) {
    section(ui, title, |ui| {
        ui.colored_label(if m.success > 0 { TEAL } else { AMBER }, m.label());
        caption(ui, m.usage());
        for (reason, n) in &m.reasons {
            ui.horizontal_wrapped(|ui| {
                mark(ui, format!("{:.2}%", *n as f64 * 100. / m.trials as f64));
                ui.label(format!("{} · {n}", reason.label()));
            });
        }
        ui.separator();
        if !m.unpriced.is_empty() {
            ui.colored_label(
                AMBER,
                format!(
                    "Price missing · {}",
                    m.unpriced.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
            );
        }
        if !m.stale.is_empty() {
            ui.colored_label(AMBER, format!("{} stale material quotes", m.stale.len()));
        }
        for (label, d) in m.spending() {
            mark(ui, format!("{label} through stopping"));
            for (stat, amount) in [("Mean", d.mean), ("Median", d.median), ("P90", d.p90)] {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized(vec2(55., 16.), Label::new(RichText::new(stat).color(MUTED)));
                    ui.label(amount.to_string());
                });
            }
        }
        caption(ui, m.completion());
        ui.collapsing("Mean quantities and unit quotes", |ui| {
            for (name, row) in &m.resources {
                ui.label(format!(
                    "{name} · use {:.4} · buy {:.4}",
                    row.mean_used, row.mean_buy
                ));
                if let Some(q) = &row.quote {
                    caption(ui, format!("{} ex each · {}", q.ex, q.label()));
                } else {
                    ui.colored_label(AMBER, "Unknown price");
                }
            }
        });
    });
}

impl Form {
    pub(super) fn rehearsal_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>, busy: bool) {
        let s = &mut self.simulation;
        let strategy = &mut self.request.strategy;
        let before = strategy.clone();
        let report = self.report.as_deref();
        let mut run = false;
        section(ui, "Rehearse a risky route", |ui| {
            if let Some(item) = &self.item {
                ui.horizontal_wrapped(|ui| {
                    mark(
                        ui,
                        format!(
                            "{} · ilvl {} · {}",
                            item.base,
                            item.item_level,
                            item.rarity.label()
                        ),
                    );
                    if let Some(r) = report {
                        let source = if r.request.resources.archive {
                            "25 Dec snapshot"
                        } else if r.request.resources.example {
                            "Boots illustration"
                        } else {
                            "Cached exchange"
                        };
                        caption(
                            ui,
                            format!(
                                "{source} · remaining shopping budget · {}",
                                r.progress.remaining.shown_cap()
                            ),
                        );
                    }
                    if ui.button("Set prices and budget").clicked() {
                        self.tab = Tab::Supplies
                    }
                });
            }
            if let Some(r) = report
                && r.proof.status != p::Status::NoProof
            {
                ui.colored_label(AMBER, r.proof.status.label());
                caption(
                    ui,
                    "Check the Plan first. Only unresolved risky routes can be rehearsed.",
                );
                if ui.button("View plan").clicked() {
                    self.tab = Tab::Review;
                }
                return;
            }
            ui.checkbox(&mut strategy.risk, "Explore risky crafting on this item");
            if !strategy.risk {
                strategy.reset_once();
                caption(
                    ui,
                    "The local simulation uses community estimates. Nothing is spent or recorded. Change targets and check the guaranteed plan first.",
                );
                return;
            }
            if let Some(id) = &strategy.replace {
                ui.colored_label(
                    AMBER,
                    format!("Starting with a selected removal · {id}. Change it in Progress."),
                );
            }
            tracker::grades(ui, &mut strategy.grade);
            ui.horizontal_wrapped(|ui| {
                ui.label("Seed");
                let seed = ui.add(DragValue::new(&mut s.seed).range(0..=u32::MAX));
                identify(&seed, "Rehearsal seed");
                ui.label("Actions per path");
                let cap = ui.add(DragValue::new(&mut s.limit).range(1..=250));
                identify(&cap, "Currency action limit");
                ui.checkbox(&mut s.both, "Compare weights if available");
                ui.checkbox(&mut s.five, "Stop at five of six keepers");
            });
            caption(ui, p::POLICY);
            ui.horizontal_wrapped(|ui| {
                let button = ui.add_enabled(!busy, primary("Run 10,000 paths"));
                run = button.clicked();
                if ui.button("Edit first action").clicked() {
                    self.tab = Tab::Track;
                }
                caption(
                    ui,
                    format!(
                        "First side · {} · each model starts with the same seed",
                        strategy.aim.label()
                    ),
                );
            });
        });
        if run {
            *action = Some(Action::Rehearse);
            return;
        }
        if *strategy != before {
            *action = Some(Action::Update);
            return;
        }
        let Some(r) = report else { return };
        if let Some(note) = &r.pricing_warning {
            ui.colored_label(AMBER, note);
        }
        if let Some(q) = r.quotes.get(p::DIVINE) {
            caption(ui, format!("1 div = {} ex · {}", q.ex, q.label()));
        } else {
            caption(
                ui,
                "Divine conversion unavailable. Choose a quote in Materials.",
            );
        }
        if r.request.rehearsal != Some(*s) {
            if r.rehearsal.is_some() {
                caption(ui, "Settings changed. Run again for updated results.");
            }
            return;
        }
        if let Some(note) = &r.rehearsal_issue {
            ui.colored_label(AMBER, note);
        }
        let Some(v) = &r.rehearsal else { return };
        caption(ui, v.evidence.note());
        let primary = if s.five {
            "Primary · five keepers"
        } else {
            "Primary · all targets"
        };
        if let Some(alt) = &v.alternate
            && ui.available_width() >= 860.
        {
            ui.columns(2, |cols| {
                cols[0].push_id("primary-sample", |ui| results(ui, primary, &v.primary));
                cols[1].push_id("alt-sample", |ui| results(ui, "Alternative weights", alt));
            });
        } else {
            ui.push_id("primary-sample", |ui| results(ui, primary, &v.primary));
            if let Some(alt) = &v.alternate {
                ui.push_id("alt-sample", |ui| results(ui, "Alternative weights", alt));
            } else if s.both {
                caption(ui, "No complete second model is available for this item.");
            }
        }
        caption(
            ui,
            format!(
                "{} states explored. Intervals describe sampling variation only. Rules and weights may differ in game. No expenses were recorded.",
                v.states
            ),
        );
    }
}
