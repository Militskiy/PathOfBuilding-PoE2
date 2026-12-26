use super::*;
use p::{Counts, DIVINE, EXALTED, REPLACEMENT, Resources};
use std::sync::LazyLock;
static MATERIALS: LazyLock<Vec<(&str, &str, String)>> = LazyLock::new(|| {
    let mut list = p::library()
        .materials
        .values()
        .map(|(k, n)| (k.as_str(), n.as_str(), format!("{n} {k}").to_lowercase()))
        .collect::<Vec<_>>();
    list.push(("Base", REPLACEMENT, "replacement base".into()));
    list.sort_unstable_by_key(|v| v.1);
    list.dedup_by_key(|v| v.1);
    list
});
#[derive(Default)]
pub(super) struct Editor {
    query: String,
    selected: String,
}
fn quantity(ui: &mut Ui, name: &str, key: &str, map: &mut Counts) -> bool {
    let mut value = map.get(key).copied().unwrap_or_default();
    ui.label(name);
    if ui
        .add(DragValue::new(&mut value).range(0..=1_000_000_000u32))
        .changed()
    {
        if value == 0 {
            map.remove(key);
        } else {
            map.insert(key.into(), value);
        }
        true
    } else {
        false
    }
}
fn budget(ui: &mut Ui, store: &mut Resources) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let mut cap = store.cap.is_some();
        if ui.checkbox(&mut cap, "Limit extra shopping").changed() {
            store.cap = cap.then_some(0.);
            changed = true
        }
        if let Some(value) = store.cap.as_mut() {
            changed |= ui
                .add(
                    DragValue::new(value)
                        .speed(0.1)
                        .range(0.0..=1e12)
                        .max_decimals(8),
                )
                .changed();
            changed |= ui
                .selectable_value(&mut store.in_divines, false, "ex")
                .changed();
            changed |= ui
                .selectable_value(&mut store.in_divines, true, "div")
                .changed();
        }
    });
    changed |= ui
        .checkbox(&mut store.owned_only, "Only use unreserved stock")
        .changed();
    caption(
        ui,
        "Owned materials still have value. Shopping uses the shortfall after reserves. Prices do not guarantee availability.",
    );
    changed
}
impl Form {
    pub(super) fn supply_panel(&mut self, ui: &mut Ui, league: &str, action: &mut Option<Action>) {
        let s = &mut self.store;
        let material = if s.selected.is_empty() {
            DIVINE
        } else {
            &s.selected
        };
        let store = &mut self.request.resources;
        let mut changed = false;
        section(ui, "Budget and quote source", |ui| {
            ui.horizontal_wrapped(|ui| {
                mark(ui, league);
                if ui
                    .selectable_label(!store.example && !store.archive, "Cached exchange")
                    .clicked()
                    && (store.example || store.archive)
                {
                    if store.example {
                        store.quotes.clear();
                    }
                    store.example = false;
                    store.archive = false;
                    changed = true;
                }
                if league == p::ARCHIVE_LEAGUE
                    && ui
                        .selectable_label(store.archive, "25 Dec snapshot")
                        .clicked()
                    && !store.archive
                {
                    if store.example {
                        store.quotes.clear();
                    }
                    store.example = false;
                    store.archive = true;
                    changed = true;
                }
                if ui
                    .selectable_label(store.example, "Boots illustration")
                    .clicked()
                    && !store.example
                {
                    if store.quotes.is_empty() {
                        store.archive = false;
                        store.example = true;
                        store.quotes = Resources::boots_example(league).quotes;
                        changed = true;
                    } else {
                        self.problem =
                            Some("Remove manual plan quotes first to use the illustration.".into());
                    }
                }
                if ui.button("Reprice").clicked() {
                    changed = true;
                }
                if ui.button("View plan").clicked() {
                    self.tab = Tab::Review;
                }
            });
            if store.example {
                ui.colored_label(AMBER,"Illustration only · 100 ex per div. Body 3, Greater Body 12, socket 1, Desert Rune 2 ex.");
            } else if store.archive {
                ui.colored_label(AMBER,"25 Dec 2026 · historical scenario only. Rehearsals can use these quotes under a cap. Manual prices override individual entries.");
            } else {
                caption(
                    ui,
                    "Use the latest cached estimates for this league. Refresh Currency Exchange separately. Manual entries here apply only to this plan.",
                );
            }
            changed |= budget(ui, store);
            ui.horizontal_wrapped(|ui| {
                let mut manual = store.starting_ex.is_some();
                if ui
                    .checkbox(&mut manual, "Value the starting item separately")
                    .changed()
                {
                    store.starting_ex = manual.then_some(0.);
                    changed = true;
                }
                if let Some(value) = store.starting_ex.as_mut() {
                    changed |= ui
                        .add(
                            DragValue::new(value)
                                .suffix(" ex")
                                .speed(0.1)
                                .range(0.0..=1e12)
                                .max_decimals(8),
                        )
                        .changed();
                }
                caption(
                    ui,
                    "Owned item · excluded from the shopping cap and consumption",
                );
            });
        });
        let mut next_name = None;
        section(ui, "Find a material", |ui| {
            let response = ui.add(
                TextEdit::singleline(&mut s.query)
                    .hint_text("Currency, Essence, Omen, Rune or replacement base")
                    .desired_width(f32::INFINITY)
                    .char_limit(90),
            );
            identify(&response, "Find a crafting material");
            let query = s.query.to_lowercase();
            let hits = || {
                MATERIALS
                    .iter()
                    .filter(|v| query.split_whitespace().all(|word| v.2.contains(word)))
            };
            if response.changed()
                && let Some(first) = hits().next()
            {
                next_name = Some(first.1.to_string());
            }
            let current = next_name.as_deref().unwrap_or(material);
            if hits().next().is_none() {
                caption(ui, "No match. Try a shorter part of the name.");
            } else {
                ComboBox::from_id_salt("supplies")
                    .width(ui.available_width())
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (category, name, _) in hits() {
                            if ui
                                .selectable_label(*name == material, format!("{name} · {category}"))
                                .clicked()
                            {
                                next_name = Some(name.to_string());
                            }
                        }
                    });
            }
            ui.horizontal_wrapped(|ui| {
                for n in [
                    DIVINE,
                    p::ARTIFICER,
                    "Desert Rune",
                    "Essence of the Body",
                    "Greater Essence of the Body",
                    REPLACEMENT,
                ] {
                    if ui.small_button(n).clicked() {
                        next_name = Some(n.into());
                    }
                }
            });
        });
        if let Some(n) = next_name {
            s.selected = n
        }
        let key = if s.selected.is_empty() {
            DIVINE
        } else {
            &s.selected
        };
        let report = self.report.as_deref();
        section(ui, key, |ui| {
            if let Some(q) = report.and_then(|r| r.quotes.get(key)) {
                ui.colored_label(
                    if q.stale { AMBER } else { TEAL },
                    format!("{} ex each · {}", p::amount(Some(q.ex)), q.label()),
                );
            } else if report.is_some() {
                ui.colored_label(
                    AMBER,
                    "Cost unknown · enter a price or refresh the exchange",
                );
            }
            ui.horizontal_wrapped(|ui| {
                changed |= quantity(ui, "Owned", key, &mut store.stock);
                changed |= quantity(ui, "Reserve", key, &mut store.reserve);
                caption(ui, format!("{} usable", store.available(key)));
                let mut ban = store.excluded.contains(key);
                if ui.checkbox(&mut ban, "Exclude").changed() {
                    if ban {
                        store.excluded.insert(key.into());
                    } else {
                        store.excluded.remove(key);
                    }
                    changed = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !store.example && key != EXALTED {
                    let mut manual = store.quotes.contains_key(key);
                    if ui.checkbox(&mut manual, "Manual ex per unit").changed() {
                        if manual {
                            store.quotes.insert(
                                key.into(),
                                report.and_then(|r| r.quotes.get(key)).map_or(0., |q| q.ex),
                            );
                        } else {
                            store.quotes.remove(key);
                        }
                        changed = true;
                    }
                    if let Some(value) = store.quotes.get_mut(key) {
                        changed |= ui
                            .add(
                                DragValue::new(value)
                                    .range(0.0..=1e10)
                                    .speed(0.01)
                                    .max_decimals(10),
                            )
                            .changed();
                    }
                }
                let mut fee = store.fees.contains_key(key);
                if ui.checkbox(&mut fee, "Known gold per purchase").changed() {
                    if fee {
                        store.fees.insert(key.into(), 0);
                    } else {
                        store.fees.remove(key);
                    }
                    changed = true;
                }
                if let Some(gold) = store.fees.get_mut(key) {
                    changed |= ui.add(DragValue::new(gold)).changed();
                }
            });
            if let Some(desc) = p::library().descriptions.get(key) {
                caption(ui, desc);
            }
            if let Some(rule) = report.and_then(|r| r.methods.iter().find(|m| m.material == key)) {
                if let Some(err) = &rule.blocked {
                    ui.colored_label(AMBER, err);
                } else {
                    ui.label(&rule.effect);
                }
                caption(ui, &rule.source);
            } else if key == REPLACEMENT {
                caption(
                    ui,
                    "Price one matching fresh base. A new base is allowed only after a failed opening in a risky route.",
                );
            } else {
                caption(
                    ui,
                    "Listed in the patch inventory. No guaranteed operation with this material on this item.",
                );
            }
        });
        section(ui, "Plan adjustments", |ui| {
            let keys = store
                .stock
                .keys()
                .chain(store.reserve.keys())
                .chain(store.fees.keys())
                .chain(store.quotes.keys())
                .chain(&store.excluded)
                .collect::<std::collections::BTreeSet<_>>();
            if keys.is_empty() {
                caption(ui, "No adjustments. Stock defaults to zero.");
            }
            for k in keys {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(k).clicked() {
                        s.selected = k.clone();
                    }
                    caption(
                        ui,
                        format!(
                            "{} owned · {} reserved{}{}{}",
                            store.stock.get(k).unwrap_or(&0),
                            store.reserve.get(k).unwrap_or(&0),
                            if store.excluded.contains(k) {
                                " · excluded"
                            } else {
                                ""
                            },
                            store
                                .quotes
                                .get(k)
                                .map(|p| format!(" · {p} ex"))
                                .unwrap_or_default(),
                            store
                                .fees
                                .get(k)
                                .map(|p| format!(" · {p} gold"))
                                .unwrap_or_default()
                        ),
                    );
                });
            }
        });
        if changed {
            store.league = Some(league.to_string());
            *action = Some(Action::Update);
        }
    }
}
