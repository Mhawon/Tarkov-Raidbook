//! Arbre d'une quête : ses prérequis à gauche, ses suites à droite.

use std::collections::HashMap;

use crate::game::Quest;

#[derive(Debug, Clone, PartialEq)]
pub struct Node<'a> {
    pub quest: &'a Quest,
    /// Colonne : négative pour un prérequis, 0 pour la quête elle-même.
    pub column: i32,
    /// Hauteur, en lignes ; 0 pour la quête elle-même.
    pub row: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tree<'a> {
    pub nodes: Vec<Node<'a>>,
    /// Indices dans `nodes` : le prérequis, puis la quête qui en dépend. Seulement les liens directs.
    pub links: Vec<(usize, usize)>,
}

type Near = HashMap<usize, Vec<usize>>;

impl<'a> Tree<'a> {
    /// Vide si la quête est inconnue. Celles de l'autre faction sont omises.
    pub fn new(quests: &'a [Quest], id: &str, faction: Option<&str>) -> Self {
        let index: HashMap<&str, usize> = quests
            .iter()
            .enumerate()
            .filter(|(_, q)| q.id == id || q.suits(faction))
            .map(|(i, q)| (q.id.as_str(), i))
            .collect();
        let Some(&root) = index.get(id) else {
            return Self::default();
        };
        let (mut before, mut after) = (Near::new(), Near::new());
        for &i in index.values() {
            let mut required: Vec<usize> = quests[i]
                .requires
                .iter()
                .filter_map(|r| index.get(r.task.as_str()).copied())
                .collect();
            required.sort_unstable();
            required.dedup();
            for &r in &required {
                after.entry(r).or_default().push(i);
            }
            if required.is_empty() {
                // Rien d'autre à faire que débloquer le marchand. Dans l'autre sens, la quête qui
                // le débloque aurait toutes les siennes pour suites.
                let opens = |j: &usize| quests[*j].unlocks.contains(&quests[i].trader) && *j != i;
                required.extend(index.values().copied().filter(opens));
                required.sort_unstable();
            }
            before.insert(i, required);
        }
        for list in after.values_mut() {
            list.sort_by_key(|i| (&quests[*i].trader, quests[*i].level, &quests[*i].name));
        }
        let mut tree = Self::default();
        let mut places = HashMap::new();
        for (near, side) in [(&before, -1), (&after, 1)] {
            for (i, (depth, row)) in arrange(root, near, quests.len() as i32) {
                places.entry(i).or_insert_with(|| {
                    tree.nodes.push(Node {
                        quest: &quests[i],
                        column: depth * side,
                        row,
                    });
                    tree.nodes.len() - 1
                });
            }
        }
        for (&i, &to) in &places {
            let known = before[&i].iter().filter_map(|r| places.get(r));
            tree.links.extend(known.map(|&from| (from, to)));
        }
        tree.links.sort_unstable();
        tree.simplify();
        tree
    }

    /// Ligne que suit un lien entre ses deux colonnes, sans passer derrière une autre quête.
    pub fn lane(&self, from: usize, to: usize) -> f32 {
        let (from, to) = (&self.nodes[from], &self.nodes[to]);
        let between = |n: &&Node| from.column < n.column && n.column < to.column;
        let crossed: Vec<f32> = self.nodes.iter().filter(between).map(|n| n.row).collect();
        let free = |row: &f32| crossed.iter().all(|other| (other - row).abs() >= 0.5);
        let steps = (1..60).flat_map(|i| [i as f32 * 0.25, i as f32 * -0.25]);
        let mut rows = [from.row, to.row]
            .into_iter()
            .chain(steps.map(|step| from.row + step));
        rows.find(free).unwrap_or(from.row)
    }

    /// Retire les liens déjà impliqués par une chaîne plus longue : ils passeraient derrière les
    /// quêtes intermédiaires et sembleraient en partir.
    fn simplify(&mut self) {
        let all = self.links.clone();
        let detour = |from: usize, to: usize| {
            let mut seen = vec![false; self.nodes.len()];
            let next = |i: usize| all.iter().filter(move |l| l.0 == i).map(|l| l.1);
            let mut todo: Vec<_> = next(from).filter(|i| *i != to).collect();
            while let Some(i) = todo.pop() {
                if i == to {
                    return true;
                }
                if i != from && !std::mem::replace(&mut seen[i], true) {
                    todo.extend(next(i));
                }
            }
            false
        };
        self.links.retain(|(from, to)| !detour(*from, *to));
    }
}

/// Colonne et ligne de tout ce qu'on atteint depuis `root`. Une quête se place juste après la plus
/// lointaine de celles dont elle dépend, et au milieu de ses propres suites.
fn arrange(root: usize, near: &Near, limit: i32) -> Vec<(usize, (i32, f32))> {
    let mut depths = HashMap::from([(root, 0)]);
    // Les données n'ont pas de boucle ; s'il en venait une, `limit` l'arrêterait.
    let mut todo = vec![root];
    while let Some(i) = todo.pop() {
        let depth = depths[&i] + 1;
        for &next in near.get(&i).into_iter().flatten() {
            if depth < limit && next != root && depths.get(&next).is_none_or(|d| *d < depth) {
                depths.insert(next, depth);
                todo.push(next);
            }
        }
    }
    let mut placed = HashMap::new();
    let mut free = 0.0;
    place(root, near, &depths, &mut placed, &mut free);
    let middle = placed[&root];
    let place = |(i, row): (usize, f32)| (i, (depths[&i], row - middle));
    let mut all: Vec<_> = placed.into_iter().map(place).collect();
    all.sort_unstable_by_key(|(i, (depth, _))| (*depth, *i));
    all
}

/// Chaque branche occupe ses propres lignes : rien ne se recouvre.
fn place(
    i: usize,
    near: &Near,
    depths: &HashMap<usize, i32>,
    placed: &mut HashMap<usize, f32>,
    free: &mut f32,
) -> f32 {
    // Retenue d'avance : une quête à plusieurs prérequis n'est placée qu'une fois.
    placed.insert(i, 0.0);
    let mut rows = Vec::new();
    for &next in near.get(&i).into_iter().flatten() {
        if depths.get(&next) == Some(&(depths[&i] + 1)) && !placed.contains_key(&next) {
            rows.push(place(next, near, depths, placed, free));
        }
    }
    let row = match (rows.first(), rows.last()) {
        (Some(first), Some(last)) => (first + last) / 2.0,
        _ => {
            *free += 1.0;
            *free - 1.0
        }
    };
    placed.insert(i, row);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Requirement;

    fn quest(id: &str, requires: &[&str]) -> Quest {
        let requires = requires.iter().map(|task| Requirement {
            task: (*task).to_owned(),
            status: vec!["complete".to_owned()],
        });
        Quest {
            id: id.to_owned(),
            name: id.to_owned(),
            faction: "Any".to_owned(),
            requires: requires.collect(),
            ..Quest::default()
        }
    }

    fn places(tree: &Tree) -> Vec<(String, i32, f32)> {
        let all = tree.nodes.iter();
        let mut all: Vec<_> = all.map(|n| (n.quest.id.clone(), n.column, n.row)).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    #[test]
    fn both_sides() {
        // a → b → c → {d, e}, et e dépend aussi de d : une colonne plus loin.
        let quests = [
            quest("a", &[]),
            quest("b", &["a"]),
            quest("c", &["b"]),
            quest("d", &["c"]),
            quest("e", &["c", "d"]),
            quest("f", &["c"]),
            quest("seule", &[]),
        ];
        let tree = Tree::new(&quests, "c", None);
        let expected = [
            ("a", -2, 0.0),
            ("b", -1, 0.0),
            ("c", 0, 0.0),
            ("d", 1, -0.5),
            ("e", 2, -0.5),
            ("f", 1, 0.5),
        ];
        assert_eq!(
            places(&tree),
            expected.map(|(i, c, r)| (i.to_owned(), c, r))
        );
        // c → e est déjà dit par c → d → e.
        assert_eq!(tree.links.len(), 5);
        assert_eq!(Tree::new(&quests, "seule", None).nodes.len(), 1);
        assert!(Tree::new(&quests, "absente", None).nodes.is_empty());
    }

    #[test]
    fn long_links_avoid_other_quests() {
        // f attend aussi b, placée deux colonnes avant elle, avec e entre les deux.
        let quests = [
            quest("a", &[]),
            quest("b", &["a"]),
            quest("c", &["a"]),
            quest("d", &["b"]),
            quest("e", &["c"]),
            quest("f", &["e", "b"]),
        ];
        let tree = Tree::new(&quests, "a", None);
        let at = |id: &str| tree.nodes.iter().position(|n| n.quest.id == id).unwrap();
        assert!(tree.links.contains(&(at("b"), at("f"))));
        let lane = tree.lane(at("b"), at("f"));
        for id in ["d", "e"] {
            assert!((tree.nodes[at(id)].row - lane).abs() >= 0.5);
        }
        // Colonnes voisines : tout droit.
        assert_eq!(tree.lane(at("a"), at("b")), tree.nodes[at("a")].row);
    }

    #[test]
    fn loops_and_traders() {
        let looped = [quest("a", &["b"]), quest("b", &["a"]), quest("c", &["b"])];
        assert_eq!(Tree::new(&looped, "a", None).nodes.len(), 3);

        let mut quests = [
            quest("ouvre", &[]),
            quest("première", &[]),
            quest("usec", &["ouvre"]),
        ];
        quests[0].unlocks = vec!["jaeger".to_owned()];
        quests[1].trader = "jaeger".to_owned();
        quests[2].faction = "USEC".to_owned();
        let tree = Tree::new(&quests, "première", Some("BEAR"));
        assert_eq!((tree.nodes.len(), tree.links.len()), (2, 1));
        assert_eq!(Tree::new(&quests, "ouvre", Some("BEAR")).nodes.len(), 1);
    }
}
