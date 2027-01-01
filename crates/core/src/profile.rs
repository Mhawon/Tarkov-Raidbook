//! Progression du joueur, tenue par l'outil, et règles d'accès aux quêtes.
//!
//! Écrit d'après les données publiques de tarkov.dev. Le code de TarkovTracker est sous GPL : ne
//! rien en reprendre.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::chain::gather;
use crate::game::{GameData, Quest, Trader, TraderNeed};
use crate::quests::QuestView;
use crate::raid::Raid;
use crate::screen::same_name;
use crate::story::ChapterRecord;

pub const MAX_LEVEL: u32 = 79;

const DAY: u64 = 24 * 3600 * 1000;
/// Les gains de réputation plus vieux ne servent plus à rien.
const KEEP_GAINS: u64 = 30 * DAY;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuestState {
    Taken,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestRecord {
    pub state: QuestState,
    /// Depuis quand, en millisecondes ; 0 si inconnu.
    #[serde(default)]
    pub at: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectiveRecord {
    pub count: u32,
    pub complete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TraderRecord {
    pub level: u32,
    pub reputation: f64,
    /// Réputation calculée d'après les quêtes, pas relevée dans le jeu.
    pub estimated: bool,
}

impl Default for TraderRecord {
    fn default() -> Self {
        Self {
            level: 1,
            reputation: 0.0,
            estimated: false,
        }
    }
}

/// Réputation gagnée ou perdue chez un marchand.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Gain {
    pub at: u64,
    pub amount: f64,
}

/// Quête commencée, rendue ou échouée, d'après les journaux du jeu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestEvent {
    pub id: String,
    pub state: QuestState,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// L'utilisateur a choisi d'où partir (import ou zéro).
    pub ready: bool,
    pub level: u32,
    /// « USEC » ou « BEAR ».
    pub faction: Option<String>,
    pub quests: BTreeMap<String, QuestRecord>,
    pub objectives: BTreeMap<String, ObjectiveRecord>,
    pub traders: BTreeMap<String, TraderRecord>,
    /// Du plus ancien au plus récent, sur un mois.
    pub gains: BTreeMap<String, Vec<Gain>>,
    /// Objets déjà réunis, comptés à la main, par `Need::key`.
    pub owned: BTreeMap<String, u32>,
    /// Date du dernier événement pris dans les journaux : les précédents ne sont jamais rejoués,
    /// ils déferaient les corrections faites à la main.
    pub seen: u64,
    /// Quêtes terminées puis reprises dans le jeu ces derniers jours, et quand.
    pub retaken: Vec<(String, u64)>,
    /// Chapitres de l'histoire lus dans le jeu, par `Chapter::id`, ou par leur nom s'il est inconnu.
    pub story: BTreeMap<String, ChapterRecord>,
    /// Niveau de chaque construction de la planque.
    pub hideout: BTreeMap<String, u32>,
    /// Recettes du cercle des cultistes déjà faites, par `Ritual::key`.
    pub rituals: BTreeSet<String>,
    /// Parties jouées, de la plus ancienne à la plus récente.
    pub raids: Vec<Arc<Raid>>,
    /// Début de la dernière partie notée : les journaux plus anciens ont déjà été repris, et une
    /// partie retirée à la main ne revient pas.
    pub raids_since: u64,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            ready: false,
            level: 1,
            faction: None,
            quests: BTreeMap::new(),
            objectives: BTreeMap::new(),
            traders: BTreeMap::new(),
            gains: BTreeMap::new(),
            owned: BTreeMap::new(),
            seen: 0,
            retaken: Vec::new(),
            story: BTreeMap::new(),
            hideout: BTreeMap::new(),
            rituals: BTreeSet::new(),
            raids: Vec::new(),
            raids_since: 0,
        }
    }
}

impl Profile {
    /// Ajoute une partie. Les plus anciennes s'en vont, le fichier est relu à chaque lancement.
    pub fn add_raid(&mut self, raid: Raid) {
        self.raids_since = self.raids_since.max(raid.at);
        self.raids.push(Arc::new(raid));
        self.trim_raids();
    }

    fn trim_raids(&mut self) {
        const KEPT: usize = 1000;
        let extra = self.raids.len().saturating_sub(KEPT);
        self.raids.drain(..extra);
    }

    /// Parties retrouvées dans les journaux ; renvoie le nombre de nouvelles.
    pub fn add_past_raids(&mut self, past: Vec<Raid>) -> usize {
        /// Écart entre l'heure du journal et celle où l'outil l'a lu.
        const SLACK: u64 = 60_000;
        let read = self.raids_since;
        if read == 0 {
            // Première reprise : ce qui n'a rien de plus que les journaux en revient mieux daté.
            self.raids.retain(|r| {
                r.end.is_some() || r.exp.is_some() || r.kills.is_some() || !r.stats.is_empty()
            });
        }
        let mut added = 0;
        for raid in past.into_iter().filter(|r| r.at > read) {
            self.raids_since = self.raids_since.max(raid.at);
            let end = |r: &Raid| r.at + r.seconds * 1000;
            // Suivie en direct, peut-être depuis son milieu.
            let same = |r: &&mut Arc<Raid>| r.at < end(&raid) + SLACK && raid.at < end(r) + SLACK;
            if let Some(known) = self.raids.iter_mut().find(same) {
                if known.side.is_none() && raid.side.is_some() {
                    Arc::make_mut(known).side = raid.side;
                }
                continue;
            }
            self.raids.push(Arc::new(raid));
            added += 1;
        }
        self.raids.sort_by_key(|r| r.at);
        self.trim_raids();
        added
    }

    pub fn raid(&self, at: u64) -> Option<&Arc<Raid>> {
        self.raids.iter().rev().find(|r| r.at == at)
    }

    pub fn edit_raid(&mut self, at: u64) -> Option<&mut Raid> {
        let raid = self.raids.iter_mut().rev().find(|r| r.at == at);
        raid.map(Arc::make_mut)
    }

    /// Reporte ce qui était noté sur des quêtes provisoires ; `replaced` : ancien et nouvel
    /// identifiant. Le détail des objectifs n'a pas d'équivalent sûr.
    pub fn adopt(&mut self, replaced: &[(String, String)]) {
        for (old, new) in replaced {
            if let Some(record) = self.quests.remove(old) {
                self.quests.entry(new.clone()).or_insert(record);
            }
        }
    }

    pub fn holds_any(&self, replaced: &[(String, String)]) -> bool {
        replaced
            .iter()
            .any(|(old, _)| self.quests.contains_key(old))
    }

    pub fn state(&self, id: &str) -> Option<QuestState> {
        self.quests.get(id).map(|q| q.state)
    }

    fn done(&self, id: &str) -> bool {
        self.state(id) == Some(QuestState::Done)
    }

    pub fn set_quest(&mut self, id: &str, state: Option<QuestState>, at: u64) {
        match state {
            Some(state) => {
                let record = QuestRecord { state, at };
                self.quests.insert(id.to_owned(), record);
            }
            None => {
                self.quests.remove(id);
            }
        }
    }

    pub fn trader(&self, id: &str) -> TraderRecord {
        self.traders.get(id).copied().unwrap_or_default()
    }

    /// Applique ce qui est plus récent que la dernière lecture ; rend ce qui a changé.
    pub fn apply(&mut self, events: &[QuestEvent], game: &GameData) -> Vec<QuestEvent> {
        let seen = self.seen;
        let mut changed = Vec::new();
        for event in events.iter().filter(|e| e.at > seen) {
            self.seen = self.seen.max(event.at);
            let before = self.state(&event.id);
            if before != Some(event.state) {
                let again = (before, event.state) == (Some(QuestState::Done), QuestState::Taken);
                if again && game.quest(&event.id).is_some_and(|q| !q.restartable) {
                    self.note_retaken(&event.id, event.at);
                }
                self.set_quest(&event.id, Some(event.state), event.at);
                self.credit(&event.id, before, event.at, game);
                changed.push(event.clone());
            }
        }
        changed
    }

    /// Ajoute la réputation d'une quête qui vient d'être réussie, ou la retire si elle ne l'est
    /// plus. `before` est son état d'avant.
    pub fn credit(&mut self, id: &str, before: Option<QuestState>, at: u64, game: &GameData) {
        let sign = match (before == Some(QuestState::Done), self.done(id)) {
            (false, true) => 1.0,
            (true, false) => -1.0,
            _ => return,
        };
        let Some(quest) = game.quest(id) else { return };
        if sign > 0.0 {
            self.spend(quest);
        }
        for (trader, amount) in &quest.standing {
            let old = self.trader(trader);
            // Relevée dans le jeu depuis : une validation faite par erreur n'y a jamais compté.
            if sign < 0.0 && !old.estimated {
                continue;
            }
            let reputation = round(old.reputation + sign * amount);
            let mut new = TraderRecord {
                reputation,
                estimated: true,
                ..old
            };
            if let Some(trader) = game.trader(trader) {
                new.level = relevel(old.level, trader, self.level, old.reputation, reputation);
            }
            self.traders.insert(trader.clone(), new);
            let gains = self.gains.entry(trader.clone()).or_default();
            gains.retain(|g| g.at + KEEP_GAINS > at);
            let amount = sign * amount;
            gains.push(Gain { at, amount });
        }
    }

    /// Ajoute des chapitres lus dans le jeu ; les étapes qui n'ont pas été revues restent.
    pub fn add_story(&mut self, read: &BTreeMap<String, ChapterRecord>) {
        for (id, seen) in read {
            // Le même chapitre inconnu, lu une autre fois.
            let twin = self.story.keys().find(|k| same_name(k, id)).cloned();
            let record = self.story.entry(twin.unwrap_or_else(|| id.clone()));
            let record = record.or_default();
            record.name.clone_from(&seen.name);
            // Sinon un chapitre terminé redeviendrait en cours.
            if seen.sure {
                record.done = seen.done;
            }
            record.merge(&seen.steps);
        }
    }

    pub fn owned(&self, key: &str) -> u32 {
        self.owned.get(key).copied().unwrap_or(0)
    }

    pub fn set_owned(&mut self, key: &str, count: u32) {
        if count == 0 {
            self.owned.remove(key);
        } else {
            self.owned.insert(key.to_owned(), count);
        }
    }

    /// Retire des objets réunis ce que la quête a consommé.
    pub fn spend(&mut self, quest: &Quest) {
        let whole = QuestView {
            quest,
            status: Status::Taken,
            // Un objet à trouver seulement reste au joueur.
            objectives: (quest.objectives.iter())
                .filter(|o| o.kind != "findItem")
                .map(|o| (o, false))
                .collect(),
            elsewhere: Vec::new(),
        };
        for wanted in gather(&[whole], &Self::default()) {
            if wanted.need.used_up() {
                let key = wanted.key();
                self.set_owned(&key, self.owned(&key).saturating_sub(wanted.count));
            }
        }
    }

    /// Réputation gagnée chez un marchand depuis 24 heures.
    pub fn gained(&self, trader: &str, now: u64) -> f64 {
        let gains = self.gains.get(trader).into_iter().flatten();
        let recent = gains.filter(|g| g.at + DAY > now && g.at <= now);
        round(recent.map(|g| g.amount).sum())
    }

    /// Réputation relevée dans le jeu : le niveau du marchand s'en déduit.
    pub fn set_reputation(&mut self, trader: &str, reputation: f64, game: &GameData) {
        let mut record = self.trader(trader);
        record.reputation = reputation;
        record.estimated = false;
        if let Some(trader) = game.trader(trader) {
            record.level = trader.level(self.level, reputation);
        }
        self.traders.insert(trader.to_owned(), record);
    }

    /// Le niveau du joueur compte aussi pour celui des marchands.
    pub fn set_level(&mut self, level: u32, game: &GameData) {
        let old = std::mem::replace(&mut self.level, level);
        for trader in &game.traders {
            let mut record = self.trader(&trader.id);
            let before = trader.level(old, record.reputation);
            let after = trader.level(level, record.reputation);
            let new = follow(record.level, before, after);
            if new != record.level {
                record.level = new;
                self.traders.insert(trader.id.clone(), record);
            }
        }
    }

    /// Réputation inconnue : au moins celle des quêtes réussies. À faire après un import.
    pub fn estimate(&mut self, game: &GameData) {
        let mut sums: BTreeMap<&str, f64> = BTreeMap::new();
        for quest in game.quests.iter().filter(|q| self.done(&q.id)) {
            for (trader, amount) in &quest.standing {
                *sums.entry(trader).or_default() += amount;
            }
        }
        for (id, sum) in sums {
            let mut record = self.trader(id);
            let sum = round(sum);
            if record.reputation != 0.0 || sum == 0.0 {
                continue;
            }
            record.reputation = sum;
            record.estimated = true;
            if let Some(trader) = game.trader(id) {
                record.level = record.level.max(trader.level(self.level, sum));
            }
            self.traders.insert(id.to_owned(), record);
        }
    }
}

/// Le jeu affiche deux décimales ; une de plus évite de perdre les petits gains.
fn round(reputation: f64) -> f64 {
    (reputation * 1000.0).round() / 1000.0
}

fn relevel(level: u32, trader: &Trader, player: u32, before: f64, after: f64) -> u32 {
    follow(
        level,
        trader.level(player, before),
        trader.level(player, after),
    )
}

/// Un niveau réglé à la main ne bouge que si le calcul le dépasse.
fn follow(level: u32, before: u32, after: u32) -> u32 {
    if before == after {
        level
    } else if level == before {
        after
    } else if after > before {
        level.max(after)
    } else {
        level
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Acceptée dans le jeu.
    Taken,
    /// Conditions remplies.
    Available,
    /// Conditions connues remplies, mais une autre ne peut pas être vérifiée.
    Unsure,
    Locked,
    Done,
    Failed,
}

/// Ce qui empêche de prendre une quête.
#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    Level(u32),
    /// Quête à avoir dans un de ces états : « complete », « active » ou « failed ».
    Quest(String, Vec<String>),
    Trader(TraderNeed),
    /// Quêtes d'un palier à finir chez un marchand : palier, nombre demandé, nombre fait.
    Quota {
        trader: String,
        tier: u32,
        count: u32,
        done: u32,
    },
    /// Marchand à débloquer par cette quête.
    TraderClosed(String),
    /// Encore ce nombre de millisecondes.
    Wait(u64),
}

/// Condition d'une quête, remplie ou non, hors quêtes prérequises.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub reason: Reason,
    pub met: bool,
}

/// Un profil confronté au catalogue des quêtes.
pub struct Rules<'a> {
    pub profile: &'a Profile,
    quests: HashMap<&'a str, &'a Quest>,
    /// Marchands à débloquer, et la quête qui le fait.
    closed: HashMap<&'a str, &'a str>,
    /// Quêtes réussies par marchand et palier.
    finished: HashMap<(&'a str, u32), u32>,
    /// Quêtes dont une autre dépend.
    followed: HashSet<&'a str>,
    now: u64,
}

impl<'a> Rules<'a> {
    pub fn new(quests: &'a [Quest], profile: &'a Profile, now: u64) -> Self {
        let mut closed = HashMap::new();
        for quest in quests {
            for trader in &quest.unlocks {
                closed.insert(trader.as_str(), quest.id.as_str());
            }
        }
        // Une quête déjà prise chez un marchand prouve qu'il est ouvert.
        for quest in quests {
            if profile.quests.contains_key(&quest.id) {
                closed.remove(quest.trader.as_str());
            }
        }
        closed.retain(|_, quest| !profile.done(quest));
        let mut finished = HashMap::new();
        for quest in quests.iter().filter(|q| profile.done(&q.id)) {
            if let Some(tier) = quest.tier {
                *finished.entry((quest.trader.as_str(), tier)).or_default() += 1;
            }
        }
        let faction = profile.faction.as_deref();
        let mine = quests.iter().filter(|q| q.suits(faction));
        let followed = mine.flat_map(|q| q.requires.iter().map(|r| r.task.as_str()));
        Self {
            profile,
            quests: quests.iter().map(|q| (q.id.as_str(), q)).collect(),
            closed,
            finished,
            followed: followed.collect(),
            now,
        }
    }

    pub fn quest(&self, id: &str) -> Option<&'a Quest> {
        self.quests.get(id).copied()
    }

    /// Nom d'une quête, ou son identifiant si elle n'est plus au catalogue.
    pub fn name<'s>(&'s self, id: &'s str) -> &'s str {
        self.quests.get(id).map_or(id, |q| &q.name)
    }

    /// Quête faite qui exclut celle-ci.
    pub fn excluded_by(&self, quest: &'a Quest) -> Option<&'a str> {
        let mut others = quest.excluded_by.iter().map(String::as_str);
        others.find(|id| self.profile.done(id))
    }

    /// État enregistré, ou « échouée » si une autre quête l'exclut : rien n'est écrit, donc
    /// rouvrir l'autre suffit à la rendre.
    fn state(&self, id: &str) -> Option<QuestState> {
        let state = self.profile.state(id);
        let excluded = || {
            let quest = self.quests.get(id);
            quest.is_some_and(|quest| self.excluded_by(quest).is_some())
        };
        if state != Some(QuestState::Done) && excluded() {
            return Some(QuestState::Failed);
        }
        state
    }

    fn meets(&self, id: &str, wanted: &str) -> bool {
        let state = self.state(id);
        match wanted {
            "complete" => state == Some(QuestState::Done),
            "failed" => state == Some(QuestState::Failed),
            "active" => matches!(state, Some(QuestState::Taken | QuestState::Done)),
            _ => false,
        }
    }

    /// Niveaux et nombres de quêtes exigés, remplis ou non.
    pub fn conditions(&self, quest: &Quest) -> Vec<Condition> {
        let mut all = Vec::new();
        if quest.level > 1 {
            all.push(Condition {
                reason: Reason::Level(quest.level),
                met: self.profile.level >= quest.level,
            });
        }
        for need in &quest.traders {
            all.push(Condition {
                reason: Reason::Trader(need.clone()),
                met: need.met(self.profile.trader(&need.trader)),
            });
        }
        if let Some(quota) = quest.quota {
            let level = self.profile.trader(&quest.trader).level;
            let count = quota.count(self.profile.faction.as_deref());
            let done = self.finished(&quest.trader, quota.tier);
            if quota.tier > 1 && (count == 0 || level < quota.tier) {
                let need = TraderNeed {
                    trader: quest.trader.clone(),
                    reputation: false,
                    compare: ">=".to_owned(),
                    value: f64::from(quota.tier),
                };
                let met = level >= quota.tier;
                let reason = Reason::Trader(need);
                all.push(Condition { reason, met });
            }
            if count > 0 {
                let reason = Reason::Quota {
                    trader: quest.trader.clone(),
                    tier: quota.tier,
                    count,
                    done,
                };
                let met = done >= count || level > quota.tier;
                all.push(Condition { reason, met });
            }
        }
        all
    }

    /// Quêtes réussies chez un marchand, à un palier.
    pub fn finished(&self, trader: &str, tier: u32) -> u32 {
        self.finished.get(&(trader, tier)).copied().unwrap_or(0)
    }

    /// Un prérequis, une condition ou une suite : l'arbre a quelque chose à montrer.
    pub fn linked(&self, quest: &Quest) -> bool {
        !quest.requires.is_empty()
            || quest.note.is_some()
            || self.followed.contains(quest.id.as_str())
            || self.closed.contains_key(quest.trader.as_str())
            || !self.conditions(quest).is_empty()
    }

    /// L'autre faction n'a pas cette quête : elle ne peut pas la bloquer.
    fn possible(&self, id: &str) -> bool {
        let quest = self.quests.get(id);
        quest.is_some_and(|q| q.suits(self.profile.faction.as_deref()))
    }

    pub fn reasons(&self, quest: &Quest) -> Vec<Reason> {
        let conditions = self.conditions(quest).into_iter();
        let mut reasons: Vec<_> = conditions.filter(|c| !c.met).map(|c| c.reason).collect();
        if let Some(opener) = self.closed.get(quest.trader.as_str())
            && *opener != quest.id
        {
            reasons.push(Reason::TraderClosed((*opener).to_owned()));
        }
        let mut last = 0;
        for need in &quest.requires {
            // Quête retirée du catalogue : traitée par `status`.
            if !self.possible(&need.task) {
                continue;
            }
            if need
                .status
                .iter()
                .any(|wanted| self.meets(&need.task, wanted))
            {
                last = last.max(self.profile.quests.get(&need.task).map_or(0, |q| q.at));
            } else {
                let reason = Reason::Quest(need.task.clone(), need.status.clone());
                reasons.push(reason);
            }
        }
        let end = last + quest.delay * 1000;
        if quest.delay > 0 && last > 0 && end > self.now {
            reasons.push(Reason::Wait(end - self.now));
        }
        reasons
    }

    pub fn status(&self, quest: &Quest) -> Status {
        match self.state(&quest.id) {
            Some(QuestState::Taken) => return Status::Taken,
            Some(QuestState::Done) => return Status::Done,
            Some(QuestState::Failed) => return Status::Failed,
            None => {}
        }
        let known = |id: &str| self.quests.contains_key(id);
        if !self.reasons(quest).is_empty() {
            Status::Locked
        } else if quest.uncertain
            || quest.note.is_some()
            || quest.requires.iter().any(|r| !known(&r.task))
        {
            Status::Unsure
        } else {
            Status::Available
        }
    }

    /// Ce qui est forcément vrai si cette quête est prise. Un prérequis « réussie ou échouée » ne
    /// dit pas lequel : laissé de côté.
    pub fn implied(&self, id: &str) -> Vec<(String, QuestState)> {
        let mut found = HashMap::new();
        let mut order = Vec::new();
        let mut left = vec![id];
        let mut visited = HashSet::new();
        while let Some(id) = left.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(quest) = self.quests.get(id) else {
                continue;
            };
            for need in &quest.requires {
                let has = |wanted: &str| need.status.iter().any(|s| s == wanted);
                let state = match (has("complete"), has("active"), has("failed")) {
                    (true, false, false) => QuestState::Done,
                    (_, true, false) => QuestState::Taken,
                    _ => continue,
                };
                if !self.possible(&need.task) {
                    continue;
                }
                let current = self.state(&need.task);
                let already = match state {
                    QuestState::Taken => current.is_some(),
                    _ => matches!(current, Some(QuestState::Done | QuestState::Failed)),
                };
                left.push(&need.task);
                if already {
                    continue;
                }
                let entry = found.entry(need.task.clone()).or_insert_with(|| {
                    order.push(need.task.clone());
                    state
                });
                if state == QuestState::Done {
                    *entry = state;
                }
            }
        }
        order
            .into_iter()
            .map(|id| (id.clone(), found[&id]))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisional_quests_become_real() {
        let mut profile = Profile::default();
        profile.set_quest("raidbook-a", Some(QuestState::Done), 5);
        let replaced = [("raidbook-a".to_owned(), "real".to_owned())];
        assert!(profile.holds_any(&replaced));
        profile.adopt(&replaced);
        assert!(!profile.holds_any(&replaced));
        assert_eq!(profile.state("real"), Some(QuestState::Done));
    }
    use crate::Quota;
    use crate::game::Requirement;

    use QuestState::{Done, Taken};

    fn quest(id: &str, requires: &[(&str, &[&str])]) -> Quest {
        let requires = requires.iter().map(|(task, status)| Requirement {
            task: (*task).into(),
            status: status.iter().map(|s| (*s).to_owned()).collect(),
        });
        Quest {
            id: id.into(),
            name: id.into(),
            trader: "t".into(),
            faction: "Any".into(),
            requires: requires.collect(),
            ..Quest::default()
        }
    }

    #[test]
    fn past_raids_come_once() {
        let raid = |at: u64, minutes: u64| Raid {
            at: at * 60_000,
            seconds: minutes * 60,
            ..Raid::default()
        };
        let mut profile = Profile::default();
        // Suivie en direct depuis son milieu, sans le camp.
        let mut live = raid(110, 20);
        live.end = Some(crate::raid::End::Survived);
        profile.raids.push(Arc::new(live));
        // Fausse partie notée par une version d'essai.
        profile.raids.push(Arc::new(raid(500, 0)));
        let past = |more: &[Raid]| {
            let mut all = vec![raid(10, 30), raid(100, 30), raid(140, 5)];
            all[1].side = Some(crate::raid::Side::Scav);
            all.extend_from_slice(more);
            all
        };
        assert_eq!(profile.add_past_raids(past(&[])), 2);
        let starts = |p: &Profile| p.raids.iter().map(|r| r.at / 60_000).collect::<Vec<_>>();
        assert_eq!(starts(&profile), [10, 110, 140]);
        assert!(profile.raids[1].side.is_some());
        // Retirée à la main, elle ne revient pas.
        profile.raids.remove(0);
        assert_eq!(profile.add_past_raids(past(&[raid(200, 9)])), 1);
        assert_eq!(starts(&profile), [110, 140, 200]);
    }

    fn profile(quests: &[(&str, QuestState)]) -> Profile {
        let mut profile = Profile::default();
        for (id, state) in quests {
            profile.set_quest(id, Some(*state), 1000);
        }
        profile
    }

    fn status(quests: &[Quest], profile: &Profile, id: &str) -> Status {
        let quest = quests.iter().find(|q| q.id == id).unwrap();
        Rules::new(quests, profile, 5000).status(quest)
    }

    fn game(quests: &[Quest]) -> GameData {
        let level = |level, player, reputation| crate::game::TraderLevel {
            level,
            player,
            reputation,
        };
        GameData {
            maps: vec![],
            quests: quests.to_vec(),
            traders: vec![Trader {
                id: "t".into(),
                levels: vec![level(1, 0, 0.0), level(2, 6, 0.2), level(3, 21, 0.5)],
            }],
            stations: vec![],
            skipped: 0,
            replaced: Vec::new(),
        }
    }

    #[test]
    fn reputation_follows_quests_and_gives_the_trader_level() {
        let mut quests = vec![quest("a", &[]), quest("b", &[])];
        quests[0].standing = vec![("t".into(), 0.1)];
        quests[1].standing = vec![("t".into(), 0.1)];
        let game = game(&quests);
        let mut p = profile(&[]);
        p.set_level(10, &game);
        let now = 100 * DAY;
        p.apply(
            &[event("a", Done, now - 2 * DAY), event("b", Done, now)],
            &game,
        );
        let trader = p.trader("t");
        assert_eq!((trader.level, trader.reputation), (2, 0.2));
        assert!(trader.estimated);
        assert_eq!(p.gained("t", now), 0.1);
        // Rouverte : la réputation repart avec elle.
        p.set_quest("b", Some(Taken), now);
        p.credit("b", Some(Done), now, &game);
        assert_eq!((p.trader("t").level, p.trader("t").reputation), (1, 0.1));
        assert_eq!(p.gained("t", now), 0.0);
        // Relevée dans le jeu : c'est elle qui compte.
        p.set_reputation("t", 0.6, &game);
        assert_eq!(p.trader("t").level, 2);
        p.set_level(21, &game);
        assert_eq!(p.trader("t").level, 3);
        assert!(!p.trader("t").estimated);
        // Annuler une quête ne touche pas à une valeur relevée.
        p.set_quest("a", None, now);
        p.credit("a", Some(Done), now, &game);
        assert_eq!(p.trader("t").reputation, 0.6);
    }

    #[test]
    fn unknown_reputation_is_estimated_without_lowering_a_level() {
        let mut quests = vec![quest("a", &[])];
        quests[0].standing = vec![("t".into(), 0.3)];
        let game = game(&quests);
        let mut p = profile(&[("a", Done)]);
        let record = TraderRecord {
            level: 3,
            ..TraderRecord::default()
        };
        p.traders.insert("t".into(), record);
        p.estimate(&game);
        assert_eq!((p.trader("t").level, p.trader("t").reputation), (3, 0.3));
        p.set_reputation("t", 0.1, &game);
        p.estimate(&game);
        assert_eq!(p.trader("t").reputation, 0.1);
    }

    fn event(id: &str, state: QuestState, at: u64) -> QuestEvent {
        QuestEvent {
            id: id.into(),
            state,
            at,
        }
    }

    #[test]
    fn chains_and_levels() {
        let mut quests = vec![
            quest("a", &[]),
            quest("b", &[("a", &["complete"])]),
            quest("c", &[("b", &["active"])]),
        ];
        quests[1].level = 5;
        let mut p = profile(&[]);
        assert_eq!(status(&quests, &p, "a"), Status::Available);
        assert_eq!(status(&quests, &p, "b"), Status::Locked);
        p.set_quest("a", Some(Done), 1);
        let reasons = Rules::new(&quests, &p, 0).reasons(&quests[1]);
        assert_eq!(reasons, [Reason::Level(5)]);
        p.level = 5;
        assert_eq!(status(&quests, &p, "b"), Status::Available);
        // « active » : il faut l'avoir prise, pas seulement pouvoir la prendre.
        assert_eq!(status(&quests, &p, "c"), Status::Locked);
        p.set_quest("b", Some(Taken), 1);
        assert_eq!(status(&quests, &p, "c"), Status::Available);
    }

    #[test]
    fn exclusions_follow_the_other_quest() {
        let mut quests = vec![
            quest("x", &[]),
            quest("y", &[]),
            quest("z", &[("y", &["failed"])]),
        ];
        quests[0].excluded_by = vec!["y".into()];
        quests[1].excluded_by = vec!["x".into()];
        let mut p = profile(&[("y", Taken), ("x", Done)]);
        assert_eq!(status(&quests, &p, "y"), Status::Failed);
        assert_eq!(status(&quests, &p, "z"), Status::Available);
        // Rouvrir x rend y telle qu'elle était.
        p.set_quest("x", None, 0);
        assert_eq!(status(&quests, &p, "y"), Status::Taken);
        assert_eq!(status(&quests, &p, "z"), Status::Locked);
    }

    #[test]
    fn traders_delays_and_unknown_conditions() {
        let mut quests = vec![quest("a", &[]), quest("b", &[("a", &["complete"])])];
        quests[1].delay = 6;
        let mut p = profile(&[("a", Done)]);
        // Finie à 1 s, il est 5 s, 6 s d'attente.
        let reasons = Rules::new(&quests, &p, 5000).reasons(&quests[1]);
        assert_eq!(reasons, [Reason::Wait(2000)]);
        assert!(Rules::new(&quests, &p, 7000).reasons(&quests[1]).is_empty());
        // Date inconnue : ne bloque pas.
        p.set_quest("a", Some(Done), 0);
        assert_eq!(status(&quests, &p, "b"), Status::Available);

        quests[1].uncertain = true;
        assert_eq!(status(&quests, &p, "b"), Status::Unsure);
        quests[1].uncertain = false;
        quests[1].requires[0].task = "retirée".into();
        assert_eq!(status(&quests, &p, "b"), Status::Unsure);

        let need = |reputation, compare: &str, value| TraderNeed {
            trader: "t".into(),
            reputation,
            compare: compare.into(),
            value,
        };
        quests[0].traders = vec![need(false, ">=", 2.0), need(true, "<", 0.5)];
        p = profile(&[]);
        assert_eq!(status(&quests, &p, "a"), Status::Locked);
        let trader = TraderRecord {
            level: 2,
            reputation: 0.4,
            ..TraderRecord::default()
        };
        p.traders.insert("t".into(), trader);
        assert_eq!(status(&quests, &p, "a"), Status::Available);
    }

    #[test]
    fn a_trader_is_opened_by_a_quest() {
        let mut quests = vec![quest("intro", &[]), quest("j1", &[]), quest("j2", &[])];
        quests[0].unlocks = vec!["jaeger".into()];
        quests[1].trader = "jaeger".into();
        quests[2].trader = "jaeger".into();
        assert_eq!(status(&quests, &profile(&[]), "j1"), Status::Locked);
        let opened = profile(&[("intro", Done)]);
        assert_eq!(status(&quests, &opened, "j1"), Status::Available);
        // Une autre de ses quêtes est déjà prise : il est forcément ouvert.
        let proved = profile(&[("j2", Taken)]);
        assert_eq!(status(&quests, &proved, "j1"), Status::Available);
    }

    #[test]
    fn implied_prerequisites() {
        let quests = vec![
            quest("a", &[]),
            quest("b", &[("a", &["complete"])]),
            quest("c", &[("a", &["active"]), ("e", &["complete", "failed"])]),
            quest("d", &[("b", &["complete"]), ("c", &["active"])]),
            quest("e", &[("d", &["complete"])]),
        ];
        let p = profile(&[]);
        let mut found = Rules::new(&quests, &p, 0).implied("d");
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let wanted = [("a", Done), ("b", Done), ("c", Taken)];
        assert_eq!(found, wanted.map(|(id, state)| (id.to_owned(), state)));
        let p = profile(&[("b", Done), ("c", Taken), ("a", Done)]);
        assert!(Rules::new(&quests, &p, 0).implied("d").is_empty());
    }

    #[test]
    fn old_events_never_undo_a_correction() {
        let mut p = profile(&[]);
        let events = [event("a", Taken, 10), event("a", Done, 20)];
        assert_eq!(p.apply(&events, &game(&[])).len(), 2);
        p.set_quest("a", Some(Taken), 30);
        assert!(p.apply(&events, &game(&[])).is_empty());
        assert_eq!(p.state("a"), Some(Taken));
        // Deux événements à la même date comptent tous les deux.
        assert_eq!(
            p.apply(&[event("a", Done, 40), event("b", Taken, 40)], &game(&[]))
                .len(),
            2
        );
    }

    #[test]
    fn a_reset_seen_while_playing_is_noticed() {
        let quests = [quest("a", &[]), quest("b", &[])];
        let mut p = profile(&[("a", Done), ("b", Done)]);
        p.apply(&[event("a", Taken, 10)], &game(&quests));
        assert!(!p.looks_reset());
        p.apply(&[event("b", Taken, 20)], &game(&quests));
        assert!(p.looks_reset());
    }

    #[test]
    fn a_quota_opens_with_quests_or_the_next_level() {
        let quest = |id: &str, quota| Quest {
            id: id.to_owned(),
            trader: "t".to_owned(),
            faction: "Any".to_owned(),
            tier: Some(1),
            quota,
            ..Quest::default()
        };
        let quests = [
            quest("a", None),
            quest("b", None),
            quest("c", Some(Quota::new(1, 2))),
        ];
        let status = |p: &Profile| Rules::new(&quests, p, 0).status(&quests[2]);
        let mut p = Profile::default();
        p.set_quest("a", Some(QuestState::Done), 1);
        assert_eq!(status(&p), Status::Locked);
        let rules = Rules::new(&quests, &p, 0);
        let reason = Reason::Quota {
            trader: "t".to_owned(),
            tier: 1,
            count: 2,
            done: 1,
        };
        assert_eq!(rules.reasons(&quests[2]), [reason]);
        assert!(rules.linked(&quests[2]) && !rules.linked(&quests[0]));
        let mut next = p.clone();
        next.traders.entry("t".to_owned()).or_default().level = 2;
        assert_eq!(status(&next), Status::Available);
        p.set_quest("b", Some(QuestState::Done), 1);
        assert_eq!(status(&p), Status::Available);
    }

    #[test]
    fn the_other_faction_does_not_block() {
        let quest = |id: &str, faction: &str, requires: &[&str]| Quest {
            id: id.to_owned(),
            faction: faction.to_owned(),
            requires: requires
                .iter()
                .map(|task| Requirement {
                    task: (*task).to_owned(),
                    status: vec!["complete".to_owned()],
                })
                .collect(),
            ..Quest::default()
        };
        let quests = [
            quest("b", "BEAR", &[]),
            quest("u", "USEC", &[]),
            quest("c", "Any", &["b", "u"]),
        ];
        let mut p = Profile {
            faction: Some("BEAR".to_owned()),
            ..Profile::default()
        };
        assert_eq!(
            Rules::new(&quests, &p, 0).status(&quests[2]),
            Status::Locked
        );
        p.set_quest("b", Some(QuestState::Done), 1);
        assert_eq!(
            Rules::new(&quests, &p, 0).status(&quests[2]),
            Status::Available
        );
    }
}
