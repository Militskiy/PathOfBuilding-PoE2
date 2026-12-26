//! Compare a copy of the active saved character. No account or credential access.
use super::*;
use crate::snapshots::{Origin, Summary};

pub(in crate::desktop) type ImpactAnswer = p::BuildComparison;

impl Assistant {
    pub(super) fn impact_compare(&mut self, ctx: &Context) {
        let Some(chosen) = self
            .upgrade
            .current()
            .filter(|s| s.origin != Origin::Manual)
            .cloned()
        else {
            return;
        };
        let Some(report) = self.craft.report.as_mut() else {
            return;
        };
        self.craft.export = None;
        Arc::make_mut(report).comparison = None;
        let report = report.clone();
        let branch = self.craft.branch;
        let runtime = self.upgrade.engine.clone();
        let cancel = p::Cancel::default();
        let ticket = cancel.clone();
        self.job(ctx, move |home| {
            let result = report.compare_saved(&home, &runtime, &chosen, branch, &cancel)?;
            Ok(Reply::CraftImpact(Box::new(result)))
        });
        self.craft.cancel = ticket;
    }

    pub(in crate::desktop) fn impact_reply(&mut self, answer: ImpactAnswer) {
        if let Some(report) = self.craft.report.as_mut() {
            Arc::make_mut(report).comparison = Some(answer);
            self.craft.export = None;
        }
    }
}

pub(super) fn panel(
    ui: &mut Ui,
    action: &mut Option<Action>,
    r: &p::Report,
    branch: usize,
    busy: bool,
    character: Option<&Summary>,
) {
    if !r.warnings.is_empty()
        || !r.conflicts.is_empty()
        || r.progress.state.phase != p::Phase::Work
        || r.progress.state.miss.is_some()
    {
        return;
    }
    let hypothetical = r.proof.selected.is_none();
    if hypothetical
        && (!r.request.strategy.risk
            || r.proof.status != p::Status::NoProof
            || !r
                .request
                .goals
                .hard()
                .all(|g| !g.total && g.roll.is_none() && g.tier.is_some()))
    {
        return;
    }
    ui.collapsing("Check character impact in PoB2", |ui| {
        caption(ui, "Compare on a copy of the saved build. This leaves your gear unchanged.");
        if hypothetical {
            ui.colored_label(AMBER, "Hypothetical tiers only. The calculator cannot prove that they can be crafted.");
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(s) = character.filter(|s| s.origin != Origin::Manual) {
                    ui.label(format!("{} · {} · Level {}", s.name, s.class, s.level));
                    if ui.add(primary("Compare on a copy")).clicked() {
                        *action = Some(Action::Compare);
                    }
                } else {
                    caption(ui, "Choose a complete character in Account to compare. You can still plan without one.");
                }
                if ui.button("Open Account").clicked() {
                    *action = Some(Action::Account);
                }
            });
        });
        if let Some(v) = r.comparison.as_ref().filter(|v| v.branch == branch) {
            ui.strong(format!(
                "{} · PoB2 {} · revision {}",
                v.basis, v.engine_version, v.character_revision
            ));
            caption(ui, "Low and high rolls are examples. They do not bound every character statistic.");
            for warning in &v.warnings {
                ui.colored_label(AMBER, warning);
            }
            for row in &v.rows {
                section(ui, &format!("{} · {}", row.slot, row.endpoint), |ui| {
                    if let Some(reason) = &row.unavailable {
                        ui.colored_label(AMBER, reason);
                        return;
                    }
                    mark(ui, "Equipped to finished");
                    ui.label(p::Impact::deltas(&row.equipped_to_finished));
                    caption(ui, format!("Socket-free swap · {}", p::Impact::deltas(&row.socket_free)));
                    if !row.socket_effect.is_empty() {
                        caption(ui, format!("New sockets only · {}", p::Impact::deltas(&row.socket_effect)));
                    }
                    for warning in &row.warnings {
                        ui.colored_label(AMBER, warning);
                    }
                });
            }
        }
    });
}
