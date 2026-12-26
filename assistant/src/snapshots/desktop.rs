//! The desktop's last selection is independent of roster order and sync timestamps.
use super::{Connection, Result, Ticket, check_key, ensure, storage};
use serde::{Deserialize, Serialize};

const KEY: &str = "desktop-character";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Preferences {
    pub sync_on_launch: bool,
    pub last: Option<Character>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Character {
    pub league: String,
    pub name: String,
}

impl Preferences {
    pub fn load(db: &Connection) -> Result<Self> {
        let prefs = storage::load::<Self>(db, KEY)?.unwrap_or_default();
        if let Some(last) = &prefs.last {
            check_key(&last.league, &last.name)?;
        }
        Ok(prefs)
    }

    pub fn select(&mut self, league: &str, name: &str) {
        self.last = Some(Character {
            league: league.into(),
            name: name.into(),
        });
    }

    pub fn matches(&self, league: &str, name: &str) -> bool {
        self.last
            .as_ref()
            .is_some_and(|c| c.league == league && c.name == name)
    }

    pub fn save(&self, db: &Connection) -> Result<()> {
        storage::save(db, KEY, self)
    }
}

pub(crate) enum Action {
    Select,
    Launch,
}

impl Ticket {
    pub(crate) fn check(&self) -> Result<()> {
        self.with_current(|| Ok(()))
    }

    pub(crate) fn desktop(mut self, action: Action) -> Self {
        self.desktop = Some(action);
        self
    }

    // Inside the same write transaction as the snapshot and Undo point. A
    // different window can change the preference while a download is running.
    pub(super) fn apply_desktop(&self, db: &Connection, league: &str, name: &str) -> Result<()> {
        match self.desktop {
            None => (),
            Some(Action::Select) => {
                let mut prefs = Preferences::load(db)?;
                prefs.select(league, name);
                prefs.save(db)?;
            }
            Some(Action::Launch) => {
                let prefs = Preferences::load(db)?;
                ensure!(
                    prefs.sync_on_launch && prefs.matches(league, name),
                    "Launch sync cancelled because the character or setting changed."
                );
            }
        }
        Ok(())
    }
}
