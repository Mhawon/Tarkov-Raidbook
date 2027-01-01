//! Quêtes que tarkov.dev n'a pas encore : mêmes champs que les siennes, d'après le wiki. Chacune
//! s'efface devant la vraie, reconnue à sa page du wiki.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use crate::game::Quest;
use crate::wiki::page_of;

/// Début des identifiants donnés ici, inconnus du jeu et de TarkovTracker.
pub const EXTRA: &str = "raidbook-";

#[derive(Deserialize)]
pub(crate) struct File {
    pub tasks: Value,
    pub fr: HashMap<String, String>,
    pub en: HashMap<String, String>,
}

pub(crate) static FILE: LazyLock<File> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/extra_quests.json"))
        .expect("quêtes embarquées")
});

fn page(quest: &Quest) -> Option<String> {
    let page = page_of(quest.wiki.as_deref()?)?;
    Some(page.replace('_', " ").to_lowercase())
}

/// Ajoute celles qui manquent. Renvoie les autres, avec l'identifiant de la vraie.
pub(crate) fn add(quests: &mut Vec<Quest>, extra: Vec<Quest>) -> Vec<(String, String)> {
    let known = quests.iter().filter_map(|q| Some((page(q)?, q.id.clone())));
    let known: HashMap<_, _> = known.collect();
    let mut replaced = Vec::new();
    let mut missing = Vec::new();
    for quest in extra {
        match page(&quest).and_then(|p| known.get(&p)) {
            Some(id) => replaced.push((quest.id, id.clone())),
            None => missing.push(quest),
        }
    }
    for need in missing.iter_mut().flat_map(|q| &mut q.requires) {
        if let Some((_, id)) = replaced.iter().find(|(old, _)| *old == need.task) {
            need.task.clone_from(id);
        }
    }
    quests.append(&mut missing);
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Lang;
    use crate::game::{GameData, Texts};

    fn load(tasks: &str) -> GameData {
        let maps = br#"{"data":{"mobs":{},"lootContainers":{},"maps":{}}}"#;
        let texts = Texts::new(vec![br#"{"data":{"real name":"Trails"}}"#]).unwrap();
        let texts = texts.with_lang(Lang::Fr).with_extra();
        GameData::parse(maps, tasks.as_bytes(), &texts).unwrap()
    }

    #[test]
    fn extra_quests_are_whole() {
        let game = load(r#"{"data":{"tasks":{}}}"#);
        assert_eq!((game.skipped, game.quests.len()), (0, 12));
        for quest in &game.quests {
            assert!(quest.id.starts_with(EXTRA) && quest.name != format!("{} name", quest.id));
            assert!(!quest.objectives.is_empty() && !quest.trader.is_empty());
            for need in &quest.requires {
                assert!(game.quest(&need.task).is_some(), "{}", need.task);
            }
            for objective in &quest.objectives {
                assert!(objective.id.starts_with(EXTRA) && objective.text != objective.id);
            }
        }
        for id in FILE.en.keys() {
            assert!(FILE.fr.contains_key(id), "{id}");
        }
    }

    #[test]
    fn real_quests_win() {
        let game = load(
            r#"{"data":{"tasks":{"real":{"id":"real","name":"real name","objectives":[],
            "wikiLink":"https://escapefromtarkov.fandom.com/wiki/The_Guiding_Hand_-_Trails"}}}}"#,
        );
        assert_eq!(game.quests.len(), 12);
        assert_eq!(
            game.replaced,
            [("raidbook-trails".to_owned(), "real".to_owned())]
        );
        let mark = game.quest("raidbook-the-mark").unwrap();
        assert_eq!(mark.requires[0].task, "real");
    }
}
