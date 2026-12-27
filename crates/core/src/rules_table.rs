//! Conditions que les données publiques laissent sous forme de compteurs internes, ou omettent.
//!
//! La table relie chaque compteur au palier du marchand ; elle vient d'une comparaison, faite une
//! fois, entre les données et les fiches du wiki.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::game::{Quest, Requirement};

#[derive(Deserialize)]
struct Table {
    /// Compteur : palier de ses quêtes.
    counters: HashMap<String, u32>,
    quests: HashMap<String, Fix>,
}

#[derive(Deserialize)]
struct Fix {
    tier: Option<u32>,
    /// Pour un BEAR, puis pour un USEC.
    #[serde(default)]
    count: [u32; 2],
    #[serde(default)]
    requires: Vec<Link>,
    /// En français, puis en anglais.
    note: Option<[String; 2]>,
}

#[derive(Deserialize)]
struct Link {
    task: String,
    status: Vec<String>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/quest_rules.json")).expect("table embarquée")
});

/// Quêtes à finir chez le marchand, parmi celles d'un palier. Atteindre le palier suivant suffit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub tier: u32,
    /// Pour un BEAR, puis pour un USEC.
    count: [u32; 2],
}

impl Quota {
    pub fn new(tier: u32, count: u32) -> Self {
        Self {
            tier,
            count: [count; 2],
        }
    }

    /// Faction inconnue : le moins exigeant.
    pub fn count(self, faction: Option<&str>) -> u32 {
        let [bear, usec] = self.count;
        match faction {
            Some(f) if f.eq_ignore_ascii_case("BEAR") => bear,
            Some(f) if f.eq_ignore_ascii_case("USEC") => usec,
            _ => bear.min(usec),
        }
    }
}

/// Palier d'un compteur du jeu.
pub fn counter_tier(id: &str) -> Option<u32> {
    TABLE.counters.get(id).copied()
}

/// Ajoute ce que les données omettent, et range la quête dans un palier de son marchand.
pub fn complete(quest: &mut Quest) {
    if let Some(fix) = TABLE.quests.get(&quest.id) {
        if let (None, Some(tier)) = (quest.quota, fix.tier) {
            let count = fix.count;
            quest.quota = Some(Quota { tier, count });
        }
        for link in &fix.requires {
            if quest.requires.iter().all(|r| r.task != link.task) {
                quest.requires.push(Requirement {
                    task: link.task.clone(),
                    status: link.status.clone(),
                });
            }
        }
        quest.note.clone_from(&fix.note);
    }
    let own = |n: &&crate::game::TraderNeed| {
        n.trader == quest.trader && !n.reputation && n.compare == ">="
    };
    let level = quest.traders.iter().find(own).map(|n| n.value as u32);
    let free = quest.requires.is_empty() && quest.note.is_none() && quest.traders.is_empty();
    quest.tier = quest.quota.map(|q| q.tier).or(level).or(free.then_some(1));
}
