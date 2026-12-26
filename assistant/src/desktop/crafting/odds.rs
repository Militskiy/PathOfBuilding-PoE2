use super::*;
use p::{Comparison, ExaltInput, Modifier, Odds, percent};

#[derive(Default)]
pub(super) struct Controls {
    target: String,
    add: String,
    active: Option<String>,
}
fn picker(
    ui: &mut Ui,
    list: &[editor::Choice],
    query: &mut String,
    family: Option<&str>,
    tier: Option<u32>,
    initialize: bool,
) -> Option<&'static Modifier> {
    let filter = ui.add(
        TextEdit::singleline(query)
            .hint_text("Search by stat or name")
            .char_limit(90)
            .desired_width(f32::INFINITY),
    );
    identify(&filter, "Filter modifier families");
    let text = query.to_lowercase();
    let hits = || {
        list.iter()
            .filter(|c| text.split_whitespace().all(|q| c.search.contains(q)))
    };
    let mut group = hits()
        .find(|c| family == Some(c.family.as_str()))
        .or_else(|| hits().next());
    let Some(mut choice) = group else {
        caption(ui, "No matching modifier family.");
        return None;
    };
    let mut changed = filter.changed() || initialize && family.is_none();
    ComboBox::from_id_salt("family")
        .width(ui.available_width())
        .selected_text(&choice.text)
        .show_ui(ui, |ui| {
            ui.set_max_width(580.);
            for c in hits() {
                if ui
                    .selectable_label(choice.family == c.family, &c.text)
                    .clicked()
                {
                    group = Some(c);
                    changed = true
                }
            }
        });
    choice = group.unwrap();
    let mut m = choice
        .tiers
        .iter()
        .find(|m| Some(m.tier) == tier && family == Some(choice.family.as_str()))
        .copied()
        .unwrap_or(choice.tiers[0]);
    ComboBox::from_id_salt("tier")
        .width(ui.available_width())
        .selected_text(format!("T{} · {} · ilvl {}+", m.tier, m.name, m.level))
        .show_ui(ui, |ui| {
            ui.set_max_width(580.);
            for v in &choice.tiers {
                if ui
                    .selectable_label(
                        v.id == m.id,
                        format!(
                            "T{} · ilvl {} · {}",
                            v.tier,
                            v.level,
                            v.effect.replace('\n', " & ")
                        ),
                    )
                    .clicked()
                {
                    m = v;
                    changed = true;
                }
            }
        });
    changed.then_some(m)
}
fn grade(ui: &mut Ui, row: &Odds, tracking: bool) {
    let label = row.roll.name();
    section(ui, &label, |ui| {
        if let Some(message) = &row.unavailable {
            ui.colored_label(AMBER, message);
            return;
        }
        caption(
            ui,
            format!("{} eligible tiers · floor {}", row.entries.len(), row.floor),
        );
        if let Some(primary) = &row.primary {
            if tracking {
                mark(ui, "ANY ACCEPTED MODIFIER");
                ui.strong(percent(primary.accepted));
            }
            mark(ui, "STAT AND TIER ON THIS USE");
            ui.label(
                RichText::new(percent(Some(primary.tier)))
                    .font(serif(25.))
                    .color(TEAL),
            );
            ui.label(format!("Any tier   {}", percent(Some(primary.any))));
            ui.label(format!(
                "Tier given stat   {}",
                if primary.any > 0. {
                    percent(primary.given)
                } else {
                    "n/a".into()
                }
            ));
            if let Some(m) = &row.mass {
                caption(
                    ui,
                    format!("Tier {} · family {} · pool {}", m.tier, m.family, m.pool),
                );
            }
            if let Some(alt) = &row.alternate {
                ui.separator();
                mark(ui, "ALTERNATE MODEL");
                ui.label(alt.label());
            }
            if let Some(split) = &row.side_first {
                ui.separator();
                mark(ui, "EVEN SIDE FIRST");
                ui.label(split.label());
            }
        } else {
            ui.colored_label(AMBER, "Unknown odds · incomplete weights");
        }
        if let Some(reason) = &row.exclusion {
            ui.colored_label(AMBER, reason);
        }
        ui.separator();
        if row.price.consumed.ex.is_some() {
            ui.colored_label(GOLD, row.price.consumed.to_string());
        }
        caption(ui, row.price.status.label());
        ui.push_id(row.roll.grade, |ui| {
            ui.collapsing("Materials and quotes", |ui| {
                guarantees::money(ui, &row.price)
            });
            ui.collapsing("Inspect eligible pool", |ui| {
                caption(
                    ui,
                    "Relative weights by modifier ID. An asterisk marks a possible default.",
                );
                ScrollArea::vertical()
                    .id_salt("weight-pool")
                    .max_height(275.)
                    .show(ui, |ui| {
                        for entry in &row.entries {
                            let text = format!(
                                "{} · {}{}",
                                entry.id,
                                entry
                                    .weight
                                    .map_or_else(|| "unknown".into(), |n| n.to_string()),
                                if entry.provisional { "*" } else { "" }
                            );
                            ui.colored_label(
                                if entry.exact {
                                    TEAL
                                } else if entry.same {
                                    GOLD
                                } else {
                                    MUTED
                                },
                                text,
                            )
                            .on_hover_ui(|ui| {
                                if let Some((source, modifier, tier)) = &entry.provenance {
                                    ui.label(format!("{source} · {modifier} · source tier {tier}"));
                                } else {
                                    ui.label("Relative weight unavailable");
                                }
                            });
                        }
                    });
            });
        });
    });
}

pub(super) fn compare(ui: &mut Ui, comp: &Comparison, tracking: bool) {
    ui.strong(format!("{} · ilvl {}", comp.target.label(), comp.level));
    if let Some(e) = &comp.evidence {
        caption(ui, e.note());
    } else {
        caption(
            ui,
            "The ordinary pool is available. The community weights do not cover every tier on this base.",
        );
    }
    if ui.available_width() >= 780. {
        ui.columns(3, |columns| {
            for (i, row) in comp.rows.iter().enumerate() {
                grade(&mut columns[i], row, tracking);
            }
        });
    } else {
        for row in &comp.rows {
            grade(ui, row, tracking);
        }
    }
    caption(
        ui,
        "Each column describes one use on this item. Tier given stat is conditional on the family appearing. It is not the chance of success per use.",
    );
    if !comp.side_options.is_empty() {
        ui.collapsing("Compare the cost and odds with each side Omen",|ui|{
            caption(ui,"Each option uses one Orb and at most one side Omen. Check your reserved slots and current plan before choosing.");
            for group in comp.side_options.chunks(3){
                ui.separator();
                for opt in group {
                    ui.strong(opt.name());
                    caption(ui,opt.detail());
                }
            }
        });
    }
    if let Some(e) = &comp.evidence {
        ui.collapsing("Weight sources and assumptions",|ui|{
            caption(ui,format!("{} · catalog {} · {} · {}  ·  {}",e.primary,e.patch,e.class,e.variant,e.revision));
            caption(ui,e.detail());
            caption(ui,e.page.as_str());
            caption(ui,e.source.as_str());
            if let Some(url)=e.overrides_url{caption(ui,format!("Replacements and adjustments · {url}"));}
            if let Some(url)=e.alternative{caption(ui,format!("Inferred POE2_HTC weights · {url}"));}
            caption(ui,"Main model chooses by weight from the whole eligible pool. The side-first comparison uses equally likely open sides, then weights within that side. Neither estimates individual numeric rolls.");
        });
    }
}
impl Form {
    pub(super) fn exalt_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let Some(item) = &self.item else { return };
        if item.rarity != p::Rarity::Rare {
            section(ui, "Check one Exalted Orb", |ui| {
                ui.label("An Exalted Orb needs a Rare item with an open slot. Open a Rare item under Base item or use the five-affix example.");
                if self.journal.is_empty() && ui.button("Open the five-affix Greatsword").clicked()
                {
                    *action = Some(Action::Import(Start::Json(
                        p::example("one-exalt").into(),
                        p::Goals::for_example("one-exalt"),
                    )))
                }
            });
            return;
        }
        let query = &mut self.request.exalt;
        let old = query.clone();
        let odds = self.report.as_ref().map(|r| &r.odds);
        let comp = odds.and_then(|o| o.exalt.as_ref());
        let target = comp.map(|v| v.target);
        let e = &mut self.exalt_ui;
        section(ui, "Check one Exalted Orb", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&item.base);
                let mut level = query.item_level.unwrap_or(item.item_level);
                if ui
                    .add(DragValue::new(&mut level).prefix("ilvl ").range(1..=100))
                    .changed()
                {
                    query.item_level = Some(level);
                }
                if ui.button("Reset comparison").clicked() {
                    *query = ExaltInput::default();
                    *e = Controls::default();
                }
                caption(
                    ui,
                    "Edits affect only this comparison. No expense is recorded.",
                );
            });
            let select = |ui: &mut Ui, query: &mut ExaltInput, filter: &mut String| {
                mark(ui, "DESIRED STAT AND TIER");
                let family = query
                    .family
                    .as_deref()
                    .map(p::alias)
                    .or_else(|| target.map(|m| m.family.as_str()));
                if let Some(m) = picker(
                    ui,
                    &self.list,
                    filter,
                    family,
                    query.tier.or_else(|| target.map(|m| m.tier)),
                    false,
                ) {
                    query.family = Some(m.family.clone());
                    query.tier = Some(m.tier);
                }
            };
            let sides = |ui: &mut Ui, query: &mut ExaltInput| {
                mark(ui, "OMEN OF EXALTATION");
                ui.horizontal_wrapped(|ui| {
                    for (side, label) in [
                        (None, "None"),
                        (Some(Side::Prefix), "Sinistral · prefix"),
                        (Some(Side::Suffix), "Dextral · suffix"),
                    ] {
                        ui.selectable_value(&mut query.side, side, label);
                    }
                });
                if let Some(c) = comp {
                    let n = c
                        .affixes
                        .iter()
                        .filter(|m| m.modifier.side == Side::Prefix)
                        .count();
                    ui.label(format!(
                        "{} / {} prefixes   ·   {} / {} suffixes",
                        n,
                        item.capacity(Side::Prefix),
                        c.affixes.len() - n,
                        item.capacity(Side::Suffix)
                    ));
                }
                caption(
                    ui,
                    "An Omen restricts the side. It does not choose the modifier.",
                );
            };
            if ui.available_width() > 710. {
                ui.columns(2, |cols| {
                    select(&mut cols[0], query, &mut e.target);
                    sides(&mut cols[1], query);
                });
            } else {
                select(ui, query, &mut e.target);
                sides(ui, query);
            }
            ui.collapsing("Edit occupied affixes on a copy", |ui| {
                for line in &item.affixes {
                    let m = &line.modifier;
                    let mut held = !query.remove.contains(&m.id);
                    ui.add_enabled_ui(!line.fractured, |ui| {
                        if ui.checkbox(&mut held, m.label()).changed() {
                            if held {
                                query.remove.remove(&m.id);
                            } else {
                                query.remove.insert(m.id.clone());
                            }
                        }
                    });
                }
                let mut remove = None;
                for (i, id) in query.add.iter().enumerate() {
                    if ui.small_button(format!("Remove · {id}")).clicked() {
                        remove = Some(i)
                    }
                }
                if let Some(index) = remove {
                    query.add.remove(index);
                }
                ui.push_id("assume", |ui| {
                    let selected = e
                        .active
                        .as_deref()
                        .and_then(|id| item.pool().iter().find(|m| m.id == id));
                    if let Some(m) = picker(
                        ui,
                        &self.list,
                        &mut e.add,
                        selected.map(|m| m.family.as_str()),
                        selected.map(|m| m.tier),
                        true,
                    ) {
                        e.active = Some(m.id.clone());
                    }
                    if let Some(id) = &e.active
                        && ui
                            .add_enabled(query.add.len() < 6, Button::new("Add hypothetical affix"))
                            .clicked()
                    {
                        query.add.push(id.clone());
                    }
                });
            });
        });
        if old != *query {
            *action = Some(Action::Update);
            return;
        }
        if let Some(err) = odds.and_then(|o| o.error.as_ref()) {
            ui.colored_label(BAD, err);
        }
        if let Some(c) = comp {
            if self.request.resources.example {
                ui.colored_label(AMBER, "Illustrative prices only");
            }
            compare(ui, c, false);
        }
    }
}
