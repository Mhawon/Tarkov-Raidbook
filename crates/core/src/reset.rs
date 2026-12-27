//! Remises à zéro de la progression (wipe, prestige), retrouvées dans les journaux du jeu.
//!
//! Le jeu n'écrit rien de tel. La preuve vient des quêtes : reprendre une quête déjà rendue, ou
//! dont une suite a déjà été prise, est impossible sans repartir de zéro.

use std::collections::{HashMap, HashSet};

use crate::game::Quest;
use crate::profile::{Profile, QuestEvent, QuestState, Rules};

/// Une quête rendue puis reprise suffit. Une suite déjà prise peut venir d'un arbre des quêtes
/// changé par une mise à jour du jeu : il en faut deux.
const PROOF: u32 = 2;
/// Au-delà, une quête sans prérequis peut aussi bien être la dernière d'avant.
const START_LEVEL: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reset {
    /// Premier événement de la nouvelle progression.
    pub at: u64,
    /// La quête qui ouvre le prestige venait d'être rendue.
    pub prestige: bool,
    /// Trouvée d'après le niveau du joueur, qui ne baisse jamais autrement.
    pub level: bool,
}

/// Dernière remise à zéro visible dans ces événements, donnés du plus ancien au plus récent.
pub fn last_reset(events: &[QuestEvent], quests: &[Quest]) -> Option<Reset> {
    let known: HashMap<&str, &Quest> = quests.iter().map(|q| (q.id.as_str(), q)).collect();
    let events: Vec<_> = events
        .iter()
        .filter(|e| known.contains_key(e.id.as_str()))
        .collect();
    let blank = Profile::default();
    let rules = Rules::new(quests, &blank, 0);
    let mut before: HashMap<&str, Vec<String>> = HashMap::new();
    let mut life = Life::default();
    let mut start = None;
    for i in 0..events.len() {
        let proofs = |event: &QuestEvent| life.proofs(event, known[event.id.as_str()]);
        if proofs(events[i]) > 0 {
            let mut seen = HashSet::new();
            let taken = events[i..].iter().filter(|e| e.state == QuestState::Taken);
            let distinct = taken.filter(|e| seen.insert(e.id.as_str()));
            if distinct.map(|e| proofs(e)).sum::<u32>() >= PROOF {
                let first = rewind(&events, i, start.unwrap_or(0), &known);
                start = Some(first);
                life = Life::default();
                for event in &events[first..i] {
                    life.add(event, &rules, &mut before);
                }
            }
        }
        life.add(events[i], &rules, &mut before);
    }
    let start = start?;
    let prestige = |e: &&QuestEvent| {
        let wiki = known[e.id.as_str()].wiki.as_deref().unwrap_or_default();
        e.state == QuestState::Done && wiki.contains("New_Beginning")
    };
    Some(Reset {
        level: false,
        at: events[start].at,
        prestige: events[..start].iter().rev().take(5).any(prestige),
    })
}

/// Ce qui est acquis depuis la dernière remise à zéro.
#[derive(Default)]
struct Life {
    done: HashSet<String>,
    /// Forcément rendues : une de leurs suites a été prise.
    implied: HashSet<String>,
}

impl Life {
    fn proofs(&self, event: &QuestEvent, quest: &Quest) -> u32 {
        if event.state != QuestState::Taken || quest.restartable {
            0
        } else if self.done.contains(&event.id) {
            PROOF
        } else {
            // Une nouvelle progression commence par des quêtes de bas niveau.
            (quest.level <= START_LEVEL && self.implied.contains(&event.id)).into()
        }
    }

    fn add<'e>(
        &mut self,
        event: &'e QuestEvent,
        rules: &Rules,
        before: &mut HashMap<&'e str, Vec<String>>,
    ) {
        if event.state == QuestState::Done {
            self.done.insert(event.id.clone());
        }
        let before = before.entry(&event.id).or_insert_with(|| {
            let implied = rules.implied(&event.id).into_iter();
            let done = implied.filter(|(_, state)| *state == QuestState::Done);
            done.map(|(id, _)| id).collect()
        });
        self.implied.extend(before.iter().cloned());
    }
}

/// La première quête reprise n'est pas toujours la première prise : remonte tant que ce qui
/// précède peut appartenir à un personnage neuf.
fn rewind(
    events: &[&QuestEvent],
    proof: usize,
    floor: usize,
    known: &HashMap<&str, &Quest>,
) -> usize {
    let fresh = |slice: &[&QuestEvent]| {
        let (mut taken, mut done) = (HashSet::new(), HashSet::new());
        let fresh = slice.iter().all(|event| {
            let quest = known[event.id.as_str()];
            match event.state {
                QuestState::Taken => {
                    taken.insert(event.id.as_str());
                    quest.level <= START_LEVEL
                        && quest.requires.iter().all(|r| {
                            !r.status.iter().any(|s| s == "complete")
                                || done.contains(r.task.as_str())
                        })
                }
                // Rendue sans avoir été prise ici : elle l'a été avant.
                state => {
                    if state == QuestState::Done {
                        done.insert(event.id.as_str());
                    }
                    taken.contains(event.id.as_str())
                }
            }
        });
        // Sa propre fin d'avant n'en fait pas partie.
        fresh && !done.contains(events[proof].id.as_str())
    };
    // Une quête rendue ne vaut qu'avec sa prise, plus haut : un échec n'arrête pas la remontée.
    const REACH: usize = 40;
    let first = floor.max(proof.saturating_sub(REACH));
    (first..proof)
        .find(|from| fresh(&events[*from..proof]))
        .unwrap_or(proof)
}

impl Profile {
    /// Ce profil contient-il des quêtes d'avant cette remise à zéro ?
    pub fn older_than(&self, reset: Reset) -> bool {
        self.quests.values().any(|q| self.is_old(q.at, reset))
    }

    /// Une quête lue à l'écran ou saisie à la main n'a pas de date : elle est d'avant si ce profil
    /// a connu l'ancienne progression.
    fn is_old(&self, at: u64, reset: Reset) -> bool {
        match at {
            0 => reset.level || !self.retaken.is_empty(),
            at => at < reset.at,
        }
    }

    /// Ne garde que ce qui date de la nouvelle progression. Les objectifs, les objets et les
    /// marchands n'ont pas de date : ils repartent de zéro, comme dans le jeu.
    pub fn restart(&self, reset: Reset) -> Self {
        let mut quests = self.quests.clone();
        quests.retain(|_, q| !self.is_old(q.at, reset));
        Self {
            ready: self.ready,
            faction: self.faction.clone(),
            seen: self.seen,
            quests,
            ..Self::default()
        }
    }

    /// Note une quête terminée qui vient d'être reprise dans le jeu.
    pub(crate) fn note_retaken(&mut self, id: &str, at: u64) {
        const WINDOW: u64 = 7 * 24 * 3600 * 1000;
        self.retaken
            .retain(|(old, since)| old != id && since + WINDOW > at);
        self.retaken.push((id.to_owned(), at));
    }

    /// Complète les journaux avec les quêtes reprises que ce profil savait terminées : ceux d'avant
    /// la remise à zéro ont pu être effacés.
    pub fn with_retaken(&self, events: &[QuestEvent]) -> Vec<QuestEvent> {
        let mut all = events.to_vec();
        for (id, at) in &self.retaken {
            let done = |e: &QuestEvent| e.id == *id && e.state == QuestState::Done && e.at < *at;
            if !events.iter().any(done) {
                let (id, state) = (id.clone(), QuestState::Done);
                all.push(QuestEvent { id, state, at: 0 });
            }
        }
        all.sort_by_key(|e| e.at);
        all
    }

    /// Plusieurs quêtes terminées ont été reprises : la progression a sans doute été remise à
    /// zéro. Une seule peut être une erreur de saisie, corrigée par le jeu.
    pub fn looks_reset(&self) -> bool {
        self.retaken.len() >= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Requirement;

    use QuestState::{Done, Failed, Taken};

    fn quest(id: &str, after: &[&str], level: u32) -> Quest {
        let requires = after.iter().map(|task| Requirement {
            task: (*task).into(),
            status: vec!["complete".into()],
        });
        Quest {
            id: id.into(),
            faction: "Any".into(),
            level,
            requires: requires.collect(),
            ..Quest::default()
        }
    }

    /// a → b → c → d, et deux quêtes seules : e au début, z à haut niveau.
    fn quests() -> Vec<Quest> {
        let mut prestige = quest("p", &[], 25);
        prestige.wiki = Some("https://x/wiki/New_Beginning_(Prestige_1)".into());
        vec![
            quest("a", &[], 1),
            quest("b", &["a"], 2),
            quest("c", &["b"], 5),
            quest("d", &["c"], 20),
            quest("e", &[], 2),
            quest("z", &[], 40),
            prestige,
        ]
    }

    fn events(list: &[(&str, QuestState)]) -> Vec<QuestEvent> {
        let event = |(i, (id, state)): (usize, &(&str, QuestState))| QuestEvent {
            id: (*id).into(),
            state: *state,
            at: (i as u64 + 1) * 10,
        };
        list.iter().enumerate().map(event).collect()
    }

    fn at(list: &[(&str, QuestState)]) -> Option<u64> {
        last_reset(&events(list), &quests()).map(|r| r.at)
    }

    #[test]
    fn a_normal_progress_has_no_reset() {
        assert_eq!(at(&[]), None);
        let normal = [
            ("a", Taken),
            ("a", Done),
            ("b", Taken),
            ("e", Taken),
            ("b", Failed),
            ("b", Taken),
            ("b", Done),
            ("c", Taken),
            ("d", Taken),
        ];
        assert_eq!(at(&normal), None);
        // Une seule quête d'avant reprise : l'arbre a pu changer.
        assert_eq!(at(&[("d", Taken), ("c", Taken)]), None);
        // Deux quêtes de haut niveau dans un ordre inattendu non plus.
        let mut quests = quests();
        quests.push(quest("f", &["d"], 30));
        quests[2].level = 15;
        let list = events(&[("f", Taken), ("d", Taken), ("c", Taken)]);
        assert_eq!(last_reset(&list, &quests), None);
    }

    #[test]
    fn a_quest_taken_again_is_a_reset() {
        assert_eq!(at(&[("a", Taken), ("a", Done), ("a", Taken)]), Some(30));
        // La plus récente compte.
        let twice = [
            ("a", Taken),
            ("a", Done),
            ("a", Taken),
            ("a", Done),
            ("a", Taken),
        ];
        assert_eq!(at(&twice), Some(50));
    }

    #[test]
    fn old_logs_may_miss_the_first_quests() {
        // Les journaux ne commencent qu'à la quête d : a, b et c n'y sont pas rendues.
        assert_eq!(
            at(&[
                ("d", Taken),
                ("d", Done),
                ("a", Taken),
                ("a", Done),
                ("b", Taken)
            ]),
            Some(30)
        );
    }

    #[test]
    fn quests_taken_just_before_the_proof_are_kept() {
        let list = [
            ("a", Done),
            ("d", Taken),
            ("z", Taken),
            ("e", Taken),
            ("e", Done),
            ("a", Taken),
        ];
        // e est nouvelle, z ne peut pas l'être.
        assert_eq!(at(&list), Some(40));
    }

    #[test]
    fn prestige_is_recognised() {
        let list = events(&[("a", Done), ("p", Taken), ("p", Done), ("a", Taken)]);
        let reset = last_reset(&list, &quests()).unwrap();
        assert_eq!((reset.at, reset.prestige), (40, true));
    }

    #[test]
    fn a_profile_restarts_from_a_date() {
        let mut old = Profile {
            ready: true,
            level: 40,
            faction: Some("USEC".into()),
            seen: 90,
            ..Profile::default()
        };
        old.set_quest("a", Some(Done), 10);
        old.set_quest("b", Some(Done), 0);
        old.set_quest("e", Some(Taken), 50);
        let reset = |at, level| Reset {
            at,
            prestige: false,
            level,
        };
        assert!(old.older_than(reset(50, false)) && !old.older_than(reset(10, false)));
        // Sans rien de repris, « b » a pu être lue à l'écran après la remise à zéro.
        let kept = |p: &Profile, r| p.restart(r).quests.into_keys().collect::<Vec<_>>();
        assert_eq!(kept(&old, reset(50, false)), ["b", "e"]);
        assert_eq!(kept(&old, reset(50, true)), ["e"]);
        old.note_retaken("e", 50);
        assert_eq!(kept(&old, reset(50, false)), ["e"]);
        let new = old.restart(reset(50, false));
        assert_eq!((new.level, new.seen, new.ready), (1, 90, true));
        assert_eq!(new.faction, old.faction);
    }

    #[test]
    fn the_profile_replaces_lost_logs() {
        let list = events(&[("e", Taken), ("a", Taken), ("a", Done), ("b", Taken)]);
        assert_eq!(last_reset(&list, &quests()), None);
        let mut profile = Profile::default();
        profile.note_retaken("a", 20);
        profile.note_retaken("b", 40);
        let list = profile.with_retaken(&list);
        assert_eq!(last_reset(&list, &quests()).map(|r| r.at), Some(10));
    }

    #[test]
    fn two_quests_taken_again_raise_the_question() {
        let mut profile = Profile::default();
        profile.note_retaken("a", 10);
        profile.note_retaken("a", 20);
        assert!(!profile.looks_reset());
        profile.note_retaken("b", 30);
        assert!(profile.looks_reset());
        // Une erreur corrigée il y a longtemps ne compte plus.
        profile.note_retaken("c", 30 + 8 * 24 * 3600 * 1000);
        assert!(!profile.looks_reset());
    }
}
