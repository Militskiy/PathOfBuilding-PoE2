use super::*;
use p::{Bill, Leaf, Report, Status};

pub(super) fn money(ui: &mut Ui, bill: &Bill) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(
            if bill.status.usable() { TEAL } else { AMBER },
            bill.status.label(),
        );
        if bill.stale {
            ui.colored_label(AMBER, "Stale quote");
        }
    });
    ui.strong(format!("Use   {}", bill.consumed));
    ui.label(format!("Buy   {}", bill.shopping));
    caption(
        ui,
        format!(
            "Additional gold fees · {}",
            bill.gold
                .map_or_else(|| "unknown".into(), |n| n.to_string())
        ),
    );
    if let Some(q) = &bill.conversion {
        caption(
            ui,
            format!("1 div = {} ex · {}", p::amount(Some(q.ex)), q.label()),
        )
    }
    if !bill.lines.is_empty() {
        ui.separator();
        mark(ui, "SHOPPING LIST");
        for row in &bill.lines {
            ui.label(format!(
                "{} × {}   ·   buy {}",
                row.quantity, row.name, row.purchase
            ));
            if let Some(q) = &row.quote {
                caption(
                    ui,
                    format!("{} ex each · {}", p::amount(Some(q.ex)), q.label()),
                );
            } else {
                ui.colored_label(AMBER, "No verified price");
            }
        }
    }
}

fn steps(ui: &mut Ui, path: &Leaf) {
    section(ui, "Crafting instructions", |ui| {
        for (i, s) in path.instructions.iter().enumerate() {
            let rule = &s.rule;
            if i > 0 {
                ui.separator();
            }
            ui.horizontal_wrapped(|ui| {
                mark(ui, format!("STEP {}", i + 1));
                ui.strong(format!("1 × {}", rule.material));
                ui.colored_label(GOLD, s.price.consumed.to_string());
            });
            caption(ui, &rule.requires);
            ui.label(&rule.effect);
            if matches!(s.rule.method, p::Method::Promote | p::Method::Upgrade)
                && !path.observed[i].starts_with("All rolls")
            {
                ui.colored_label(TEAL, format!("If you see {}", path.observed[i]));
            }
            ui.label(&rule.check);
            caption(
                ui,
                format!("Running value · {}   ·   {}", s.cumulative, rule.source),
            );
        }
    });
}
fn finished(ui: &mut Ui, r: &Report, path: &Leaf) {
    section(ui, "Minimum result", |ui| {
        for (g, v) in r.eligibility.iter().zip(&path.stats) {
            if g.target.preferred {
                continue;
            }
            ui.label(&g.name);
            if let Some(r) = v {
                ui.colored_label(TEAL, format!("Guaranteed {} · possible range {r}", r.low));
            }
        }
        if !r.protected.is_empty() {
            mark(ui, "KEPT THROUGHOUT");
            for line in &r.protected {
                ui.label(line.effect());
            }
        }
        caption(
            ui,
            format!(
                "{} preferred targets met on every roll of this branch.",
                path.preferred
            ),
        );
    })
}

impl Form {
    pub(super) fn review_panel(
        &mut self,
        ui: &mut Ui,
        action: &mut Option<Action>,
        busy: bool,
        character: Option<&crate::snapshots::Summary>,
    ) {
        let Some(r) = self.report.as_deref() else {
            if self.problem.is_some() && ui.button("Review targets").clicked() {
                self.tab = Tab::Targets
            }
            return;
        };
        let proof = &r.proof;
        section(ui, &r.item.base, |ui| {
            ui.horizontal_wrapped(|ui| {
                let color = match proof.status {
                    Status::Satisfied | Status::Guaranteed => TEAL,
                    Status::Conflicting => BAD,
                    _ => AMBER,
                };
                ui.label(
                    RichText::new(proof.status.label())
                        .font(strong(17.))
                        .color(color),
                );
                caption(
                    ui,
                    format!(
                        "ilvl {} · {} · {}",
                        r.item.item_level,
                        r.item.rarity.label(),
                        r.league
                    ),
                );
            });
            for c in &r.conditions {
                ui.colored_label(
                    if c.met { TEAL } else { TEXT },
                    format!("{} · {}", if c.met { "Met" } else { "Open" }, c.name),
                );
            }
            ui.label(proof.note());
            if r.starting_value.ex.is_some() {
                caption(
                    ui,
                    format!(
                        "Starting item · {} · excluded from spending",
                        r.starting_value
                    ),
                );
            }
            if r.request.resources.example {
                ui.colored_label(
                    AMBER,
                    "Illustrative prices only · switch to league quotes in Materials",
                );
            }
            if let Some(err) = &r.pricing_warning {
                ui.colored_label(AMBER, err);
            }
            for issue in r.warnings.iter().chain(&r.conflicts) {
                ui.colored_label(AMBER, issue);
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(primary(if r.finished {
                        "Review completed item"
                    } else if proof.selected.is_some() {
                        "Record progress"
                    } else if !r.conflicts.is_empty() || !r.warnings.is_empty() {
                        "Review requirements"
                    } else {
                        "Review risky route"
                    }))
                    .clicked()
                {
                    self.tab = if (!r.conflicts.is_empty() || !r.warnings.is_empty())
                        && self.journal.is_empty()
                    {
                        Tab::Targets
                    } else {
                        Tab::Track
                    };
                }
                if ui.button("Edit targets").clicked() {
                    self.tab = Tab::Targets
                }
                if ui.button("Prices and reserves").clicked() {
                    self.tab = Tab::Supplies
                }
                if ui.button("Recheck plan").clicked() {
                    *action = Some(Action::Update)
                }
                if self.journal.is_empty()
                    && r.item.base == "Rough Greaves"
                    && r.item.rarity == p::Rarity::Magic
                    && r.request.goals.targets.len() == 2
                    && r.request.goals.targets[0].family == p::alias("life")
                    && r.request.goals.targets[1].family == p::alias("fire")
                {
                    for value in [80, 90, 110] {
                        if ui
                            .selectable_label(
                                r.request.goals.targets[0].roll == Some(value as f64),
                                format!("+{value} Life"),
                            )
                            .clicked()
                        {
                            self.request.goals.targets[0].roll = Some(value as f64);
                            *action = Some(Action::Update)
                        }
                    }
                }
            });
        });
        if let Some(plan) = &proof.selected {
            self.branch = self.branch.min(plan.paths.len() - 1);
            if plan.paths.len() > 1 {
                section(ui, "Follow the observed roll", |ui| {
                    ui.strong(format!(
                        "{} outcomes · worst consumption {}",
                        plan.paths.len(),
                        plan.worst.consumed
                    ));
                    caption(
                        ui,
                        format!(
                            "Lowest consumption {}. Do not select an outcome before you observe it.",
                            plan.best.consumed
                        ),
                    );
                    let labels = |n: usize| {
                        format!(
                            "{} · {}",
                            plan.paths[n]
                                .observed
                                .first()
                                .map_or("Finished", String::as_str),
                            plan.paths[n].cost.consumed
                        )
                    };
                    ComboBox::from_id_salt("branch")
                        .selected_text(labels(self.branch))
                        .show_ui(ui, |ui| {
                            for n in 0..plan.paths.len() {
                                ui.selectable_value(&mut self.branch, n, labels(n));
                            }
                        });
                });
            }
            let path = &plan.paths[self.branch];
            let right = |ui: &mut Ui| {
                section(ui, "Estimated cost", |ui| {
                    caption(
                        ui,
                        format!("Shopping limit · {}", r.request.resources.shown_cap()),
                    );
                    money(ui, &path.cost);
                });
                finished(ui, r, path);
            };
            if !path.operations.is_empty() {
                if ui.available_width() >= 875. {
                    ui.columns(2, |cols| {
                        steps(&mut cols[0], path);
                        right(&mut cols[1])
                    });
                } else {
                    steps(ui, path);
                    right(ui);
                }
            } else {
                right(ui);
            }
        }
        impact::panel(ui, action, r, self.branch, busy, character);
        export::search(ui, action, r, busy);
        section(ui, "Search and alternatives", |ui| {
            ui.label(&proof.scope);
            caption(
                ui,
                format!(
                    "Up to {} steps · {} states · {} legal choices · rules {}",
                    proof.bound, proof.visited, proof.considered, r.rules
                ),
            );
            for a in &proof.alternatives {
                ui.label(format!(
                    "Start with {} · {} steps · {}",
                    a.first,
                    a.steps,
                    a.worst.detail()
                ));
            }
            if !proof.witness.is_empty() {
                ui.collapsing("Why other candidates failed", |ui| {
                    for w in &proof.witness {
                        ui.label(w);
                    }
                });
            }
            if proof.status == Status::NoProof {
                for w in proof.witness.iter().take(3) {
                    ui.colored_label(AMBER, w);
                }
                if r.item.rarity == p::Rarity::Normal {
                    ui.label(
                        "The opening modifier is random. A successful opening cannot be assumed.",
                    );
                }
            }
            caption(ui, r.coverage.summary());
            if !r.coverage.candidates.is_empty() {
                ui.collapsing("Compare Essence tiers for these targets", |ui| {
                    for c in &r.coverage.candidates {
                        ui.strong(c.label());
                        caption(
                            ui,
                            c.blocked.as_deref().unwrap_or("Eligible Magic promotion"),
                        );
                        caption(ui, c.price.detail());
                    }
                });
            }
            ui.collapsing("Other currencies, Omens and exclusions", |ui| {
                caption(
                    ui,
                    format!(
                        "Unmapped Essences · {}",
                        r.coverage.missing_mappings.join(", ")
                    ),
                );
                for m in &r.coverage.mechanics {
                    ui.strong(format!("{} · {}", m.name, m.scope));
                    ui.label(m.reason);
                    if let Some(b) = &m.bill {
                        caption(ui, format!("{} · {}", m.inputs.join(" + "), b.detail()));
                    }
                }
                caption(
                    ui,
                    format!(
                        "RePoE material text, PoB2 Essence.lua and mechanic evidence · {}",
                        r.coverage.source
                    ),
                );
            });
            ui.collapsing("Methods for this item", |ui| {
                for op in &r.methods {
                    ui.strong(&op.material);
                    caption(ui, op.blocked.as_deref().unwrap_or(&op.effect));
                }
            });
        });
    }
}
