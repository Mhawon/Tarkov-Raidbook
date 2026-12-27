//! Étapes de quête terminées, d'après la notification du jeu : « Objectif secondaire terminé :
//! Livraison à risque ». Elle nomme la quête, pas l'étape.

use crate::extracts::simplify;
use crate::game::{Objective, Pos, Quest};
use crate::screen::named_quests;

/// En mètres. Au-delà, le joueur n'est pas à cet endroit ; la position date de quelques secondes.
const NEAR: f64 = 25.0;

/// Quêtes nommées par ces lignes, une par notification.
pub fn finished_quests<'a>(quests: &[&'a Quest], lines: &[String]) -> Vec<&'a Quest> {
    let has = |head: &[char], word: &str| {
        let word = simplify(word);
        head.windows(word.len()).any(|part| part == word)
    };
    let named = |line: &String| {
        let (head, name) = line.split_once([':', '：'])?;
        let head = simplify(head);
        let step = ["object", "subtask"].iter().any(|word| has(&head, word));
        let done = ["termin", "complet"].iter().any(|word| has(&head, word));
        if !step || !done {
            return None;
        }
        match named_quests(quests.iter().copied(), name.trim())[..] {
            [quest] => Some(quest),
            _ => None,
        }
    };
    lines.iter().filter_map(named).collect()
}

/// Étapes qui peuvent être celle de la notification, parmi celles qui restent (`todo`). Une
/// position récente écarte les endroits éloignés.
pub fn finished_steps<'a>(
    quest: &'a Quest,
    map_id: &str,
    pos: Option<&Pos>,
    todo: impl Fn(&Objective) -> bool,
) -> Vec<&'a Objective> {
    let here = |o: &&Objective| {
        // Le reste se termine hors partie, ou en la quittant.
        let kind = matches!(
            o.kind.as_str(),
            "visit"
                | "mark"
                | "plantItem"
                | "plantQuestItem"
                | "shoot"
                | "useItem"
                | "findQuestItem"
        );
        kind && (o.on_map(map_id) || (o.maps.is_empty() && o.places.is_empty())) && todo(o)
    };
    let mut steps: Vec<_> = quest.objectives.iter().filter(here).collect();
    let Some(pos) = pos else { return steps };
    let distance = |o: &Objective| {
        let places = o.places.iter().filter(|p| p.map == map_id);
        let distances = places.map(|p| {
            let flat = (p.pos.x - pos.x).hypot(p.pos.z - pos.z);
            if p.contains(pos) { 0.0 } else { flat }
        });
        distances.min_by(f64::total_cmp)
    };
    let nearest = steps.iter().filter_map(|o| distance(o));
    let Some(nearest) = nearest.min_by(f64::total_cmp).filter(|d| *d <= NEAR) else {
        return steps;
    };
    // Sans lieu connu, une étape a pu se faire n'importe où.
    steps.retain(|o| distance(o).is_none_or(|d| d <= nearest + NEAR));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Place;

    fn step(id: &str, kind: &str, x: Option<f64>) -> Objective {
        let place = |x| Place {
            map: "m".into(),
            pos: Pos { x, y: 0.0, z: 0.0 },
            bottom: 0.0,
            top: 0.0,
            outline: Vec::new(),
        };
        Objective {
            id: id.into(),
            text: String::new(),
            kind: kind.into(),
            optional: false,
            count: 1,
            maps: vec!["m".into()],
            places: x.map(place).into_iter().collect(),
            needs: vec![],
            same_raid: false,
        }
    }

    fn quest(id: &str, names: &[&str]) -> Quest {
        Quest {
            id: id.into(),
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            ..Quest::default()
        }
    }

    #[test]
    fn a_notice_names_its_quest() {
        let quests = [
            quest("risk", &["Livraison à risque", "Hot Delivery"]),
            quest("sale", &["Liquidation totale !", "Big Sale"]),
        ];
        let quests: Vec<_> = quests.iter().collect();
        let ids = |lines: &[&str]| {
            let lines: Vec<_> = lines.iter().map(|l| (*l).to_owned()).collect();
            let found = finished_quests(&quests, &lines).into_iter();
            found.map(|q| q.id.clone()).collect::<Vec<_>>()
        };
        let line = "Objectif secondaire terminé : Livraison à risque";
        assert_eq!(ids(&[line, "C", line]), ["risk", "risk"]);
        assert_eq!(
            ids(&["0bjectif secondaire termine: Liquidation totale I"]),
            ["sale"]
        );
        assert_eq!(ids(&["Objective completed: Hot Delivery"]), ["risk"]);
        // La liste de la carte, une autre notification, une quête qui n'est pas suivie.
        assert!(ids(&["Livraison à risque", "Objet reçu : Livraison à risque"]).is_empty());
        assert!(ids(&["Objectif secondaire échoué : Livraison à risque"]).is_empty());
        assert!(ids(&["Objectif secondaire terminé : Irrésistible"]).is_empty());
    }

    #[test]
    fn the_position_tells_steps_apart() {
        let mut quest = quest("q", &[]);
        quest.objectives = vec![
            step("a", "plantItem", Some(0.0)),
            step("b", "plantItem", Some(1.0)),
            step("c", "plantItem", Some(200.0)),
            step("d", "giveItem", None),
        ];
        let ids = |quest: &Quest, x: Option<f64>, done: &str| {
            let pos = x.map(|x| Pos { x, y: 0.0, z: 0.0 });
            let steps = finished_steps(quest, "m", pos.as_ref(), |o| o.id != done);
            steps.iter().map(|o| o.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&quest, None, ""), ["a", "b", "c"]);
        assert_eq!(ids(&quest, Some(5.0), ""), ["a", "b"]);
        assert_eq!(ids(&quest, Some(5.0), "a"), ["b"]);
        assert_eq!(ids(&quest, Some(190.0), ""), ["c"]);
        // Loin de tout : la position ne dit rien.
        assert_eq!(ids(&quest, Some(100.0), ""), ["a", "b", "c"]);
        quest.objectives.push(step("kill", "shoot", None));
        assert_eq!(ids(&quest, Some(190.0), ""), ["c", "kill"]);
        assert!(finished_steps(&quest, "autre", None, |_| true).is_empty());
    }
}
