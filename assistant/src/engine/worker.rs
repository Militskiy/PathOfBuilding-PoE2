//! Pipe protocol. No user data, account information or scripts on the command line.
use super::{DEMO, Info, MAX_FRAME, Request, Response, Stats, vm::Machine};
use crate::pack::{self, millis};
use anyhow::{Context, Result, bail, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

fn write_packet(out: &mut impl Write, value: &impl Serialize) -> Result<()> {
    let buf = serde_json::to_vec(value)?;
    ensure!(buf.len() <= MAX_FRAME, "Calculator packet too large");
    out.write_all(&(buf.len() as u32).to_le_bytes())?;
    out.write_all(&buf)?;
    out.flush()?;
    Ok(())
}

fn read_packet<T: DeserializeOwned>(reader: &mut impl Read) -> Result<T> {
    let mut prefix = [0; 4];
    reader.read_exact(&mut prefix)?;
    let len = u32::from_le_bytes(prefix) as usize;
    ensure!(len > 0 && len <= MAX_FRAME, "Invalid calculator packet");
    let mut buf = vec![0; len];
    reader.read_exact(&mut buf)?;
    Ok(serde_json::from_slice(&buf)?)
}

pub fn serve(path: &Path) -> Result<()> {
    let mut stdout = io::stdout().lock();
    let mut stdin = io::stdin().lock();
    let load = || {
        let bytes = pack::read_bounded(path, pack::MAX_PACK)?;
        let verified = pack::verify(&bytes, &pack::trust_anchor()?)?;
        crate::release::check_bundle(path, &verified)?;
        Machine::new(verified)
    };
    let (machine, info) = match load() {
        Ok(pair) => pair,
        Err(e) => {
            let reason = e.to_string();
            write_packet(&mut stdout, &Response::Failed(reason))?;
            return Ok(());
        }
    };
    let pinned = info.digest.clone();
    write_packet(&mut stdout, &Response::Ready(Box::new(info)))?;
    let mut vm = Some(machine);
    while let Ok(request) = read_packet(&mut stdin) {
        if vm.is_none() {
            let (fresh, reopened) = load()?;
            ensure!(reopened.digest == pinned, "Engine changed during recovery");
            vm = Some(fresh);
        }
        let response = match vm.as_ref().unwrap().handle(request) {
            Ok(reply) => reply,
            // Lua diagnostics may include character names or item text.
            Err(error) => {
                vm = None;
                Response::Failed(safe_issue(&error).into())
            }
        };
        write_packet(&mut stdout, &response)?;
    }
    Ok(())
}

// Lua errors may contain private strings. Return fixed phrases only.
fn safe_issue(error: &anyhow::Error) -> &'static str {
    let source = error.downcast_ref::<mlua::Error>();
    let text = match source {
        Some(mlua::Error::RuntimeError(text)) => text.as_str(),
        _ => "",
    };
    let first = text.lines().next().unwrap_or_default();
    for (condition, description) in [
        (
            "Missing active gem level",
            "Missing skill level. PoB2 could not match the skill to a weapon attack or equipped item. Your saved build was kept.",
        ),
        (
            "Required item was skipped",
            "A required item was skipped by PoB2. Check the installed calculator version.",
        ),
        (
            "Jewel was skipped",
            "A jewel was skipped by PoB2. Check the installed calculator version.",
        ),
        (
            "Rune was skipped",
            "A rune was skipped by PoB2. Check the installed calculator version.",
        ),
        (
            "Invalid weapon-set passive",
            "A weapon-set passive could not be verified on this tree.",
        ),
        (
            "Unexpected retained passive",
            "Unexpected retained passive after import. Previous build kept.",
        ),
        (
            "Unrecognised gems",
            "Unrecognised gems. Check the calculator and gem versions.",
        ),
        (
            "The imported build needs review",
            "PoB2 build review is required. Previous build kept.",
        ),
    ] {
        if first.ends_with(condition) {
            return description;
        }
    }
    if error.to_string() == "Tree version lacks a passive" {
        return "This tree version lacks a passive allocated on the character. Check for a passive reset in game or update the calculator. Your saved build was kept.";
    }
    if text.contains("ImportItem") {
        return "PoB2 Lua item import stopped. Check the calculator version.";
    }
    if text.contains("ImportSkill") {
        return "PoB2 Lua gem import stopped. Check the calculator version.";
    }
    if text.contains("ImportPassive") {
        return "PoB2 Lua tree import stopped. Check the calculator version.";
    }
    if text.contains("importCharacter") || first.contains("ImportTab.lua") {
        return "PoB2 Lua import stopped. Check the calculator version.";
    }
    if text.contains("calculate") || first.contains("Calc") {
        return "PoB2 Lua calculation stopped. Check the calculator version.";
    }
    if source.is_none() {
        return "PoB2 XML validation or calculation stopped. Check the calculator version.";
    }
    "PoB2 could not process this build. Check the engine revision and input."
}

const TIMEOUT: Duration = Duration::from_secs(60);
struct Process {
    child: Child,
    tx: Sender<Request>,
    rx: Receiver<Response>,
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Process {
    fn receive(&mut self) -> Result<Response> {
        match self.rx.recv_timeout(TIMEOUT) {
            Ok(Response::Failed(reason)) => bail!("{}", reason),
            Ok(reply) => Ok(reply),
            Err(error) => {
                let _ = self.child.kill();
                bail!("Calculator stopped or timed out ({error})")
            }
        }
    }
}

pub struct Worker {
    process: Process,
    pub info: Info,
}

/// Calculator workers and the native-update self-test share the same restricted
/// environment. No player profile, provider settings, cookies or developer PATH.
pub(crate) fn child_command(exe: &Path) -> Result<Command> {
    let mut cmd = Command::new(exe.canonicalize()?);
    cmd.current_dir(working_directory()?)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000 | 0x00004000);
    }
    Ok(cmd)
}

impl Worker {
    pub fn spawn(path: &Path) -> Result<Self> {
        // A library test executable has the Rust test runner entry point. The
        // opt-in desktop test uses the verified Windows release for its worker.
        #[cfg(test)]
        let (_pin, _, exe) = crate::release::verified_test_host()?;
        #[cfg(not(test))]
        let exe = std::env::current_exe()?;
        crate::release::regular(
            &std::fs::symlink_metadata(path).context("Engine pack unavailable")?,
        )?;
        let path = path.canonicalize().context("Engine pack unavailable")?;
        let mut cmd = child_command(&exe)?;
        cmd.arg("--engine-worker").arg(&path).stdin(Stdio::piped());
        let mut child = cmd.spawn()?;
        let mut input = child.stdin.take().context("Calculator input unavailable")?;
        let mut output = child
            .stdout
            .take()
            .context("Calculator output unavailable")?;
        let (tx, requests) = mpsc::channel::<Request>();
        let (replies, rx) = mpsc::channel::<Response>();
        thread::spawn(move || {
            while let Ok(response) = read_packet(&mut output) {
                if replies.send(response).is_err() {
                    break;
                }
                let Ok(request) = requests.recv() else { break };
                if write_packet(&mut input, &request).is_err() {
                    break;
                }
            }
        });
        let mut process = Process { child, tx, rx };
        let Response::Ready(info) = process.receive()? else {
            bail!("Invalid engine handshake")
        };
        Ok(Self {
            process,
            info: *info,
        })
    }

    fn call(&mut self, req: Request) -> Result<Response> {
        self.process
            .tx
            .send(req)
            .map_err(|_| anyhow::anyhow!("Calculator stopped"))?;
        self.process.receive()
    }
    fn provenance(&self, build_revision: String) -> super::Provenance {
        super::Provenance {
            source: self.info.revision.source.clone(),
            engine_hash: self.info.digest.clone(),
            bridge: self.info.revision.bridge,
            build_revision,
        }
    }
    /// Always evaluate through the worker, even if a caller cached this XML.
    /// A mismatch invalidates the entire batch and the current Lua state.
    pub(crate) fn verify_control(&mut self, xml: &str, expected: &Stats) -> Result<()> {
        let observed = self.calculate(vec![xml.to_owned()])?;
        if observed.first() != Some(expected) {
            let _ = self.process.child.kill();
            bail!("The unchanged PoB2 build drifted. Discarded the batch and stopped this worker.")
        }
        Ok(())
    }
    pub fn calculate(&mut self, xmls: Vec<String>) -> Result<Vec<Stats>> {
        self.evaluate(xmls, Request::Evaluate)
    }
    pub(crate) fn inspect(&mut self, xmls: Vec<String>) -> Result<Vec<Stats>> {
        self.evaluate(xmls, Request::Inspect)
    }
    fn evaluate(
        &mut self,
        xmls: Vec<String>,
        make: fn(Vec<String>) -> Request,
    ) -> Result<Vec<Stats>> {
        let count = xmls.len();
        let revisions = xmls.iter().map(pack::digest).collect::<Vec<_>>();
        let Response::Stats(mut results) = self.call(make(xmls))? else {
            bail!("Expected measured statistics")
        };
        ensure!(results.len() == count, "Incomplete calculator batch");
        for (result, build_revision) in results.iter_mut().zip(revisions) {
            result.provenance = Some(self.provenance(build_revision));
        }
        Ok(results)
    }
    pub fn progress(
        &mut self,
        xmls: Vec<String>,
        discovery: Option<super::progression::Discovery>,
    ) -> Result<Vec<super::progression::Reading>> {
        let revisions = xmls.iter().map(pack::digest).collect::<Vec<_>>();
        let Response::Progress(mut readings) = self.call(Request::Progress { xmls, discovery })?
        else {
            bail!("Expected progression statistics")
        };
        ensure!(
            readings.len() == revisions.len(),
            "Incomplete progression batch"
        );
        for (r, build_revision) in readings.iter_mut().zip(revisions) {
            r.stats.provenance = Some(self.provenance(build_revision));
        }
        Ok(readings)
    }
    pub fn import(&mut self, previous: &str, character: serde_json::Value) -> Result<String> {
        let Response::Build(xml) = self.call(Request::Import {
            previous: previous.into(),
            character,
        })?
        else {
            bail!("Expected an imported build")
        };
        Ok(xml)
    }
    pub fn round_trip(&mut self, xml: &str) -> Result<String> {
        let Response::Build(xml) = self.call(Request::RoundTrip(xml.into()))? else {
            bail!("Expected a saved build")
        };
        Ok(xml)
    }
    pub fn control(&mut self) -> Result<Vec<Stats>> {
        let changed = DEMO.replace("+15 to maximum Life", "+45 to maximum Life");
        let stats = self.calculate(vec![DEMO.into(), changed, DEMO.into()])?;
        ensure!(
            stats[0] == stats[2],
            "PoB2 calculator state changed between builds"
        );
        ensure!(
            stats[0].skill == "Blade of Night"
                && stats[0].stat("dps").is_some_and(|v| v > 0.)
                && stats[0].stat("life") == Some(71.)
                && stats[1].stat("life") == Some(101.),
            "Unexpected synthetic build result"
        );
        Ok(stats)
    }
    pub fn validate(&mut self) -> Result<super::Validation> {
        let start = Instant::now();
        let first = self.control()?;
        let first_ms = millis(start);
        let start = Instant::now();
        let character: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/character.json"))?;
        let initial = self.import("", character.clone())?;
        let planned=DEMO.replace(r#"<Slot name="Boots" itemId="0"/>"#,r#"<Slot name="Boots" itemId="1"/>"#)
            .replace("Experiment","Équipement Ω")
            .replace("</PathOfBuilding2>",r#"<Config><Input name="conditionMoving" boolean="true"/></Config></PathOfBuilding2>"#);
        let xml = self.import(&planned, character)?;
        let saved = self.round_trip(&xml)?;
        let doc = crate::build::parse(&saved)?;
        ensure!(
            crate::build::slot_raw(&doc, "2", "Boots").is_some_and(|s| s.contains("Trial Step"))
                && saved.contains("Équipement Ω")
                && saved.contains("conditionMoving"),
            "Lost plan or configuration"
        );
        let check = self.calculate(vec![xml, saved, DEMO.into(), initial])?;
        ensure!(
            check[0].equivalent(&check[1])
                && check[0].level == 47
                && check[0].skill == "Spark"
                && check[3].skill == "Spark"
                && check[0]
                    .slots
                    .get("Ring 1")
                    .is_some_and(|s| s == "Iron Ring"),
            "Character import or reload failed"
        );
        ensure!(
            check[2] == first[0] && self.control()? == first,
            "Shared state across characters"
        );
        Ok(super::Validation {
            life: first.iter().map(|s| s.stat("life")).collect(),
            skill: first[0].skill.clone(),
            dps: first[0].stat("dps"),
            other: check[0].skill.clone(),
            first_batch_ms: first_ms,
            validate_reload_ms: millis(start),
        })
    }
}

/// CreateProcessW rejects a working directory longer than MAX_PATH even when
/// the executable and pack arguments support extended Unicode paths. The
/// calculator reads only the explicit pack and needs no writable directory.
pub(crate) fn working_directory() -> Result<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
        let mut path = [0u16; 260];
        // SAFETY: the OS receives a writable buffer and its exact element count.
        let len = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
        ensure!(
            (1..path.len()).contains(&len),
            "Windows system directory unavailable"
        );
        Ok(OsString::from_wide(&path[..len]).into())
    }
    #[cfg(not(windows))]
    {
        Ok(std::env::temp_dir())
    }
}
