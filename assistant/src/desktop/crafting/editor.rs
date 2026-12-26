use super::*;
use p::{Goal, Intent, Rarity};

pub(super) struct Choice {
    pub(super) family: String,
    pub(super) text: String,
    pub(super) search: String,
    pub(super) tiers: Vec<&'static p::Modifier>,
}
pub(super) fn choices(item: &p::Item) -> Vec<Choice> {
    let mut list = Vec::<Choice>::new();
    for m in item.pool() {
        if let Some(c) = list.last_mut().filter(|c| c.family == m.family) {
            c.search.push_str(&format!(
                " {} {}",
                m.name.to_lowercase(),
                m.id.to_lowercase()
            ));
            c.tiers.push(m);
        } else {
            let text = format!("{} · {}", m.side.label(), m.effect.replace('\n', " & "));
            list.push(Choice {
                family: m.family.clone(),
                search: format!("{text} {} {} {}", m.family, m.name, m.id).to_lowercase(),
                text,
                tiers: vec![m],
            });
        }
    }
    list
}
#[derive(Default)]
pub(super) struct Draft {
    query: String,
    index: usize,
    minimum: bool,
    exact: bool,
    value: String,
    total: bool,
    preferred: bool,
    component: usize,
    tier: Option<u32>,
}
impl Draft {
    fn choose(&mut self, ui: &mut Ui, list: &[Choice], ilvl: u32) -> Option<Goal> {
        let filter = ui.add(
            TextEdit::singleline(&mut self.query)
                .id_salt("family-search")
                .hint_text("Search a stat, affix name or ID")
                .desired_width(f32::INFINITY)
                .char_limit(90),
        );
        identify(&filter, "Search crafting modifiers");
        let text = self.query.to_lowercase();
        let hits = || {
            list.iter()
                .enumerate()
                .filter(|(_, c)| text.split_whitespace().all(|s| c.search.contains(s)))
        };
        if filter.changed() {
            self.index = hits().next().map_or(usize::MAX, |(i, _)| i);
            self.tier = None;
            self.component = 0;
        }
        let Some(current) = list.get(self.index) else {
            caption(ui, "No matching ordinary modifier on this base.");
            return None;
        };
        let changed = ComboBox::from_id_salt("modifier-family")
            .width(ui.available_width())
            .selected_text(&current.text)
            .show_ui(ui, |ui| {
                ui.set_max_width(490.);
                let mut changed = false;
                for (i, c) in hits() {
                    changed |= ui.selectable_value(&mut self.index, i, &c.text).changed()
                }
                changed
            })
            .inner
            .unwrap_or(false);
        if changed {
            self.component = 0;
            self.tier = None;
        }
        let current = list.get(self.index)?;
        let current_tier = current
            .tiers
            .iter()
            .find(|m| Some(m.tier) == self.tier)
            .copied();
        let reference = current_tier.unwrap_or(current.tiers[0]);
        ui.add_enabled_ui(!self.total, |ui| {
            ComboBox::from_id_salt("modifier-tier")
                .width(ui.available_width())
                .selected_text(current_tier.map_or("Any eligible tier".into(), |m| {
                    format!("T{} · {} · ilvl {}", m.tier, m.name, m.level)
                }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.tier, None, "Any eligible tier");
                    for m in &current.tiers {
                        let text = format!(
                            "T{} · {} · ilvl {}{} · {}",
                            m.tier,
                            m.name,
                            m.level,
                            if m.level > ilvl { " · blocked" } else { "" },
                            m.effect.replace('\n', " & ")
                        );
                        ui.selectable_value(&mut self.tier, Some(m.tier), text);
                    }
                });
        });
        if let Some(t) = current_tier {
            ui.colored_label(if t.level <= ilvl { TEAL } else { AMBER }, &t.effect);
        }
        let fields = p::ranges(&reference.effect);
        if !fields.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut self.minimum, "Set a value").changed() && !self.minimum {
                    self.total = false;
                    self.exact = false
                }
                if self.minimum
                    && ui.checkbox(&mut self.total, "Item total").changed()
                    && self.total
                {
                    self.tier = None;
                }
            });
            if self.minimum {
                ui.horizontal_wrapped(|ui| {
                    if fields.len() > 1 {
                        self.component = self.component.min(fields.len() - 1);
                        ComboBox::from_id_salt("roll-num")
                            .width(94.)
                            .selected_text(format!("Value {}", self.component + 1))
                            .show_ui(ui, |ui| {
                                for i in 0..fields.len() {
                                    ui.selectable_value(
                                        &mut self.component,
                                        i,
                                        format!("Value {}", i + 1),
                                    );
                                }
                            });
                    }
                    ui.selectable_value(&mut self.exact, false, "At least");
                    ui.selectable_value(&mut self.exact, true, "Exact");
                    let r = ui.add(
                        TextEdit::singleline(&mut self.value)
                            .hint_text("Roll")
                            .desired_width(65.)
                            .char_limit(12),
                    );
                    identify(&r, "Target roll");
                });
                caption(
                    ui,
                    if self.total {
                        "Includes eligible contributions from implicits and augments."
                    } else {
                        "Applies to this explicit modifier only."
                    },
                );
            }
        }
        let use_value = self.minimum && !fields.is_empty();
        let roll = if use_value {
            self.value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && n.abs() <= 1_000_000.)
        } else {
            None
        };
        let mut add = false;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.preferred, false, "Required");
            ui.selectable_value(&mut self.preferred, true, "Preferred");
            add = ui
                .add_enabled(!use_value || roll.is_some(), primary("Add target"))
                .clicked();
        });
        add.then(|| Goal {
            family: current.family.clone(),
            tier: self.tier,
            component: self.component,
            roll,
            exact: use_value && self.exact,
            total: use_value && self.total,
            preferred: self.preferred,
        })
    }
}
impl Form {
    pub(super) fn base_panel(&mut self, ui: &mut Ui, busy: bool, action: &mut Option<Action>) {
        if let Some((name, level, checked)) = &mut self.assumption {
            section(ui, "Confirm the starting base", |ui| {
                ui.strong(&*name);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Item level");
                    ui.add(DragValue::new(level).range(1..=100));
                });
                ui.checkbox(
                    checked,
                    "I have a Normal base with 0% quality, no added sockets and no inserts.",
                );
                caption(
                    ui,
                    "Only the base name and suggested level came from the price browser.",
                );
                if ui
                    .add_enabled(*checked && !busy, primary("Use base"))
                    .clicked()
                {
                    *action = Some(Action::Import(Start::Assumed(name.clone(), *level)))
                }
            });
        }
        let mut paste = |ui: &mut Ui, action: &mut Option<Action>| {
            section(ui, "Paste one item", |ui| {
                caption(
                    ui,
                    "Paste JSON here with Ctrl+V. The planner uses a local copy. No sign-in or character required.",
                );
                let edit = ui.add(
                    TextEdit::multiline(&mut self.raw)
                        .id_salt("craft-input")
                        .desired_width(f32::INFINITY)
                        .desired_rows(9)
                        .char_limit(65_537)
                        .hint_text("Assistant item v1 or GGG Item JSON"),
                );
                identify(&edit, "Base item JSON");
                if edit.changed() {
                    *action = Some(Action::Clear)
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!busy && !self.raw.trim().is_empty(), primary("Read item"))
                        .clicked()
                    {
                        *action = Some(Action::Import(Start::Json(
                            self.raw.clone(),
                            p::Goals::default(),
                        )))
                    }
                    if ui.button("Clear").clicked() {
                        self.raw.clear();
                        *action = Some(Action::Clear);
                    }
                    caption(ui, format!("{} / 65,536 bytes", self.raw.len()));
                });
                ui.collapsing("JSON example and field guide",|ui|{
                    ui.add(Label::new(p::example("boots")).selectable(true).wrap());
                    caption(ui,"Use exact family IDs under prefixes and suffixes. A number records a roll. Use an array for a hybrid, or a tier such as T1 to leave the precise roll unknown.");
                });
            });
        };
        let examples = |ui: &mut Ui, action: &mut Option<Action>| {
            section(ui, "Try a worked example", |ui| {
                for (name, key, description) in [
                    (
                        "Greatsword · ilvl 73",
                        "sword73",
                        "See which of the six T1 groups are blocked.",
                    ),
                    (
                        "Fresh Greatsword · ilvl 82",
                        "sword82",
                        "Start with the same implicit and six eligible tiers.",
                    ),
                    (
                        "Check one Exalted Orb",
                        "one-exalt",
                        "Five occupied groups and one open suffix.",
                    ),
                    (
                        "Magic Rough Greaves",
                        "boots",
                        "Keep Mana and Fire Resistance. Add Life and a rune.",
                    ),
                ] {
                    if ui
                        .add_enabled(
                            !busy,
                            Button::new(RichText::new(name).color(GOLD))
                                .min_size(vec2(ui.available_width(), 32.)),
                        )
                        .clicked()
                    {
                        *action = Some(Action::Import(Start::Json(
                            p::example(key).into(),
                            p::Goals::for_example(key),
                        )));
                    }
                    caption(ui, description);
                }
                ui.horizontal_wrapped(|ui| {
                    for (key, label) in [("normal", "Normal boots"), ("rare", "Rare boots")] {
                        if ui.add_enabled(!busy, Button::new(label)).clicked() {
                            *action = Some(Action::Import(Start::Json(
                                p::example(key).into(),
                                p::Goals::for_example(key),
                            )))
                        }
                    }
                });
            });
        };
        if ui.available_width() >= 780. {
            ui.columns(2, |cols| {
                paste(&mut cols[0], action);
                examples(&mut cols[1], action);
            });
        } else {
            paste(ui, action);
            examples(ui, action);
        }
        caption(
            ui,
            "You can also open a row in Quick Loot, Loot History, Upgrade Check or Crafting Bases and choose Plan craft.",
        );
    }

    pub(super) fn target_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let Some(item) = &self.item else { return };
        let goals = &mut self.request.goals;
        let mut changed = false;
        let inspect = |ui: &mut Ui, goals: &mut p::Goals| {
            let mut change = false;
            section(ui, &item.base, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        match item.rarity {
                            Rarity::Normal => TEXT,
                            Rarity::Magic => BLUE,
                            Rarity::Rare => GOLD,
                        },
                        item.rarity.label(),
                    );
                    ui.label(format!(
                        "ilvl {} · {}% quality · {}",
                        item.item_level, item.quality, item.spec.class
                    ));
                });
                let sockets = if item.sockets.is_empty() {
                    "None".into()
                } else {
                    item.sockets.join(" · ")
                };
                caption(
                    ui,
                    format!(
                        "Sockets · {sockets}    /    Character level required by base · {}",
                        item.spec.requirements["level"]
                    ),
                );
                for (i, effect) in item.implicits.iter().enumerate() {
                    let source = item
                        .spec
                        .implicit_ids
                        .get(i)
                        .map_or("Unresolved", String::as_str);
                    ui.colored_label(BLUE, format!("Implicit · {effect} · {source}"));
                }
                for v in &item.spec.hidden {
                    caption(ui, v.label());
                }
                for effect in &item.enchants {
                    ui.colored_label(AMBER, format!("Enchantment · {effect}"));
                }
                for issue in &item.restrictions {
                    ui.colored_label(BAD, issue);
                }
                for s in [Side::Prefix, Side::Suffix] {
                    mark(
                        ui,
                        format!(
                            "{}es  ·  {} / {}",
                            s.label(),
                            item.count(s),
                            item.capacity(s)
                        ),
                    );
                    for line in item.affixes.iter().filter(|l| l.modifier.side == s) {
                        let m = &line.modifier;
                        let mut intent = goals.intent(line);
                        let old = intent;
                        ui.push_id(&m.id, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(format!(
                                    "T{} · {}{}",
                                    m.tier,
                                    m.name,
                                    if line.fractured {
                                        " · fractured"
                                    } else if line.marked {
                                        " · marked"
                                    } else {
                                        ""
                                    }
                                ));
                                ui.add_enabled_ui(!line.fractured, |ui| {
                                    ComboBox::from_id_salt("intent")
                                        .width(112.)
                                        .selected_text(match intent {
                                            Intent::Keep => "Keep",
                                            Intent::Improve => "Improve",
                                            Intent::Replace => "May replace",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut intent, Intent::Keep, "Keep");
                                            ui.selectable_value(
                                                &mut intent,
                                                Intent::Improve,
                                                "Improve",
                                            );
                                            ui.selectable_value(
                                                &mut intent,
                                                Intent::Replace,
                                                "May replace",
                                            );
                                        });
                                });
                            });
                            ui.colored_label(TEXT, line.effect());
                            if line.rolls.is_some() {
                                caption(ui, format!("Range · {}", m.effect.replace('\n', " & ")))
                            } else {
                                caption(ui, "Tier supplied · exact values unknown");
                            }
                            caption(ui, format!("RePoE · {} · {}", m.id, m.groups.join(", ")));
                        });
                        if old != intent {
                            goals.changes.insert(m.id.clone(), intent);
                            change = true;
                        }
                    }
                }
                ui.collapsing("Base ID and tags", |ui| {
                    caption(ui, &item.spec.id);
                    caption(ui, item.spec.tags.join(" · "));
                });
            });
            change
        };
        let mut edit = |ui: &mut Ui, goals: &mut p::Goals| {
            let mut change = false;
            section(ui, "Add a target", |ui| {
                if let Some(g) = self.draft.choose(ui, &self.list, item.item_level)
                    && goals.targets.len() < 24
                {
                    goals.targets.push(g);
                    change = true;
                }
                ui.separator();
                change |= ui
                    .checkbox(&mut goals.allow_sockets, "Allow new sockets and augments")
                    .changed();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Finish as");
                    let before = goals.final_rarity;
                    ComboBox::from_id_salt("final-rarity")
                        .selected_text(before.map_or("Any rarity", |v| v.label()))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut goals.final_rarity, None, "Any rarity");
                            for v in [Rarity::Normal, Rarity::Magic, Rarity::Rare] {
                                ui.selectable_value(&mut goals.final_rarity, Some(v), v.label());
                            }
                        });
                    change |= goals.final_rarity != before;
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Keep free");
                    change |= ui
                        .add(
                            DragValue::new(&mut goals.free_prefixes)
                                .range(0..=item.capacity_at(p::Rarity::Rare, Side::Prefix) as u8)
                                .suffix(" prefix"),
                        )
                        .changed();
                    change |= ui
                        .add(
                            DragValue::new(&mut goals.free_suffixes)
                                .range(0..=item.capacity_at(p::Rarity::Rare, Side::Suffix) as u8)
                                .suffix(" suffix"),
                        )
                        .changed();
                });
            });
            change
        };
        if ui.available_width() >= 810. {
            ui.columns(2, |cols| {
                changed |= inspect(&mut cols[0], goals);
                changed |= edit(&mut cols[1], goals);
            });
        } else {
            changed |= inspect(ui, goals);
            changed |= edit(ui, goals);
        }
        let report = self.report.as_ref();
        section(ui, "Finished item", |ui| {
            if goals.targets.is_empty() {
                caption(
                    ui,
                    "Choose a family and tier or minimum. Keep preserves the original value throughout.",
                );
            }
            let mut remove = None;
            for (i, goal) in goals.targets.iter().enumerate() {
                let e = report.and_then(|r| r.eligibility.get(i));
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i)
                        }
                        let (color, status) = match e {
                            Some(a) if a.met => (TEAL, "Met"),
                            Some(a) if !a.allowed => (BAD, "Blocked"),
                            Some(_) => (GOLD, "Open"),
                            None => (MUTED, "Checking"),
                        };
                        ui.colored_label(color, status);
                        ui.label(e.map_or_else(|| goal.label(item), |a| a.name.clone()));
                        if let Some(level) = e.and_then(|v| v.min_level) {
                            caption(ui, format!("ilvl {level}+"));
                        }
                    });
                });
            }
            if let Some(index) = remove {
                goals.targets.remove(index);
                changed = true;
            }
            if let Some(r) = report {
                for issue in r.conflicts.iter().chain(&r.warnings) {
                    ui.colored_label(AMBER, issue);
                }
            }
            if item.base == "Greatsword"
                && item.item_level < 82
                && report.is_some_and(|r| r.eligibility.iter().any(|e| !e.allowed))
            {
                caption(
                    ui,
                    "A separate example can fit all six T1 groups. Your saved item stays unchanged.",
                );
                if ui.button("Open fresh ilvl 82 example").clicked() {
                    *action = Some(Action::Import(Start::Json(
                        p::example("sword82").into(),
                        p::Goals::sword(),
                    )));
                }
            }
            if ui
                .add_enabled(
                    report.is_some() && !changed,
                    primary("Find guaranteed plan"),
                )
                .clicked()
            {
                self.tab = Tab::Review;
            }
        });
        if changed {
            *action = Some(Action::Update)
        }
    }
}
