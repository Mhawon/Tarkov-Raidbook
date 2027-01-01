//! Ce qu'une suite de quêtes demande et rapporte, tout compris.

use crate::game::{Need, NeedKind, Offer, Quest, Stack};
use crate::profile::{Profile, Status};
use crate::quests::QuestView;

/// Un objet à réunir, toutes quêtes confondues.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted<'a> {
    pub need: &'a Need,
    pub count: u32,
    pub quests: Vec<&'a Quest>,
}

impl Wanted<'_> {
    pub fn key(&self) -> String {
        self.need.key()
    }
}

/// Récompenses additionnées.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Gains<'a> {
    pub experience: u64,
    pub standing: Vec<(&'a str, f64)>,
    pub skills: Vec<(&'a str, u32)>,
    pub items: Vec<Stack>,
    pub offers: Vec<&'a Offer>,
    pub crafts: Vec<&'a Stack>,
    /// Marchands débloqués.
    pub unlocks: Vec<&'a str>,
}

fn open(view: &&QuestView) -> bool {
    !matches!(view.status, Status::Done | Status::Failed)
}

/// Objets propres à une quête : ils se ramassent en partie, inutile d'en garder d'avance.
fn quest_item(kind: &str) -> bool {
    matches!(kind, "findQuestItem" | "giveQuestItem" | "plantQuestItem")
}

/// Ce qu'il reste à réunir pour les quêtes qui ne sont pas finies.
pub fn gather<'a>(views: &[QuestView<'a>], profile: &Profile) -> Vec<Wanted<'a>> {
    let mut all: Vec<Wanted> = Vec::new();
    for view in views.iter().filter(open) {
        // « Trouver 3 objets » puis « remettre 3 objets » : ce sont les mêmes trois.
        let mut mine: Vec<(&Need, u32, u32)> = Vec::new();
        for (objective, done) in view.objectives.iter().chain(&view.elsewhere) {
            if *done || objective.optional || quest_item(&objective.kind) {
                continue;
            }
            let already = profile.objectives.get(&objective.id).map_or(0, |o| o.count);
            for need in &objective.needs {
                let count = need.remaining(already);
                let (found, other) = match objective.kind.as_str() {
                    "findItem" if need.kind == NeedKind::Find => (count, 0),
                    _ => (0, count),
                };
                match mine.iter_mut().find(|(n, ..)| n.same(need)) {
                    Some((_, f, o)) if need.used_up() => {
                        *f += found;
                        *o += other;
                    }
                    Some(_) => {}
                    None => mine.push((need, found, other)),
                }
            }
        }
        for (need, found, other) in mine {
            let count = found.max(other);
            match all.iter_mut().find(|w| w.need.same(need)) {
                Some(wanted) => {
                    if need.used_up() {
                        wanted.count += count;
                    }
                    wanted.quests.push(view.quest);
                }
                None => all.push(Wanted {
                    need,
                    count,
                    quests: vec![view.quest],
                }),
            }
        }
    }
    all.sort_by_key(|w| match w.need.kind {
        NeedKind::Key => 0,
        NeedKind::Item => 1,
        NeedKind::Find => 2,
        NeedKind::Weapon => 3,
    });
    all
}

pub fn gains<'a>(quests: impl IntoIterator<Item = &'a Quest>) -> Gains<'a> {
    let mut all = Gains::default();
    for quest in quests {
        all.experience += u64::from(quest.reward.experience);
        for (trader, amount) in &quest.standing {
            match all.standing.iter_mut().find(|(t, _)| t == trader) {
                Some((_, total)) => *total += amount,
                None => all.standing.push((trader, *amount)),
            }
        }
        for (skill, levels) in &quest.reward.skills {
            match all.skills.iter_mut().find(|(s, _)| s == skill) {
                Some((_, total)) => *total += levels,
                None => all.skills.push((skill, *levels)),
            }
        }
        for item in &quest.reward.items {
            match all.items.iter_mut().find(|i| i.id == item.id) {
                Some(known) => known.count = known.count.saturating_add(item.count),
                None => all.items.push(item.clone()),
            }
        }
        // Plusieurs quêtes peuvent débloquer la même chose.
        for offer in &quest.reward.offers {
            let same = |o: &&Offer| {
                o.trader == offer.trader && o.level == offer.level && o.item.id == offer.item.id
            };
            if !all.offers.iter().any(same) {
                all.offers.push(offer);
            }
        }
        for item in &quest.reward.crafts {
            if !all.crafts.iter().any(|c| c.id == item.id) {
                all.crafts.push(item);
            }
        }
        all.unlocks.extend(quest.unlocks.iter().map(String::as_str));
    }
    all.items.sort_by_key(|i| !i.is_money());
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Objective, Reward};
    use crate::profile::QuestState;

    fn need(kind: NeedKind, id: &str, count: u32) -> Need {
        Need {
            kind,
            ids: vec![id.to_owned()],
            names: vec![id.to_owned()],
            count,
            raid: false,
        }
    }

    fn quest(id: &str, objectives: &[(&str, Need)]) -> Quest {
        let objective = |(i, (kind, need)): (usize, &(&str, Need))| Objective {
            id: format!("{id}-{i}"),
            text: String::new(),
            kind: (*kind).to_owned(),
            optional: false,
            count: need.count,
            maps: Vec::new(),
            places: Vec::new(),
            needs: vec![need.clone()],
            same_raid: false,
        };
        Quest {
            id: id.to_owned(),
            level: 10,
            standing: vec![("t".to_owned(), 0.1)],
            reward: Reward {
                experience: 500,
                items: vec![Stack {
                    id: "vis".to_owned(),
                    name: "Vis".to_owned(),
                    count: 2,
                }],
                ..Reward::default()
            },
            objectives: objectives.iter().enumerate().map(objective).collect(),
            ..Quest::default()
        }
    }

    fn view(quest: &Quest, status: Status) -> QuestView<'_> {
        QuestView {
            quest,
            status,
            objectives: quest.objectives.iter().map(|o| (o, false)).collect(),
            elsewhere: Vec::new(),
        }
    }

    #[test]
    fn items_of_several_quests() {
        use NeedKind::{Find, Item, Key};
        let a = quest(
            "a",
            &[
                ("findItem", need(Find, "gaz", 3)),
                ("giveItem", need(Find, "gaz", 3)),
                ("visit", need(Key, "clé", 1)),
                ("giveQuestItem", need(Find, "dossier", 1)),
            ],
        );
        let b = quest(
            "b",
            &[
                ("giveItem", need(Find, "gaz", 2)),
                ("mark", need(Item, "balise", 1)),
                ("mark", need(Item, "balise", 1)),
                ("visit", need(Key, "clé", 1)),
            ],
        );
        let views = [view(&a, Status::Taken), view(&b, Status::Locked)];
        let mut profile = Profile::default();
        let found = |views: &[QuestView], profile: &Profile| {
            let all = gather(views, profile).into_iter();
            let all = all.map(|w| (w.need.ids[0].clone(), w.count, w.quests.len()));
            all.collect::<Vec<_>>()
        };
        let row = |id: &str, count, quests| (id.to_owned(), count, quests);
        assert_eq!(
            found(&views, &profile),
            [row("clé", 1, 2), row("balise", 2, 1), row("gaz", 5, 2)]
        );
        // Deux déjà remis, puis la quête finie.
        profile
            .objectives
            .entry("b-0".to_owned())
            .or_default()
            .count = 1;
        assert_eq!(found(&views, &profile)[2], row("gaz", 4, 2));
        let views = [view(&a, Status::Done), view(&b, Status::Locked)];
        assert_eq!(found(&views, &profile)[2], row("gaz", 1, 1));
    }

    #[test]
    fn rewards_add_up() {
        let (mut a, mut b) = (quest("a", &[]), quest("b", &[]));
        for quest in [&mut a, &mut b] {
            quest.reward.offers.push(Offer {
                trader: "t".to_owned(),
                level: 2,
                item: quest.reward.items[0].clone(),
            });
        }
        b.reward.offers[0].level = 3;
        let all = gains([&a, &b, &a]);
        assert_eq!(all.offers.len(), 2);
        let all = gains([&a, &b]);
        assert_eq!((all.experience, all.items[0].count), (1000, 4));
        assert_eq!(all.standing, [("t", 0.2)]);
    }

    #[test]
    fn handed_over_items_leave_the_stash() {
        let a = quest(
            "a",
            &[
                ("findItem", need(NeedKind::Find, "gaz", 3)),
                ("giveItem", need(NeedKind::Find, "gaz", 3)),
                ("visit", need(NeedKind::Key, "clé", 1)),
                ("findItem", need(NeedKind::Find, "montre", 1)),
            ],
        );
        let mut profile = Profile::default();
        profile.set_owned("montre", 1);
        profile.set_owned("gaz", 5);
        profile.set_owned("clé", 1);
        profile.set_quest("a", Some(QuestState::Done), 1);
        profile.spend(&a);
        assert_eq!((profile.owned("gaz"), profile.owned("clé")), (2, 1));
        profile.spend(&a);
        assert_eq!(profile.owned("gaz"), 0);
        assert!(!profile.owned.contains_key("gaz"));
        // À trouver, pas à remettre.
        assert_eq!(profile.owned("montre"), 1);
    }
}
