//! Associe un texte lu par OCR à un objet, en signalant le doute au lieu de deviner.

use std::collections::{BTreeMap, HashMap};

const MIN_QUERY: usize = 3;
const MIN_PREFIX: usize = 8;
const MAX_CANDIDATES: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    None,
    One(usize),
    /// Plusieurs objets plausibles, du meilleur au moins bon.
    Several(Vec<usize>),
}

struct Group {
    key: String,
    len: usize,
    numbers: Vec<String>,
    /// Objets partageant cette clé, avec leur nom simplement mis en minuscules.
    members: Vec<(usize, String)>,
}

pub struct Matcher {
    groups: Vec<Group>,
    by_key: HashMap<String, usize>,
    by_skeleton: HashMap<String, Vec<usize>>,
}

/// Ne garde que lettres et chiffres : l'OCR se trompe souvent sur espaces et ponctuation.
fn key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ä' => out.push('a'),
            'ç' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ò' | 'ó' | 'ô' | 'ö' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            '×' => out.push('x'),
            // Lettres cyrilliques identiques aux latines, présentes dans certains noms.
            'а' => out.push('a'),
            'к' => out.push('k'),
            'м' => out.push('m'),
            'т' => out.push('t'),
            'с' => out.push('c'),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Confond les caractères visuellement proches (O/0, I/l/1).
fn skeleton(key: &str) -> String {
    key.chars()
        .map(|c| match c {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect()
}

fn numbers(key: &str) -> Vec<String> {
    key.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn plain(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Matcher {
    /// Les noms, dans l'ordre : `find` rend leur rang.
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut grouped: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
        for (index, name) in names.into_iter().enumerate() {
            let key = key(name);
            if !key.is_empty() {
                grouped.entry(key).or_default().push((index, plain(name)));
            }
        }
        let groups: Vec<Group> = grouped
            .into_iter()
            .map(|(key, members)| Group {
                len: key.chars().count(),
                numbers: numbers(&key),
                key,
                members,
            })
            .collect();
        let mut by_key = HashMap::new();
        let mut by_skeleton: HashMap<String, Vec<usize>> = HashMap::new();
        for (g, group) in groups.iter().enumerate() {
            by_key.insert(group.key.clone(), g);
            by_skeleton.entry(skeleton(&group.key)).or_default().push(g);
        }
        Self {
            groups,
            by_key,
            by_skeleton,
        }
    }

    pub fn find(&self, text: &str) -> Match {
        let query = key(text);
        let len = query.chars().count();
        if len < MIN_QUERY {
            return Match::None;
        }

        if let Some(&g) = self.by_key.get(&query) {
            let members = &self.groups[g].members;
            let wanted = plain(text);
            let same: Vec<_> = members
                .iter()
                .filter(|(_, name)| *name == wanted)
                .map(|(i, _)| (*i, 1.0))
                .collect();
            return outcome(if same.is_empty() {
                members.iter().map(|(i, _)| (*i, 1.0)).collect()
            } else {
                same
            });
        }

        if let Some(found) = self.by_skeleton.get(&skeleton(&query)) {
            return outcome(self.expand(found.iter().map(|&g| (g, 0.99))));
        }

        // Titre coupé à droite.
        if len >= MIN_PREFIX {
            let start = self.groups.partition_point(|g| g.key < query);
            let mut found: Vec<(usize, f64)> = self.groups[start..]
                .iter()
                .enumerate()
                .take_while(|(_, g)| g.key.starts_with(&query))
                .map(|(i, g)| (start + i, len as f64 / g.len as f64))
                .collect();
            if !found.is_empty() {
                found.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                return outcome(self.expand(found.into_iter()));
            }
        }

        self.fuzzy(&query, len)
    }

    fn fuzzy(&self, query: &str, len: usize) -> Match {
        let threshold = if len < MIN_PREFIX { 0.85 } else { 0.75 };
        let mut found: Vec<(usize, usize, f64)> = self
            .groups
            .iter()
            .enumerate()
            .filter_map(|(g, group)| {
                let longest = group.len.max(len) as f64;
                if 1.0 - group.len.abs_diff(len) as f64 / longest < threshold {
                    return None;
                }
                let distance = strsim::levenshtein(query, &group.key);
                let score = 1.0 - distance as f64 / longest;
                (score >= threshold).then_some((g, distance, score))
            })
            .collect();
        found.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.total_cmp(&a.2)).then(a.0.cmp(&b.0)));
        let Some(&(best, distance, _)) = found.first() else {
            return Match::None;
        };
        found.retain(|f| f.1 < distance + 2);
        let candidates = self.expand(found.into_iter().map(|(g, _, s)| (g, s)));
        // « 20 coups » et « 30 coups » ne diffèrent que d'un chiffre : ne pas trancher.
        if self.groups[best].numbers != numbers(query) {
            return Match::Several(candidates.into_iter().map(|c| c.0).collect());
        }
        outcome(candidates)
    }

    fn expand(&self, groups: impl Iterator<Item = (usize, f64)>) -> Vec<(usize, f64)> {
        groups
            .flat_map(|(g, score)| self.groups[g].members.iter().map(move |(i, _)| (*i, score)))
            .take(MAX_CANDIDATES)
            .collect()
    }
}

fn outcome(mut candidates: Vec<(usize, f64)>) -> Match {
    candidates.truncate(MAX_CANDIDATES);
    match candidates[..] {
        [] => Match::None,
        [(index, _)] => Match::One(index),
        _ => Match::Several(candidates.into_iter().map(|c| c.0).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(names: &[&'a str], text: &str) -> Vec<&'a str> {
        match Matcher::new(names.iter().copied()).find(text) {
            Match::None => Vec::new(),
            Match::One(i) => vec![names[i]],
            Match::Several(all) => {
                // Même seul, un candidat douteux n'est pas une réponse.
                let mut found: Vec<_> = all.iter().map(|i| names[*i]).collect();
                found.push("?");
                found
            }
        }
    }

    #[test]
    fn tolerates_reading_mistakes() {
        let names = ["Rechargeable battery", "Car battery", "D Size battery"];
        for text in [
            "Rechargeable battery",
            "rechargeablebattery",
            "Rechargeab1e battery",
            "Rechargeable batt",
            "Rechargeahle hattery",
        ] {
            assert_eq!(find(&names, text), ["Rechargeable battery"], "{text}");
        }
        let gun = "Fusil d'assaut Colt M4A1 5,56 x 45 mm";
        assert_eq!(find(&[gun], "Fusil d’assaut Colt M4A1 5.56x45mm"), [gun]);
    }

    #[test]
    fn homonyms_are_all_given() {
        let same = ["Bandana", "Bandana"];
        assert_eq!(find(&same, "Bandana"), ["Bandana", "Bandana", "?"]);
        // Même clé, mais la ponctuation permet de trancher.
        assert_eq!(find(&["AB-12", "AB 12"], "ab 12"), ["AB 12"]);
    }

    #[test]
    fn doubtful_numbers_are_not_guessed() {
        let names = ["Chargeur PMAG 20 coups", "Chargeur PMAG 30 coups"];
        assert_eq!(find(&names, "Chargeur PMAG 30 coup"), [names[1]]);
        assert_eq!(find(&names, "Chargeur PMAG 3O coups"), [names[1]]);
        assert_eq!(find(&names, "Chargeur PMAG 80 coups").len(), 3);
        assert_eq!(find(&names, "Chargeur PMAG").len(), 3);
        assert_eq!(find(&names[..1], "Chargeur PMAG 80 coups"), [names[0], "?"]);
    }

    #[test]
    fn unrelated_text_matches_nothing() {
        let names = ["Rechargeable battery", "Bandana", "Pince ronde"];
        for text in ["", "  ", "ab", "...", "Vendre au marchand", "zzzzzzzz"] {
            assert!(find(&names, text).is_empty(), "{text}");
        }
    }
}
