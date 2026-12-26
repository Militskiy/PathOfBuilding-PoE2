//! Release work has its own channel. Browsing prices never cancels a validated
//! switch or invalidates a result from an unrelated league.
use super::{theme::*, *};
use crate::{
    engine::update::Installation,
    release::{self, Kind, Proposal, Status},
};
use std::path::Path;

#[derive(Default)]
pub(super) struct Updates {
    pub open: bool,
    pub source: String,
    pub status: Option<Status>,
    pub proposal: Option<Proposal>,
    pub message: Option<Result<String, String>>,
    pub recovery: bool,
    work: Option<Receiver<ReplyStatus>>,
    switching: bool,
    working: &'static str,
}

type ReplyStatus = Result<Outcome, (Option<Status>, String)>;

enum Task {
    Check,
    Verify,
    Install(String),
    PreviousEngine(String),
    Baseline,
    PreviousApp(String),
    Original,
}
struct Outcome {
    status: Status,
    proposal: Option<Proposal>,
    message: String,
    changed: bool,
}
impl Task {
    fn title(&self) -> &'static str {
        match self {
            Self::Check => "Checking signatures and installed versions…",
            Self::Verify => "Verifying files and testing the calculator…",
            Self::Install(_) => "Staging and testing the proposed update…",
            _ => "Testing recovery before switching…",
        }
    }
    fn run(self, home: &Path, input: Option<&Path>) -> Result<Outcome> {
        let start = Instant::now();
        let install = Installation::new(home)?;
        let _slot = if matches!(self, Task::Baseline | Task::PreviousEngine(_)) {
            release::guard_engine_switch()?
        } else {
            None
        };
        let result = match self {
            Self::Check => {
                let check = release::check(home, input)?;
                return Ok(Outcome {
                    status: check.installed,
                    proposal: check.proposal,
                    message: check.message,
                    changed: false,
                });
            }
            Self::Verify => {
                let v = release::verify(home)?;
                let summary = if v.native_manifest {
                    "Signed application verified."
                } else {
                    "Local build without a signed application inventory."
                };
                return Ok(Outcome {
                    status: release::status(home)?,
                    proposal: None,
                    message: format!(
                        "{summary} {} · 71 → 101 → 71 life · {} import passed.",
                        v.result.skill, v.result.other
                    ),
                    changed: false,
                });
            }
            Self::Install(pin) => release::install(home, input, &pin)?,
            Self::PreviousEngine(hash) => {
                release::Applied::engine(install.rollback_checked(Some(&hash))?, start)
            }
            Self::Baseline => release::Applied::engine(install.recover_baseline()?, start),
            Self::PreviousApp(id) => release::restore(home, Some(&id))?,
            Self::Original => release::restore(home, None)?,
        };
        Ok(Outcome {
            status: release::status(home)?,
            proposal: None,
            message: format!("{}  {:.1} s", result.message, result.elapsed_ms / 1000.),
            changed: !result.restart,
        })
    }
}
impl Updates {
    fn start(&mut self, ctx: &Context, home: PathBuf, task: Task) {
        if self.work.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.working = task.title();
        self.switching = !matches!(task, Task::Check | Task::Verify);
        self.message = None;
        self.proposal = None;
        let input = self.source.trim().trim_matches('"');
        let path = (!input.is_empty()).then(|| PathBuf::from(input));
        let ctx = ctx.clone();
        let result = std::thread::Builder::new()
            .name("release-check".into())
            .stack_size(8 << 20)
            .spawn(move || {
                // A bad download or damaged selector must never hide recovery actions.
                let result = task
                    .run(&home, path.as_deref())
                    .map_err(|e| (release::status(&home).ok(), e.to_string()));
                let _ = sender.send(result);
                ctx.request_repaint();
            });
        if result.is_err() {
            self.switching = false;
            self.message = Some(Err("Unable to start an update. Try again.".to_string()));
        } else {
            self.work = Some(receiver)
        }
    }
    fn poll(&mut self, ctx: &Context) -> bool {
        let Some(work) = self.work.as_ref() else {
            return false;
        };
        let result = match work.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Disconnected) => Err((
                None,
                "The update worker stopped. Check the installed version.".into(),
            )),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return false;
            }
        };
        self.work = None;
        self.switching = false;
        match result {
            Ok(outcome) => {
                self.proposal = outcome.proposal;
                self.status = Some(outcome.status);
                self.message = Some(Ok(outcome.message));
                outcome.changed
            }
            Err((status, error)) => {
                self.status = status;
                self.message = Some(Err(error));
                false
            }
        }
    }
    fn content(&mut self, ui: &mut Ui, can_install: bool) -> Option<Task> {
        let mut action = None;
        let idle = self.work.is_none();
        let pending = self
            .status
            .as_ref()
            .is_some_and(|s| s.installed_application.is_some());
        let enabled = idle && can_install;
        if let Some(s) = &self.status {
            if let Some(active) = &s.active {
                let r = &active.revision;
                ui.label(
                    RichText::new(format!(
                        "Application {}     ·     PoB2 {}     ·     Tree {}",
                        s.application,
                        r.version,
                        r.tree.replace('_', ".")
                    ))
                    .color(PAPER)
                    .strong(),
                );
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "{}    ·    Bridge {}    ·    LuaJIT 2.1",
                            &r.source[..12],
                            r.bridge
                        ))
                        .color(MUTED),
                    )
                    .selectable(true),
                )
                .on_hover_text(format!("Source {}\nEngine {}", r.source, active.hash));
            } else {
                ui.label(format!(
                    "Application {}  ·  Calculator unavailable",
                    s.application
                ));
            }
            for note in &s.warnings {
                ui.colored_label(AMBER, note);
            }
            if let Some(v) = &s.installed_application {
                ui.colored_label(AMBER, format!("Restart to use application {v}."));
            }
        }
        ui.add_space(6.);
        if let Some(message) = &self.message {
            match message {
                Ok(text) => {
                    ui.colored_label(if self.proposal.is_some() { GOLD } else { TEAL }, text)
                }
                Err(text) => ui.colored_label(BAD, text),
            };
        }
        if !idle {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(self.working);
            });
        }
        if let Some(p) = &self.proposal {
            ui.separator();
            ui.add_space(3.);
            let action_name = match p.kind {
                Kind::Application => format!(
                    "Install application {}",
                    p.application.as_deref().unwrap_or_default()
                ),
                Kind::Engine => format!("Install PoB2 {}", p.engine.version),
            };
            ui.label(
                RichText::new(format!(
                    "PoB2 {}  ·  {}  ·  {:.1} MiB",
                    p.engine.version,
                    &p.engine.source[..12],
                    p.bytes as f64 / 1048576.
                ))
                .strong()
                .color(PAPER),
            );
            ui.label(if p.kind == Kind::Application {
                "Keeps your current application and calculator. Takes effect on restart."
            } else {
                "Switches after the import and gear tests pass. Saved builds stay unchanged."
            });
            let fresh = (0..900).contains(&(storage::now() - p.checked_at));
            if !fresh {
                ui.colored_label(AMBER, "This check has expired. Check again to install.");
            }
            if ui
                .add_enabled(enabled && fresh && !pending, primary(&action_name))
                .clicked()
            {
                action = Some(Task::Install(p.receipt.clone()));
            }
        }
        ui.add_space(8.);
        ui.separator();
        ui.label(RichText::new("Signed update folder or .pack file").color(TEXT));
        let path = ui.add_enabled(
            idle,
            TextEdit::singleline(&mut self.source)
                .hint_text("Optional local path")
                .desired_width(f32::INFINITY),
        );
        identify(&path, "Signed update folder or calculator file");
        if path.changed() {
            self.proposal = None;
            self.message = None
        }
        let enter = path.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(idle && !pending, Button::new("Check for updates"))
                .clicked()
                || (idle && !pending && enter)
            {
                action = Some(Task::Check);
            }
            if ui
                .add_enabled(idle, Button::new("Verify installation"))
                .clicked()
            {
                action = Some(Task::Verify);
            }
            if ui.selectable_label(self.recovery, "Recovery").clicked() {
                self.recovery = !self.recovery
            }
        });
        if self.recovery {
            ui.add_space(6.);
            ui.label(RichText::new("Recovery").font(serif(19.)).color(GOLD));
            ui.label("The selected version must pass its calculator checks before it can replace the current one.");
            ui.vertical(|ui| {
                if let Some(status) = &self.status {
                    if let Some(engine) = &status.previous
                        && ui
                            .add_enabled(
                                enabled && !pending,
                                Button::new(format!(
                                    "Restore PoB2 {}  ·  {}",
                                    engine.revision.version,
                                    &engine.revision.source[..10]
                                )),
                            )
                            .clicked()
                    {
                        action = Some(Task::PreviousEngine(engine.hash.clone()));
                    }
                    if let Some(app) = &status.previous_application
                        && ui
                            .add_enabled(
                                enabled,
                                Button::new(format!(
                                    "Restore application {} and calculator",
                                    app.version
                                )),
                            )
                            .clicked()
                    {
                        action = Some(Task::PreviousApp(app.id.clone()));
                    }
                    if status.can_recover_program {
                        if ui.add_enabled(enabled, Button::new("Restore original application")).clicked() {
                            action = Some(Task::Original);
                        }
                        ui.label("Keeps its selected calculator if valid. Otherwise restores its verified bundle.");
                    }
                }
                if ui
                    .add_enabled(
                        enabled && !pending,
                        Button::new("Restore bundled calculator"),
                    )
                    .clicked()
                {
                    action = Some(Task::Baseline);
                }
            });
        }
        if !can_install {
            ui.colored_label(
                AMBER,
                "Finish the current character operation before changing versions.",
            );
        }
        action
    }
}

impl Assistant {
    pub(super) fn open_updates(&mut self, ctx: &Context) {
        self.updates.open = true;
        self.updates.start(ctx, self.home.clone(), Task::Check);
    }
    pub(super) fn poll_updates(&mut self, ctx: &Context) {
        if self.updates.poll(ctx) && matches!(self.page, Page::Account | Page::Upgrade) {
            self.switch(ctx, self.page);
        }
    }
    pub(super) fn update_dialog(&mut self, ctx: &Context) {
        if !self.updates.open {
            return;
        }
        let mut action = None;
        let can_install = !self.upgrade.launch_pending()
            && (!matches!(self.page, Page::Account | Page::Upgrade)
                || !(self.busy || self.upgrade.reviewing()));
        let close = modal(
            ctx,
            Id::unique("updates"),
            "Updates & recovery",
            (!self.updates.switching).then_some("Close"),
            |ui| {
                action = self.updates.content(ui, can_install);
            },
        );
        if let Some(task) = action {
            self.updates.start(ctx, self.home.clone(), task)
        }
        if !self.updates.switching && close {
            self.updates.open = false;
        }
    }
}
