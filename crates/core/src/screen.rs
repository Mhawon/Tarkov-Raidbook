//! Quêtes et réputations retrouvées dans le texte lu sur la page des marchands, puis dans l'onglet
//! « Quêtes » du personnage.
//!
//! Chaque ligne est comparée aux seuls noms connus, et une ligne douteuse ne donne rien. La place
//! des choses à l'écran est l'affaire de l'application.

use std::collections::{BTreeMap, BTreeSet};

use crate::extracts::{mistakes, simplify};
use crate::game::{GameData, Quest};
use crate::profile::{MAX_LEVEL, Profile, QuestState, Rules};
use crate::story::{Chapter, ChapterRecord, StoryStep};

/// État d'une quête d'après le fond de sa ligne : bleu si elle est terminée, orange si elle est en
/// cours, rouge si elle ne peut pas encore être prise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Done,
    Current,
    Locked,
}

/// D'après la teinte seule : la luminosité change au survol. Gris et noir ne disent rien.
pub fn row(back: [u8; 3]) -> Option<Row> {
    let [red, green, blue] = back.map(i32::from);
    let most = red.max(blue);
    if most < 16 || (red - blue).abs() * 10 < most * 3 {
        None
    } else if blue > red {
        Some(Row::Done)
    } else if (green - blue) * 3 < red - blue {
        Some(Row::Locked)
    } else {
        Some(Row::Current)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Standing {
    pub level: Option<u32>,
    pub reputation: Option<f64>,
}

/// Ce qui a été lu depuis le début de la lecture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// Niveau du joueur.
    pub level: Option<u32>,
    pub traders: BTreeMap<String, Standing>,
    /// Lignes vues, sous chaque état. Une même ligne est lue plusieurs fois pendant le défilement.
    quests: BTreeMap<String, [u32; 2]>,
    /// Verrouillées dans le jeu.
    locked: BTreeSet<String>,
    /// Quêtes du même nom, impossibles à distinguer.
    twins: BTreeSet<String>,
    /// Reconnues, quel que soit leur état.
    seen: BTreeSet<String>,
    /// Lignes de l'onglet « Quêtes » du personnage : toutes les quêtes acceptées, même celles des
    /// marchands sans page. Plusieurs identifiants si elles portent le même nom.
    accepted: BTreeSet<Vec<String>>,
    /// Lignes de cet onglet absentes du catalogue.
    unknown: Vec<String>,
    /// Chapitres de l'histoire ouverts un par un.
    pub story: BTreeMap<String, ChapterRecord>,
}

impl Reading {
    /// Ajoute ce que montre un chapitre ouvert. `done` : aucune valeur si l'état n'a pas été
    /// reconnu.
    pub fn chapter(&mut self, name: &str, done: Option<bool>, steps: &[StoryStep]) {
        let id = Chapter::named(name).map(|c| c.id.to_owned());
        // Un chapitre inconnu garde son nom, lu parfois avec une faute.
        let id = id
            .or_else(|| self.story.keys().find(|k| same_name(k, name)).cloned())
            .unwrap_or_else(|| name.to_owned());
        let record = self.story.entry(id).or_default();
        if record.name.is_empty() {
            name.clone_into(&mut record.name);
        }
        record.done = done.unwrap_or(record.done);
        record.sure |= done.is_some();
        record.merge(steps);
    }

    /// Ajoute une ligne de la liste. `found` : le résultat de `named_quests`.
    pub fn add(&mut self, found: &[&Quest], row: Option<Row>) {
        self.seen.extend(found.iter().map(|q| q.id.clone()));
        match (found, row) {
            ([quest], Some(Row::Locked)) => {
                self.locked.insert(quest.id.clone());
            }
            ([quest], Some(row)) => {
                self.quests.entry(quest.id.clone()).or_default()[row as usize] += 1;
            }
            ([_, _, ..], Some(_)) => self.twins.extend(found.iter().map(|q| q.id.clone())),
            _ => {}
        }
    }

    /// Ajoute une ligne de l'onglet « Quêtes ». `found` : le résultat de `named_quests`.
    pub fn accept(&mut self, found: &[&Quest], line: &str) {
        if !found.is_empty() {
            let ids = found.iter().map(|q| q.id.clone());
            self.accepted.insert(ids.collect());
        } else if line.chars().filter(|c| c.is_alphabetic()).count() >= 4
            // La même ligne, relue pendant le défilement.
            && !self.unknown.iter().any(|known| same_name(known, line))
        {
            self.unknown.push(line.trim().to_owned());
        }
    }

    /// Nombre de quêtes lues dans l'onglet « Quêtes », au catalogue ou non.
    pub fn accepted(&self) -> usize {
        self.accepted.len() + self.unknown.len()
    }

    /// Lignes de l'onglet « Quêtes » absentes du catalogue.
    pub fn unlisted(&self) -> usize {
        self.unknown.len()
    }

    /// État lu le plus souvent pour une quête.
    fn state(&self, quest: &str) -> Option<Row> {
        match self.quests.get(quest) {
            Some([done, current]) if done >= current => Some(Row::Done),
            Some(_) => Some(Row::Current),
            None => self.locked.contains(quest).then_some(Row::Locked),
        }
    }

    /// Quêtes de ce marchand lues comme terminées, puis en cours.
    pub fn tally(&self, game: &GameData, trader: &str) -> [usize; 2] {
        let quests = game.quests.iter().filter(|q| q.trader == trader);
        let states: Vec<_> = quests.filter_map(|q| self.state(&q.id)).collect();
        [Row::Done, Row::Current].map(|row| states.iter().filter(|s| **s == row).count())
    }

    /// Quêtes reconnues depuis `old`, par leur nom, dans l'ordre du catalogue.
    pub fn news(&self, old: &Self, game: &GameData) -> Vec<(String, Option<Row>)> {
        let accepted = self.accepted.difference(&old.accepted);
        // Un même nom pour plusieurs quêtes : une seule ligne.
        let accepted: BTreeSet<_> = accepted.filter_map(|ids| ids.first()).collect();
        let mut names = Vec::new();
        for quest in &game.quests {
            let row = if accepted.contains(&quest.id) {
                Some(Row::Current)
            } else if self.seen.contains(&quest.id) && !old.seen.contains(&quest.id) {
                self.state(&quest.id)
            } else {
                continue;
            };
            if !names.iter().any(|(name, _)| *name == quest.name) {
                names.push((quest.name.clone(), row));
            }
        }
        let unknown = self.unknown.iter().skip(old.unknown.len());
        names.extend(unknown.map(|name| (name.clone(), None)));
        names
    }

    /// Nombre de quêtes de ce marchand reconnues à l'écran.
    pub fn count(&self, game: &GameData, trader: &str) -> usize {
        let quests = game.quests.iter().filter(|q| q.trader == trader);
        quests.filter(|q| self.seen.contains(&q.id)).count()
    }

    pub fn is_empty(&self) -> bool {
        let nothing = |s: &Standing| *s == Standing::default();
        self.level.is_none()
            && self.traders.values().all(nothing)
            && self.quests.is_empty()
            && self.accepted.is_empty()
            && self.story.is_empty()
    }

    /// Profil corrigé d'après cette lecture, à montrer avant de l'accepter.
    pub fn apply(&self, old: &Profile, game: &GameData, now: u64) -> ScreenImport {
        let mut profile = old.clone();
        if let Some(level) = self.level {
            profile.set_level(level.clamp(1, MAX_LEVEL), game);
        }
        for (id, standing) in &self.traders {
            if let Some(reputation) = standing.reputation {
                profile.set_reputation(id, reputation, game);
            }
            // L'argent dépensé compte aussi, mais n'est pas dans les données : l'insigne du jeu
            // l'emporte sur le calcul.
            if let Some(level) = standing.level {
                let mut record = profile.trader(id);
                record.level = level;
                profile.traders.insert(id.clone(), record);
            }
        }
        profile.add_story(&self.story);
        let known = |id: &String| game.quest(id);
        let (mut done, mut taken, mut doubtful) = (Vec::new(), Vec::new(), Vec::new());
        let faction = profile.faction.clone();
        let suits = |id: &&String| known(id).is_some_and(|q| q.suits(faction.as_deref()));
        // L'onglet « Quêtes » fait foi : tout ce qu'il contient est accepté.
        let mut accepted = BTreeSet::new();
        for ids in &self.accepted {
            let mut own: Vec<_> = ids.iter().filter(suits).collect();
            if ids.len() == 1 {
                own = ids.iter().collect();
            }
            match own[..] {
                [id] => {
                    accepted.insert(id.clone());
                }
                // Même nom, même camp : celle que les marchands ou le profil disent en cours.
                _ => {
                    let current = |id: &&&String| {
                        let read = self.quests.get(**id);
                        read.is_some_and(|[blue, orange]| orange > blue)
                            || read.is_none() && old.state(id) == Some(QuestState::Taken)
                    };
                    let current: Vec<_> = own.iter().filter(current).collect();
                    match current[..] {
                        [id] => {
                            accepted.insert((*id).clone());
                        }
                        _ => doubtful.extend(own.into_iter().cloned()),
                    }
                }
            }
        }
        for id in &accepted {
            if known(id).is_some() && profile.state(id) != Some(QuestState::Taken) {
                taken.push(id.clone());
                profile.set_quest(id, Some(QuestState::Taken), 0);
            }
        }
        for (id, [blue, orange]) in &self.quests {
            let Some(quest) = known(id) else { continue };
            if accepted.contains(id) || doubtful.contains(id) {
                continue;
            }
            let state = match blue.cmp(orange) {
                std::cmp::Ordering::Greater => QuestState::Done,
                std::cmp::Ordering::Less => QuestState::Taken,
                std::cmp::Ordering::Equal => {
                    doubtful.push(id.clone());
                    continue;
                }
            };
            // Hors d'atteinte à ce niveau : la couleur a été mal comprise.
            let trader = profile.trader(&quest.trader).level;
            if quest.level > profile.level || quest.tier.is_some_and(|tier| tier > trader) {
                doubtful.push(id.clone());
                continue;
            }
            if profile.state(id) != Some(state) {
                match state {
                    QuestState::Done => done.push(id.clone()),
                    _ => taken.push(id.clone()),
                }
                profile.set_quest(id, Some(state), 0);
            }
        }
        let twins = self.twins.iter().filter(|id| profile.state(id).is_none());
        for id in twins.filter(suits) {
            if !doubtful.contains(id) {
                doubtful.push(id.clone());
            }
        }
        let mut deduced = Vec::new();
        let read: BTreeSet<_> = self.quests.keys().chain(&accepted).collect();
        for id in &read {
            let id = id.as_str();
            if profile.state(id).is_none() || doubtful.iter().any(|d| d == id) {
                continue;
            }
            for (id, state) in Rules::new(&game.quests, &profile, now).implied(id) {
                // Lue à l'écran : ce qui a été vu l'emporte sur la déduction.
                if !read.contains(&id) {
                    profile.set_quest(&id, Some(state), 0);
                    deduced.push(id);
                }
            }
        }
        if !profile.ready {
            profile.ready = true;
            // Les anciens journaux n'apprendraient rien de plus, sauf si aucune quête n'a été lue.
            if !read.is_empty() {
                profile.seen = now;
            }
        }
        // Le défilement a pu s'arrêter trop tôt : signalées, sans rien changer.
        let quests = game.quests.iter().map(|q| &q.id);
        let missing = quests.filter(|id| {
            let tab = |ids: &Vec<String>| ids.contains(id);
            !self.accepted.is_empty()
                && profile.state(id) == Some(QuestState::Taken)
                && !self.accepted.iter().any(tab)
        });
        let missing = missing.cloned().collect();
        // Une quête échouée peut avoir la même couleur.
        let begun = |id: &&String| {
            !read.contains(id)
                && matches!(
                    profile.state(id),
                    Some(QuestState::Taken | QuestState::Done)
                )
        };
        let locked = self.locked.iter().filter(begun).cloned().collect();
        let accepted = self.accepted.iter().flatten();
        let seen = self.seen.iter().chain(accepted).cloned().collect();
        ScreenImport {
            profile,
            done,
            taken,
            deduced,
            doubtful,
            missing,
            unknown: self.unknown.clone(),
            locked,
            seen,
            tab_read: !self.accepted.is_empty(),
        }
    }
}

/// Changements tirés d'une lecture. Les quêtes déjà dans cet état ne sont pas citées.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenImport {
    pub profile: Profile,
    pub done: Vec<String>,
    pub taken: Vec<String>,
    /// Déduites des prérequis.
    pub deduced: Vec<String>,
    /// À vérifier à la main : laissées telles quelles.
    pub doubtful: Vec<String>,
    /// En cours dans le profil, mais pas vues dans l'onglet « Quêtes » s'il a été lu.
    pub missing: Vec<String>,
    /// Noms lus dans cet onglet et absents du catalogue.
    pub unknown: Vec<String>,
    /// Commencées dans le profil, verrouillées dans le jeu.
    pub locked: Vec<String>,
    /// Reconnues à l'écran, quel que soit leur état.
    pub seen: BTreeSet<String>,
    /// L'onglet « Quêtes » a été lu.
    pub tab_read: bool,
}

/// Dernier nombre d'un nom (« Partie 2 ») : les quêtes d'une série ne diffèrent que par lui.
fn number(name: &str) -> Option<&str> {
    let start = name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    Some(&name[start..]).filter(|n| !n.is_empty())
}

/// Fautes entre un nom et une ligne entière ; aucune valeur si ce n'est pas lui.
fn distance(name: &str, line: &str) -> Option<usize> {
    let last = number(name);
    if last != number(line.trim()) {
        return None;
    }
    let (name, line) = (simplify(name), simplify(line));
    // « Partie 21 » lue « Partie z1 » : ce n'est pas la partie 1.
    let before = |text: &[char]| text.iter().rev().nth(last.map_or(0, str::len)).copied();
    if last.is_some() && before(&name) != before(&line) {
        return None;
    }
    // `mistakes` cherche dans une partie de la ligne : dans les deux sens, la ligne est comparée
    // en entier.
    let wrong = mistakes(&name, &line).max(mistakes(&line, &name));
    let gap = name.len().abs_diff(line.len());
    let wrong = wrong.max(gap);
    (!name.is_empty() && wrong <= name.len() / 6).then_some(wrong)
}

/// La ligne entière est ce nom, à quelques fautes près.
pub fn same_name(name: &str, line: &str) -> bool {
    distance(name, line).is_some()
}

/// Quêtes dont le nom est celui de cette ligne : plusieurs si elles portent le même, aucune si deux
/// noms différents conviennent autant. `quests` : celles du marchand affiché, si possible.
pub fn named_quests<'a>(quests: impl IntoIterator<Item = &'a Quest>, line: &str) -> Vec<&'a Quest> {
    let (mut best, mut found) = (usize::MAX, Vec::<(&Quest, Vec<char>)>::new());
    for quest in quests {
        let scored = quest
            .names
            .iter()
            .filter_map(|n| Some((distance(n, line)?, n)));
        let Some((wrong, name)) = scored.min_by_key(|(wrong, _)| *wrong) else {
            continue;
        };
        if wrong < best {
            best = wrong;
            found.clear();
        }
        if wrong == best {
            found.push((quest, simplify(name)));
        }
    }
    let same = found.windows(2).all(|pair| pair[0].1 == pair[1].1);
    if same {
        found.into_iter().map(|(quest, _)| quest).collect()
    } else {
        Vec::new()
    }
}

/// Réputation écrite seule sur une ligne : « 0.25 », « +0,25 », « -1.30 ». Deux décimales au moins
/// (trois chez Fence), sinon c'est un prix, un niveau ou une heure.
pub fn reputation(line: &str) -> Option<f64> {
    let text = line.trim().replace(',', ".").replace(['−', '–'], "-");
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text.strip_prefix('+').unwrap_or(&text)),
    };
    let (whole, decimals) = digits.trim().split_once('.')?;
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !number(whole) || !number(decimals) || whole.len() > 2 || !(2..=3).contains(&decimals.len())
    {
        return None;
    }
    let value: f64 = format!("{whole}.{decimals}").parse().ok()?;
    Some(sign * value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(id: &str, names: &[&str]) -> Quest {
        Quest {
            id: id.to_owned(),
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            ..Quest::default()
        }
    }

    #[test]
    fn a_chapter_keeps_its_state_when_it_was_not_recognized() {
        let step = StoryStep {
            text: "Parlez à Skier".into(),
            ..StoryStep::default()
        };
        let mut profile = Profile::default();
        let mut read = |done| {
            let mut reading = Reading::default();
            reading.chapter("Excursion", done, std::slice::from_ref(&step));
            profile.add_story(&reading.story);
            // Tel qu'il sera relu au prochain lancement.
            let saved = serde_json::to_string(&profile).unwrap();
            profile = serde_json::from_str(&saved).unwrap();
            assert_eq!(profile.story["tour"].steps.len(), 1);
            profile.story["tour"].done
        };
        assert!(!read(None));
        assert!(read(Some(true)));
        assert!(read(None));
        assert!(!read(Some(false)));
    }

    #[test]
    fn news_since_the_last_look() {
        let quests: Vec<_> = ["a", "b", "c"]
            .map(|id| Quest {
                name: id.to_uppercase(),
                trader: "t".to_owned(),
                ..quest(id, &[])
            })
            .into();
        let mut reading = Reading::default();
        reading.add(&[&quests[0]], Some(Row::Done));
        let old = reading.clone();
        reading.add(&[&quests[0]], Some(Row::Done));
        reading.add(&[&quests[1]], Some(Row::Current));
        reading.accept(&[], "Inconnue");
        let game = GameData {
            quests,
            ..GameData::default()
        };
        assert_eq!(
            reading.news(&old, &game),
            [
                ("B".to_owned(), Some(Row::Current)),
                ("Inconnue".to_owned(), None)
            ]
        );
        assert_eq!(reading.tally(&game, "t"), [1, 1]);
        assert_eq!(reading.unlisted(), 1);
    }

    #[test]
    fn names_a_quest() {
        let quests = [
            quest("bait", &["Appâtage", "Chumming"]),
            quest("s2", &["Signal - Partie 2", "Signal - Part 2"]),
            quest("s3", &["Signal - Partie 3", "Signal - Part 3"]),
            quest("bear", &["Contact", "Contact"]),
            quest("usec", &["Contact", "Contact"]),
        ];
        let ids = |line: &str| -> Vec<&str> {
            let found = named_quests(&quests, line);
            found.into_iter().map(|q| q.id.as_str()).collect()
        };
        assert_eq!(ids("Appatage"), ["bait"]);
        assert_eq!(ids("CHUMMlNG"), ["bait"]);
        assert_eq!(ids("Signa1-Partie 3"), ["s3"]);
        assert_eq!(ids("Contact"), ["bear", "usec"]);
        // Numéro perdu, phrase qui cite la quête, texte sans rapport : rien.
        for line in [
            "Signal - Partie",
            "Signal - Partie z3",
            "Rendre la quête Appâtage",
            "25",
            "",
        ] {
            assert!(ids(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn colors_of_the_list() {
        // Relevées sur une capture du jeu : terminées, en cours, puis fond et titres.
        for back in [[13, 25, 30], [17, 27, 33], [14, 26, 32]] {
            assert_eq!(row(back), Some(Row::Done));
        }
        assert_eq!(row([32, 23, 9]), Some(Row::Current));
        for back in [[36, 10, 9], [60, 18, 20], [30, 12, 8]] {
            assert_eq!(row(back), Some(Row::Locked));
        }
        for back in [[1, 2, 1], [34, 34, 28], [60, 60, 60]] {
            assert_eq!(row(back), None);
        }
    }

    #[test]
    fn a_reading_corrects_the_profile() {
        let mut quests = vec![
            quest("faite", &["A"]),
            quest("encours", &["B"]),
            quest("rouverte", &["C"]),
            quest("trop haute", &["D"]),
            quest("bear", &["E"]),
            quest("usec", &["E"]),
        ];
        quests[3].level = 40;
        quests[4].faction = "BEAR".into();
        quests[5].faction = "USEC".into();
        let game = GameData {
            quests: quests.clone(),
            ..GameData::default()
        };
        let mut old = Profile {
            ready: true,
            seen: 5,
            faction: Some("BEAR".into()),
            ..Profile::default()
        };
        old.set_quest("rouverte", Some(QuestState::Done), 3);
        let mut reading = Reading::default();
        assert!(reading.is_empty());
        reading.traders.insert("prapor".into(), Standing::default());
        assert!(reading.is_empty());
        let fresh = reading.apply(&Profile::default(), &game, 100).profile;
        assert_eq!((fresh.ready, fresh.seen), (true, 0));
        reading.level = Some(27);
        let standing = Standing {
            level: Some(3),
            reputation: Some(3.35),
        };
        reading.traders.insert("prapor".into(), standing);
        reading.add(&[&quests[0]], Some(Row::Done));
        reading.add(&[&quests[0]], Some(Row::Done));
        reading.add(&[&quests[0]], Some(Row::Current));
        reading.add(&[&quests[1]], Some(Row::Current));
        reading.add(&[&quests[2]], Some(Row::Current));
        reading.add(&[&quests[3]], Some(Row::Done));
        reading.add(&[&quests[4], &quests[5]], Some(Row::Done));
        let result = reading.apply(&old, &game, 100);
        assert_eq!(result.done, ["faite"]);
        assert_eq!(result.taken, ["encours", "rouverte"]);
        assert_eq!(result.doubtful, ["trop haute", "bear"]);
        let profile = result.profile;
        assert_eq!((profile.level, profile.seen), (27, 5));
        let trader = profile.trader("prapor");
        assert_eq!((trader.level, trader.reputation), (3, 3.35));
        assert_eq!(profile.state("rouverte"), Some(QuestState::Taken));
    }

    #[test]
    fn the_quest_tab_has_the_last_word() {
        let mut quests = vec![
            quest("btr", &["Protégez le ciel"]),
            quest("before", &["Désorienter"]),
            quest("blue", &["Vitamins"]),
            quest("left", &["Nostalgie"]),
            quest("bear", &["Swag - Partie 1"]),
            quest("usec", &["Swag - Partie 1"]),
            quest("n1", &["Nouveau départ"]),
            quest("n2", &["Nouveau départ"]),
        ];
        for quest in &mut quests {
            quest.faction = "Any".into();
        }
        // Au-dessus du niveau lu : acceptée quand même, l'onglet le dit.
        quests[0].level = 40;
        quests[0].requires = vec![crate::game::Requirement {
            task: "before".into(),
            status: vec!["complete".into()],
        }];
        quests[4].faction = "BEAR".into();
        quests[5].faction = "USEC".into();
        let game = GameData {
            quests: quests.clone(),
            ..GameData::default()
        };
        let mut old = Profile {
            ready: true,
            faction: Some("BEAR".into()),
            ..Profile::default()
        };
        old.set_quest("left", Some(QuestState::Taken), 1);
        let mut reading = Reading::default();
        reading.add(&[&quests[2]], Some(Row::Done));
        reading.add(&[&quests[3]], Some(Row::Current));
        // Rien n'est signalé tant que l'onglet n'a pas été lu.
        assert!(reading.apply(&old, &game, 9).missing.is_empty());
        for line in [
            "Protégez le ciel",
            "Vitamins",
            "Swag - Partie 1",
            "Nouveau départ",
            "Nouvelle quête",
            "Nouvel1e quête",
            "0%",
        ] {
            reading.accept(&named_quests(&quests, line), line);
        }
        assert_eq!(reading.accepted(), 5);
        let result = reading.apply(&old, &game, 9);
        assert_eq!(result.taken, ["bear", "blue", "btr"]);
        assert_eq!(result.deduced, ["before"]);
        assert_eq!(result.doubtful, ["n1", "n2"]);
        assert_eq!(result.missing, ["left"]);
        assert_eq!(result.unknown, ["Nouvelle quête"]);
        assert_eq!(result.profile.state("left"), Some(QuestState::Taken));
        // Des homonymes du même camp : le profil départage.
        old.set_quest("n2", Some(QuestState::Taken), 1);
        let result = reading.apply(&old, &game, 9);
        assert!(result.doubtful.is_empty());
        assert_eq!(result.profile.state("n1"), None);
    }

    #[test]
    fn reads_a_reputation() {
        assert_eq!(reputation("+0,25"), Some(0.25));
        assert_eq!(reputation(" 6.00 "), Some(6.0));
        assert_eq!(reputation("−1.30"), Some(-1.3));
        assert_eq!(reputation("2.594"), Some(2.594));
        for line in [
            "0.2", "00:03", "12", "1 250.00", "125.00", "1.3.5", "a.25", "",
        ] {
            assert_eq!(reputation(line), None, "{line}");
        }
    }
}
