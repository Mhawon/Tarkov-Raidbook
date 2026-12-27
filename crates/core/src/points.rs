//! De quoi distinguer les points d'une même quête : un numéro par endroit et un nom court.

use crate::game::{Objective, Place};

/// En dessous, « trouver » et « baliser » le même véhicule sont un seul endroit.
const SAME_SPOT: f64 = 8.0;
const SAME_HEIGHT: f64 = 3.0;
const MAX_LENGTH: usize = 64;

pub fn same_spot(a: &Place, b: &Place) -> bool {
    a.map == b.map
        && (a.pos.x - b.pos.x).hypot(a.pos.z - b.pos.z) < SAME_SPOT
        && (a.pos.y - b.pos.y).abs() < SAME_HEIGHT
}

/// Numéro de chaque objectif sur cette carte ; deux objectifs au même endroit ont le même. Vide si
/// la quête n'a qu'un seul endroit : il n'y a rien à distinguer.
pub fn numbers(objectives: &[&Objective], map: &str) -> Vec<Option<usize>> {
    let here = |o: &&Objective| -> Vec<Place> {
        let places = o.places.iter().filter(|p| p.map == map);
        places.cloned().collect()
    };
    let places: Vec<_> = objectives.iter().map(here).collect();
    let mut numbers: Vec<Option<usize>> = Vec::new();
    let mut last = 0;
    for (i, own) in places.iter().enumerate() {
        let shared = (0..i).find(|j| {
            let other = &places[*j];
            own.iter().any(|a| other.iter().any(|b| same_spot(a, b)))
        });
        numbers.push(match shared {
            Some(j) => numbers[j],
            None if own.is_empty() => None,
            None => {
                last += 1;
                Some(last)
            }
        });
    }
    if last > 1 { numbers } else { Vec::new() }
}

/// « Localisez le groupe envoyé à la jetée du littoral » devient « Groupe envoyé à la jetée » :
/// sans le verbe, ni la carte, que l'on voit déjà.
pub fn short_text(text: &str, map_name: &str) -> String {
    const LINKS: [&str; 24] = [
        "dans", "sur", "de", "du", "des", "la", "le", "les", "à", "au", "zone", "in", "on", "at",
        "of", "the", "and", "et", "un", "une", "a", "an", "any", "tout",
    ];
    const ARTICLES: [&str; 13] = [
        "la", "le", "les", "à", "the", "and", "et", "un", "une", "a", "an", "any", "au",
    ];
    const VERBS: [&str; 17] = [
        "locate",
        "find",
        "mark",
        "stash",
        "obtain",
        "place",
        "plant",
        "launch",
        "eliminate",
        "reach",
        "access",
        "scout",
        "visit",
        "inspect",
        "check",
        "recover",
        "retrieve",
    ];
    let mut rest = text.trim().trim_end_matches('.');
    let lower = rest.to_lowercase();
    let map = map_name.to_lowercase();
    // Mettre en minuscules peut changer la longueur de certains caractères : dans ce cas, tant pis.
    if !map.is_empty() && lower.len() == rest.len() && lower.ends_with(&map) {
        rest = &rest[..rest.len() - map.len()];
        for article in ["l'", "l’", "d'", "d’"] {
            rest = rest.strip_suffix(article).unwrap_or(rest);
        }
    }
    let mut words: Vec<&str> = rest.split_whitespace().collect();
    let link = |word: &str| LINKS.contains(&word.to_lowercase().as_str());
    while rest.len() < text.len() && words.last().is_some_and(|w| link(w)) {
        words.pop();
    }
    let article = |word: &str| ARTICLES.contains(&word.to_lowercase().as_str());
    let verb = |word: &str| {
        let word = word.to_lowercase();
        (word.len() > 4 && word.ends_with("ez")) || VERBS.contains(&word.as_str())
    };
    if words.first().is_some_and(|w| verb(w)) {
        let skipped = words.iter().take_while(|w| verb(w) || article(w)).count();
        // Un texte fait seulement de cela est gardé tel quel.
        if skipped < words.len() {
            words.drain(..skipped);
        }
    }
    let mut out = String::new();
    for word in words {
        if !out.is_empty() && out.chars().count() + 1 + word.chars().count() > MAX_LENGTH {
            out.push('…');
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    for article in ["l'", "l’", "d'", "d’", "L'", "L’"] {
        if let Some(name) = out.strip_prefix(article) {
            out = name.to_owned();
        }
    }
    let mut chars = out.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Pos;

    #[test]
    fn short_texts() {
        let short = |text, map| short_text(text, map);
        let text = "Localisez le groupe envoyé à la jetée du littoral";
        assert_eq!(short(text, "Littoral"), "Groupe envoyé à la jetée");
        let text = "Trouvez et inspectez le deuxième BMP-2 de la base militaire";
        assert_eq!(short(text, "Base militaire"), "Deuxième BMP-2");
        assert_eq!(short("Balisez l'hélicoptère", "Littoral"), "Hélicoptère");
        let text = "Locate and mark the first tank on Shoreline";
        assert_eq!(short(text, "Shoreline"), "First tank");
        let text = "Localisez de nuit le point de livraison dans l'usine";
        assert_eq!(short(text, "Usine"), "De nuit le point de livraison");
        let text = "Déposez une ration militaire Iskra dans le bunker ZB-016 dans les bois";
        assert_eq!(
            short(text, "Bois"),
            "Ration militaire Iskra dans le bunker ZB-016"
        );
        assert_eq!(short("Trouvez", ""), "Trouvez");
        assert_eq!(short("", "Bois"), "");
    }

    #[test]
    fn one_number_per_spot() {
        let objective = |points: &[(f64, f64)]| Objective {
            id: String::new(),
            text: String::new(),
            kind: String::new(),
            optional: false,
            count: 1,
            maps: Vec::new(),
            needs: Vec::new(),
            same_raid: false,
            places: points
                .iter()
                .map(|(x, z)| Place {
                    map: "m".into(),
                    pos: Pos {
                        x: *x,
                        y: 0.0,
                        z: *z,
                    },
                    bottom: 0.0,
                    top: 0.0,
                    outline: Vec::new(),
                })
                .collect(),
        };
        let find = objective(&[(0.0, 0.0)]);
        let other = objective(&[(50.0, 0.0), (90.0, 0.0)]);
        let mark = objective(&[(3.0, 2.0)]);
        let sell = objective(&[]);
        assert_eq!(
            numbers(&[&find, &other, &mark, &sell], "m"),
            [Some(1), Some(2), Some(1), None]
        );
        assert!(numbers(&[&find, &mark], "m").is_empty());
        assert!(numbers(&[&find, &other], "ailleurs").is_empty());
    }
}
