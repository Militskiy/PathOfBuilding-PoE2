use super::*;
use anyhow::Result;
use serde_json::{Value, json};
use std::time::Instant;

#[test]
fn supplied_examples_and_catalog_tiers() -> Result<()> {
    let started = Instant::now();
    let base = read_item(example("sword73"))?;
    eprintln!(
        "Loaded bundled catalog and item in {:.2} ms",
        started.elapsed().as_secs_f64() * 1000.
    );
    assert_eq!(base.rarity, Rarity::Normal);
    assert_eq!(base.spec.requirements["level"], 73);
    assert_eq!(
        base.implicits,
        ["25% increased Melee Strike Range with this weapon"]
    );
    let all = Goals::sword();
    let a = all.eligibility(&base);
    assert_eq!(
        a.iter()
            .filter(|v| v.allowed)
            .map(|v| v.target.family.as_str())
            .collect::<Vec<_>>(),
        [alias("crit")]
    );
    assert_eq!(all.conflicts(&base).len(), 5);
    let fresh = read_item(example("sword82"))?;
    assert_eq!(fresh.item_level, 82);
    assert_eq!(fresh.spec.requirements["level"], 73);
    assert!(all.eligibility(&fresh).iter().all(|e| e.allowed && !e.met));
    assert_eq!(
        all.eligibility(&fresh)
            .iter()
            .map(|e| e.min_level.unwrap())
            .collect::<Vec<_>>(),
        [82, 81, 75, 77, 81, 73]
    );
    let rare = read_item(example("one-exalt"))?;
    assert_eq!(rare.count(Side::Prefix), 3);
    assert_eq!(rare.open(Side::Suffix), 1);
    assert_eq!(rare.line("hybrid").unwrap().effect().lines().count(), 2);
    assert_eq!(rare.line("melee").unwrap().rolls, Some(vec![5.]));
    assert_eq!(all.hard().filter(|g| g.met(&rare)).count(), 5);
    assert!(!all.met(&rare));
    assert_eq!(base.item_level, 73);
    for input in ["sword73", "sword82", "one-exalt", "boots", "rare", "normal"] {
        let item = read_item(example(input))?;
        assert_eq!(
            item.fingerprint(),
            read_item(&item.as_json()?)?.fingerprint()
        );
    }
    let source = library();
    source.check_revision()?;
    assert_eq!(source.pool("Greatsword")?.len(), 161);
    assert!(
        source
            .bases
            .values()
            .all(|v| v.implicits.len() == v.implicit_ids.len()
                && v.implicits.iter().all(|line| !line.trim().is_empty()))
    );
    let shield = normal("Aged Tower Shield", 82)?;
    assert!(shield.check_ready().is_ok());
    assert_eq!(
        shield.spec.hidden[0].id,
        "ShieldImplicitDisplayRaiseShield1"
    );
    assert_eq!(read_item(&shield.as_json()?)?, shield);
    let hidden = normal("Adherent Bow", 82)?;
    assert!(hidden.check_ready().is_err());
    let dir = tempfile::tempdir()?;
    let result = analyze(
        dir.path(),
        "Practice",
        &hidden,
        &Request::default(),
        &Cancel::default(),
    )?;
    assert_eq!(result.proof.status, Status::Incomplete);
    assert!(result.markdown().contains("Hidden base effect"));
    assert!(result.progress.next.is_none());
    if let Some(home) = std::env::var_os("POB2_TEST_CATALOG_HOME") {
        let path = std::path::Path::new(&home);
        source.check_catalog(path)?;
        let db = crate::catalog::require(path)?;
        for name in ["Greatsword", "Rough Greaves", "Iron Ring"] {
            let original = crate::catalog::pool(&db, name, None)?;
            assert_eq!(source.pool(name)?.len(), original.len());
            for a in &original {
                let m = source.modifier(name, &a.id)?;
                let max = original
                    .iter()
                    .filter(|b| b.family == a.family)
                    .map(|b| b.tier_index)
                    .max()
                    .unwrap();
                assert_eq!(m.tier, max - a.tier_index + 1);
                assert_eq!(m.groups, a.groups);
                assert_eq!(m.effect, a.effect);
            }
        }
    }
    Ok(())
}
#[test]
fn grouped_observations_and_identity() -> Result<()> {
    let raw = json!({"baseType":"Greatsword","identified":true,"ilvl":82,"rarity":"Magic","account":{"name":"PRIVATE_OVERRIDE"},"inventoryId":"Weapon",
       "properties":[{"name":"Quality","values":[["+15%",1]]}],"sockets":[{"type":"rune"}],
       "implicitMods":[{"description":"25% increased Melee Strike Range with this weapon"}],
       "explicitMods":[{"description":"77% increased Physical Damage\n+198 to Accuracy Rating","flags":{"fractured":true}},"27% increased Attack Speed"]});
    let item = read_item(&raw.to_string())?;
    assert_eq!(item.count(Side::Prefix), 1);
    assert_eq!(item.line("hybrid").unwrap().rolls, Some(vec![77., 198.]));
    assert_eq!(item.line("speed").unwrap().modifier.tier, 1);
    assert_eq!(item.quality, 15);
    assert_eq!(item.sockets, ["empty"]);
    assert!(item.fractured());
    assert!(!item.as_json()?.contains("PRIVATE_OVERRIDE"));
    let mut odd = raw.clone();
    odd["enchantMods"] = json!(["<tag>\n![link](anywhere)"]);
    let restricted = read_item(&odd.to_string())?;
    let cleaned = restricted.editor_json()?;
    assert!(!cleaned.contains("PRIVATE_OVERRIDE"));
    assert_eq!(read_item(&cleaned)?, restricted);
    let home = tempfile::tempdir()?;
    let r = analyze(
        home.path(),
        "Practice",
        &restricted,
        &Request::default(),
        &Cancel::default(),
    )?;
    assert!(!r.markdown().contains("<tag>") && !r.markdown().contains("![link]"));
    assert!(r.progress.next.is_none() && r.proof.status == Status::Incomplete);
    let mut bad = raw;
    bad["explicitMods"][0]["description"] =
        json!("77% increased Physical Damage\n+201 to Accuracy Rating");
    assert!(read_item(&bad.to_string()).is_err());
    let armour = read_item(example("boots"))?;
    assert_eq!(armour.line("fire").unwrap().modifier.tier, 6);
    let mut with = armour.clone();
    with.sockets.push("Desert Rune".into());
    let targets = Goals::boots(80);
    let mut fire = targets.targets[1].clone();
    assert_eq!(fire.value(&armour), Some(Interval::point(20.)));
    assert_eq!(fire.value(&with), Some(Interval::point(34.)));
    assert!(fire.met(&with));
    fire.total = false;
    assert!(!fire.met(&with));
    assert_eq!(targets.protected(&armour).len(), 2);
    assert_eq!(armour.sockets.len(), 0);
    Ok(())
}
#[test]
fn exact_rolls_restrictions_and_conflicts() -> Result<()> {
    let base = read_item(example("rare"))?;
    let mut g = Goal::minimum("life", 96.);
    assert!(g.met(&base));
    g.exact = true;
    assert!(g.met(&base));
    g.roll = Some(95.);
    assert!(!g.met(&base));
    let mut targets = Goals {
        targets: vec![g],
        ..Default::default()
    };
    assert_eq!(targets.conflicts(&base).len(), 1);
    targets.targets[0].preferred = true;
    assert!(targets.conflicts(&base).is_empty() && targets.met(&base));
    targets.free_prefixes = 2;
    assert!(!targets.conflicts(&base).is_empty());
    let mut bad: Value = serde_json::from_str(example("boots"))?;
    for (field, val) in [
        ("itemLevel", json!(0)),
        ("version", json!(2)),
        ("version", Value::Null),
        ("corrupted", json!(true)),
        ("identified", json!(false)),
        ("rarity", json!("Unique")),
        ("extra", json!(true)),
        ("prefixes", json!({"fire":20})),
        ("suffixes", json!({"fire":20,"FireResistance":"T6"})),
    ] {
        let mut v = bad.clone();
        v[field] = val;
        assert!(read_item(&v.to_string()).is_err(), "{field}");
    }
    bad.as_object_mut().unwrap().remove("prefixes");
    assert!(read_item(&bad.to_string()).is_err());
    for s in [
        "{}",
        r#"{"base":"Rough Greaves","base":"Greatsword"}"#,
        "{",
        &"1".repeat(65537),
    ] {
        assert!(read_item(s).is_err());
    }
    assert!(guard_json(r#"{"k":[[[[[[[[[[[[[0]]]]]]]]]]]]]}"#).is_err());
    assert!(read_item(example("ad-hoc")).is_ok());
    Ok(())
}
#[test]
fn other_equipment_and_read_only_loot() -> Result<()> {
    let text = "Item Class: Boots\nRarity: Rare\nStone Step\nRough Greaves\n--------\nItem Level: 73\n--------\n+96 to maximum Life\n+20 to maximum Mana\n+20% to Fire Resistance";
    let x = item_from_copy(text)?;
    assert_eq!(x.affixes.len(), 3);
    assert_eq!(x.line("life").unwrap().modifier.tier, 4);
    let ring = normal("Iron Ring", 76)?;
    assert_eq!(socket_limit(&ring), 0);
    assert!(
        library()
            .tier(&ring.base, "life", 1)?
            .effect
            .contains("120-139")
    );
    let mut raw: Value = serde_json::from_str(example("sword82"))?;
    raw["rarity"] = json!("Magic");
    raw["prefixes"] = json!({"hybrid":[76,200]});
    let hybrid = read_item(&raw.to_string())?;
    assert_eq!(hybrid.affixes.len(), 1);
    raw["prefixes"] = json!({"hybrid":[76,200.5]});
    assert!(read_item(&raw.to_string()).is_err());
    Ok(())
}

#[test]
fn minimum_level_and_exacts_follow_the_full_roll_ladder() -> Result<()> {
    let base = read_item(example("sword73"))?;
    let mut set = Goals {
        targets: vec![Goal::minimum("speed", 26.), Goal::minimum("crit", 58.5)],
        ..Default::default()
    };
    set.targets[1].exact = true;
    let results = set.eligibility(&base);
    assert_eq!(results[0].min_level, Some(77));
    assert!(!results[0].allowed);
    assert_eq!(results[1].min_level, None);
    assert!(!results[1].allowed);
    assert_eq!(set.conflicts(&base).len(), 2);
    set.targets[1].exact = false;
    assert!(set.eligibility(&base)[1].allowed);
    Ok(())
}

#[test]
fn implicit_weapon_sockets_follow_the_base() -> Result<()> {
    let hammer = normal("Kalguuran Forgehammer", 82)?;
    assert_eq!(socket_limit(&hammer), 3);
    assert_eq!(hammer.sockets, ["empty"; 3]);
    hammer.check_ready()?;
    let item = read_item(
        r#"{"base":"Kalguuran Forgehammer","rarity":"Normal","itemLevel":82,"socket":"none","prefixes":{},"suffixes":{}}"#,
    )?;
    assert!(item.check_ready().is_err());
    let from_ggg = read_item(
        r#"{"baseType":"Kalguuran Forgehammer","ilvl":82,"rarity":"Normal","identified":true,"sockets":[{"type":"rune"},{"type":"rune"},{"type":"rune"}],"implicitMods":["Has 3 Sockets"]}"#,
    )?;
    assert_eq!(from_ggg.sockets, hammer.sockets);
    from_ggg.check_ready()?;
    for name in ["Kalguuran Shortsword", "Runic Shortsword"] {
        let sword = normal(name, 82)?;
        assert_eq!(socket_limit(&sword), 2);
        assert!(sword.sockets.is_empty());
        sword.check_ready()?;
    }
    Ok(())
}
