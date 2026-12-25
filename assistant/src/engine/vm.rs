use super::{Info, Request, Response, Stats};
use crate::build::{self, attr};
use crate::pack::{Verified, millis};
use anyhow::{Result, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use mlua::{Function, Lua, LuaOptions, LuaSerdeExt, StdLib, Table};
use std::time::Instant;

pub(super) struct Machine {
    lua: Lua,
}

impl Machine {
    pub fn new(pack: Verified) -> Result<(Self, Info)> {
        let start = Instant::now();
        let libs =
            StdLib::TABLE | StdLib::STRING | StdLib::OS | StdLib::MATH | StdLib::BIT | StdLib::JIT;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        lua.set_memory_limit(1024 * 1024 * 1024)?;
        let sources = pack.sources;
        let source = lua.create_function(move |lua, path: String| {
            sources
                .get(&path)
                .map(|data| lua.create_string(data))
                .transpose()
        })?;
        let codec = lua.create_table()?;
        codec.set(
            "encode",
            lua.create_function(|_, bytes: mlua::LuaString| Ok(STANDARD.encode(bytes.as_bytes())))?,
        )?;
        codec.set(
            "decode",
            lua.create_function(|lua, text: mlua::LuaString| {
                let bytes = text.as_bytes();
                let raw = STANDARD
                    .decode(&bytes)
                    .or_else(|_| STANDARD_NO_PAD.decode(&bytes))
                    .map_err(mlua::Error::external)?;
                lua.create_string(raw)
            })?,
        )?;
        let runtime: String = lua
            .load(include_str!("../../engine/host.lua"))
            .set_name("@host.lua")
            .call((source, codec))?;
        ensure!(runtime.starts_with("LuaJIT 2.1"), "Incompatible runtime");
        ensure!(
            lua.globals().get::<String>("latestTreeVersion")? == pack.revision.tree,
            "Passive tree pin mismatch"
        );
        // PoB's desktop launch sets the GC pause to 400%. Disposable builds
        // create enough short-lived data to reach the worker limit before then.
        lua.load("collectgarbage('setpause', 130)").exec()?;
        let mut times = pack.times;
        times.initialize_ms = millis(start);
        let info = Info {
            revision: pack.revision,
            digest: pack.digest,
            times,
            runtime,
        };
        Ok((Self { lua }, info))
    }

    fn calculate(&self, xml: &str, labels: bool) -> Result<Stats> {
        self.check_build(xml)?;
        if self.lua.used_memory() > 700 * 1024 * 1024 {
            self.lua.gc_collect()?;
        }
        let calculate: Function = self.lua.globals().get("calculate")?;
        let stats: Table = calculate.call((xml, labels))?;
        let result: Stats = self.lua.from_value(mlua::Value::Table(stats))?;
        ensure!(
            result.stat("life").is_some() && result.values.values().all(|v| v.is_finite()),
            "Missing or invalid calculated statistics"
        );
        Ok(result)
    }

    pub fn handle(&self, request: Request) -> Result<Response> {
        let labels = matches!(&request, Request::Inspect(_));
        Ok(match request {
            Request::Evaluate(xmls) | Request::Inspect(xmls) => {
                ensure!(
                    !xmls.is_empty() && xmls.len() <= 256,
                    "Invalid calculator batch size"
                );
                let out = xmls
                    .iter()
                    .map(|xml| self.calculate(xml, labels))
                    .collect::<Result<Vec<_>>>()?;
                Response::Stats(out)
            }
            Request::Progress { xmls, discovery } => {
                ensure!(
                    !xmls.is_empty() && xmls.len() <= 128,
                    "Split progression trials into smaller batches"
                );
                let params = if let Some(spec) = discovery {
                    ensure!(
                        xmls.len() == 1 && spec.radius <= 10 && spec.nodes.len() <= 128,
                        "Invalid discovery radius or target count"
                    );
                    self.lua.to_value(&spec)?
                } else {
                    mlua::Value::Table(self.lua.create_table()?)
                };
                let read: Function = self.lua.globals().get("progression").map_err(|_| {
                    anyhow::anyhow!("Install an engine pack with progression support")
                })?;
                let mut out = Vec::with_capacity(xmls.len());
                for xml in &xmls {
                    let stats = self.calculate(xml, false)?;
                    let raw: mlua::Value = read.call(params.clone())?;
                    let progress = self.lua.from_value(raw)?;
                    out.push(super::progression::Reading { stats, progress });
                }
                Response::Progress(out)
            }
            Request::RoundTrip(xml) => {
                self.calculate(&xml, false)?;
                let saved: String = self.lua.load("return build:SaveDB('code')").eval()?;
                self.check_build(&saved)?;
                Response::Build(saved)
            }
            Request::Import {
                previous,
                character,
            } => {
                if !previous.is_empty() {
                    self.check_build(&previous)?;
                }
                let import: Function = self.lua.globals().get("importCharacter")?;
                let xml: String = import.call((previous, self.lua.to_value(&character)?))?;
                self.check_build(&xml)?;
                Response::Build(xml)
            }
        })
    }
    fn check_build(&self, xml: &str) -> Result<()> {
        let doc = build::parse(xml)?;
        let live: String = self.lua.globals().get("liveTargetVersion")?;
        ensure!(
            attr(doc.get_child("Build").unwrap(), "targetVersion") == Some(&live),
            "Unsupported build version"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::DEMO, pack};
    use std::path::Path;
    #[test]
    #[ignore = "requires a signed calculator pack via POB2_TEST_PACK"]
    fn repeated_real_comparisons() -> Result<()> {
        let path = std::env::var("POB2_TEST_PACK")?;
        let verified = pack::verify(
            &pack::read_bounded(Path::new(&path), pack::MAX_PACK)?,
            &pack::trust_anchor()?,
        )?;
        let (machine, _) = Machine::new(verified)?;
        let changed = DEMO.replace("+15 to maximum Life", "+45 to maximum Life");
        for _ in 0..50 {
            let result = machine.handle(Request::Evaluate(vec![
                DEMO.into(),
                changed.clone(),
                DEMO.into(),
            ]));
            assert!(machine.lua.used_memory() < 900 * 1024 * 1024);
            let Response::Stats(stats) = result? else {
                panic!()
            };
            assert_eq!(stats[0], stats[2]);
            assert_eq!(stats[1].stat("life"), Some(101.));
        }
        Ok(())
    }
}
