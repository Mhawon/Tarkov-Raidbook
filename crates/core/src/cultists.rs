//! Cercle des cultistes : recettes spéciales, lues sur la page « Hideout » du wiki, et sacrifices
//! les moins chers pour atteindre une valeur donnée.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::api::{Error, Fetcher};
use crate::article::without_comments;
use crate::cache::Store;
use crate::wiki::{API, get, kept, title};

/// Objets acceptés par le cercle en une fois.
pub const PLACES: usize = 5;
/// Valeur à partir de laquelle le rituel dure 14 heures, avec de meilleures chances.
pub const LONG: u64 = 350_001;
/// Valeur à partir de laquelle il a une chance sur quatre de durer 6 heures, et de rendre alors des
/// objets demandés par les quêtes et la planque.
pub const QUESTS: u64 = 400_000;
/// Ce que l'amulette sacrée ajoute à la valeur, en pour cent, sans la compétence de planque.
pub const AMULET: u64 = 15;

/// Objet d'une recette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offering {
    /// Titre de sa page sur le wiki.
    pub page: String,
    /// Nom affiché, parfois plus précis que la page.
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ritual {
    pub gives: Vec<Offering>,
    /// « 1 h 6 min ».
    pub time: String,
    pub gets: Vec<Offering>,
    /// Le jeu choisit parmi `gets`.
    pub any: bool,
    /// Texte du wiki quand il ne nomme pas les objets reçus.
    pub note: String,
    pub repeat: bool,
}

impl Ritual {
    /// Ce qui la distingue des autres, pour retenir qu'elle est faite.
    pub fn key(&self) -> String {
        let gives = self.gives.iter().map(|o| format!("{}x{}", o.name, o.count));
        gives.collect::<Vec<_>>().join("+")
    }
}

/// Recettes spéciales, gardées 30 jours en cache.
pub fn rituals(fetcher: &dyn Fetcher, store: &Store) -> Result<Vec<Ritual>, Error> {
    kept(store, "cultist-rituals", || {
        let url = format!("{API}&action=parse&prop=wikitext&redirects=1&page=Hideout");
        let answer = get(fetcher, &url)?;
        Ok(parse(
            answer["parse"]["wikitext"].as_str().unwrap_or_default(),
        ))
    })
}

fn parse(text: &str) -> Vec<Ritual> {
    let text = without_comments(text);
    let mut all = Vec::new();
    // Section en cours : aucune, ou recettes à refaire ou non.
    let mut repeat = None;
    let mut cells: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("==") {
            repeat = match line.trim_matches('=').trim() {
                "Unique Sacrifices" => Some(false),
                "Repeatable Sacrifices" => Some(true),
                _ => None,
            };
            cells.clear();
            continue;
        }
        let Some(repeat) = repeat else {
            continue;
        };
        if line.starts_with("|-") || line.starts_with("|}") {
            all.extend(ritual(&std::mem::take(&mut cells), repeat));
        } else if let Some(cell) = line.strip_prefix(['!', '|']) {
            cells.push(cell.trim().to_owned());
        } else if let Some(cell) = cells.last_mut() {
            cell.push(' ');
            cell.push_str(line);
        }
    }
    all
}

/// Ligne du tableau : objets donnés, durée, objets reçus, séparés par des flèches.
fn ritual(cells: &[String], repeat: bool) -> Option<Ritual> {
    let mut cells = cells.iter().filter(|c| !c.contains('→'));
    let (gives, time, gets) = (cells.next()?, cells.next()?, cells.next()?);
    let given = offerings(gives);
    let received = offerings(gets);
    if given.is_empty() {
        return None;
    }
    let words = plain(gets);
    let any = words.split(' ').any(|word| matches!(word, "or" | "and/or"));
    Some(Ritual {
        gives: given,
        time: time.replace("sec", "s"),
        any: any && !received.is_empty(),
        note: if received.is_empty() {
            words
        } else {
            String::new()
        },
        gets: received,
        repeat,
    })
}

/// « `[[File:…|link=…]] x2<br/>[[Page|Nom]]` », une ou plusieurs fois.
fn offerings(cell: &str) -> Vec<Offering> {
    let parts = cell.split("[[File:").skip(1);
    let read = |part: &str| {
        let (_, after) = part.split_once("]]")?;
        let (count, link) = after.split_once("[[")?;
        let count = count.trim_start().strip_prefix('x').map(|c| {
            let digits = c.chars().take_while(char::is_ascii_digit);
            digits.collect::<String>()
        });
        let link = link.split("]]").next()?;
        let (page, name) = link.split_once('|').unwrap_or((link, link));
        Some(Offering {
            page: title(page.trim()),
            name: name.trim().to_owned(),
            count: count.and_then(|c| c.parse().ok()).unwrap_or(1),
        })
    };
    parts.filter_map(read).collect()
}

/// Texte seul, sans liens ni balises.
fn plain(cell: &str) -> String {
    let spaced = cell.replace("<br/>", " ").replace("<br>", " ");
    let spans = crate::article::spans(&spaced);
    let text: String = spans.iter().map(|s| s.text.as_str()).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Objet à sacrifier : sa valeur pour le cercle, et ce qu'il coûte.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Good {
    pub id: String,
    pub value: u64,
    pub cost: u64,
}

/// Objets d'un sacrifice et leur nombre, dans l'ordre de leur valeur.
pub type Combo<'a> = Vec<(&'a Good, u32)>;

/// Sacrifices les moins chers dont la valeur atteint `target`. Chacun se passe de l'objet principal
/// des précédents, sinon ils ne changeraient que d'un détail. `special` : contenus des recettes, qui
/// donneraient autre chose.
pub fn combos<'a>(
    goods: &'a [Good],
    target: u64,
    special: &[BTreeMap<String, u32>],
    most: usize,
) -> Vec<Combo<'a>> {
    let mut found = Vec::new();
    let mut left_out: HashSet<&str> = HashSet::new();
    while found.len() < most {
        let left = goods.iter().filter(|g| !left_out.contains(g.id.as_str()));
        let Some(combo) = cheapest(left.collect(), target) else {
            break;
        };
        let Some((main, _)) = combo.iter().max_by_key(|(g, n)| g.value * u64::from(*n)) else {
            break;
        };
        left_out.insert(&main.id);
        let content = combo.iter().map(|(g, n)| (g.id.clone(), *n)).collect();
        if !special.contains(&content) {
            found.push(combo);
        }
    }
    found
}

/// Remplissage exact : pour chaque nombre d'objets et chaque valeur, le coût le plus bas.
fn cheapest(mut goods: Vec<&Good>, target: u64) -> Option<Combo<'_>> {
    /// Pas des valeurs, arrondies en dessous : le total réel n'est jamais plus bas que prévu.
    const STEP: u64 = 100;
    goods.retain(|g| g.value >= STEP);
    // Inutile de garder un objet si d'autres valent autant pour moins cher.
    goods.sort_by_key(|g| (g.cost, std::cmp::Reverse(g.value)));
    let mut best = 0;
    goods.retain(|g| {
        let better = g.value.min(target) > best;
        best = best.max(g.value);
        better
    });
    let top = usize::try_from(target.div_ceil(STEP)).ok()?;
    let mut costs = vec![vec![None::<u64>; top + 1]; PLACES + 1];
    let mut from = vec![vec![(0_usize, 0_usize); top + 1]; PLACES + 1];
    costs[0][0] = Some(0);
    for count in 0..PLACES {
        for value in 0..top {
            let Some(cost) = costs[count][value] else {
                continue;
            };
            for (i, good) in goods.iter().enumerate() {
                let gained = usize::try_from(good.value / STEP).unwrap_or(top);
                let to = (value + gained).min(top);
                let cost = cost + good.cost;
                if costs[count + 1][to].is_none_or(|known| cost < known) {
                    costs[count + 1][to] = Some(cost);
                    from[count + 1][to] = (value, i);
                }
            }
        }
    }
    let ends = (1..=PLACES).filter_map(|count| Some((costs[count][top]?, count)));
    let (_, count) = ends.min()?;
    let mut picked: BTreeMap<usize, u32> = BTreeMap::new();
    let mut value = top;
    for count in (1..=count).rev() {
        let (before, i) = from[count][value];
        *picked.entry(i).or_default() += 1;
        value = before;
    }
    let mut combo: Combo = picked.into_iter().map(|(i, n)| (goods[i], n)).collect();
    combo.sort_by_key(|(good, _)| std::cmp::Reverse(good.value));
    Some(combo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offering(name: &str, count: u32) -> Offering {
        Offering {
            page: name.into(),
            name: name.into(),
            count,
        }
    }

    #[test]
    fn rituals_of_the_wiki() {
        let text = "===Cultist Circle===\n=====Unique Sacrifices=====\n{| class=\"wikitable\"\n\
            ! colspan=\"2\" |Sacrificed Item\n! Duration\n! colspan=\"2\" |Outcome\n|-\n\
            ![[File:K.png|link=Kappa]] x1<br/>[[Kappa|Kappa (Old)]]\n!<big>→</big>\n!1 h 6 min\n\
            !<big>→</big>\n![[File:A.png|link=A]]<br/>[[A]]<br/>and/or<br/>[[File:B.png]]<br/>[[B]]\
            <br/>(2 items total)\n|-\n|}\n=====Repeatable Sacrifices=====\n{|\n|-\n\
            ![[File:R.png|link=Ref]] x5<br/>[[Ref]]\n!<big>→</big>\n!11 min 6 sec\n!<big>→</big>\n\
            !Any 1 item from<br/>[[Pass#1|Season 1]].\n|-\n|}\n==Next==\n|-\n![[File:X.png]]<br/>[[X]]\n";
        let all = parse(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].gives[0].page, "Kappa");
        assert_eq!(all[0].gives[0].name, "Kappa (Old)");
        assert_eq!(all[0].gets, [offering("A", 1), offering("B", 1)]);
        assert!(all[0].any && !all[0].repeat);
        assert_eq!(all[1].gives, [offering("Ref", 5)]);
        assert_eq!(all[1].time, "11 min 6 s");
        assert_eq!(all[1].note, "Any 1 item from Season 1.");
        assert!(all[1].repeat);
    }

    fn good(id: &str, value: u64, cost: u64) -> Good {
        Good {
            id: id.into(),
            value,
            cost,
        }
    }

    fn ids(combo: &Combo) -> Vec<(String, u32)> {
        combo.iter().map(|(g, n)| (g.id.clone(), *n)).collect()
    }

    #[test]
    fn the_cheapest_sacrifices() {
        let goods = [
            good("vaccine", 250_000, 40_000),
            good("salad", 152_000, 73_000),
            good("whiskey", 50_000, 21_000),
            good("bad", 50_000, 90_000),
        ];
        let found = combos(&goods, LONG, &[], 5);
        // 250 000 + 2 × 50 000 manque la cible d'un rouble.
        assert_eq!(ids(&found[0]), [("vaccine".into(), 2)]);
        assert_eq!(ids(&found[1]), [("salad".into(), 1), ("whiskey".into(), 4)]);
        // Le whisky pesait plus que la salade : c'est lui qui est remplacé.
        assert_eq!(ids(&found[2]), [("salad".into(), 3)]);
        assert_eq!(found.len(), 3);
        for combo in &found {
            let value: u64 = combo.iter().map(|(g, n)| g.value * u64::from(*n)).sum();
            assert!(value >= LONG);
        }
    }

    #[test]
    fn a_special_recipe_is_not_a_sacrifice() {
        let goods = [good("cat", 400_000, 10), good("salad", 200_000, 20)];
        let special = [BTreeMap::from([("cat".to_owned(), 1)])];
        let found = combos(&goods, LONG, &special, 5);
        assert_eq!(found.len(), 1);
        assert_eq!(ids(&found[0]), [("salad".into(), 2)]);
    }
}
