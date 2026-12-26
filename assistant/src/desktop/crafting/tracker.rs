use super::*;
use p::{Aim, Finale, Grade, Observation, Operation, Phase, Report, Step, Strategy};

#[derive(Default)]
pub(super) struct Entry {
    query: String,
    selection: Option<String>,
    values: String,
    raw: String,
    paste: bool,
    paid: bool,
    verified: bool,
    ack: bool,
    preview: Option<bool>,
    end: bool,
}
impl Entry {
    pub(super) fn reset_input(&mut self) {
        self.paid = false;
        self.verified = false;
        self.ack = false;
        self.preview = None;
        self.end = false;
    }
    fn observe(&mut self, ui: &mut Ui, step: &Step) -> Option<Observation> {
        let mut event = Observation::default();
        let mut valid = true;
        let allow_paste = !matches!(
            step.op,
            Operation::Bone { .. } | Operation::Echo | Operation::Inspect | Operation::Lock
        );
        let paste = if matches!(step.op, Operation::Divine) {
            true
        } else if allow_paste {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_value(&mut self.paste, false, "Observed result")
                    .changed()
                    | ui.selectable_value(&mut self.paste, true, "Paste updated JSON")
                        .changed()
                {
                    self.reset_input();
                }
            });
            self.paste
        } else {
            false
        };
        if paste {
            let response = ui.add(
                TextEdit::multiline(&mut self.raw)
                    .code_editor()
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .char_limit(65537)
                    .hint_text("One updated item. Keep all earlier affixes, sockets and marks."),
            );
            identify(&response, "Observed crafting result JSON");
            if response.changed() {
                self.reset_input();
            }
            valid = !self.raw.trim().is_empty();
            event.item = Some(self.raw.clone());
        } else if step.op == Operation::Inspect {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_value(&mut self.preview, Some(true), "Only the unwanted line")
                    .changed()
                    | ui.selectable_value(&mut self.preview, Some(false), "Other or uncertain")
                        .changed()
                {
                    self.paid = false;
                }
            });
            event.only_unwanted = self.preview;
            valid = self.preview.is_some();
        } else if step.op.accepts_modifier() {
            if matches!(step.op, Operation::Fracture) {
                ui.colored_label(
                    AMBER,
                    "Record the random outcome only after the fracture is visible.",
                );
            }
            if step.choices.len() == 1 {
                self.selection = Some(step.choices[0].id.clone());
                ui.label(step.choices[0].label());
            } else {
                let response = ui.add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(f32::INFINITY)
                        .char_limit(85)
                        .hint_text("Find the observed family or tier, e.g. speed T1"),
                );
                identify(&response, "Search observed modifier");
                if response.changed() {
                    self.selection = None;
                    self.values.clear();
                    self.reset_input();
                }
                let text = self.query.to_lowercase();
                let selected = step
                    .choices
                    .iter()
                    .find(|m| Some(&m.id) == self.selection.as_ref());
                let label = selected.map_or_else(
                    || "Select the actual modifier and tier".into(),
                    |m| m.label(),
                );
                ComboBox::from_id_salt("actual-roll")
                    .width(ui.available_width())
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.set_max_width(570.);
                        let mut found = false;
                        for m in &step.choices {
                            let label = m.label();
                            let filter = format!("{label} {} {}", m.id, m.family).to_lowercase();
                            if !text.split_whitespace().all(|w| filter.contains(w)) {
                                continue;
                            }
                            found = true;
                            if ui
                                .selectable_label(Some(&m.id) == self.selection.as_ref(), label)
                                .clicked()
                            {
                                self.selection = Some(m.id.clone());
                                self.values.clear();
                                self.reset_input();
                            }
                        }
                        if !found {
                            ui.label("No eligible match. Stop if the observed line is missing.");
                        }
                    });
            }
            event.modifier = self.selection.clone();
            valid = step
                .choices
                .iter()
                .any(|m| Some(&m.id) == self.selection.as_ref());
            if valid && !matches!(step.op, Operation::Fracture) {
                let field = ui.add(
                    TextEdit::singleline(&mut self.values)
                        .desired_width(f32::INFINITY)
                        .char_limit(100)
                        .hint_text("Actual numbers in order, e.g. 76, 182"),
                );
                identify(&field, "Observed numeric rolls");
                if field.changed() {
                    self.reset_input();
                }
                caption(
                    ui,
                    "Leave empty only if a verified tier is enough. Separate numeric components with commas.",
                );
                if !self.values.trim().is_empty() {
                    match self
                        .values
                        .split(',')
                        .map(|v| v.trim().parse::<f64>())
                        .collect::<Result<Vec<_>, _>>()
                    {
                        Ok(v) => event.rolls = Some(v),
                        Err(_) => {
                            valid = false;
                            ui.colored_label(BAD, "Enter numbers separated by commas.");
                        }
                    }
                }
            }
        }
        let verify = match step.op {
            Operation::Restart => {
                Some("I verified the matching new base and set aside the missed item.")
            }
            Operation::Fracture => {
                Some("I accepted all values and verified the observed permanent fracture.")
            }
            Operation::Bone { .. } => {
                Some("Desecration is pending. The five keepers are unchanged.")
            }
            Operation::Echo => Some("The offers were rerolled once."),
            Operation::Well => Some("I verified the single new desecrated mark."),
            Operation::Divine => {
                Some("I permitted a value reroll and verified the preview cleared.")
            }
            _ if step.confirmation => Some("Only the unwanted line was highlighted in game."),
            _ => None,
        };
        if let Some(message) = verify {
            ui.checkbox(&mut self.verified, message);
            valid &= self.verified;
        }
        if step.needs_price_ack {
            ui.checkbox(&mut self.ack, "I understand this cost is unknown or stale.");
            valid &= self.ack;
        }
        ui.checkbox(
            &mut self.paid,
            if step.quantities.is_empty() {
                "I verified this result in game."
            } else {
                "I used these materials in game and verified the result."
            },
        );
        event.confirmed = self.paid;
        event.verified = self.verified;
        event.acknowledge_cost = self.ack;
        ui.add_enabled(valid && self.paid, primary("Record and recalculate"))
            .clicked()
            .then_some(event)
    }
}
pub(super) fn grades(ui: &mut Ui, grade: &mut Grade) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Grade");
        for value in Grade::ALL {
            ui.selectable_value(grade, value, value.label());
        }
    });
}
fn options(ui: &mut Ui, r: &Report, strategy: &mut Strategy) {
    let state = &r.progress.state;
    let item = &r.item;
    let active = state.miss.is_some() || state.phase != Phase::Work;
    if r.proof.selected.is_none() && r.conflicts.is_empty() && r.warnings.is_empty() {
        ui.checkbox(&mut strategy.risk, "Explore risky crafting on this item");
        if !strategy.risk {
            strategy.reset_once();
            caption(
                ui,
                "Random outcomes can miss indefinitely. No action will run in game.",
            );
            return;
        }
        ui.colored_label(
            AMBER,
            "Risky route · verify every outcome before continuing.",
        );
        if state.phase == Phase::Work {
            if (state.miss.is_none() || strategy.replace.is_some())
                && r.proof.status == p::Status::NoProof
            {
                let goals = &r.request.goals;
                let choices = item
                    .affixes
                    .iter()
                    .filter(|l| p::replaceable(item, goals, l))
                    .collect::<Vec<_>>();
                if !choices.is_empty() || strategy.replace.is_some() {
                    mark(ui, "RECOVER AN EXISTING MODIFIER");
                    caption(
                        ui,
                        "Optional. Select exactly one unlocked line to check its removal. Verify the in-game selection before using any materials.",
                    );
                    let mut focus = strategy.replace.clone();
                    ui.selectable_value(&mut focus, None, "Leave the starting lines alone");
                    for line in choices {
                        ui.selectable_value(
                            &mut focus,
                            Some(line.modifier.id.clone()),
                            format!(
                                "Check removal · {} · T{} · {}",
                                line.modifier.side.label(),
                                line.modifier.tier,
                                line.effect().replace('\n', " & ")
                            ),
                        );
                    }
                    if focus != strategy.replace {
                        strategy.reset_once();
                        strategy.replace = focus;
                    }
                } else if item.full()
                    && item.rarity == p::Rarity::Rare
                    && r.request.goals.hard().next().is_some()
                {
                    caption(
                        ui,
                        "All eligible lines are protected. To evaluate an unwanted modifier, choose May replace or Improve in Targets first.",
                    );
                }
            }
            grades(ui, &mut strategy.grade);
            if active {
                if !item.marked() {
                    ui.checkbox(&mut strategy.lock, "Use a Hinekora’s Lock preview instead");
                    if r.progress
                        .stop
                        .as_ref()
                        .is_some_and(|s| s.contains("Erasure"))
                        || strategy.allow_combined
                    {
                        ui.checkbox(
                            &mut strategy.allow_combined,
                            "Inspect Whittling + Erasure · simulator evidence only",
                        );
                    }
                }
            } else {
                if r.progress.can_aim {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Side");
                        for aim in [Aim::Auto, Aim::Any, Aim::Prefix, Aim::Suffix] {
                            ui.selectable_value(&mut strategy.aim, aim, aim.label());
                        }
                    });
                }
                if r.progress.can_fracture {
                    ui.checkbox(
                        &mut strategy.fracture,
                        "Consider a random fracture before continuing",
                    );
                }
                if r.progress.can_desecrate {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Last slot");
                        for (v, t) in [
                            (Finale::Preserved, "Preserved Jawbone"),
                            (Finale::Ancient, "Ancient Jawbone"),
                            (Finale::Exalt, "Exalted Orb"),
                        ] {
                            ui.selectable_value(&mut strategy.final_slot, v, t);
                        }
                    });
                }
            }
        }
        if state.phase == Phase::BadPreview {
            ui.checkbox(
                &mut strategy.reroll,
                "Check eligibility for a Divine reroll of unlocked values",
            );
        }
        if state.phase == Phase::Reveal {
            ui.checkbox(
                &mut strategy.echo,
                "No target offered · consider Abyssal Echoes once",
            );
        }
    }
}

fn details(ui: &mut Ui, r: &Report) {
    section(ui, "Current item", |ui| {
        caption(
            ui,
            format!(
                "{} · ilvl {} · {} · {}% quality",
                r.item.base,
                r.item.item_level,
                r.item.rarity.label(),
                r.item.quality
            ),
        );
        for v in &r.item.spec.hidden {
            caption(ui, v.label());
        }
        for line in &r.item.implicits {
            caption(ui, format!("Implicit · {line}"));
        }
        for l in &r.item.affixes {
            let bad = r.progress.state.miss.as_ref() == Some(&l.modifier.id);
            let note = if l.marked && bad {
                "Marked miss"
            } else if bad {
                "Recover"
            } else if l.fractured {
                "Fractured"
            } else if l.marked {
                "Desecrated"
            } else {
                match r.request.goals.intent(l) {
                    p::Intent::Replace => "May replace",
                    p::Intent::Improve => "Improve",
                    p::Intent::Keep => "Keep",
                }
            };
            ui.colored_label(
                if bad { AMBER } else { TEAL },
                format!(
                    "{note} · {} · T{} {} · level {}",
                    l.modifier.side.label(),
                    l.modifier.tier,
                    l.modifier.name,
                    l.modifier.level
                ),
            );
            ui.label(l.effect());
        }
        for socket in &r.item.sockets {
            caption(ui, format!("Socket · {socket}"));
        }
        ui.separator();
        mark(ui, "GOALS");
        for goal in &r.conditions {
            ui.colored_label(
                if goal.met { TEAL } else { TEXT },
                format!("{} · {}", if goal.met { "Met" } else { "Open" }, goal.name),
            );
        }
        for goal in &r.eligibility {
            ui.colored_label(
                if goal.met { TEAL } else { TEXT },
                format!("{} · {}", if goal.met { "Met" } else { "Open" }, goal.name),
            );
        }
    });
}
fn history(ui: &mut Ui, r: &Report, action: &mut Option<Action>) {
    let h = &r.progress;
    section(ui, "Recorded spending", |ui| {
        caption(
            ui,
            "Only confirmed inputs in this session. Undo corrects this record and cannot change an item in game.",
        );
        ui.strong(format!(
            "{} steps · {} replacements",
            h.receipts.len(),
            h.state.replacements
        ));
        ui.label(format!("Consumption · {}", h.consumed));
        ui.label(format!("Purchases · {}", h.purchased));
        caption(
            ui,
            format!("Remaining shopping limit · {}", h.remaining.shown_cap()),
        );
        if !h.receipts.is_empty() {
            if ui.button("Undo last recorded input").clicked() {
                *action = Some(Action::Change(Change::Undo));
            }
            for entry in h.receipts.iter().rev() {
                ui.separator();
                ui.strong(format!("{} · {}", entry.number, entry.title));
                ui.label(&entry.result);
                caption(
                    ui,
                    format!(
                        "{} · {}",
                        entry.bill.consumed,
                        storage::timestamp(entry.recorded_at)
                    ),
                );
                ui.push_id(entry.number, |ui| {
                    ui.collapsing("Recorded prices", |ui| guarantees::money(ui, &entry.bill))
                });
            }
        }
    });
}
impl Form {
    pub(super) fn session_summary(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        section(ui, "Active session", |ui| {
            ui.label("The current copy includes confirmed changes. Use Progress to enter the next result. Ending the session clears the in-memory history.");
            if ui.button("Continue tracking").clicked() {
                self.tab = Tab::Track;
            }
            ui.checkbox(
                &mut self.tracker.end,
                "Discard this session and its history",
            );
            if ui
                .add_enabled(self.tracker.end, Button::new("End session"))
                .clicked()
            {
                *action = Some(Action::Reset);
            }
            ui.add(
                Label::new(RichText::new(&self.raw).monospace())
                    .selectable(true)
                    .wrap(),
            );
        });
    }
    pub(super) fn track_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>, busy: bool) {
        let Some(r) = &self.report else {
            if !busy {
                if ui.button("Recheck current item").clicked() {
                    *action = Some(Action::Update);
                }
                if !self.journal.is_empty() && ui.button("Undo last recorded input").clicked() {
                    *action = Some(Action::Change(Change::Undo));
                }
            }
            return;
        };
        let strategy = &mut self.request.strategy;
        let old = strategy.clone();
        let data = &r.progress;
        section(ui, "Crafting progress", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&r.item.base);
                caption(
                    ui,
                    format!(
                        "{} · ilvl {} · step {}",
                        r.league,
                        r.item.item_level,
                        data.receipts.len() + 1
                    ),
                );
                if ui.button("Check prices").clicked() {
                    self.tab = Tab::Supplies
                }
                if !data.receipts.is_empty() && ui.button("Undo last input").clicked() {
                    *action = Some(Action::Change(Change::Undo))
                }
            });
            if r.request.resources.example {
                ui.colored_label(
                    AMBER,
                    "Illustrative prices only. Review actual prices before spending.",
                );
            }
            for issue in r.warnings.iter().chain(&r.conflicts) {
                ui.colored_label(AMBER, issue);
            }
            options(ui, r, strategy);
            if let Some(message) = &data.stop {
                ui.colored_label(if r.finished { TEAL } else { AMBER }, message);
            }
            if !data.list.is_empty() {
                ui.collapsing("Full order and recovery branches", |ui| {
                    for (i, s) in data.list.iter().enumerate() {
                        ui.label(format!("{}. {s}", i + 1));
                    }
                });
            }
        });
        if old != *strategy {
            self.tracker = Default::default();
            *action = Some(Action::Update);
            return;
        }
        let mut next = |ui: &mut Ui| {
            if let Some(step) = &data.next {
                section(ui, "Next operation", |ui| {
                    ui.strong(&step.title);
                    for (n, q) in &step.quantities {
                        mark(ui, format!("{q} × {n}"));
                    }
                    if !step.quantities.is_empty() {
                        ui.colored_label(GOLD, step.bill.detail());
                    }
                    ui.label(&step.instruction);
                    ui.colored_label(TEAL, &r.odds.event);
                    if let Some(comp) = &r.odds.current {
                        ui.collapsing("Compare grades and odds", |ui| {
                            odds::compare(ui, comp, true)
                        });
                    }
                    ui.label(&step.check);
                    caption(ui, &step.miss);
                    if let Some(block) = &step.blocked {
                        ui.colored_label(BAD, format!("Stop · {block}"));
                    } else {
                        ui.separator();
                        mark(ui, "RECORD THE RESULT");
                        if let Some(input) = self.tracker.observe(ui, step) {
                            *action = Some(Action::Change(Change::Record(Box::new(input))))
                        }
                    }
                });
            }
        };
        if ui.available_width() >= 930. && data.next.is_some() {
            ui.columns(2, |cols| {
                next(&mut cols[0]);
                details(&mut cols[1], r);
            });
        } else {
            next(ui);
            details(ui, r);
        }
        history(ui, r, action);
    }
}
