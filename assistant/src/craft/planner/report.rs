use super::{Eligibility, Goals, Item, Line, REVISION, RULES, library};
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
    cancel.check()?;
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
    cancel.check()?;
    Ok(Report {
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
    })
}
