//! Contrôle des règles sur les vraies données : `profile <cache> <regular|pve>`.
//!
//! Compte les quêtes par état au départ, puis joue toute la progression de proche en proche : une
//! quête jamais atteinte signale une règle fausse, ou une donnée manquante.

use std::collections::BTreeMap;

use tmo_core::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, mode] = args.as_slice() else {
        return Err("usage : profile <cache> <regular|pve>".into());
    };
    let mode = if mode == "pve" {
        GameMode::Pve
    } else {
        GameMode::Regular
    };
    let data = load(&Client::default(), &Store::new(dir), mode, Lang::Fr)?;
    let quests = &data.game.quests;
    let show = |title: &str, profile: &Profile| {
        let rules = Rules::new(quests, profile, u64::MAX);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for quest in quests {
            *counts
                .entry(format!("{:?}", rules.status(quest)))
                .or_default() += 1;
        }
        println!("{title} : {counts:?}");
    };
    let mut profile = Profile::default();
    let rules = Rules::new(quests, &profile, u64::MAX);
    let alone = quests.iter().filter(|q| !rules.linked(q)).count();
    println!(
        "Sans prérequis, condition ni suite : {alone} sur {}",
        quests.len()
    );
    // Sans jamais passer au palier suivant, chaque compteur doit pouvoir être rempli.
    for level in 1..=4 {
        let mut profile = Profile {
            level: MAX_LEVEL,
            ..Profile::default()
        };
        for quest in quests {
            let trader = profile.traders.entry(quest.trader.clone()).or_default();
            (trader.level, trader.reputation) = (level, 1.0);
        }
        loop {
            let rules = Rules::new(quests, &profile, u64::MAX);
            let open = |q: &&Quest| matches!(rules.status(q), Status::Available | Status::Unsure);
            let Some(next) = quests.iter().find(open).map(|q| q.id.clone()) else {
                break;
            };
            profile.set_quest(&next, Some(QuestState::Done), 0);
        }
        let rules = Rules::new(quests, &profile, u64::MAX);
        let quota = |q: &&Quest| {
            let reasons = rules.reasons(q);
            q.tier == Some(level) && reasons.iter().any(|r| matches!(r, Reason::Quota { .. }))
        };
        let stuck: Vec<_> = quests.iter().filter(quota).map(|q| &q.name).collect();
        println!("Palier {level} : compteurs impossibles : {stuck:?}");
    }
    show("Niveau 1", &profile);
    profile.level = MAX_LEVEL;
    for quest in quests {
        let best = TraderRecord {
            level: 4,
            reputation: 1.0,
            ..TraderRecord::default()
        };
        profile.traders.insert(quest.trader.clone(), best);
    }
    show("Niveau maximal", &profile);
    loop {
        let rules = Rules::new(quests, &profile, u64::MAX);
        let open = |q: &&Quest| matches!(rules.status(q), Status::Available | Status::Unsure);
        // Une seule à la fois : la suivante peut être exclue par celle-ci.
        let Some(next) = quests.iter().find(open).map(|q| q.id.clone()) else {
            break;
        };
        profile.set_quest(&next, Some(QuestState::Done), 0);
    }
    show("Tout joué", &profile);
    let rules = Rules::new(quests, &profile, u64::MAX);
    for quest in quests.iter().filter(|q| rules.status(q) == Status::Locked) {
        println!(
            "  {} ({}) : {:?}",
            quest.name,
            quest.id,
            rules.reasons(quest)
        );
    }
    Ok(())
}
