use super::{
    choices::{Change, Step},
    project::Copies,
    verify,
};
use crate::{
    build::Layout,
    engine::{
        progression::{Discovery, Reading},
        worker::Worker,
    },
    profiles::Profile,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub struct Session<'a> {
    pub worker: &'a mut Worker,
    pub builds: usize,
    pub controls: usize,
    control: Option<(String, Rc<Reading>)>,
    cache: HashMap<String, Rc<Reading>>,
}
impl<'a> Session<'a> {
    pub fn new(worker: &'a mut Worker) -> Self {
        Self {
            worker,
            builds: 0,
            controls: 0,
            control: None,
            cache: HashMap::new(),
        }
    }
    fn flush(&mut self, xmls: &mut Vec<String>) -> Result<()> {
        if xmls.is_empty() {
            return Ok(());
        }
        let results = self.worker.progress(xmls.clone(), None)?;
        let (control, initial) = self
            .control
            .as_ref()
            .context("Missing progression control")?;
        self.worker.verify_control(control, &initial.stats)?;
        self.controls += 1;
        self.builds += results.len();
        for (xml, r) in xmls.drain(..).zip(results) {
            self.cache.insert(crate::pack::digest(&xml), Rc::new(r));
        }
        Ok(())
    }
    fn batch<'b>(&mut self, inputs: impl IntoIterator<Item = &'b str>) -> Result<()> {
        let mut unseen = BTreeMap::new();
        for xml in inputs {
            let key = crate::pack::digest(xml);
            if !self.cache.contains_key(&key) {
                unseen.insert(key, xml);
            }
        }
        let mut bytes = 0;
        let mut set = vec![];
        for xml in unseen.into_values() {
            if bytes + xml.len() > 10_000_000 || set.len() >= 32 {
                self.flush(&mut set)?;
                bytes = 0
            }
            bytes += xml.len();
            set.push(xml.to_owned());
        }
        self.flush(&mut set)
    }
    fn known(&self, xml: &str) -> Result<Rc<Reading>> {
        self.cache
            .get(&crate::pack::digest(xml))
            .cloned()
            .context("Incomplete calculator response")
    }
    pub fn discover(&mut self, xml: &str, query: Discovery) -> Result<Rc<Reading>> {
        let r = Rc::new(
            self.worker
                .progress(vec![xml.to_owned()], Some(query))?
                .remove(0),
        );
        self.cache.insert(crate::pack::digest(xml), r.clone());
        self.builds += 1;
        self.control = Some((xml.to_owned(), r.clone()));
        Ok(r)
    }
    pub fn read(&mut self, xml: &str) -> Result<Rc<Reading>> {
        self.batch([xml])?;
        self.known(xml)
    }
    pub fn verify_final(&mut self, xml: &str) -> Result<Rc<Reading>> {
        let prior = self.cache.remove(&crate::pack::digest(xml));
        let result = self.read(xml)?;
        ensure!(
            prior.is_none_or(|v| v.stats == result.stats),
            "Final plan changed on recalculation"
        );
        Ok(result)
    }
    pub fn measure(
        &mut self,
        mut trials: Vec<&mut Trial>,
        state: &State,
        profile: &Profile,
        target: u32,
    ) -> Result<()> {
        for pass in 0..2 {
            if trials.is_empty() {
                break;
            }
            let copies = trials
                .iter_mut()
                .map(|trial| {
                    Copies::new(
                        &state.xml,
                        &trial.step,
                        state.read.progress.group,
                        trial.level,
                    )
                    .map_err(|e| trial.issue = Some(e.to_string()))
                    .ok()
                })
                .collect::<Vec<_>>();
            self.batch(copies.iter().flatten().flat_map(|c| {
                [
                    Some(&c.control),
                    Some(&c.changed),
                    c.before.as_ref(),
                    c.after.as_ref(),
                ]
                .into_iter()
                .flatten()
                .map(String::as_str)
            }))?;
            let mut delayed = vec![];
            for (trial, pair) in trials.into_iter().zip(copies) {
                let Some(pair) = pair else { continue };
                let after = self.known(&pair.changed)?;
                if let Change::Gear { slot, .. } = &trial.step.change
                    && let Some(&level) = after.stats.item_levels.get(slot)
                    && level > trial.step.level()
                {
                    trial.step.requires.insert("level".into(), level as f64);
                    trial.row["requires"]["level"] = json!(level);
                    if pass == 0 && level > trial.level && level <= target {
                        trial.level = level;
                        trial.row["at_level"] = json!(level);
                        delayed.push(trial);
                        continue;
                    }
                }
                if let Err(e) = self.observe(trial, pair, after, state, profile) {
                    trial.issue = Some(e.to_string())
                }
            }
            trials = delayed;
        }
        Ok(())
    }
    fn observe(
        &self,
        t: &mut Trial,
        pair: Copies,
        after: Rc<Reading>,
        state: &State,
        profile: &Profile,
    ) -> Result<()> {
        ensure!(
            t.level >= t.step.level(),
            "Requires level {}",
            t.step.level()
        );
        let before = self.known(&pair.control)?;
        let bare_before = if let Some(xml) = pair.before.as_ref() {
            self.known(xml)?
        } else {
            before.clone()
        };
        let bare_after = if let Some(xml) = pair.after.as_ref() {
            self.known(xml)?
        } else {
            after.clone()
        };
        let old = Layout::from_xml(&pair.control)?;
        let new = Layout::from_xml(&pair.changed)?;
        for (a, b) in [(&before, &after), (&bare_before, &bare_after)] {
            verify::validate(a, &old)?;
            verify::consistent(&state.read, a, None)?;
            verify::validate(b, &new)?;
            verify::consistent(a, b, Some(&t.step))?;
        }
        t.score = verify::score(
            &mut t.row,
            profile,
            &t.step,
            (&before.stats, &after.stats),
            (&bare_before.stats, &bare_after.stats),
        )?;
        t.next = Some(State {
            xml: pair.changed,
            read: after,
        });
        Ok(())
    }
}
pub struct State {
    pub xml: String,
    pub read: Rc<Reading>,
}
pub struct Trial {
    pub step: Step,
    pub level: u32,
    pub row: Value,
    pub next: Option<State>,
    pub score: f64,
    pub condition: Option<String>,
    pub issue: Option<String>,
}
impl Trial {
    pub fn new(step: Step, level: u32, row: Value, condition: Option<String>) -> Self {
        Self {
            step,
            level,
            row,
            next: None,
            score: 0.,
            condition,
            issue: None,
        }
    }
}
