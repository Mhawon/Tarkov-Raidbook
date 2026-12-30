//! Parties jouées : camp, issue, éliminations et statistiques, d'après les écrans de fin du jeu.
//!
//! Les places sont celles d'un cadre 16:9 de 2560 × 1440, relevées sur des captures françaises. Les
//! textes anglais viennent des traductions du jeu.

use serde::{Deserialize, Serialize};

use crate::screen::same_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Pmc,
    Scav,
}

/// Issue annoncée par le jeu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    Survived,
    /// Sorti trop tôt : le jeu ne compte pas la partie comme réussie.
    RunThrough,
    Killed,
    Missing,
    Left,
    Transit,
}

impl End {
    pub const ALL: [Self; 6] = [
        Self::Survived,
        Self::RunThrough,
        Self::Killed,
        Self::Missing,
        Self::Left,
        Self::Transit,
    ];

    /// Textes du jeu, en français puis en anglais.
    pub fn names(self) -> [&'static str; 2] {
        match self {
            Self::Survived => ["Survivant", "Survived"],
            Self::RunThrough => ["Touriste", "Run Through"],
            Self::Killed => ["Tué au combat", "Killed in Action"],
            Self::Missing => ["Disparu au combat", "Missing in Action"],
            Self::Left => ["Abandon", "Left the Action"],
            Self::Transit => ["Transféré", "Transferred"],
        }
    }

    /// Ce qui attendait l'extraction est acquis ou perdu. Aucune valeur : au joueur de le dire, une
    /// sortie trop rapide suffit à certaines étapes et pas à d'autres.
    pub fn survived(self) -> Option<bool> {
        match self {
            Self::Survived => Some(true),
            Self::Killed | Self::Missing | Self::Left => Some(false),
            Self::RunThrough | Self::Transit => None,
        }
    }
}

/// Ligne de la liste des éliminations, telle que le jeu l'écrit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kill {
    /// Rang dans la liste du jeu ; 0 s'il n'a pas été lu.
    pub number: usize,
    pub place: String,
    pub time: String,
    pub name: String,
    pub level: String,
    pub faction: String,
    /// Arme, partie du corps, distance.
    pub how: String,
}

impl Kill {
    /// Même élimination, si deux des trois repères concordent.
    fn is(&self, other: &Self) -> bool {
        let number = self.number != 0 && self.number == other.number;
        let name = self.name == other.name || same_name(&self.name, &other.name);
        usize::from(number) + usize::from(self.time == other.time) + usize::from(name) >= 2
    }
}

/// Groupe de statistiques : titre, puis nom et valeur.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatGroup {
    pub name: String,
    pub stats: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Raid {
    /// Début, en millisecondes depuis 1970 : distingue une partie d'une autre.
    pub at: u64,
    /// Noms normalisés ; plusieurs après un transit.
    pub maps: Vec<String>,
    pub side: Option<Side>,
    pub end: Option<End>,
    /// Durée donnée par le jeu, sinon mesurée par l'outil.
    #[serde(deserialize_with = "saved_seconds")]
    pub seconds: u64,
    pub exp: Option<u64>,
    /// Aucune valeur : la liste n'a pas été vue.
    pub kills: Option<Vec<Kill>>,
    pub stats: Vec<StatGroup>,
}

/// Un des écrans de fin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndPage {
    Result {
        end: Option<End>,
        seconds: Option<u64>,
        exp: Option<u64>,
    },
    Kills(Vec<Kill>),
    Stats(Vec<StatGroup>),
}

impl Raid {
    /// Reporte un écran. Le jeu fait défiler les nombres : la dernière lecture l'emporte.
    pub fn read(&mut self, page: EndPage) -> bool {
        let before = self.clone();
        match page {
            EndPage::Result { end, seconds, exp } => {
                self.end = end.or(self.end);
                self.seconds = seconds.unwrap_or(self.seconds);
                self.exp = exp.or(self.exp);
            }
            EndPage::Kills(kills) => {
                let all = self.kills.get_or_insert_default();
                // La liste défile : la même ligne est relue ailleurs, parfois avec une faute.
                let mut before = all.len();
                for kill in kills {
                    let known = all[..before].iter().position(|k| k.is(&kill));
                    if let Some(at) = known {
                        all.remove(at);
                        before -= 1;
                    }
                    all.push(kill);
                }
                all.sort_by(|a, b| a.time.cmp(&b.time).then(a.number.cmp(&b.number)));
            }
            EndPage::Stats(groups) => {
                for group in groups {
                    for (name, value) in group.stats {
                        let mut stats = self.stats.iter_mut().flat_map(|g| &mut g.stats);
                        if let Some(stat) = stats.find(|(n, _)| *n == name) {
                            stat.1 = value;
                            continue;
                        }
                        let same = |g: &StatGroup| g.name == group.name;
                        let at = self.stats.iter().position(same).unwrap_or_else(|| {
                            self.stats.push(StatGroup {
                                name: group.name.clone(),
                                stats: Vec::new(),
                            });
                            self.stats.len() - 1
                        });
                        self.stats[at].stats.push((name, value));
                    }
                }
            }
        }
        *self != before
    }

    /// Nombre d'éliminations : la liste a pu ne pas être déroulée jusqu'au bout.
    pub fn kill_count(&self) -> Option<usize> {
        let listed = self.kills.as_ref().map(|kills| {
            let last = kills.iter().map(|k| k.number).max();
            last.unwrap_or(0).max(kills.len())
        });
        let count = |name| self.stat(name).and_then(|v| v.parse::<usize>().ok());
        let counted = ["Scavs tués", "PMCs tués", "Boss tués"].map(count);
        let counted = counted.into_iter().flatten().reduce(|a, b| a + b);
        // Un nombre invraisemblable est une faute de lecture.
        let listed = listed.map(|n| {
            if n > 200 {
                self.kills.as_ref().map_or(0, Vec::len)
            } else {
                n
            }
        });
        listed.max(counted.filter(|n| *n <= 200))
    }

    /// Valeur d'une statistique, par son nom français.
    pub fn stat(&self, french: &str) -> Option<&str> {
        let names = LABELS.iter().find(|names| names[0] == french)?;
        let mut stats = self.stats.iter().flat_map(|g| &g.stats);
        let found = stats.find(|(name, _)| names.contains(&name.as_str()));
        found.map(|(_, value)| value.as_str())
    }
}

/// Texte lu, à sa place dans le cadre.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
}

/// Boutons du bas.
const FOOT: f32 = 1190.0;

/// Titre commun à tous les écrans de fin.
pub fn is_end_title(text: &str) -> bool {
    ["RAID TERMINÉ", "RAID ENDED"]
        .iter()
        .any(|title| same_name(title, text))
}

/// Statistiques connues : elles corrigent une lecture coupée par l'image de fond.
const LABELS: [[&str; 2]; 51] = [
    [
        "Réputation auprès de Fence pour extraction",
        "Successful exfil",
    ],
    [
        "Extraction par coopération opérateur et scav",
        "PMC and Scav co-op exfil",
    ],
    ["Assistance aux scavs", "Scav assistance"],
    [
        "Pénalité d'élimination de scavs",
        "Penalty for killing Scavs",
    ],
    [
        "Pénalité d'élimination de boss",
        "Penalty for killing Bosses",
    ],
    ["Élimination de traitre", "Traitor-Scav kill"],
    ["Changement de réputation total", "Overall standing change"],
    ["Zone la moins endommagée", "Least damaged area"],
    ["Nourritures consommées", "Food consumed"],
    ["Boissons consommées", "Drinks consumed"],
    ["Soins utilisés", "Medicine used"],
    ["Km parcourus", "Km traveled"],
    ["Coffres-forts déverrouillés", "Safes unlocked"],
    ["Provisions trouvées", "Provisions found"],
    ["Clés trouvées", "Keys found"],
    ["Biens à échanger trouvés", "Barter goods found"],
    ["Équipements trouvés", "Equipment found"],
    ["Accessoires d'arme trouvés", "Mods found"],
    ["Armes trouvées", "Weapons found"],
    ["Armes de jet trouvées", "Throwable weapons found"],
    ["Munitions trouvées", "Ammo found"],
    ["Argent trouvé", "Credits found"],
    ["Conteneurs trouvés", "Containers found"],
    ["Caisses ouvertes", "Cases opened"],
    ["Porte déverrouillées", "Doors unlocked"],
    ["Munitions utilisées", "Ammo used"],
    ["Quantité de sang perdue", "Blood lost"],
    ["PV guéris", "HP healed"],
    ["Corps fouillés", "Bodies looted"],
    ["Armes spéciales trouvées", "Special weapons found"],
    ["Dégâts distribués au corps", "Damage dealt to body"],
    [
        "Dégâts absorbés par les protections",
        "Damage absorbed by armor",
    ],
    ["Tirs réussis", "Hit count"],
    ["Tirs fatals", "Fatal hits"],
    ["Précision globale", "Overall accuracy"],
    ["BEARs tués", "BEARs killed"],
    ["USECs tués", "USECs killed"],
    ["Scavs tués", "Scavs killed"],
    ["PMCs tués", "PMCs killed"],
    ["Boss tués", "Bosses killed"],
    ["Éliminations au fusil d'assaut", "Assault rifle kills"],
    [
        "Éliminations au fusil de précision",
        "Bolt-action rifle kills",
    ],
    ["Éliminations au fusil-mitrailleur", "Machine gun kills"],
    ["Éliminations au pistolet-mitrailleur", "SMG kills"],
    ["Éliminations au pistolet", "Pistol kills"],
    ["Éliminations au fusil", "Shotgun kills"],
    ["Éliminations au couteau", "Melee weapon kills"],
    ["Éliminations au lance-grenades", "Grenade launcher kills"],
    ["Plus longue distance de tir", "Longest shot distance"],
    ["Plus longue série d'éliminations", "Longest kill streak"],
    ["Tirs dans la tête", "Headshots"],
];

fn label(text: &str) -> String {
    let mut known = LABELS.iter().flatten();
    let known = known.find(|name| same_name(name, text));
    // Tiret lu tantôt court, tantôt long : « niveau 11–30 ».
    known.map_or_else(
        || text.replace('–', "-").replace('’', "'"),
        |name| (*name).to_owned(),
    )
}

/// L'écran de fin que montrent ces textes, si c'en est un.
pub fn end_page(words: &[Word]) -> Option<EndPage> {
    /// Titre et sous-titre.
    const HEAD: f32 = 125.0;
    let head = || words.iter().filter(|w| w.y < HEAD);
    if !head().any(|w| is_end_title(&w.text)) {
        return None;
    }
    let titled = |names: [&str; 2]| head().any(|w| names.iter().any(|n| same_name(n, &w.text)));
    let body = words.iter().filter(|w| w.y >= HEAD && w.y < FOOT);
    if titled(["LISTE D'ÉLIMINATION(S)", "YOUR KILL LIST"]) {
        return Some(EndPage::Kills(kills(body)));
    }
    if titled(["STATISTIQUES DE RAID", "RAID STATISTICS"]) {
        return Some(EndPage::Stats(stats(body)));
    }
    let (mut end, mut seconds, mut exp) = (None, None, None);
    for word in body {
        let named = |e: &End| e.names().iter().any(|n| same_name(n, &word.text));
        end = end.or_else(|| End::ALL.into_iter().find(named));
        seconds = seconds.or_else(|| duration(&word.text));
        if word.y > 900.0 {
            exp = exp.or_else(|| experience(&word.text));
        }
    }
    // Un autre écran peut porter le même titre : expérience, compétences.
    (end.is_some() || seconds.is_some()).then_some(EndPage::Result { end, seconds, exp })
}

/// Total, après une icône où est écrit « EXP » ou « EXP+ », lue plus ou moins bien.
fn experience(text: &str) -> Option<u64> {
    let digits = text.find(|c: char| c.is_ascii_digit())?;
    let (icon, count) = text.split_at(digits);
    let count: String = count.split_whitespace().collect();
    let icon = icon.starts_with("EX") && icon.chars().count() <= 6;
    icon.then(|| count.parse().ok()).flatten()
}

/// « 00:20:22 », quelle que soit la fausse lettre lue dans l'icône d'à côté.
fn duration(text: &str) -> Option<u64> {
    let clock = text.split_whitespace().last()?;
    let parts: Vec<u64> = clock
        .split(':')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let &[hours, minutes, seconds] = parts.as_slice() else {
        return None;
    };
    (minutes < 60 && seconds < 60).then_some(two_digit_hours(hours * 3600 + minutes * 60 + seconds))
}

/// Le jeu écrit les heures sur deux chiffres : un troisième est l'icône d'à côté, collée au texte
/// (« 900:20:22 »).
fn two_digit_hours(seconds: u64) -> u64 {
    seconds % (100 * 3600)
}

/// Répare les durées enregistrées avant la 0.57.1.
fn saved_seconds<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u64, D::Error> {
    serde::Deserialize::deserialize(from).map(two_digit_hours)
}

/// Lignes de texte : ce qui est à la même hauteur, de gauche à droite.
fn rows<'a>(words: impl Iterator<Item = &'a Word>) -> Vec<Vec<&'a Word>> {
    const SAME: f32 = 16.0;
    let mut words: Vec<_> = words.collect();
    words.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<&Word>> = Vec::new();
    for word in words {
        match rows.last_mut() {
            Some(row) if word.y - row[0].y < SAME => row.push(word),
            _ => rows.push(vec![word]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    rows
}

fn kills<'a>(words: impl Iterator<Item = &'a Word>) -> Vec<Kill> {
    /// Sous les titres des colonnes.
    const TOP: f32 = 320.0;
    /// Début des colonnes : numéro, zone, heure, joueur, niveau, faction, état ; puis le bord.
    const COLUMNS: [f32; 8] = [400.0, 470.0, 760.0, 940.0, 1385.0, 1470.0, 1695.0, 2190.0];
    let mut found = Vec::new();
    // Le pointeur de la souris est pris pour un « A », et décalerait toute la ligne.
    let place = COLUMNS[0]..COLUMNS[7];
    let words = words.filter(|w| w.y >= TOP && place.contains(&w.x) && w.text.trim() != "A");
    for row in rows(words) {
        let cell = |column: usize| {
            let inside = |w: &&&Word| (COLUMNS[column]..COLUMNS[column + 1]).contains(&w.x);
            let texts = row.iter().filter(inside).map(|w| w.text.trim());
            hidden(texts.collect::<Vec<_>>().join(" "))
        };
        // Sans heure : « Aucune élimination », ou une ligne coupée par le défilement.
        let Some(time) = duration(&cell(2)) else {
            continue;
        };
        let level: String = cell(4).chars().filter(char::is_ascii_digit).collect();
        found.push(Kill {
            number: cell(0).parse().unwrap_or(0),
            place: cell(1),
            time: format!("{:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60),
            name: cell(3),
            level,
            // Sigle français du jeu, que personne n'emploie.
            faction: cell(5).replace("SMP", "PMC"),
            how: cell(6).replace(']', ")"),
        });
    }
    found
}

/// Le jeu écrit « ??? » pour ce qu'il ne dit pas, souvent lu « 777 ».
fn hidden(text: String) -> String {
    let count = text.chars().count();
    let marks = text.chars().all(|c| matches!(c, '?' | '7' | '2'));
    if marks && (count == 3 || text.contains('?')) {
        String::new()
    } else {
        text
    }
}

/// Sous le nom de la carte.
const STATS_TOP: f32 = 215.0;
/// À gauche, les icônes des groupes ; à droite, les valeurs.
const STATS_LEFT: f32 = 615.0;
const STATS_VALUES: f32 = 1680.0;
const STATS_RIGHT: f32 = 1940.0;

const GROUPS: [[&str; 2]; 4] = [
    ["Réputation", "Standing"],
    [
        "Santé et condition physique",
        "Health and physical condition",
    ],
    ["Fouille", "Looting"],
    ["Combat", "Combat"],
];

/// Lignes des statistiques : hauteur, nom, valeur.
fn stat_rows<'a>(words: impl Iterator<Item = &'a Word>) -> Vec<(f32, String, Option<&'a str>)> {
    let place = STATS_LEFT..STATS_RIGHT;
    let rows = rows(words.filter(|w| w.y >= STATS_TOP && place.contains(&w.x)));
    let read = rows.into_iter().filter_map(|row| {
        // Icônes prises pour des lettres.
        let name = row.iter().filter(|w| w.x < STATS_VALUES);
        let name: String = name
            .map(|w| w.text.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|t| t.chars().count() > 1)
            .collect::<Vec<_>>()
            .join(" ");
        let value = row.iter().rev().find(|w| w.x >= STATS_VALUES);
        let value = value.map(|w| w.text.trim());
        (!name.is_empty()).then_some((row[0].y, name, value))
    });
    read.collect()
}

/// Hauteur des statistiques lues sans leur valeur : un chiffre seul échappe à la détection.
pub fn missing_values(words: &[Word]) -> Vec<f32> {
    let body = words.iter().filter(|w| w.y < FOOT);
    let rows = stat_rows(body).into_iter();
    let missing = rows.filter(|(_, name, value)| value.is_none() && group(name).is_none());
    missing.map(|(y, ..)| y).collect()
}

fn group(text: &str) -> Option<&'static str> {
    let mut names = GROUPS.iter().flatten();
    names.find(|name| same_name(name, text)).copied()
}

fn stats<'a>(words: impl Iterator<Item = &'a Word>) -> Vec<StatGroup> {
    let mut groups: Vec<StatGroup> = Vec::new();
    for (_, name, value) in stat_rows(words) {
        if let Some(name) = group(&name) {
            groups.push(StatGroup {
                name: name.to_owned(),
                stats: Vec::new(),
            });
        } else if let Some(value) = value {
            if groups.is_empty() {
                // La liste a défilé : son titre n'est plus là.
                groups.push(StatGroup::default());
            }
            let name = label(&name);
            let value = volume(&name, value);
            groups.last_mut().unwrap().stats.push((name, value));
        }
    }
    groups.retain(|g| !g.stats.is_empty());
    groups
}

/// « 0.1l » est lu « 0.11 ».
fn volume(name: &str, value: &str) -> String {
    let litres = ["Quantité de sang perdue", "Blood lost"].contains(&name);
    match value.strip_suffix(['1', 'l', 'I', '|']) {
        Some(value) if litres => format!("{value} l"),
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &[(f32, f32, &str)]) -> Vec<Word> {
        // Lus sur une capture de 3440 de large : le cadre commence à 440.
        let word = |(x, y, text): &(f32, f32, &str)| Word {
            text: (*text).to_owned(),
            x: x - 440.0,
            y: *y,
        };
        all.iter().map(word).collect()
    }

    #[test]
    fn an_icon_read_as_a_digit_is_not_hours() {
        for text in ["00:20:22", "9 00:20:22", "900:20:22"] {
            assert_eq!(duration(text), Some(1222), "{text}");
        }
        assert_eq!(duration("901:20:22"), Some(4822));
        // Partie enregistrée avec cette faute, puis sans durée.
        let saved = |text| serde_json::from_str::<Raid>(text).unwrap().seconds;
        assert_eq!(saved(r#"{"at":1,"seconds":3241222}"#), 1222);
        assert_eq!(saved(r#"{"at":1,"seconds":1842}"#), 1842);
        assert_eq!(saved(r#"{"at":1}"#), 0);
    }

    #[test]
    fn result() {
        let page = words(&[
            (1522.0, 9.0, "RAID TERMINÉ"),
            (1567.0, 68.0, "EXTRACTION PRÉMATURÉE"),
            (1548.0, 782.0, "· Un Nom"),
            (1462.0, 847.0, "Survivant"),
            (1776.0, 872.0, "9 00:20:22"),
            (1637.0, 968.0, "EXD 1 510"),
            (1618.0, 1224.0, "SUIVANT"),
        ]);
        let expected = EndPage::Result {
            end: Some(End::Survived),
            seconds: Some(1222),
            exp: Some(1510),
        };
        assert_eq!(end_page(&page), Some(expected.clone()));
        assert_eq!(end_page(&page[1..]), None);
        let mut raid = Raid::default();
        assert!(raid.read(expected.clone()) && !raid.read(expected));
        for end in End::ALL {
            for name in end.names() {
                let page = words(&[(1522.0, 9.0, "RAID ENDED"), (1462.0, 847.0, name)]);
                assert!(
                    matches!(end_page(&page), Some(EndPage::Result { end: Some(e), .. }) if e == end)
                );
            }
        }
        // Un autre écran du même titre.
        assert_eq!(end_page(&words(&[(1522.0, 9.0, "RAID ENDED")])), None);
    }

    #[test]
    fn kill_list() {
        let head = [
            (1526.0, 17.0, "RAID TERMINÉ"),
            (1581.0, 66.0, "LISTE DÉLIMINATIONS)"),
            (2159.0, 275.0, "ÉTAT"),
            (934.0, 279.0, "ZONE"),
        ];
        let mut none = head.to_vec();
        none.push((1473.0, 655.0, "AUCUNE ÉLIMINATION"));
        assert_eq!(end_page(&words(&none)), Some(EndPage::Kills(Vec::new())));
        let mut some = head.to_vec();
        some.extend([
            (854.0, 354.0, "1"),
            (934.0, 354.0, "Littoral"),
            (1221.0, 350.0, "00:03:09"),
            (1399.0, 352.0, "Sema Ebuchiy"),
            (1856.0, 366.0, "-"),
            (1931.0, 354.0, "SCAV"),
            (2159.0, 356.0, "Tir dans la tête (AK-12, 26m]"),
            (2673.0, 580.0, "A"),
            (2000.0, 580.0, "A"),
            (1221.0, 588.0, "00:11:22"),
            (856.0, 592.0, "4"),
            (1399.0, 592.0, "777"),
            (1931.0, 592.0, "SMP"),
            (2157.0, 592.0, "?77"),
            (934.0, 594.0, "Littoral"),
            (1852.0, 596.0, "?"),
        ]);
        let Some(EndPage::Kills(kills)) = end_page(&words(&some)) else {
            panic!()
        };
        assert_eq!(kills.len(), 2);
        assert_eq!(kills[0].name, "Sema Ebuchiy");
        assert_eq!(kills[0].how, "Tir dans la tête (AK-12, 26m)");
        assert_eq!((kills[1].name.as_str(), kills[1].how.as_str()), ("", ""));
        assert_eq!((kills[1].number, kills[1].faction.as_str()), (4, "PMC"));
        // Relue après un défilement, avec une faute : la même ligne ne compte pas deux fois.
        let mut raid = Raid::default();
        raid.read(EndPage::Kills(kills.clone()));
        let mut again = kills;
        again[0].name = "Sema Ebuchly".into();
        again[1].number = 0;
        again.push(Kill {
            number: 5,
            time: "00:11:31".into(),
            ..Kill::default()
        });
        raid.read(EndPage::Kills(again));
        assert_eq!(raid.kills.as_ref().unwrap().len(), 3);
        assert_eq!(
            raid.kill_count(),
            Some(5),
            "la ligne 5 existe, d'autres n'ont pas été vues"
        );
    }

    #[test]
    fn statistics() {
        let page = words(&[
            (1522.0, 9.0, "RAID TERMINÉ"),
            (1587.0, 70.0, "STATISTIQUES DE RAID"),
            (1563.0, 138.0, "O BASE MILITAIRE"),
            (1067.0, 250.0, "Réputation"),
            (1108.0, 303.0, "Réputation auprès de Fence pourexti"),
            (1532.0, 307.0, "raction"),
            (2314.0, 307.0, "0.01"),
            (1104.0, 586.0, "Fouille"),
            (1073.0, 590.0, "淮"),
            (2294.0, 637.0, "2.025"),
            (1108.0, 641.0, "Km parcourus"),
            (689.0, 1123.0, "R"),
        ]);
        let Some(EndPage::Stats(groups)) = end_page(&page) else {
            panic!()
        };
        let mut raid = Raid::default();
        raid.read(EndPage::Stats(groups));
        assert_eq!(raid.stats.len(), 2);
        assert_eq!(raid.stats[1].name, "Fouille");
        assert_eq!(raid.stat("Km parcourus"), Some("2.025"));
        // La liste défile : la suite rejoint son groupe, un nom sans valeur n'en est pas un.
        let more = [
            Word {
                text: "Km parcourus".into(),
                x: 668.0,
                y: 240.0,
            },
            Word {
                text: "2.9".into(),
                x: 1880.0,
                y: 240.0,
            },
            Word {
                text: "Corps fouillés".into(),
                x: 668.0,
                y: 300.0,
            },
            Word {
                text: "Combat".into(),
                x: 668.0,
                y: 350.0,
            },
        ];
        assert_eq!(missing_values(&more), [300.0]);
        raid.read(EndPage::Stats(stats(more.iter())));
        assert_eq!(raid.stats.len(), 2);
        assert_eq!(raid.stat("Km parcourus"), Some("2.9"));
        let fence = raid.stat("Réputation auprès de Fence pour extraction");
        assert_eq!(fence, Some("0.01"));
    }
}
