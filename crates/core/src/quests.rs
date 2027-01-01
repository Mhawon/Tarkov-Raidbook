//! Quêtes d'une carte, selon la progression du joueur.

use serde::{Deserialize, Serialize};

use crate::game::{GameData, Need, NeedKind, Objective, Pos, Quest};
use crate::profile::{Profile, QuestState, Rules, Status};

/// Quêtes à montrer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    #[default]
    Taken,
    /// Et celles qui peuvent être prises.
    Available,
    All,
}

#[derive(Debug, Clone)]
pub struct QuestView<'a> {
    pub quest: &'a Quest,
    pub status: Status,
    /// Objectifs situés sur la carte, avec leur état.
    pub objectives: Vec<(&'a Objective, bool)>,
    /// Les autres : autre carte, remise à un marchand…
    pub elsewhere: Vec<(&'a Objective, bool)>,
}

impl QuestView<'_> {
    /// Objectifs obligatoires qui restent à faire.
    pub fn remaining(&self) -> impl Iterator<Item = &Objective> {
        let all = self.objectives.iter().chain(&self.elsewhere);
        all.filter(|(o, done)| !done && !o.optional)
            .map(|(o, _)| *o)
    }

    /// La quête peut être validée sans attendre la fin de la partie.
    pub fn immediate(&self) -> bool {
        self.remaining().all(Objective::immediate)
    }
}

/// Lieux à visiter des quêtes prises, pas encore faits, dont la zone contient cette position.
pub fn visited<'a>(
    data: &'a GameData,
    profile: &Profile,
    map_id: &str,
    pos: &Pos,
) -> Vec<&'a Objective> {
    let taken = |q: &&Quest| {
        let record = profile.quests.get(&q.id);
        q.suits(profile.faction.as_deref()) && record.is_some_and(|r| r.state == QuestState::Taken)
    };
    let todo = |o: &&Objective| {
        o.kind == "visit"
            && o.count <= 1
            && !profile.objectives.get(&o.id).is_some_and(|o| o.complete)
            && o.places.iter().any(|p| p.map == map_id && p.contains(pos))
    };
    let quests = data.quests.iter().filter(taken);
    quests.flat_map(|q| &q.objectives).filter(todo).collect()
}

/// Une quête entière, sans distinguer de carte.
pub fn whole<'a>(quest: &'a Quest, rules: &Rules) -> QuestView<'a> {
    let status = rules.status(quest);
    let objectives = &rules.profile.objectives;
    let done = |id: &str| status == Status::Done || objectives.get(id).is_some_and(|o| o.complete);
    let all = quest.objectives.iter().map(|o| (o, done(&o.id)));
    QuestView {
        quest,
        status,
        objectives: all.collect(),
        elsewhere: Vec::new(),
    }
}

/// Quêtes ayant au moins un objectif sur la carte. Sauf avec `Filter::All`, seulement celles où il
/// reste à faire.
pub fn on_map<'a>(
    data: &'a GameData,
    rules: &Rules,
    map_id: &str,
    filter: Filter,
) -> Vec<QuestView<'a>> {
    let profile = rules.profile;
    let faction = profile.faction.as_deref();
    let mut views: Vec<_> = data
        .quests
        .iter()
        .filter(|q| q.suits(faction) && q.objectives.iter().any(|o| o.on_map(map_id)))
        .filter_map(|quest| {
            let status = rules.status(quest);
            let wanted = match filter {
                Filter::Taken => status == Status::Taken,
                Filter::Available => {
                    matches!(status, Status::Taken | Status::Available | Status::Unsure)
                }
                Filter::All => true,
            };
            if !wanted {
                return None;
            }
            let done = |id: &str| {
                status == Status::Done || profile.objectives.get(id).is_some_and(|o| o.complete)
            };
            let all = quest.objectives.iter().map(|o| (o, done(&o.id)));
            let (objectives, elsewhere) = all.partition(|(o, _)| o.on_map(map_id));
            let view = QuestView {
                quest,
                status,
                objectives,
                elsewhere,
            };
            // Tout est fait mais la quête n'est pas validée : il reste à le faire.
            let todo =
                view.objectives.iter().any(|(_, done)| !done) || view.remaining().next().is_none();
            (filter == Filter::All || todo).then_some(view)
        })
        .collect();
    let rank = |status| match status {
        Status::Taken => 0,
        Status::Available => 1,
        Status::Unsure => 2,
        Status::Locked | Status::Done | Status::Failed => 3,
    };
    views.sort_by_cached_key(|v| (rank(v.status), v.quest.name.to_lowercase()));
    views
}

/// Un objet à emmener, toutes quêtes confondues.
#[derive(Debug, Clone)]
pub struct Carried<'a> {
    pub need: &'a Need,
    pub count: u32,
    pub quests: Vec<&'a Quest>,
}

/// Regroupe ce que demandent des objectifs, donnés avec leur quête et le nombre déjà fait.
pub fn to_carry<'a>(
    objectives: impl IntoIterator<Item = (&'a Quest, &'a Objective, u32)>,
) -> Vec<Carried<'a>> {
    let mut all: Vec<Carried> = Vec::new();
    for (quest, objective, already) in objectives {
        let carried = objective.needs.iter().filter(|n| n.kind != NeedKind::Find);
        for need in carried {
            let count = need.remaining(already);
            let same = |c: &&mut Carried| c.need.kind == need.kind && c.need.ids == need.ids;
            match all.iter_mut().find(same) {
                Some(carried) => {
                    if need.kind == NeedKind::Item {
                        carried.count += count;
                    }
                    if !carried.quests.iter().any(|q| q.id == quest.id) {
                        carried.quests.push(quest);
                    }
                }
                None => all.push(Carried {
                    need,
                    count,
                    quests: vec![quest],
                }),
            }
        }
    }
    all.sort_by_key(|c| match c.need.kind {
        NeedKind::Key => 0,
        NeedKind::Item => 1,
        NeedKind::Weapon | NeedKind::Find => 2,
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Place;
    use crate::game::Requirement;
    use crate::profile::{ObjectiveRecord, Profile, QuestState};

    fn quest(id: &str, faction: &str, requires: &[(&str, &str)]) -> Quest {
        let objective = |n: u32, map: &str| Objective {
            id: format!("{id}-{n}"),
            text: String::new(),
            kind: "visit".into(),
            optional: false,
            count: 1,
            maps: vec![map.into()],
            places: vec![],
            needs: vec![],
            same_raid: false,
        };
        Quest {
            id: id.into(),
            name: id.into(),
            level: 5,
            faction: faction.into(),
            requires: requires
                .iter()
                .map(|(task, status)| Requirement {
                    task: (*task).into(),
                    status: vec![(*status).into()],
                })
                .collect(),
            objectives: vec![objective(1, "bois"), objective(2, "usine")],
            ..Quest::default()
        }
    }

    fn data() -> GameData {
        GameData {
            maps: vec![],
            quests: vec![
                quest("a", "Any", &[]),
                quest("b", "Any", &[("a", "complete")]),
                quest("c", "BEAR", &[]),
            ],
            traders: vec![],
            stations: Vec::new(),
            skipped: 0,
            replaced: Vec::new(),
        }
    }

    fn names(views: &[QuestView]) -> Vec<String> {
        views.iter().map(|v| v.quest.id.clone()).collect()
    }

    fn on<'a>(
        data: &'a GameData,
        profile: &Profile,
        map: &str,
        filter: Filter,
    ) -> Vec<QuestView<'a>> {
        on_map(data, &Rules::new(&data.quests, profile, 0), map, filter)
    }

    fn profile() -> Profile {
        let mut profile = Profile {
            level: 10,
            ..Profile::default()
        };
        profile.set_quest("a", Some(QuestState::Taken), 0);
        profile
    }

    const DONE: ObjectiveRecord = ObjectiveRecord {
        complete: true,
        count: 0,
    };

    #[test]
    fn filters_quests_and_faction() {
        let data = data();
        let mut profile = profile();
        assert_eq!(names(&on(&data, &profile, "bois", Filter::Taken)), ["a"]);
        let available = on(&data, &profile, "bois", Filter::Available);
        assert_eq!(names(&available), ["a", "c"]);
        assert_eq!(on(&data, &profile, "bois", Filter::All).len(), 3);
        assert!(on(&data, &profile, "phare", Filter::All).is_empty());
        profile.faction = Some("USEC".into());
        assert_eq!(on(&data, &profile, "bois", Filter::All).len(), 2);
        // L'objectif de cette carte est fait : plus rien à y faire.
        profile.objectives.insert("a-1".into(), DONE);
        assert!(on(&data, &profile, "bois", Filter::Taken).is_empty());
        assert_eq!(names(&on(&data, &profile, "usine", Filter::Taken)), ["a"]);
    }

    #[test]
    fn standing_in_a_zone_visits_it() {
        let mut data = data();
        let mut profile = profile();
        let at = |x, y, z| Pos { x, y, z };
        let zone = Place {
            map: "bois".into(),
            pos: at(5.0, 1.0, 5.0),
            bottom: 1.0,
            top: 3.0,
            // Un L : le coin (8, 8) est dehors.
            outline: vec![
                [0., 0.],
                [10., 0.],
                [10., 5.],
                [5., 5.],
                [5., 10.],
                [0., 10.],
            ],
        };
        for quest in &mut data.quests {
            quest.objectives[0].places.push(zone.clone());
        }
        let ids = |profile: &Profile, map: &str, pos: Pos| -> Vec<String> {
            let found = visited(&data, profile, map, &pos);
            found.into_iter().map(|o| o.id.clone()).collect()
        };
        // Seule « a » est prise.
        assert_eq!(ids(&profile, "bois", at(2.0, 0.5, 8.0)), ["a-1"]);
        assert!(ids(&profile, "bois", at(8.0, 1.0, 8.0)).is_empty());
        assert!(ids(&profile, "usine", at(2.0, 1.0, 2.0)).is_empty());
        // Étages du dessous et du dessus.
        assert!(ids(&profile, "bois", at(2.0, -2.0, 2.0)).is_empty());
        assert!(ids(&profile, "bois", at(2.0, 4.0, 2.0)).is_empty());
        profile.objectives.insert("a-1".into(), DONE);
        assert!(ids(&profile, "bois", at(2.0, 1.0, 2.0)).is_empty());
    }

    #[test]
    fn immediate_quests_and_quests_ready_to_validate() {
        let mut data = data();
        let mut profile = profile();
        assert!(on(&data, &profile, "bois", Filter::Taken)[0].immediate());
        data.quests[0].objectives[1].kind = "findQuestItem".into();
        let views = on(&data, &profile, "bois", Filter::Taken);
        assert_eq!(views[0].elsewhere.len(), 1);
        assert!(!views[0].immediate());
        // L'objet est sorti : le reste est immédiat.
        profile.objectives.insert("a-2".into(), DONE);
        assert!(on(&data, &profile, "bois", Filter::Taken)[0].immediate());
        // Tout est fait : la quête reste affichée tant qu'elle n'est pas validée.
        profile.objectives.insert("a-1".into(), DONE);
        let views = on(&data, &profile, "bois", Filter::Taken);
        assert_eq!(names(&views), ["a"]);
        assert_eq!(views[0].remaining().count(), 0);
        // Un objectif facultatif ne bloque rien.
        data.quests[0].objectives[1].optional = true;
        profile.objectives.remove("a-2");
        assert!(on(&data, &profile, "bois", Filter::Taken)[0].immediate());
    }

    #[test]
    fn needs_are_grouped() {
        let mut quests = data().quests;
        let need = |kind, id: &str, count| Need {
            kind,
            ids: vec![id.into()],
            names: vec![id.into()],
            count,
            raid: false,
        };
        let marker = need(NeedKind::Item, "balise", 1);
        let key = need(NeedKind::Key, "clé", 1);
        quests[0].objectives[0].needs = vec![marker.clone(), key.clone()];
        quests[0].objectives[1].needs = vec![marker.clone(), key.clone()];
        quests[1].objectives[0].needs = vec![
            need(NeedKind::Item, "balise", 3),
            need(NeedKind::Find, "dossier", 1),
        ];
        let all = quests
            .iter()
            .flat_map(|q| q.objectives.iter().map(move |o| (q, o)));
        let carried = to_carry(all.map(|(q, o)| (q, o, u32::from(q.id == "b"))));
        let found: Vec<_> = carried
            .iter()
            .map(|c| (c.need.ids[0].as_str(), c.count, c.quests.len()))
            .collect();
        // Balises : 1 + 1 + (3 dont 1 déjà posée).
        assert_eq!(found, [("clé", 1, 1), ("balise", 4, 2)]);
    }
}
