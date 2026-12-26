//! One independent startup request. Browsing loot must neither wait for it nor
//! invalidate it. Only Account shows the result or starts interactive consent.
use super::*;
use std::path::Path;

struct Outcome {
    account: Option<Arc<Account>>,
    result: Result<Option<String>>,
}

#[derive(Default)]
pub(super) struct State {
    pending: Option<Receiver<Outcome>>,
    selection: snapshots::Selection,
    pub(super) cancelling: bool,
    pub(super) status: Option<Result<String, String>>,
}

impl Drop for State {
    fn drop(&mut self) {
        if self.pending.is_some() {
            self.selection.change();
        }
    }
}

impl Form {
    pub(in crate::desktop) fn launch_pending(&self) -> bool {
        self.launch.pending.is_some()
    }

    pub(super) fn cancel_launch(&mut self) {
        self.launch.cancelling = true;
        self.launch.selection.change();
    }
}

pub(super) fn sync(
    home: &Path,
    account: &Account,
    runtime: &Runtime,
    old: &snapshots::Snapshot,
    ticket: &snapshots::Ticket,
) -> Result<snapshots::Saved> {
    ensure!(
        old.body.origin == snapshots::Origin::Official,
        "Select a linked character in Account."
    );
    let member = old.body.link.as_ref().context("Missing account link")?;
    // Refuse a different account before starting the calculator or sending a name.
    account.for_current(account.generation(), &member.account, || Ok(()))?;
    let proposal = runtime.run(home, |worker| {
        ticket.check()?;
        snapshots::download(account, member, Some(old), worker)
    })?;
    snapshots::save_current(home, &proposal, Some(account), ticket, storage::now())
}

fn on_launch(
    home: &Path,
    account: &mut Option<Arc<Account>>,
    runtime: &Runtime,
    ticket: &snapshots::Ticket,
) -> Result<Option<String>> {
    let db = storage::open(home, false)?;
    let prefs = Preferences::load(&db)?;
    let Some(last) = prefs.last.filter(|_| prefs.sync_on_launch) else {
        return Ok(None);
    };
    let old = snapshots::get(&db, &last.league, &last.name)?
        .context("The last character is no longer saved. Select another character.")?;
    drop(db);
    if old.body.origin != snapshots::Origin::Official {
        return Ok(None);
    }
    ticket.check()?;
    let account = account.get_or_insert_with(|| Arc::new(Account::desktop(home)));
    if let Some(issue) = account.credential_problem() {
        return Err(issue.into());
    }
    if !account.remembered() {
        return Ok(None);
    }
    let saved = sync(home, account, runtime, &old, ticket)?;
    let result = if saved.duplicate {
        "already current"
    } else {
        "synced on launch"
    };
    Ok(Some(format!("{} · {} · {result}", last.name, last.league)))
}

impl Assistant {
    pub(in crate::desktop) fn start_character_sync(&mut self, ctx: &Context) {
        let home = self.home.clone();
        let ctx = ctx.clone();
        let mut account = self.upgrade.account.clone();
        let runtime = self.upgrade.engine.clone();
        let state = &mut self.upgrade.launch;
        let ticket = state.selection.ticket().desktop(Action::Launch);
        let (sender, receiver) = mpsc::channel();
        let launch = std::thread::Builder::new()
            .name("character-sync".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let result = on_launch(&home, &mut account, &runtime, &ticket);
                let _ = sender.send(Outcome { account, result });
                ctx.request_repaint();
            });
        if launch.is_ok() {
            state.pending = Some(receiver);
        } else {
            state.status = Some(Err("Unable to start launch sync.".into()));
        }
    }

    pub(in crate::desktop) fn poll_character_sync(&mut self, ctx: &Context) {
        let state = &mut self.upgrade.launch;
        let Some(pending) = &state.pending else {
            return;
        };
        match pending.try_recv() {
            Ok(outcome) => {
                self.upgrade.account = outcome.account;
                state.status = match outcome.result {
                    Ok(message) => message.map(Ok),
                    Err(_) if state.cancelling => Some(Err("Launch sync cancelled.".into())),
                    Err(e) => Some(Err(format!("Launch sync failed. {e}"))),
                };
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.status = Some(Err("Launch sync stopped. Try syncing manually.".into()));
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        }
        state.pending = None;
        state.cancelling = false;
        if self.page == Page::Account || self.page == Page::Upgrade && !self.league.is_empty() {
            self.load_characters(ctx);
        }
    }
}
