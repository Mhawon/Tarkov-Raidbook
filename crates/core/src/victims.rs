//! Qui a été éliminé : boss, garde de tel boss, raider… d'après la liste de fin de partie.
//!
//! Le jeu y écrit un rôle (« Garde », « Boss », « Raider »…) et un nom. Le rôle fait foi : un Scav
//! ordinaire peut s'appeler « Zavodskoy » comme les gardes de Reshala. Le nom dit de quel boss il
//! s'agit ; en cas de doute, la carte tranche, sinon rien n'est affirmé.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::api::Lang;
use crate::extracts::simplify;
use crate::game::GameMap;
use crate::raid::Kill;
use crate::screen::same_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rank {
    Pmc,
    Scav,
    Boss,
    Guard,
    /// Raiders, renégats, soldats, cultistes, infectés.
    Special,
    Unknown,
}

/// Boss, gardes d'un boss ou groupe.
#[derive(Debug, PartialEq, Eq)]
pub struct Gang {
    /// Sa liste de noms dans `assets/names.json`, s'il en a une.
    list: &'static str,
    pub rank: Rank,
    /// Boss, ou nom du groupe, en français puis en anglais.
    names: [&'static str; 2],
    /// Autres noms écrits par le jeu.
    also: &'static [&'static str],
    /// Mots présents dans le nom de tous ses membres.
    family: &'static [&'static str],
    /// Identifiants de ses fiches ; les données n'en gardent qu'une par nom.
    pub foes: &'static [&'static str],
    /// Noms, chez tarkov.dev, de ce qui dit sa présence sur une carte.
    signs: &'static [&'static str],
}

impl Gang {
    /// « Garde de Reshala », « Raider »… Rien pour un boss : son nom suffit.
    pub fn title(&self, lang: Lang) -> Option<String> {
        let name = self.names[usize::from(lang == Lang::En)];
        match (self.rank, lang) {
            (Rank::Boss, _) => None,
            (Rank::Guard, Lang::Fr) => Some(format!("Garde de {name}")),
            (Rank::Guard, Lang::En) => Some(format!("{name}'s guard")),
            _ => Some(name.to_owned()),
        }
    }

    pub fn portrait<'a>(&self, maps: &'a [GameMap]) -> Option<&'a str> {
        let mut bosses = maps.iter().flat_map(|m| &m.bosses);
        // Big Pipe se signale par Knight, mais n'a pas son visage.
        let mine = |name: &str| match self.rank {
            Rank::Boss => self.names[0] == name,
            _ => self.signs.contains(&name),
        };
        let boss = bosses.find(|b| mine(&b.name) && b.portrait.is_some());
        boss?.portrait.as_deref()
    }

    fn is_here(&self, maps: &[&GameMap]) -> bool {
        let mut bosses = maps.iter().flat_map(|m| &m.bosses);
        bosses.any(|b| self.signs.contains(&b.name.as_str()))
    }
}

const NONE: &[&str] = &[];

const fn boss(
    name: &'static str,
    also: &'static [&'static str],
    foes: &'static [&'static str],
    signs: &'static [&'static str],
) -> Gang {
    Gang {
        list: "",
        rank: Rank::Boss,
        names: [name, name],
        also,
        family: NONE,
        foes,
        signs,
    }
}

const fn guard(
    list: &'static str,
    name: &'static str,
    also: &'static [&'static str],
    family: &'static [&'static str],
    foes: &'static [&'static str],
    signs: &'static [&'static str],
) -> Gang {
    Gang {
        list,
        rank: Rank::Guard,
        names: [name, name],
        also,
        family,
        foes,
        signs,
    }
}

const fn group(
    list: &'static str,
    names: [&'static str; 2],
    also: &'static [&'static str],
    foes: &'static [&'static str],
    signs: &'static [&'static str],
) -> Gang {
    Gang {
        list,
        rank: Rank::Special,
        names,
        also,
        family: NONE,
        foes,
        signs,
    }
}

const CULTISTS: &[&str] = &["Prêtre Cultiste", "Cultist Priest"];

static RAIDERS: Gang = group(
    "raider",
    ["Raider", "Raider"],
    NONE,
    &["PmcBot"],
    &["Raider"],
);
static ROGUES: Gang = group(
    "rogue",
    ["Renégat", "Rogue"],
    NONE,
    &["ExUsec", "exUsecFree"],
    &["Renégat", "Rogue"],
);
static SOLDIERS: Gang = group(
    "ruaf",
    ["Soldat RUAF", "RUAF soldier"],
    NONE,
    &["vsRF", "Sentry", "vsRFSniper"],
    &["AF"],
);
static INFECTED: Gang = group("", ["Infecté", "Infected"], NONE, NONE, NONE);

/// Noms du wiki et transcriptions du jeu ; les listes de surnoms sont dans `assets/names.json`.
static GANGS: &[Gang] = &[
    boss("Reshala", NONE, &["bossBully"], &["Reshala"]),
    boss("Glukhar", &["Gluhar"], &["bossGluhar"], &["Glukhar"]),
    boss("Shturman", NONE, &["bossKojaniy"], &["Shturman"]),
    boss("Sanitar", NONE, &["bossSanitar"], &["Sanitar"]),
    boss("Kaban", NONE, &["bossBoar"], &["Kaban"]),
    boss(
        "Kollontay",
        &["Kolontay"],
        &["bossKolontay"],
        &["Kollontay"],
    ),
    boss("Zryachiy", NONE, &["bossZryachiy"], &["Zryachiy"]),
    boss(
        "Killa",
        &["Vengeful Killa"],
        &["bossKilla", "bossKillaAgro"],
        &["Killa"],
    ),
    boss(
        "Tagilla",
        &["Shadow of Tagilla"],
        &["bossTagilla", "bossTagillaAgro"],
        &["Tagilla"],
    ),
    boss("Partisan", &["Partizan"], &["bossPartisan"], &["Partisan"]),
    boss("Knight", NONE, &["bossKnight"], &["Knight"]),
    boss("Big Pipe", NONE, &["followerBigPipe"], &["Knight"]),
    boss("Birdeye", NONE, &["followerBirdEye"], &["Knight"]),
    boss("Povodyr", NONE, &["bossPovadyr"], &["Povodyr"]),
    // Venu pour un évènement : il n'a plus de fiche.
    boss("Scourge", NONE, NONE, &["Scourge"]),
    boss(
        "The Wedge",
        &["Wedge"],
        &["bossWedge", "bossWedgeLab"],
        &["The Wedge", "The Wedge (Labs)"],
    ),
    guard(
        "",
        "Reshala",
        NONE,
        &["Zavodskoy"],
        &["followerBully"],
        &["Reshala"],
    ),
    guard(
        "",
        "Shturman",
        NONE,
        &["Svetloozerskiy"],
        &["followerKojaniy"],
        &["Shturman"],
    ),
    guard(
        "glukhar",
        "Glukhar",
        NONE,
        NONE,
        &[
            "followerGluharAssault",
            "followerGluharSecurity",
            "followerGluharScout",
        ],
        &["Glukhar"],
    ),
    guard("kaban", "Kaban", NONE, NONE, &["followerBoar"], &["Kaban"]),
    guard(
        "kollontay",
        "Kollontay",
        NONE,
        &["Desantnik", "Nikolaevich", "brat"],
        &["followerKolontayAssault", "followerKolontaySecurity"],
        &["Kollontay"],
    ),
    guard(
        "sanitar",
        "Sanitar",
        NONE,
        NONE,
        &["followerSanitar"],
        &["Sanitar"],
    ),
    guard(
        "",
        "Zryachiy",
        &["Sektant"],
        NONE,
        &["followerZryachiy"],
        &["Zryachiy"],
    ),
    guard("scourge", "Scourge", NONE, NONE, NONE, &["Scourge"]),
    group(
        "black",
        ["Black Division", "Black Division"],
        NONE,
        &["blackDivision", "followerBullyBlackDiv", "pmcBotBlackDiv"],
        &["Black Div.", "Black\nDivision"],
    ),
    group(
        "",
        ["Cultiste", "Cultist"],
        &["Sektant"],
        &["sectantWarrior"],
        CULTISTS,
    ),
    group(
        "",
        ["Prêtre cultiste", "Cultist priest"],
        &["Zhrec"],
        &["sectantPriest"],
        CULTISTS,
    ),
    group(
        "",
        ["Père Noël", "Santa Claus"],
        &["Ded Moroz", "Santa Claus"],
        &["gifter"],
        &["Père Noël", "Santa Claus"],
    ),
    group(
        "",
        ["Contrebandier", "Smuggler"],
        NONE,
        &["arenaFighterEvent"],
        NONE,
    ),
];

/// Tous les groupes qui ont ce nom entier, écrit sans ce que la lecture confond.
static NAMES: LazyLock<HashMap<Vec<char>, Vec<&'static Gang>>> = LazyLock::new(|| {
    let lists: HashMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../../assets/names.json")).expect("table embarquée");
    let mut all: HashMap<_, Vec<_>> = HashMap::new();
    for gang in GANGS.iter().chain([&RAIDERS, &ROGUES, &SOLDIERS]) {
        let own = gang.names.iter().filter(|_| gang.rank == Rank::Boss);
        let own = own.chain(gang.also).copied();
        let listed = lists.get(gang.list).into_iter().flatten();
        for name in own.chain(listed.map(String::as_str)) {
            let gangs: &mut Vec<&Gang> = all.entry(simplify(name)).or_default();
            if !gangs.contains(&gang) {
                gangs.push(gang);
            }
        }
    }
    all
});

/// Groupes possibles pour ce nom.
fn gangs(name: &str) -> Vec<&'static Gang> {
    let family = |g: &&Gang| {
        let mut words = name.split_whitespace();
        words.any(|w| g.family.iter().any(|f| same_name(f, w)))
    };
    let found: Vec<_> = GANGS.iter().filter(family).collect();
    if !found.is_empty() {
        return found;
    }
    if let Some(gangs) = NAMES.get(&simplify(name)) {
        return gangs.clone();
    }
    // Avec une faute de lecture ; les noms courts n'en supportent aucune.
    let mut found: Vec<&Gang> = Vec::new();
    for (known, gangs) in NAMES.iter() {
        if same_name(&known.iter().collect::<String>(), name) {
            found.extend(
                gangs
                    .iter()
                    .filter(|g| !found.contains(g))
                    .collect::<Vec<_>>(),
            );
        }
    }
    found
}

/// Victime d'une ligne de la liste ; `maps` : cartes de la partie.
pub fn victim(kill: &Kill, maps: &[&GameMap]) -> (Rank, Option<&'static Gang>) {
    let role = kill.faction.trim().to_lowercase();
    let wanted = match role.as_str() {
        "smp" | "pmc" | "bear" | "usec" => return (Rank::Pmc, None),
        "scav" | "savage" | "sniper" => return (Rank::Scav, None),
        "raider" => return (Rank::Special, Some(&RAIDERS)),
        "renégat" | "renegat" | "rogue" => return (Rank::Special, Some(&ROGUES)),
        "af" | "ruaf" => return (Rank::Special, Some(&SOLDIERS)),
        "infecté" | "infecte" | "infected" => return (Rank::Special, Some(&INFECTED)),
        "garde" | "guard" | "follower" => Some(Rank::Guard),
        "boss" => Some(Rank::Boss),
        _ => None,
    };
    let mut found = gangs(&kill.name);
    // Knight et les siens sont tantôt « Boss », tantôt « Garde ».
    found.retain(|g| match wanted {
        Some(Rank::Guard) => {
            g.rank == Rank::Guard || g.foes.iter().any(|f| f.starts_with("follower"))
        }
        Some(rank) => g.rank == rank,
        None => true,
    });
    if found.len() > 1 || wanted.is_none() {
        found.retain(|g| g.is_here(maps));
    }
    match found[..] {
        [gang] => (gang.rank, Some(gang)),
        _ => (wanted.unwrap_or(Rank::Unknown), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Boss;

    fn map(bosses: &[&str]) -> GameMap {
        let boss = |name: &&str| Boss {
            name: (*name).to_owned(),
            portrait: Some(format!("{name}.png")),
            day: Vec::new(),
            night: Vec::new(),
        };
        GameMap {
            id: String::new(),
            name: String::new(),
            normalized_name: String::new(),
            name_id: None,
            scene_path: None,
            markers: Vec::new(),
            bosses: bosses.iter().map(boss).collect(),
            containers: Vec::new(),
        }
    }

    fn who(name: &str, faction: &str, bosses: &[&str]) -> (Rank, Option<String>) {
        let kill = Kill {
            name: name.into(),
            faction: faction.into(),
            ..Kill::default()
        };
        let (rank, gang) = victim(&kill, &[&map(bosses)]);
        (
            rank,
            gang.map(|g| g.title(Lang::Fr).unwrap_or(g.names[0].into())),
        )
    }

    #[test]
    fn guards_are_told_by_their_name() {
        let guard = |boss: &str| (Rank::Guard, Some(format!("Garde de {boss}")));
        assert_eq!(
            who("Torpeda Zavodskoy", "GARDE", &["Reshala"]),
            guard("Reshala")
        );
        // Une faute de lecture, et le texte anglais du jeu.
        assert_eq!(who("Tomeda Zavodskov", "Guard", &[]), guard("Reshala"));
        assert_eq!(who("Travmatoloq", "Garde", &[]), guard("Sanitar"));
        assert_eq!(who("Krysa Svetloozerskiy", "Garde", &[]), guard("Shturman"));
        assert_eq!(who("Omon Desantnik", "Garde", &[]), guard("Kollontay"));
        // Un Scav ordinaire porte parfois le même nom.
        assert_eq!(
            who("Anton Zavodskoy", "SCAV", &["Reshala"]),
            (Rank::Scav, None)
        );
        // Plusieurs boss possibles : la carte tranche, sinon rien n'est affirmé.
        assert_eq!(who("Basmach", "Garde", &["Glukhar"]), guard("Glukhar"));
        assert_eq!(
            who("Basmach", "Garde", &["Kaban", "Kollontay"]),
            guard("Kaban")
        );
        assert_eq!(who("Basmach", "Garde", &[]), (Rank::Guard, None));
        assert_eq!(who("Nouveau", "Garde", &["Glukhar"]), (Rank::Guard, None));
    }

    #[test]
    fn bosses_and_groups_are_told_apart() {
        let named = |rank, name: &str| (rank, Some(name.to_owned()));
        assert_eq!(who("Gluhar", "BOSS", &[]), named(Rank::Boss, "Glukhar"));
        assert_eq!(who("Kaban", "Boss", &[]), named(Rank::Boss, "Kaban"));
        assert_eq!(who("Birdeye", "Garde", &[]), named(Rank::Boss, "Birdeye"));
        assert_eq!(who("Inconnu", "Boss", &["Kaban"]), (Rank::Boss, None));
        assert_eq!(who("Berkut", "Raider", &[]), named(Rank::Special, "Raider"));
        assert_eq!(
            who("Berkut", "AF", &[]),
            named(Rank::Special, "Soldat RUAF")
        );
        assert_eq!(
            who("Rambo", "RENÉGAT", &[]),
            named(Rank::Special, "Renégat")
        );
        // Rôle caché par le jeu : seule la carte aide.
        let cultist = named(Rank::Special, "Cultiste");
        assert_eq!(who("Sektant", "", &["Prêtre Cultiste"]), cultist);
        let guard = named(Rank::Guard, "Garde de Zryachiy");
        assert_eq!(who("Sektant", "", &["Zryachiy"]), guard);
        assert_eq!(who("Sektant", "", &[]), (Rank::Unknown, None));
        assert_eq!(who("", "PMC", &["Kaban"]), (Rank::Pmc, None));
        assert_eq!(who("", "", &["Kaban"]), (Rank::Unknown, None));
    }

    #[test]
    fn every_list_has_its_gang() {
        let text = include_str!("../../../assets/names.json");
        let lists: HashMap<String, Vec<String>> = serde_json::from_str(text).unwrap();
        for list in lists.keys() {
            let mut all = GANGS.iter().chain([&RAIDERS, &ROGUES, &SOLDIERS]);
            assert!(all.any(|g| g.list == list), "{list}");
        }
        let maps = [map(&["Reshala"])];
        let (_, gang) = victim(
            &Kill {
                name: "Torpeda Zavodskoy".into(),
                faction: "Garde".into(),
                ..Kill::default()
            },
            &[],
        );
        assert_eq!(gang.unwrap().portrait(&maps), Some("Reshala.png"));
    }
}
