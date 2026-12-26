//! Saved builds are read only after an explicit request. This module has no
//! account handle, token, character refresh or save path.
use super::*;
use crate::snapshots::{self, Origin, Summary};

#[derive(Default)]
pub(super) struct Selector {
    choices: Option<Vec<Summary>>,
    index: usize,
    compared: Option<usize>,
    error: Option<String>,
}

pub(in crate::desktop) enum ImpactAnswer {
    Builds(Result<Vec<Summary>, String>),
    Calculated(Result<p::BuildComparison, String>),
}

impl Assistant {
    pub(super) fn impact_load(&mut self, ctx: &Context) {
        let league = self.league.clone();
        self.craft.local = Default::default();
        self.craft.export = None;
        if let Some(report) = self.craft.report.as_mut() {
            Arc::make_mut(report).comparison = None;
        }
        self.job(ctx, move |home| {
            let load = || -> Result<Vec<Summary>> {
                let db = storage::open(&home, false)?;
                let saved = snapshots::list(&db, &league)?;
                Ok(saved
                    .into_iter()
                    .filter(|s| s.origin != Origin::Manual)
                    .collect())
            };
            Ok(Reply::CraftImpact(Box::new(ImpactAnswer::Builds(
                load().map_err(|e| e.to_string()),
            ))))
        })
    }
    pub(super) fn impact_compare(&mut self, ctx: &Context) {
        let s = &mut self.craft.local;
        let Some(chosen) = s.choices.as_deref().and_then(|v| v.get(s.index)).cloned() else {
            return;
        };
        let Some(report) = self.craft.report.clone() else {
            return;
        };
        let branch = self.craft.branch;
        let runtime = self.upgrade.engine.clone();
        s.error = None;
        s.compared = None;
        let cancel = p::Cancel::default();
        let ticket = cancel.clone();
        self.job(ctx, move |home| {
            let result = report
                .compare_saved(&home, &runtime, &chosen, branch, &cancel)
                .map_err(|e| e.to_string());
            Ok(Reply::CraftImpact(Box::new(ImpactAnswer::Calculated(
                result,
            ))))
        });
        self.craft.cancel = ticket;
    }
    pub(in crate::desktop) fn impact_reply(&mut self, answer: ImpactAnswer) {
        let s = &mut self.craft.local;
        self.craft.export = None;
        match answer {
            ImpactAnswer::Builds(Ok(v)) => s.choices = Some(v),
            ImpactAnswer::Calculated(Ok(result)) => {
                if let Some(report) = self.craft.report.as_mut() {
                    Arc::make_mut(report).comparison = Some(result);
                    s.compared = Some(s.index);
                }
            }
            ImpactAnswer::Builds(Err(e)) | ImpactAnswer::Calculated(Err(e)) => s.error = Some(e),
        }
    }
}

impl Selector {
    pub(super) fn same_selection(&self) -> bool {
        self.compared == Some(self.index)
    }
    pub(super) fn panel(
        &mut self,
        ui: &mut Ui,
        action: &mut Option<Action>,
        r: &p::Report,
        branch: usize,
        busy: bool,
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
        ui.collapsing("Check character impact in PoB2",|ui|{
            caption(ui,"Optional · use an unchanged copy of a saved build in this league. No sync, sign-in or character edits.");
            if hypothetical{
                ui.colored_label(AMBER,"Hypothetical tiers only. The calculator cannot prove that they can be crafted.");
            }
            ui.add_enabled_ui(!busy,|ui|{
                ui.horizontal_wrapped(|ui|{
                    if ui.button(if self.choices.is_some(){"Reload saved builds"}else{"List saved builds"}).clicked(){
                        *action=Some(Action::LoadBuilds);
                    }
                    if let Some(list)=self.choices.as_deref(){
                        if list.is_empty(){
                            caption(ui,"No complete builds saved in this league. You can still plan without one.");
                        }else{
                            ComboBox::from_id_salt("craft-build")
                                .selected_text(&list[self.index].name).show_ui(ui,|ui|{
                                    for (i,s) in list.iter().enumerate(){
                                        let label=format!("{} · {} · level {}",s.name,s.class,s.level);
                                        if ui.selectable_value(&mut self.index,i,label).changed(){self.error=None;}
                                    }
                                });
                            if ui.add(primary("Compare on a copy")).clicked(){
                                *action=Some(Action::Compare);
                            }
                        }
                    }
                });
            });
            if let Some(reason)=&self.error{ui.colored_label(AMBER,reason);}
            if self.compared==Some(self.index) && let Some(v)=r.comparison.as_ref().filter(|v|v.branch==branch){
                ui.strong(format!("{} · PoB2 {} · revision {}",v.basis,v.engine_version,v.character_revision));
                caption(ui,"Low and high rolls are examples. They do not bound every character statistic.");
                for s in &v.warnings {ui.colored_label(AMBER,s);}
                for row in &v.rows{
                    section(ui,&format!("{} · {}",row.slot,row.endpoint),|ui|{
                        if let Some(reason)=&row.unavailable{
                            ui.colored_label(AMBER,reason);
                            return;
                        }
                        mark(ui,"Equipped to finished");
                        ui.label(p::Impact::deltas(&row.equipped_to_finished));
                        caption(ui,format!("Socket-free swap · {}",p::Impact::deltas(&row.socket_free)));
                        if !row.socket_effect.is_empty(){
                            caption(ui,format!("New sockets only · {}",p::Impact::deltas(&row.socket_effect)));
                        }
                        for s in &row.warnings {ui.colored_label(AMBER,s);}
                    });
                }
            }
        });
    }
}
