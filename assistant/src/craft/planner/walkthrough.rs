use super::*;
use anyhow::Result;
use std::path::Path;
const L: &str = "Practice";
const COLD: &str = "LocalAddedColdDamageTwoHand10";
const TIE: &str = "LocalAddedFireDamageTwoHand9";
const LOW: &str = "ChanceForAdditionalFrenzy1";
const BAD_SUFFIX: &str = "Strength8";
fn id(family: &str) -> String {
    library().tier("Greatsword", family, 1).unwrap().id.clone()
}
fn actual(m: Option<&str>) -> Observation {
    Observation {
        confirmed: true,
        verified: true,
        acknowledge_cost: true,
        modifier: m.map(str::to_string),
        ..Default::default()
    }
}
struct Trial {
    dir: tempfile::TempDir,
    j: Journal,
    r: Report,
}
impl Trial {
    fn start(name: &str) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let req = Request {
            goals: Goals::sword(),
            strategy: Strategy {
                risk: true,
                ..Default::default()
            },
            resources: Resources::boots_example(L),
            ..Default::default()
        };
        let r = analyze(
            dir.path(),
            L,
            &read_item(example(name))?,
            &req,
            &Cancel::default(),
        )?;
        Ok(Self {
            dir,
            j: Journal::default(),
            r,
        })
    }
    fn configure(&mut self, change: impl FnOnce(&mut Strategy)) -> Result<()> {
        change(&mut self.r.request.strategy);
        self.r = analyze_in(
            self.dir.path(),
            L,
            &self.r.item,
            &self.r.request,
            &Cancel::default(),
            &self.j,
        )?;
        Ok(())
    }
    fn submit(&mut self, o: Observation) -> Result<()> {
        let (r, j) = advance(self.dir.path(), &self.r, &self.j, &o, &Cancel::default())?;
        self.r = r;
        self.j = j;
        Ok(())
    }
    fn op(&self) -> &Operation {
        &self
            .r
            .progress
            .next
            .as_ref()
            .unwrap_or_else(|| {
                panic!(
                    "Next unavailable {:?} {:?}",
                    self.r.progress.stop, self.r.conflicts
                )
            })
            .op
    }
    fn record(&mut self, m: Option<&str>) -> Result<()> {
        self.submit(actual(m))
    }
    fn hit(&mut self, f: &str) -> Result<()> {
        self.record(Some(&id(f)))
    }
    fn roll(&self, orb: Orb) -> &Roll {
        let Operation::Roll(r) = self.op() else {
            panic!("Expected {orb:?}, got {:?}", self.op())
        };
        assert_eq!(r.orb, orb);
        r
    }
}
#[test]
fn sword_six_tier_rehearsal_all_recovery_states() -> Result<()> {
    let mut t = Trial::start("sword82")?;
    let original = t.r.item.clone();
    t.roll(Orb::Transmutation);
    let mut no = actual(Some(COLD));
    no.confirmed = false;
    assert!(t.submit(no).is_err());
    assert!(t.j.is_empty());
    t.record(Some(COLD))?;
    assert_eq!(t.op(), &Operation::Restart);
    t.record(None)?;
    assert_eq!(t.r.item, original);
    assert_eq!(t.r.progress.used[REPLACEMENT], 1);
    t.hit("flat")?;
    t.roll(Orb::Augmentation);
    let add = t.r.odds.current.as_ref().unwrap();
    assert_eq!(add.target.side, Side::Suffix);
    assert!(
        add.rows
            .iter()
            .all(|r| r.selected_rate().is_some_and(|p| p > 0.))
    );
    t.record(Some(BAD_SUFFIX))?;
    assert!(matches!(
        t.op(),
        Operation::Strip {
            side: Side::Suffix,
            ..
        }
    ));
    assert!(t.op().materials().contains_key("Omen of Dextral Annulment"));
    let mut no = actual(None);
    no.verified = false;
    assert!(t.submit(no).is_err());
    t.record(None)?;
    t.roll(Orb::Augmentation);
    t.hit("crit")?;
    t.roll(Orb::Regal);
    t.record(Some(LOW))?;
    assert_eq!(t.roll(Orb::Chaos).remove.as_deref(), Some(LOW));
    assert!(t.op().materials().contains_key("Omen of Whittling"));
    t.record(Some(TIE))?;
    assert!(t.r.progress.next.is_none());
    assert!(t.r.progress.stop.as_ref().unwrap().contains("tied"));
    t.configure(|s| s.lock = true)?;
    assert_eq!(t.op(), &Operation::Lock);
    t.record(None)?;
    assert_eq!(t.op(), &Operation::Inspect);
    t.submit(Observation {
        only_unwanted: Some(true),
        ..actual(None)
    })?;
    assert_eq!(t.op(), &Operation::AnnulPreview);
    t.record(None)?;
    assert_eq!(t.r.item.rarity, Rarity::Rare);
    assert_eq!(t.roll(Orb::Exalted).side, Some(Side::Prefix));
    t.hit("hybrid")?;
    t.hit("phys")?;
    assert!(t.r.progress.can_fracture);
    t.configure(|s| s.fracture = true)?;
    assert_eq!(t.op(), &Operation::Fracture);
    assert!(t.record(Some(COLD)).is_err());
    t.hit("flat")?;
    assert_eq!(t.roll(Orb::Exalted).side, None);
    assert!(t.r.item.line("flat").unwrap().fractured);
    t.hit("melee")?;
    assert_eq!(t.op(), &Operation::Bone { ancient: false });
    t.record(None)?;
    assert_eq!(t.op(), &Operation::Well);
    t.configure(|s| s.echo = true)?;
    t.record(None)?;
    assert_eq!(t.r.progress.state.phase, Phase::SecondReveal);
    t.configure(|s| s.echo = true)?;
    assert!(t.r.progress.next.is_none());
    t.configure(|s| s.echo = false)?;
    t.record(Some(BAD_SUFFIX))?;
    assert_eq!(t.op(), &Operation::Light);
    t.record(None)?;
    assert_eq!(t.op(), &Operation::Bone { ancient: false });
    t.record(None)?;
    t.hit("speed")?;
    assert!(t.r.finished);
    assert_eq!(t.r.proof.status, Status::Satisfied);
    assert!(t.r.progress.next.is_none());
    assert_eq!(t.r.item.affixes.len(), 6);
    assert!(t.r.item.affixes.iter().all(|l| l.modifier.tier == 1));
    assert_eq!(t.r.item.implicits, original.implicits);
    assert_eq!(t.r.progress.used[REPLACEMENT], 1);
    assert_eq!(t.r.progress.used[ECHO], 1);
    assert_eq!(t.r.progress.used[LIGHT], 1);
    assert_eq!(t.r.progress.used[FRACTURE], 1);
    assert_eq!(t.r.progress.used["Perfect Orb of Augmentation"], 2);
    assert_eq!(t.r.progress.used["Preserved Jawbone"], 2);
    assert_eq!(t.r.progress.consumed.ex, None);
    let n = t.j.len();
    let item = t.j.undo(&mut t.r.request)?;
    assert_eq!(t.j.len(), n - 1);
    assert_eq!(item.affixes.len(), 5);
    assert_eq!(t.j.state.phase, Phase::Reveal);
    Ok(())
}
#[test]
fn combined_removal_is_opt_in_and_ties_require_preview() -> Result<()> {
    let mut t = Trial::start("sword82")?;
    t.hit("phys")?;
    t.hit("crit")?;
    t.record(Some(TIE))?;
    assert!(t.r.progress.stop.as_ref().unwrap().contains("simulator"));
    t.configure(|s| s.allow_combined = true)?;
    let roll = t.roll(Orb::Chaos);
    assert_eq!(roll.erasure, Some(Side::Prefix));
    assert_eq!(roll.side, None);
    assert!(
        t.r.progress
            .next
            .as_ref()
            .unwrap()
            .choices
            .iter()
            .any(|m| m.side == Side::Suffix)
    );
    assert!(
        t.submit(Observation {
            verified: false,
            ..actual(Some(&id("speed")))
        })
        .is_err()
    );
    t.hit("speed")?;
    assert_eq!(t.r.item.count(Side::Suffix), 2);
    assert_eq!(t.roll(Orb::Exalted).side, Some(Side::Prefix));
    t.record(Some(COLD))?;
    t.configure(|s| s.lock = true)?;
    t.record(None)?;
    t.submit(Observation {
        only_unwanted: Some(false),
        ..actual(None)
    })?;
    assert_eq!(t.r.progress.state.phase, Phase::BadPreview);
    assert!(t.r.progress.next.is_none());
    t.configure(|s| s.reroll = true)?;
    assert_eq!(t.op(), &Operation::Divine);
    assert!(t.record(None).is_err());
    let mut item = t.r.item.clone();
    for line in &mut item.affixes {
        line.rolls = Some(
            ranges(&line.modifier.effect)
                .iter()
                .map(|v| v.low)
                .collect(),
        );
    }
    let mut invalid = item.clone();
    invalid.quality += 1;
    assert!(
        t.submit(Observation {
            item: Some(invalid.as_json()?),
            ..actual(None)
        })
        .is_err()
    );
    t.submit(Observation {
        item: Some(item.as_json()?),
        ..actual(None)
    })?;
    assert_eq!(t.r.progress.used[DIVINE], 1);
    assert!(t.r.progress.state.miss.is_some());
    Ok(())
}
#[test]
fn reconciliation_is_transactional_and_never_uses_a_simulation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let h: &Path = dir.path();
    let mut req = Request {
        goals: Goals::boots(80),
        resources: Resources::boots_example(L),
        ..Default::default()
    };
    let c = Cancel::default();
    let item = read_item(example("boots"))?;
    let r = analyze(h, L, &item, &req, &c)?;
    let j = Journal::default();
    let mut expected = read_item(example("rare"))?;
    expected.sockets.clear();
    let mut forged = expected.clone();
    forged
        .affixes
        .iter_mut()
        .find(|l| l.modifier.family == alias("mana"))
        .unwrap()
        .rolls = Some(vec![21.]);
    let event = |x: &Item| Observation {
        item: Some(x.as_json().unwrap()),
        ..actual(None)
    };
    assert!(advance(h, &r, &j, &event(&forged), &c).is_err());
    assert!(j.is_empty());
    let (a, j) = advance(h, &r, &j, &event(&expected), &c)?;
    assert_eq!(a.progress.consumed.ex, Some(3.));
    assert!(advance(h, &r, &j, &event(&expected), &c).is_err());
    let (b, j) = advance(h, &a, &j, &actual(None), &c)?;
    let (final_report, mut j) = advance(h, &b, &j, &actual(None), &c)?;
    assert!(final_report.finished);
    assert_eq!(final_report.progress.consumed.ex, Some(6.));
    assert_eq!(j.len(), 3);
    let prev = j.undo(&mut req)?;
    assert_eq!(prev.sockets, ["empty"]);
    assert_eq!(j.used().get("Desert Rune"), None);
    let sword = read_item(example("sword82"))?;
    let mut req = Request {
        goals: Goals::sword(),
        ..Default::default()
    };
    assert!(analyze(h, L, &sword, &req, &c)?.progress.next.is_none());
    req.strategy.risk = true;
    req.resources.cap = Some(0.);
    let r = analyze(h, L, &sword, &req, &c)?;
    assert!(r.progress.next.as_ref().unwrap().blocked.is_some());
    assert!(advance(h, &r, &Journal::default(), &actual(Some(COLD)), &c).is_err());
    let low = Trial::start("sword73")?;
    assert!(low.r.progress.next.is_none());
    Ok(())
}
