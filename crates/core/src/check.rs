//! Ce que la lecture de l'écran laisse en suspens, avec une réponse proposée d'après les journaux
//! du jeu ou TarkovTracker. L'écran l'emporte toujours : ils ne servent qu'à le compléter.

use std::collections::{BTreeMap, BTreeSet};

use crate::game::GameData;
use crate::profile::{Profile, QuestEvent, QuestState, Rules};
use crate::screen::ScreenImport;
use crate::tracker::Progress;

/// État d'une quête selon une autre source que l'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    pub state: QuestState,
    /// Date dans les journaux ; aucune pour TarkovTracker.
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Doubt {
    /// Vue à l'écran, sans que son état soit sûr.
    Unsure,
    /// En cours dans le profil, absente de l'onglet « Quêtes ».
    Missing,
    /// Verrouillée dans le jeu, commencée dans le profil.
    Locked,
    /// Connue des journaux ou du site seulement.
    Unseen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub id: String,
    pub doubt: Doubt,
    pub hint: Option<Hint>,
    /// Réponse proposée.
    pub state: Option<QuestState>,
}

/// Dernier état connu de chaque quête : les journaux depuis `from`, à défaut le site.
pub fn hints(events: &[QuestEvent], from: u64, site: Option<&Progress>) -> BTreeMap<String, Hint> {
    let mut found = BTreeMap::new();
    for (id, task) in site.into_iter().flat_map(|site| &site.tasks) {
        let state = match (task.failed, task.complete) {
            (true, _) => QuestState::Failed,
            (_, true) => QuestState::Done,
            _ => continue,
        };
        found.insert(id.clone(), Hint { state, at: None });
    }
    for event in events.iter().filter(|e| e.at >= from) {
        let newer = |h: &Hint| h.at.is_none_or(|at| at <= event.at);
        if found.get(&event.id).is_none_or(newer) {
            let (state, at) = (event.state, Some(event.at));
            found.insert(event.id.clone(), Hint { state, at });
        }
    }
    found
}

impl ScreenImport {
    /// Questions à poser, les plus incertaines d'abord.
    pub fn questions(&self, hints: &BTreeMap<String, Hint>, game: &GameData) -> Vec<Question> {
        let mut all: BTreeMap<&String, Doubt> = BTreeMap::new();
        let faction = self.profile.faction.as_deref();
        for (id, hint) in hints {
            let quest = game.quest(id).filter(|q| q.suits(faction));
            // Vue sans couleur de quête prise ou rendue : l'écran a déjà répondu. Un onglet lu
            // contient toutes les quêtes acceptées.
            let answered =
                self.seen.contains(id) || self.tab_read && hint.state == QuestState::Taken;
            if quest.is_some() && self.profile.state(id).is_none() && !answered {
                all.insert(id, Doubt::Unseen);
            }
        }
        all.extend(self.locked.iter().map(|id| (id, Doubt::Locked)));
        all.extend(self.missing.iter().map(|id| (id, Doubt::Missing)));
        all.extend(self.doubtful.iter().map(|id| (id, Doubt::Unsure)));
        let question = |(id, doubt): (&String, Doubt)| {
            let hint = hints.get(id).copied();
            let state = match doubt {
                Doubt::Locked => None,
                _ => hint.map(|h| h.state).or(self.profile.state(id)),
            };
            Question {
                id: id.clone(),
                doubt,
                hint,
                state,
            }
        };
        let mut questions: Vec<_> = all.into_iter().map(question).collect();
        questions.sort_by_key(|q| q.doubt);
        questions
    }

    /// Profil complété par les réponses. Une quête commencée l'est avec ses prérequis.
    pub fn resolve(&self, questions: &[Question], game: &GameData, now: u64) -> Profile {
        let mut profile = self.profile.clone();
        let asked: BTreeSet<_> = questions.iter().map(|q| &q.id).collect();
        for question in questions {
            if profile.state(&question.id) != question.state {
                let hint = question.hint.filter(|h| Some(h.state) == question.state);
                let at = hint.and_then(|h| h.at).unwrap_or(0);
                profile.set_quest(&question.id, question.state, at);
            }
        }
        for question in questions.iter().filter(|q| q.state.is_some()) {
            for (id, state) in Rules::new(&game.quests, &profile, now).implied(&question.id) {
                if !asked.contains(&id) && !self.seen.contains(&id) {
                    profile.set_quest(&id, Some(state), 0);
                }
            }
        }
        profile
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Quest, Requirement};
    use crate::screen::{Reading, Row};

    use QuestState::{Done, Taken};

    fn game() -> GameData {
        let quest = |id: &str| Quest {
            id: id.into(),
            faction: "Any".into(),
            ..Quest::default()
        };
        let mut quests = ["avant", "absente", "finie", "rouge", "vue"].map(quest);
        quests[2].requires = vec![Requirement {
            task: "avant".into(),
            status: vec!["complete".into()],
        }];
        GameData {
            quests: quests.to_vec(),
            ..GameData::default()
        }
    }

    fn event(id: &str, state: QuestState, at: u64) -> QuestEvent {
        let id = id.into();
        QuestEvent { id, state, at }
    }

    #[test]
    fn logs_answer_what_the_screen_did_not_show() {
        let game = game();
        let mut old = Profile::default();
        old.set_quest("absente", Some(Taken), 1);
        old.set_quest("rouge", Some(Done), 1);
        let quest = |id| game.quest(id).unwrap();
        let mut reading = Reading::default();
        reading.accept(&[quest("vue")], "vue");
        reading.add(&[quest("rouge")], Some(Row::Locked));
        let import = reading.apply(&old, &game, 100);
        let events = [
            event("absente", Done, 60),
            event("finie", Taken, 50),
            event("finie", Done, 70),
            // L'écran la montre en cours : les journaux n'y changent rien.
            event("vue", Done, 80),
            event("inconnue", Done, 80),
        ];
        let questions = import.questions(&hints(&events, 0, None), &game);
        let short: Vec<_> = questions
            .iter()
            .map(|q| (q.id.as_str(), q.doubt, q.state))
            .collect();
        assert_eq!(
            short,
            [
                ("absente", Doubt::Missing, Some(Done)),
                ("rouge", Doubt::Locked, None),
                ("finie", Doubt::Unseen, Some(Done)),
            ]
        );
        let profile = import.resolve(&questions, &game, 100);
        assert_eq!(profile.state("vue"), Some(Taken));
        assert_eq!(profile.state("absente"), Some(Done));
        assert_eq!(profile.state("avant"), Some(Done));
        assert_eq!(profile.state("rouge"), None);
        assert_eq!(profile.quests["finie"].at, 70);
        // Avant la remise à zéro : sans valeur.
        let questions = import.questions(&hints(&events, 65, None), &game);
        assert_eq!(questions[0].state, Some(Taken));
    }
}
