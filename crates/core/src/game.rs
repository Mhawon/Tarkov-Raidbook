//! Décodage des cartes et des quêtes de json.tarkov.dev.
//!
//! Tout est décodé élément par élément : un format inattendu est compté dans `skipped` sans
//! bloquer le reste.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::Lang;
use crate::hideout::Station;
use crate::loot::Container;
use crate::profile::TraderRecord;
use crate::rules_table::{Quota, complete, counter_tier};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Dictionnaires de traduction, du plus prioritaire au repli.
#[derive(Debug, Clone, Default)]
pub struct Texts {
    dicts: Vec<HashMap<String, String>>,
    /// Langue des noms fabriqués ici, faute de traduction.
    lang: Lang,
    extra: bool,
}

impl Texts {
    pub fn new(dicts: Vec<&[u8]>) -> Result<Self, serde_json::Error> {
        #[derive(Deserialize)]
        struct File {
            data: HashMap<String, Option<String>>,
        }
        let dicts = dicts.into_iter().map(|bytes| {
            let file: File = serde_json::from_slice(bytes)?;
            let texts = file.data.into_iter();
            Ok(texts.filter_map(|(k, v)| Some((k, v?))).collect())
        });
        Ok(Self {
            dicts: dicts.collect::<Result<_, serde_json::Error>>()?,
            lang: Lang::default(),
            extra: false,
        })
    }

    pub fn with_lang(self, lang: Lang) -> Self {
        Self { lang, ..self }
    }

    pub fn find(&self, key: &str) -> Option<&str> {
        self.dicts
            .iter()
            .find_map(|d| d.get(key))
            .map(String::as_str)
    }

    /// Textes des quêtes ajoutées par l'outil ; l'anglais reste en dernier.
    pub(crate) fn with_extra(mut self) -> Self {
        let file = &*crate::extra::FILE;
        if self.lang == Lang::Fr {
            self.dicts.insert(0, file.fr.clone());
        }
        self.dicts.push(file.en.clone());
        self.extra = true;
        self
    }

    /// Texte anglais : ses fichiers sont toujours chargés, en dernier.
    pub(crate) fn english(&self, key: &str) -> Option<&str> {
        let found = self.dicts.iter().rev().find_map(|d| d.get(key));
        found.map(String::as_str)
    }

    /// La clé elle-même si elle n'est traduite nulle part.
    pub fn get(&self, key: &str) -> String {
        self.find(key).unwrap_or(key).to_owned()
    }

    fn all(&self, key: &str) -> Vec<String> {
        let names = self.dicts.iter().filter_map(|d| d.get(key));
        names.cloned().collect()
    }

    pub(crate) fn item(&self, id: &str) -> String {
        self.get(&format!("{id} Name"))
    }

    /// Une nouveauté du jeu est souvent publiée avec sa clé en guise de traduction.
    fn untranslated(&self, key: &str) -> bool {
        self.find(key).is_none_or(|text| text == key)
    }

    /// Nom d'un boss ; sans traduction, tiré de sa clé (`bossPovadyr`).
    pub(crate) fn mob(&self, key: &str) -> String {
        // Orthographe du jeu : « Povodyr's Path ». La clé est aussi dans « bossPovadyr Guard ».
        let name = self.get(key).replace("bossPovadyr", "Povodyr");
        if name != key {
            return name;
        }
        key.strip_prefix("boss").unwrap_or(key).to_owned()
    }

    /// Nom d'un transit sans traduction.
    fn transit_to(&self, map: &str) -> String {
        let to = match self.lang {
            Lang::Fr => "vers",
            Lang::En => "to",
        };
        format!("Transit {to} {}", self.item(map))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ExtractPmc,
    ExtractScav,
    ExtractShared,
    Transit,
    SpawnPmc,
    SpawnScav,
    Boss,
    Lock,
    Hazard,
    Switch,
}

impl Kind {
    pub const ALL: [Self; 10] = [
        Self::ExtractPmc,
        Self::ExtractScav,
        Self::ExtractShared,
        Self::Transit,
        Self::SpawnPmc,
        Self::SpawnScav,
        Self::Boss,
        Self::Lock,
        Self::Hazard,
        Self::Switch,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub kind: Kind,
    pub name: String,
    /// Nom interne d'une sortie ou d'un transit, nom d'un boss sans sa chance, identifiant de la
    /// clé d'une porte ; vide sinon.
    pub key: String,
    /// Noms dans chaque langue pour les sorties et les transits, nom anglais de la clé pour une
    /// porte ; vide sinon.
    pub names: Vec<String>,
    pub pos: Pos,
    pub bottom: f64,
    pub top: f64,
    /// Contour au sol (x, z), souvent vide.
    pub outline: Vec<[f64; 2]>,
    /// Seulement pour un boss.
    pub spawn: Option<Spawn>,
}

/// Zone d'apparition d'un boss.
#[derive(Debug, Clone, PartialEq)]
pub struct Spawn {
    /// Chance de le trouver dans cette zone, de 0 à 1.
    pub chance: f64,
    /// Points d'apparition connus.
    pub spots: Vec<Pos>,
    /// Cercle (x, z) qui les contient tous.
    pub center: [f64; 2],
    pub radius: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameMap {
    pub id: String,
    pub name: String,
    pub normalized_name: String,
    /// Noms internes du jeu, tels qu'il les écrit dans ses journaux.
    pub name_id: Option<String>,
    pub scene_path: Option<String>,
    pub markers: Vec<Marker>,
    /// Du plus probable au moins probable.
    pub bosses: Vec<Boss>,
    pub containers: Vec<Container>,
}

/// Boss ou groupe spécial (sectateurs, renégats, raiders…) d'une carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Boss {
    pub name: String,
    pub portrait: Option<String>,
    /// Chance de chaque groupe, de 0 à 1, en ordre décroissant ; vide s'il ne vient pas le jour.
    pub day: Vec<f64>,
    /// La même chose de nuit.
    pub night: Vec<f64>,
}

impl Boss {
    fn best(&self) -> f64 {
        self.day
            .iter()
            .chain(&self.night)
            .copied()
            .fold(0.0, f64::max)
    }
}

impl GameMap {
    /// Lieux d'apparition d'un boss ; certains, comme Partisan, n'en ont aucun de connu.
    pub fn boss_places(&self, name: &str) -> usize {
        let of_boss = |m: &&Marker| m.kind == Kind::Boss && m.key == name;
        self.markers.iter().filter(of_boss).count()
    }
}

/// Les PMC joués par l'ordinateur, en PvE, sont dans la même liste que les boss.
pub(crate) fn is_ai_pmc(mob: &str) -> bool {
    matches!(mob, "pmcBEAR" | "pmcUSEC")
}

/// L'Usine a une carte de jour et une de nuit : chacune montre les chances des deux.
fn merge_factory(maps: &mut [GameMap]) {
    let find = |name: &str| maps.iter().position(|m| m.normalized_name == name);
    let (Some(day), Some(night)) = (find("factory"), find("night-factory")) else {
        return;
    };
    let mut bosses = maps[day].bosses.clone();
    for boss in &mut bosses {
        boss.night.clear();
    }
    for boss in &maps[night].bosses {
        if let Some(known) = bosses.iter_mut().find(|b| b.name == boss.name) {
            known.night.clone_from(&boss.night);
        } else {
            let mut boss = boss.clone();
            boss.day.clear();
            bosses.push(boss);
        }
    }
    bosses.sort_by(|a, b| b.best().total_cmp(&a.best()));
    maps[night].bosses.clone_from(&bosses);
    maps[day].bosses = bosses;
}

/// Endroit où un objectif peut être rempli.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub map: String,
    pub pos: Pos,
    pub bottom: f64,
    pub top: f64,
    pub outline: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedKind {
    Key,
    /// À poser : balise, caméra, objet à cacher…
    Item,
    Weapon,
    /// À trouver, à fabriquer ou à rendre : rien à emmener.
    Find,
}

/// Objet à emmener en raid. Un seul des `ids` suffit.
#[derive(Debug, Clone, PartialEq)]
pub struct Need {
    pub kind: NeedKind,
    pub ids: Vec<String>,
    pub names: Vec<String>,
    pub count: u32,
    /// Seulement ceux trouvés en partie.
    pub raid: bool,
}

impl Need {
    /// Clé du compte de ce que le joueur possède déjà.
    pub fn key(&self) -> String {
        let mut key = self.ids.first().cloned().unwrap_or_default();
        if self.ids.len() > 1 {
            key.push_str(&format!("+{}", self.ids.len() - 1));
        }
        if self.raid {
            key.push('!');
        }
        key
    }

    pub fn same(&self, other: &Self) -> bool {
        self.kind == other.kind && self.raid == other.raid && self.ids == other.ids
    }

    /// Posé ou remis : il en faut autant que demandé.
    pub fn used_up(&self) -> bool {
        matches!(self.kind, NeedKind::Item | NeedKind::Find)
    }

    /// Une clé ou une arme sert plusieurs fois ; un objet posé est perdu.
    pub fn remaining(&self, already: u32) -> u32 {
        match self.kind {
            NeedKind::Item | NeedKind::Find => self.count.saturating_sub(already).max(1),
            NeedKind::Key | NeedKind::Weapon => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Objective {
    pub id: String,
    pub text: String,
    pub kind: String,
    pub optional: bool,
    pub count: u32,
    pub maps: Vec<String>,
    pub places: Vec<Place>,
    pub needs: Vec<Need>,
    /// Perdu si le joueur meurt : la quête demande de sortir, ou de tout faire en une partie.
    pub same_raid: bool,
}

impl Place {
    /// Vrai dans la zone qui déclenche l'objectif dans le jeu ; jamais pour un simple point.
    pub fn contains(&self, pos: &Pos) -> bool {
        /// En mètres : le bas des zones est parfois un peu au-dessus du sol. Moins d'un étage.
        const BELOW: f64 = 1.0;
        const ABOVE: f64 = 0.3;
        if self.outline.len() < 3 || pos.y < self.bottom - BELOW || pos.y > self.top + ABOVE {
            return false;
        }
        let next = self.outline.iter().cycle().skip(1);
        let crossed = self
            .outline
            .iter()
            .zip(next)
            .filter(|([ax, az], [bx, bz])| {
                (*az > pos.z) != (*bz > pos.z) && pos.x < (bx - ax) * (pos.z - az) / (bz - az) + ax
            });
        crossed.count() % 2 == 1
    }
}

impl Objective {
    pub fn on_map(&self, map_id: &str) -> bool {
        self.maps.iter().any(|m| m == map_id) || self.places.iter().any(|p| p.map == map_id)
    }

    /// Acquis dès que c'est fait, même si le joueur meurt ensuite. Le reste (objet à sortir,
    /// extraction, remise à un marchand…) n'est sûr qu'une fois la partie terminée.
    pub fn immediate(&self) -> bool {
        !self.same_raid && self.once()
    }

    /// Ce qui se fait sur place, sans rien rapporter.
    fn once(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "visit" | "mark" | "plantItem" | "plantQuestItem" | "shoot" | "useItem"
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Requirement {
    pub task: String,
    pub status: Vec<String>,
}

/// Niveau ou réputation exigé chez un marchand.
#[derive(Debug, Clone, PartialEq)]
pub struct TraderNeed {
    pub trader: String,
    /// Sinon, c'est le niveau.
    pub reputation: bool,
    /// « >= », « < »…
    pub compare: String,
    pub value: f64,
}

impl TraderNeed {
    pub fn met(&self, trader: TraderRecord) -> bool {
        let value = if self.reputation {
            trader.reputation
        } else {
            f64::from(trader.level)
        };
        match self.compare.as_str() {
            ">=" => value >= self.value,
            ">" => value > self.value,
            "<=" => value <= self.value,
            "<" => value < self.value,
            _ => value == self.value,
        }
    }
}

/// Un objet et sa quantité.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub id: String,
    pub name: String,
    pub count: u32,
}

impl Stack {
    /// Roubles, dollars ou euros.
    pub fn is_money(&self) -> bool {
        matches!(
            self.id.as_str(),
            "5449016a4bdc2d6f028b456f" | "5696686a4bdc2da3298b456a" | "569668774bdc2da2298b4568"
        )
    }
}

/// Objet qu'un marchand met en vente une fois la quête rendue.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub trader: String,
    pub level: u32,
    pub item: Stack,
}

/// Ce que rapporte une quête, en plus de la réputation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reward {
    pub experience: u32,
    pub items: Vec<Stack>,
    pub offers: Vec<Offer>,
    /// Compétence et niveaux gagnés.
    pub skills: Vec<(String, u32)>,
    /// Fabrications débloquées dans la planque.
    pub crafts: Vec<Stack>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Quest {
    pub id: String,
    pub name: String,
    /// Dans toutes les langues chargées : le jeu peut être dans une autre que l'outil.
    pub names: Vec<String>,
    pub trader: String,
    pub wiki: Option<String>,
    pub level: u32,
    /// « Any », « USEC » ou « BEAR ».
    pub faction: String,
    pub requires: Vec<Requirement>,
    pub traders: Vec<TraderNeed>,
    /// Quêtes dont la réussite fait échouer celle-ci.
    pub excluded_by: Vec<String>,
    /// Attente après les prérequis, en secondes.
    pub delay: u64,
    /// Palier du marchand dont elle fait partie, s'il est connu.
    pub tier: Option<u32>,
    /// Quêtes du même palier à finir d'abord.
    pub quota: Option<Quota>,
    /// Condition hors des données, en français puis en anglais.
    pub note: Option<[String; 2]>,
    /// Dépend d'une condition interne au jeu, absente des données.
    pub uncertain: bool,
    pub restartable: bool,
    /// Marchands débloqués en la rendant.
    pub unlocks: Vec<String>,
    /// Réputation gagnée en la rendant, par marchand.
    pub standing: Vec<(String, f64)>,
    pub reward: Reward,
    /// Objets reçus en la prenant.
    pub given: Vec<Stack>,
    /// Illustration du jeu, petite.
    pub image: Option<String>,
    /// Nécessaire pour le conteneur Kappa.
    pub kappa: bool,
    pub objectives: Vec<Objective>,
}

impl Quest {
    pub fn suits(&self, faction: Option<&str>) -> bool {
        self.faction == "Any" || faction.is_none_or(|f| self.faction.eq_ignore_ascii_case(f))
    }
}

/// Ce qu'un marchand exige pour un niveau.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraderLevel {
    pub level: u32,
    pub player: u32,
    pub reputation: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trader {
    pub id: String,
    /// Du plus bas au plus haut.
    pub levels: Vec<TraderLevel>,
}

impl Trader {
    /// Liste des marchands ; vide si elle est illisible, les niveaux se règlent alors à la main.
    pub fn parse(bytes: &[u8]) -> Vec<Self> {
        let value: Value = serde_json::from_slice(bytes).unwrap_or_default();
        let trader = |v: &Value| {
            let level = |l: &Value| {
                Some(TraderLevel {
                    level: l["level"].as_u64()? as u32,
                    player: l["requiredPlayerLevel"].as_u64()? as u32,
                    reputation: l["requiredReputation"].as_f64()?,
                })
            };
            let mut levels: Vec<_> = items(&v["levels"]).filter_map(level).collect();
            levels.sort_by_key(|l| l.level);
            let id = text(&v["id"])?;
            Some(Self { id, levels })
        };
        items(&value["data"]).filter_map(trader).collect()
    }

    pub fn highest(&self) -> u32 {
        self.levels.last().map_or(1, |l| l.level).max(1)
    }

    /// Niveau atteint avec ce niveau de joueur et cette réputation.
    pub fn level(&self, player: u32, reputation: f64) -> u32 {
        // Les additions laissent des écarts infimes.
        let met = |l: &&TraderLevel| player >= l.player && reputation + 1e-6 >= l.reputation;
        let reached = self.levels.iter().take_while(met).last();
        reached.map_or(1, |l| l.level).max(1)
    }

    /// Palier qui suit un niveau.
    pub fn next(&self, level: u32) -> Option<&TraderLevel> {
        self.levels.iter().find(|l| l.level > level)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameData {
    pub maps: Vec<GameMap>,
    pub quests: Vec<Quest>,
    pub traders: Vec<Trader>,
    /// Constructions de la planque ; vide si la liste n'a pas pu être lue.
    pub stations: Vec<Station>,
    pub skipped: usize,
    /// Quêtes de l'outil remplacées par les vraies : ancien et nouvel identifiant.
    pub replaced: Vec<(String, String)>,
}

impl GameData {
    pub fn trader(&self, id: &str) -> Option<&Trader> {
        self.traders.iter().find(|t| t.id == id)
    }

    pub fn quest(&self, id: &str) -> Option<&Quest> {
        self.quests.iter().find(|q| q.id == id)
    }

    pub fn parse(maps: &[u8], tasks: &[u8], texts: &Texts) -> Result<Self, serde_json::Error> {
        let maps: Value = serde_json::from_slice(maps)?;
        let tasks: Value = serde_json::from_slice(tasks)?;
        let mobs = &maps["data"]["mobs"];
        let named = items(&maps["data"]["maps"]).filter_map(|m| {
            let name = texts.english(m["name"].as_str()?)?.to_owned();
            Some((text(&m["id"])?, family(m["normalizedName"].as_str()?), name))
        });
        let extracts = items(&maps["data"]["maps"]).flat_map(|m| items(&m["extracts"]));
        let factions = extracts.filter_map(|v| {
            let (name, faction) = (v["name"].as_str()?, v["faction"].as_str()?);
            Some((name, faction, position(&v["position"])?))
        });
        let mut parser = Parser {
            texts,
            map_names: named.collect(),
            ways: items(&maps["data"]["maps"]).flat_map(ways_out).collect(),
            haunts: items(&maps["data"]["maps"])
                .flat_map(|m| haunts(m, texts))
                .collect(),
            factions: factions.collect(),
            mobs,
            containers: &maps["data"]["lootContainers"],
            skipped: 0,
        };
        let mut maps = parser.each(&maps["data"]["maps"], Parser::map);
        merge_factory(&mut maps);
        let mut quests = parser.each(&tasks["data"]["tasks"], Parser::quest);
        let mut replaced = Vec::new();
        if texts.extra {
            let extra = parser.each(&crate::extra::FILE.tasks, Parser::quest);
            replaced = crate::extra::add(&mut quests, extra);
        }
        same_order(&mut quests);
        Ok(Self {
            maps,
            quests,
            replaced,
            traders: Vec::new(),
            stations: Vec::new(),
            skipped: parser.skipped,
        })
    }
}

/// Les mêmes équivalents sont listés dans un ordre ou un autre selon l'objectif : sans cela,
/// « trouver » et « remettre » compteraient deux fois. Le premier ordre vu sert partout.
fn same_order(quests: &mut [Quest]) {
    let mut known: HashMap<Vec<String>, (Vec<String>, Vec<String>)> = HashMap::new();
    let objectives = quests.iter_mut().flat_map(|q| &mut q.objectives);
    for need in objectives.flat_map(|o| &mut o.needs) {
        if need.ids.len() < 2 {
            continue;
        }
        let mut sorted = need.ids.clone();
        sorted.sort();
        let (ids, names) = known
            .entry(sorted)
            .or_insert_with(|| (need.ids.clone(), need.names.clone()));
        need.ids.clone_from(ids);
        need.names.clone_from(names);
    }
}

/// Seuls sites d'où viennent les illustrations.
const IMAGES: [&str; 2] = [
    "https://assets.tarkov.dev/",
    "https://static.wikia.nocookie.net/",
];

struct Parser<'a> {
    texts: &'a Texts,
    /// Identifiant, famille et nom anglais de chaque carte.
    map_names: Vec<(String, String, String)>,
    ways: Vec<WayOut>,
    /// Nom d'un boss, d'un garde ou d'un groupe (Raiders, Renégats), et carte où il vient.
    haunts: Vec<(String, String)>,
    /// Nom interne, camp et position des extractions dont le camp est connu.
    factions: Vec<(&'a str, &'a str, Pos)>,
    mobs: &'a Value,
    containers: &'a Value,
    skipped: usize,
}

impl Parser<'_> {
    /// Décode une liste ou les valeurs d'un objet, en comptant les éléments illisibles.
    fn each<T>(
        &mut self,
        value: &Value,
        mut decode: impl FnMut(&mut Self, &Value) -> Option<T>,
    ) -> Vec<T> {
        let mut out = Vec::new();
        for item in items(value) {
            match decode(self, item) {
                Some(item) => out.push(item),
                None => self.skipped += 1,
            }
        }
        out
    }

    fn exit(&self, kind: Kind, key: &str, v: &Value) -> Option<Marker> {
        Some(Marker {
            key: key.to_owned(),
            names: self.texts.all(key),
            ..marker(kind, self.texts.get(key), v)?
        })
    }

    /// Les transits sans traduction sont nommés d'après leur destination, et numérotés si
    /// plusieurs y mènent.
    fn transits(&mut self, list: &Value) -> Vec<Marker> {
        let texts = self.texts;
        let nameless = |v: &Value| {
            v["description"]
                .as_str()
                .is_some_and(|k| texts.untranslated(k))
        };
        let mut seen: Vec<String> = Vec::new();
        let same = |to: &str| {
            items(list)
                .filter(|v| nameless(v) && v["map"] == to)
                .count()
        };
        self.each(list, |p, v| {
            let mut marker = p.exit(Kind::Transit, v["description"].as_str()?, v)?;
            if let Some(to) = v["map"].as_str().filter(|_| nameless(v)) {
                seen.push(to.to_owned());
                marker.name = texts.transit_to(to);
                if same(to) > 1 {
                    let number = seen.iter().filter(|m| *m == to).count();
                    marker.name.push_str(&format!(" ({number})"));
                }
                marker.names = vec![marker.name.clone()];
            }
            Some(marker)
        })
    }

    fn map(&mut self, v: &Value) -> Option<GameMap> {
        let normalized_name = text(&v["normalizedName"])?;
        let mut markers = Vec::new();
        markers.extend(self.each(&v["extracts"], |p, v| {
            let name = v["name"].as_str()?;
            // Camp absent sur l'usine de nuit et Point zéro 21+ : celui de la même sortie, au même
            // endroit, sur l'autre variante. Le nom seul ne suffit pas (« Gate 3 », PMC et Scav).
            let twin = || {
                let pos = position(&v["position"])?;
                let mut known = p.factions.iter();
                let same = known.find(|(n, _, at)| *n == name && near(at, &pos, 1.0));
                same.map(|(_, faction, _)| *faction)
            };
            let kind = match v["faction"].as_str().or_else(twin) {
                Some("pmc") => Kind::ExtractPmc,
                Some("scav") => Kind::ExtractScav,
                _ => Kind::ExtractShared,
            };
            p.exit(kind, name, v)
        }));
        markers.extend(self.transits(&v["transits"]));
        let spawns = self.each(&v["spawns"], |_, v| {
            let has = |list: &str, wanted: &str| items(&v[list]).any(|s| s == wanted);
            let kind = if !has("categories", "player") {
                return Some(None);
            } else if has("sides", "pmc") || has("sides", "all") {
                Kind::SpawnPmc
            } else if has("sides", "scav") {
                Kind::SpawnScav
            } else {
                return Some(None);
            };
            marker(kind, String::new(), v).map(Some)
        });
        markers.extend(spawns.into_iter().flatten());
        let bosses = self.each(&v["bosses"], Self::boss);
        for boss in bosses.into_iter().flatten() {
            // Plusieurs groupes du même nom au même endroit : une seule zone.
            let same = |m: &&mut Marker| {
                m.kind == Kind::Boss && m.key == boss.key && near(&m.pos, &boss.pos, 1.0)
            };
            let known = markers.iter_mut().find(same);
            match known
                .and_then(|m| m.spawn.as_mut())
                .zip(boss.spawn.as_ref())
            {
                Some((known, more)) => {
                    known.chance = 1.0 - (1.0 - known.chance) * (1.0 - more.chance);
                }
                None => markers.push(boss),
            }
        }
        markers.extend(self.each(&v["locks"], |p, v| {
            let key = v["key"].as_str()?;
            let english = p.texts.english(&format!("{key} Name"));
            Some(Marker {
                key: key.to_owned(),
                names: english.map(str::to_owned).into_iter().collect(),
                ..marker(Kind::Lock, p.texts.item(key), v)?
            })
        }));
        markers.extend(self.each(&v["hazards"], |p, v| {
            marker(Kind::Hazard, p.texts.get(v["name"].as_str()?), v)
        }));
        if normalized_name == "the-labyrinth" {
            markers.retain(|m| m.kind != Kind::Hazard || !is_blanket(&m.outline));
        }
        markers.extend(self.each(&v["switches"], |p, v| {
            // Les interrupteurs n'ont souvent qu'un nom interne, sans traduction.
            let name = v["name"].as_str().and_then(|n| p.texts.find(n));
            marker(Kind::Switch, name.unwrap_or_default().to_owned(), v)
        }));
        let mut containers = self.each(&v["lootContainers"], |p, v| {
            let known = &p.containers[v["lootContainer"].as_str()?];
            let name = p.texts.get(known["name"].as_str()?);
            let pos = position(&v["position"])?;
            let key = text(&known["normalizedName"])?;
            Some(Container::new(&normalized_name, key, name, pos))
        });
        // Carte neuve : les cadenas sont connus avant les caisses qu'ils ferment.
        if containers.is_empty() {
            containers = self.each(&v["padlocks"], |p, v| {
                let name = match p.texts.lang {
                    Lang::Fr => "Caisse ou porte à cadenas",
                    Lang::En => "Padlocked crate or door",
                };
                let key = "padlocked-crate".to_owned();
                let pos = position(&v["position"])?;
                Some(Container::new(&normalized_name, key, name.to_owned(), pos))
            });
        }
        Some(GameMap {
            containers,
            id: text(&v["id"])?,
            name: self.texts.get(v["name"].as_str()?),
            normalized_name,
            name_id: text(&v["nameId"]),
            scene_path: text(&v["scenePath"]),
            markers,
            bosses: self.boss_chances(&v["bosses"]),
        })
    }

    /// Un seul élément par nom, même si plusieurs groupes peuvent apparaître.
    fn boss_chances(&self, list: &Value) -> Vec<Boss> {
        let mut bosses: Vec<Boss> = Vec::new();
        // Règle du jeu, absente des données : les sectateurs viennent entre 22 h et 7 h.
        let mut night_only = Vec::new();
        for v in items(list) {
            let (Some(mob), Some(chance)) = (v["mob"].as_str(), v["spawnChance"].as_f64()) else {
                continue;
            };
            if chance <= 0.0 || is_ai_pmc(mob) {
                continue;
            }
            let name = self.texts.mob(mob);
            if let Some(boss) = bosses.iter_mut().find(|b| b.name == name) {
                boss.night.push(chance);
            } else {
                if mob.starts_with("sectant") {
                    night_only.push(name.clone());
                }
                let portrait = text(&self.mobs[mob]["imagePortraitLink"]);
                bosses.push(Boss {
                    name,
                    portrait: portrait.filter(|p| p.starts_with("https://assets.tarkov.dev/")),
                    day: Vec::new(),
                    night: vec![chance],
                });
            }
        }
        for boss in &mut bosses {
            boss.night.sort_by(|a, b| b.total_cmp(a));
            if !night_only.contains(&boss.name) {
                boss.day.clone_from(&boss.night);
            }
        }
        bosses.sort_by(|a, b| b.best().total_cmp(&a.best()));
        bosses
    }

    /// Un marqueur par zone, sur le point d'apparition le plus central : la moyenne des points peut
    /// tomber là où le boss ne vient jamais.
    fn boss(&mut self, v: &Value) -> Option<Vec<Marker>> {
        let mob = v["mob"].as_str()?;
        let chance = v["spawnChance"].as_f64().unwrap_or(0.0);
        if chance <= 0.0 || is_ai_pmc(mob) {
            return Some(Vec::new());
        }
        let key = self.texts.mob(mob);
        let share = |zone: &Value| zone["chance"].as_f64().unwrap_or(1.0);
        let known = |zone: &&Value| items(&zone["positions"]).any(|p| position(p).is_some());
        let total: f64 = items(&v["spawnLocations"]).filter(known).map(share).sum();
        let zones = items(&v["spawnLocations"]).filter_map(|zone| {
            let all: Vec<_> = items(&zone["positions"]).filter_map(position).collect();
            let mean = |axis: fn(&Pos) -> f64| all.iter().map(axis).sum::<f64>() / all.len() as f64;
            let center = [mean(|p| p.x), mean(|p| p.z)];
            let away = |p: &Pos| (p.x - center[0]).hypot(p.z - center[1]);
            let nearest = all.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
            nearest.copied().map(|pos| {
                let radius = all.iter().map(away).fold(0.0, f64::max);
                let spawn = Spawn {
                    chance: chance * share(zone) / total.max(f64::EPSILON),
                    spots: all,
                    center,
                    radius,
                };
                Marker {
                    kind: Kind::Boss,
                    name: key.clone(),
                    key: key.clone(),
                    names: Vec::new(),
                    pos,
                    bottom: pos.y,
                    top: pos.y,
                    outline: Vec::new(),
                    spawn: Some(spawn),
                }
            })
        });
        Some(zones.collect())
    }

    fn stack(&self, v: &Value) -> Option<Stack> {
        let id = text(&v["item"])?;
        Some(Stack {
            name: self.texts.item(&id),
            id,
            count: v["count"].as_u64().unwrap_or(1) as u32,
        })
    }

    fn stacks(&self, list: &Value) -> Vec<Stack> {
        items(list).filter_map(|v| self.stack(v)).collect()
    }

    fn reward(&self, v: &Value) -> Reward {
        let rewards = &v["finishRewards"];
        let offers = items(&rewards["offerUnlock"]).filter_map(|o| {
            Some(Offer {
                trader: text(&o["trader"])?,
                level: o["level"].as_u64().unwrap_or(1) as u32,
                item: self.stack(o)?,
            })
        });
        let skills = items(&rewards["skillLevelReward"]).filter_map(|s| {
            let name = self.texts.get(s["skill"].as_str()?);
            Some((name, s["level"].as_u64()? as u32))
        });
        Reward {
            experience: v["experience"].as_u64().unwrap_or(0) as u32,
            items: self.stacks(&rewards["items"]),
            offers: offers.collect(),
            skills: skills.collect(),
            crafts: self.stacks(&rewards["craftUnlock"]),
        }
    }

    fn quest(&mut self, v: &Value) -> Option<Quest> {
        let requires = items(&v["taskRequirements"]).filter_map(|r| {
            Some(Requirement {
                task: text(&r["task"])?,
                status: items(&r["status"]).filter_map(text).collect(),
            })
        });
        // Un genre de condition inconnu ne doit pas passer pour rempli.
        let mut uncertain = false;
        let traders = items(&v["traderRequirements"]).filter_map(|r| {
            let compare = text(&r["compareMethod"]).unwrap_or_else(|| ">=".to_owned());
            let kind = r["requirementType"].as_str().unwrap_or_default();
            let known = ["level", "reputation"].contains(&kind)
                && [">=", ">", "<=", "<", "=", "=="].contains(&compare.as_str());
            uncertain |= !known;
            known.then_some(TraderNeed {
                trader: text(&r["trader"])?,
                reputation: kind == "reputation",
                compare,
                value: r["value"].as_f64()?,
            })
        });
        let traders = traders.collect();
        let mut quota = None;
        for other in items(&v["otherRequirements"]) {
            let kind = other["type"].as_str().unwrap_or_default();
            let tier = other["variableId"].as_str().and_then(counter_tier);
            match (kind, tier, other["value"].as_u64()) {
                // Le dialogue avec le marchand est la façon même de prendre la quête.
                ("dialogue", ..) => {}
                ("globalVariable", Some(tier), Some(count))
                    if quota.is_none() && other["compareMethod"].as_str() == Some(">=") =>
                {
                    quota = Some(Quota::new(tier, count as u32));
                }
                _ => uncertain = true,
            }
        }
        let excluded_by = items(&v["failConditions"]).filter_map(|c| {
            let done = items(&c["status"]).any(|s| s.as_str() == Some("complete"));
            let other = c["type"].as_str() == Some("taskStatus") && done;
            other.then(|| text(&c["task"])).flatten()
        });
        let mut quest = Quest {
            id: text(&v["id"])?,
            name: self.texts.get(v["name"].as_str()?),
            names: self.texts.all(v["name"].as_str()?),
            trader: text(&v["trader"]).unwrap_or_default(),
            // Ouvert dans le navigateur : rien d'autre que du https.
            wiki: text(&v["wikiLink"]).filter(|url| url.starts_with("https://")),
            level: v["minPlayerLevel"].as_u64().unwrap_or(0) as u32,
            faction: text(&v["factionName"]).unwrap_or_else(|| "Any".to_owned()),
            requires: requires.collect(),
            traders,
            excluded_by: excluded_by.collect(),
            delay: v["availableDelaySecondsMin"].as_u64().unwrap_or(0),
            tier: None,
            quota,
            note: None,
            uncertain,
            restartable: v["restartable"].as_bool().unwrap_or(false),
            unlocks: items(&v["finishRewards"]["traderUnlock"])
                .filter_map(text)
                .collect(),
            standing: items(&v["finishRewards"]["traderStanding"])
                .filter_map(|s| Some((text(&s["trader"])?, s["standing"].as_f64()?)))
                .collect(),
            reward: self.reward(v),
            given: self.stacks(&v["startRewards"]["items"]),
            image: text(&v["taskImageLink"])
                .filter(|url| IMAGES.iter().any(|site| url.starts_with(site))),
            kappa: v["kappaRequired"].as_bool().unwrap_or(false),
            objectives: self.each(&v["objectives"], Self::objective),
        };
        complete(&mut quest);
        bind_to_raid(&mut quest.objectives);
        self.follow_the_quest(v, &mut quest.objectives);
        Some(quest)
    }

    fn objective(&mut self, v: &Value) -> Option<Objective> {
        let mut places: Vec<Place> = Vec::new();
        let mut add = |place: Place| {
            let same = |p: &Place| p.map == place.map && near(&p.pos, &place.pos, 0.5);
            if !places.iter().any(same) {
                places.push(place);
            }
        };
        for zone in items(&v["zones"]) {
            if let (Some(map), Some(pos)) = (text(&zone["map"]), position(&zone["position"])) {
                add(Place {
                    map,
                    pos,
                    bottom: zone["bottom"].as_f64().unwrap_or(pos.y),
                    top: zone["top"].as_f64().unwrap_or(pos.y),
                    outline: outline(&zone["outline"]),
                });
            }
        }
        for location in items(&v["possibleLocations"]) {
            let Some(map) = location["map"].as_str() else {
                continue;
            };
            for pos in items(&location["positions"]).filter_map(position) {
                add(Place {
                    map: map.to_owned(),
                    pos,
                    bottom: pos.y,
                    top: pos.y,
                    outline: Vec::new(),
                });
            }
        }
        let kind = text(&v["type"]).unwrap_or_default();
        let count = v["count"].as_u64().unwrap_or(1) as u32;
        let need = |kind, list: &Value, count| {
            // Un identifiant seul (`markerItem`) ou une liste d'équivalents.
            let ids: Vec<String> = match list {
                Value::String(id) => vec![id.clone()],
                list => items(list).filter_map(text).collect(),
            };
            let names = ids.iter().map(|id| self.texts.item(id)).collect();
            let need = Need {
                kind,
                ids,
                names,
                count,
                raid: kind == NeedKind::Find && v["foundInRaid"].as_bool() == Some(true),
            };
            (!need.ids.is_empty()).then_some(need)
        };
        let carried = match kind.as_str() {
            "plantItem" => need(NeedKind::Item, &v["items"], count),
            "mark" => need(NeedKind::Item, &v["markerItem"], count),
            "useItem" => need(NeedKind::Item, &v["useAny"], count),
            "plantQuestItem" => need(NeedKind::Item, &v["questItem"], count),
            "findQuestItem" | "giveQuestItem" => need(NeedKind::Find, &v["questItem"], count),
            "findItem" | "giveItem" => need(NeedKind::Find, &v["items"], count),
            "buildWeapon" => need(NeedKind::Find, &v["item"], count),
            "shoot" => need(NeedKind::Weapon, &v["usingWeapon"], 1),
            _ => None,
        };
        let needs = items(&v["requiredKeys"])
            .filter_map(|group| need(NeedKind::Key, group, 1))
            .chain(carried)
            .collect();
        let mut maps: Vec<String> = items(&v["maps"]).filter_map(text).collect();
        self.drop_strays(v["description"].as_str()?, &mut places, &mut maps);
        if maps.is_empty() && places.is_empty() {
            maps = self.maps_implied(v, &kind);
        }
        if kind == "extract" && places.is_empty() {
            places = self.exits_asked(v, &maps);
        }
        Some(Objective {
            needs,
            id: text(&v["id"])?,
            text: self.texts.get(v["description"].as_str()?),
            kind,
            optional: v["optional"].as_bool().unwrap_or(false),
            count,
            maps,
            places,
            same_raid: one_raid(self.texts.english(v["description"].as_str()?)),
        })
    }

    /// Cartes d'un objectif qui n'en donne aucune, quand elles ne font pas de doute : celle que
    /// nomme son texte (« … on Customs »), sinon celles où viennent toutes ses cibles.
    fn maps_implied(&self, v: &Value, kind: &str) -> Vec<String> {
        // Remis à un marchand : la carte nommée est celle d'où vient l'objet.
        if kind.starts_with("give") {
            return Vec::new();
        }
        let said = v["description"]
            .as_str()
            .and_then(|k| self.texts.english(k));
        let named = |name: &str| {
            let said = said.unwrap_or_default();
            ["on ", "in ", "from "]
                .iter()
                .any(|link| has_word(said, &format!("{link}{name}")))
        };
        let families: BTreeSet<&str> = self
            .map_names
            .iter()
            .filter(|(.., name)| named(name))
            .map(|(_, family, _)| family.as_str())
            .collect();
        let maps = self.map_names.iter();
        if !families.is_empty() {
            let maps = maps.filter(|(_, family, _)| families.contains(family.as_str()));
            return maps.map(|(id, ..)| id.clone()).collect();
        }
        let targets: Vec<_> = items(&v["targetNames"])
            .filter_map(|t| Some(self.texts.mob(t.as_str()?)))
            .collect();
        let comes = |target: &String, map: Option<&String>| {
            let mut haunts = self.haunts.iter();
            haunts.any(|(name, at)| name == target && map.is_none_or(|map| map == at))
        };
        // Une cible inconnue (« Any », « AnyPmc ») se trouve partout.
        if !targets.iter().all(|t| comes(t, None)) {
            return Vec::new();
        }
        let maps = maps.filter(|(id, ..)| targets.iter().any(|t| comes(t, Some(id))));
        maps.map(|(id, ..)| id.clone()).collect()
    }

    /// « Survive and extract from the location », « while completing the other objectives » : là où
    /// se fait le reste de la quête.
    fn follow_the_quest(&self, v: &Value, objectives: &mut [Objective]) {
        let elsewhere = objectives.iter().filter(|o| !o.optional);
        let maps: BTreeSet<String> = elsewhere.flat_map(|o| o.maps.iter().cloned()).collect();
        let follows = items(&v["objectives"]).filter_map(|o| {
            let said = self.texts.english(o["description"].as_str()?)?;
            let follows = said.contains("from the location") || said.contains("other objectives");
            follows.then(|| text(&o["id"])).flatten()
        });
        let follows: BTreeSet<String> = follows.collect();
        for objective in objectives {
            let free = objective.maps.is_empty() && objective.places.is_empty();
            if free && follows.contains(&objective.id) {
                objective.maps = maps.iter().cloned().collect();
            }
        }
    }

    /// Extraction ou transit précis demandé par un objectif ; rien si toute sortie convient.
    fn exits_asked(&self, v: &Value, maps: &[String]) -> Vec<Place> {
        let ways = || self.ways.iter().filter(|w| maps.contains(&w.place.map));
        let places = |found: Vec<&WayOut>| found.into_iter().map(|w| w.place.clone()).collect();
        if let Some(name) = v["exitName"].as_str() {
            // `WOO_TRANSIT_17` : le numéro du transit.
            let transit = name.split_once("_TRANSIT_").map(|(_, id)| id);
            let asked = |w: &&WayOut| match transit {
                Some(id) => w.to.is_some() && w.key == id,
                None => w.to.is_none() && w.key.trim() == name.trim(),
            };
            return places(ways().filter(asked).collect());
        }
        // « Use the transit from Customs to Reserve » : la destination n'est que dans le texte.
        let said = v["description"]
            .as_str()
            .and_then(|k| self.texts.english(k));
        let Some((_, said)) = said.and_then(|s| s.split_once("transit from ")) else {
            return Vec::new();
        };
        let Some((_, to)) = said.split_once(" to ") else {
            return Vec::new();
        };
        let asked = |w: &&WayOut| {
            let mut names = self.map_names.iter();
            let family = names.find(|(id, ..)| Some(id) == w.to.as_ref());
            family.is_some_and(|(_, family, _)| {
                let mut names = self.map_names.iter().filter(|(_, f, _)| f == family);
                names.any(|(.., name)| to.starts_with(name.as_str()) && has_word(to, name))
            })
        };
        places(ways().filter(asked).collect())
    }

    /// Les données ajoutent parfois un point sur une carte étrangère à l'objectif (« … on
    /// Factory », avec un point sur Littoral). Si le texte nomme une carte où il y a un point,
    /// seule celle-là compte ; sinon rien ne change, un lieu peut être décrit depuis une autre carte.
    fn drop_strays(&self, key: &str, places: &mut Vec<Place>, maps: &mut Vec<String>) {
        let Some(said) = self.texts.english(key) else {
            return;
        };
        let family = |id: &str| {
            let known = self.map_names.iter().find(|(map, ..)| map == id);
            known.map(|(_, family, _)| family.as_str())
        };
        let pointed: BTreeSet<&str> = places.iter().filter_map(|p| family(&p.map)).collect();
        let named = |f: &&str| {
            let mut names = self.map_names.iter().filter(|(_, family, _)| family == f);
            names.any(|(.., name)| has_word(said, name))
        };
        let named: BTreeSet<&str> = pointed.iter().copied().filter(named).collect();
        if named.is_empty() {
            return;
        }
        let stray =
            |id: &str| family(id).is_some_and(|f| pointed.contains(f) && !named.contains(f));
        places.retain(|p| !stray(&p.map));
        maps.retain(|m| !stray(m));
    }
}

/// Sortie d'une carte, telle que les objectifs la désignent.
struct WayOut {
    /// Nom interne d'une extraction, numéro d'un transit.
    key: String,
    /// Carte où mène un transit.
    to: Option<String>,
    place: Place,
}

/// Sorties d'une carte ouvertes au joueur ; celles des Scavs ne comptent pour aucune quête.
fn ways_out(map: &Value) -> Vec<WayOut> {
    let way = |v: &Value, key: &Value, to: Option<String>| {
        let pos = position(&v["position"])?;
        Some(WayOut {
            key: text(key)?,
            to,
            place: Place {
                map: text(&map["id"])?,
                pos,
                bottom: v["bottom"].as_f64().unwrap_or(pos.y),
                top: v["top"].as_f64().unwrap_or(pos.y),
                outline: outline(&v["outline"]),
            },
        })
    };
    let extracts = items(&map["extracts"]).filter(|v| v["faction"] != "scav");
    let extracts = extracts.filter_map(|v| way(v, &v["name"], None));
    let transits = items(&map["transits"]);
    let transits = transits.filter_map(|v| way(v, &v["id"], Some(text(&v["map"])?)));
    extracts.chain(transits).collect()
}

/// Qui vient sur une carte, gardes compris, avec l'identifiant de la carte.
fn haunts(map: &Value, texts: &Texts) -> Vec<(String, String)> {
    let Some(id) = text(&map["id"]) else {
        return Vec::new();
    };
    let groups = items(&map["bosses"]).filter(|v| v["spawnChance"].as_f64() > Some(0.0));
    let mobs = groups.flat_map(|v| {
        let escorts = items(&v["escorts"]).filter_map(|e| e["mob"].as_str());
        v["mob"].as_str().into_iter().chain(escorts)
    });
    let mobs = mobs.filter(|mob| !is_ai_pmc(mob));
    mobs.map(|mob| (texts.mob(mob), id.clone())).collect()
}

/// « (In one raid) » dans le texte de l'objectif.
fn one_raid(text: Option<&str>) -> bool {
    let text = text.unwrap_or_default().to_lowercase();
    text.contains("one raid") || text.contains("single raid")
}

/// Ce qui se fait sur la carte d'où il faut sortir ne compte qu'une fois sorti. Une extraction sans
/// carte (« Survive and extract from the location ») vaut pour toutes.
fn bind_to_raid(objectives: &mut [Objective]) {
    let exits = objectives
        .iter()
        .filter(|o| o.kind == "extract" && !o.optional);
    let exits: Vec<_> = exits.map(|o| o.maps.clone()).collect();
    for objective in objectives.iter_mut().filter(|o| o.once()) {
        let leaves = |maps: &Vec<String>| {
            maps.is_empty() || objective.maps.is_empty() || maps.iter().any(|m| objective.on_map(m))
        };
        let bound = exits.iter().any(leaves);
        objective.same_raid |= bound;
    }
}

/// Nom commun aux variantes d'une carte : de nuit, sombre, haut niveau.
fn family(normalized_name: &str) -> String {
    let name = normalized_name.trim_start_matches("night-");
    let name = ["-21", "-dark", "-tutorial"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(name);
    name.to_owned()
}

/// Vrai si le texte contient ces mots entiers : « The Lab » n'est pas dans « The Labyrinth ».
fn has_word(text: &str, word: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(word).any(|(at, found)| {
        edge(text[..at].chars().next_back()) && edge(text[at + found.len()..].chars().next())
    })
}

/// Éléments d'une liste ou valeurs d'un objet ; rien pour `null` ou un champ absent.
pub(crate) fn items(value: &Value) -> Box<dyn Iterator<Item = &Value> + '_> {
    match value {
        Value::Array(list) => Box::new(list.iter()),
        Value::Object(map) => Box::new(map.values()),
        _ => Box::new(std::iter::empty()),
    }
}

pub(crate) fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

pub(crate) fn position(v: &Value) -> Option<Pos> {
    Some(Pos {
        x: v["x"].as_f64()?,
        y: v["y"].as_f64()?,
        z: v["z"].as_f64()?,
    })
}

fn outline(v: &Value) -> Vec<[f64; 2]> {
    let points = items(v).filter_map(position);
    points.map(|p| [p.x, p.z]).collect()
}

/// Zone de plus de 40 m dans les deux sens. Dans le Labyrinthe, c'est le volume sous le sol : il
/// couvre presque toute la carte, alors que les vrais pièges font quelques mètres.
fn is_blanket(outline: &[[f64; 2]]) -> bool {
    let wide = |axis: usize| {
        let values = || outline.iter().map(|p| p[axis]);
        values().fold(f64::MIN, f64::max) - values().fold(f64::MAX, f64::min) > 40.0
    };
    wide(0) && wide(1)
}

fn near(a: &Pos, b: &Pos, distance: f64) -> bool {
    (a.x - b.x).abs() < distance && (a.y - b.y).abs() < distance && (a.z - b.z).abs() < distance
}

fn marker(kind: Kind, name: String, v: &Value) -> Option<Marker> {
    let pos = position(&v["position"])?;
    Some(Marker {
        kind,
        name,
        key: String::new(),
        names: Vec::new(),
        pos,
        bottom: v["bottom"].as_f64().unwrap_or(pos.y),
        top: v["top"].as_f64().unwrap_or(pos.y),
        outline: outline(&v["outline"]),
        spawn: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAPS: &str = r#"{"data":{"maps":{"m1":{"id":"m1","name":"m1 Name","normalizedName":"bois",
        "extracts":[{"name":"ex","faction":"pmc","position":{"x":1,"y":2,"z":3},"top":4,"bottom":null,
            "outline":[{"x":0,"y":0,"z":1}]},{"name":"casse","faction":"pmc","position":null}],
        "spawns":[{"position":{"x":0,"y":0,"z":0},"sides":["all"],"categories":["player"]},
            {"position":{"x":0,"y":0,"z":0},"sides":["scav"],"categories":["bot"]}],
        "bosses":[{"mob":"boss","spawnChance":0.6,"spawnLocations":[
            {"positions":[{"x":0,"y":0,"z":0},{"x":10,"y":0,"z":20}]},
            {"positions":[{"x":5,"y":0,"z":10}]},{"positions":[]}]},
            {"mob":"pmcBEAR","spawnChance":1,"spawnLocations":[{"positions":[{"x":5,"y":0,"z":90}]}]},{"mob":"raider","spawnChance":0.3},
            {"mob":"raider","spawnChance":0.8},{"mob":"sectantPriest","spawnChance":0.2}],
        "locks":[{"key":"k1","position":{"x":0,"y":0,"z":0}}],"hazards":null,
        "lootContainers":[{"lootContainer":"c1","position":{"x":1,"y":2,"z":3}},{"lootContainer":"c9","position":{"x":1,"y":2,"z":3}}]},
        "m2":{"id":"m2"}},"lootContainers":{"c1":{"name":"c1 Name","normalizedName":"safe"}},"mobs":{"boss":{"imagePortraitLink":"https://assets.tarkov.dev/b.png"},
        "raider":{"imagePortraitLink":"http://ailleurs/r.png"}}}}"#;
    const TASKS: &str = r#"{"data":{"tasks":{"q1":{"id":"q1","name":"q1 name","trader":"t","wikiLink":"file:///x",
        "taskRequirements":[{"task":"q0","status":["complete"]}],"restartable":true,"availableDelaySecondsMin":60,
        "traderRequirements":[{"requirementType":"level","compareMethod":">=","value":2,"trader":"t"}],
        "otherRequirements":[{"type":"globalVariable"}],"taskImageLink":"http://ailleurs/q.webp","kappaRequired":true,"experience":500,
        "startRewards":{"items":[{"item":"k1","count":2}]},"finishRewards":{"items":[{"item":"5449016a4bdc2d6f028b456f","count":30000},{"count":1}],
        "offerUnlock":[{"trader":"t","level":3,"item":"k1"}],"skillLevelReward":[{"skill":"Surgery","level":2}],"craftUnlock":null,"traderUnlock":["t2"],"traderStanding":[{"trader":"t","standing":0.1}]},
        "failConditions":[{"type":"taskStatus","task":"q9","status":["complete"]},{"type":"shoot"}],"objectives":[
        {"id":"o1","description":"o1","type":"visit","count":null,"maps":null,"requiredKeys":[["k1"],[]],
         "zones":[{"map":"m1","position":{"x":1,"y":1,"z":1},"top":2,"bottom":0},
                  {"map":"m1","position":{"x":1.2,"y":1,"z":1}},{"map":"m9","position":{"x":1,"y":1,"z":1}}],
         "possibleLocations":[{"map":"m1","positions":[{"x":50,"y":1,"z":1}]}]},
        {"id":"o2","description":"o2","type":"mark","markerItem":"balise","requiredKeys":null},
        {"id":"o3","description":"o3","type":"plantItem","count":3,"items":["x","y"]},
        {"id":"o4","description":"o4","type":"findQuestItem","questItem":"k1"},
        {"type":"sans id"}]}}}}"#;

    fn parse() -> GameData {
        let fr = br#"{"data":{"m1 Name":"Bois","boss":"Chef","k1 Name":null,"c1 Name":"Coffre"}}"#;
        let en = br#"{"data":{"m1 Name":"Woods","q1 name":"Quest","k1 Name":"Key"}}"#;
        let texts = Texts::new(vec![fr, en]).unwrap();
        GameData::parse(MAPS.as_bytes(), TASKS.as_bytes(), &texts).unwrap()
    }

    #[test]
    fn the_labyrinth_floor_is_not_a_hazard() {
        let floor = [[-29.6, -7.8], [24.1, -7.8], [24.1, 50.6], [-29.6, 50.6]];
        let trap = [
            [-42.6, -14.8],
            [-41.6, -14.8],
            [-41.6, -12.0],
            [-42.6, -12.0],
        ];
        assert!(is_blanket(&floor));
        assert!(!is_blanket(&trap));
        assert!(!is_blanket(&[]));
    }

    #[test]
    fn maps_are_implied() {
        let maps = br#"{"data":{"mobs":{},"lootContainers":{},"maps":{
            "l":{"id":"l","name":"l n","normalizedName":"the-lab","bosses":[{"mob":"PmcBot","spawnChance":0.5}]},
            "d":{"id":"d","name":"d n","normalizedName":"the-lab-dark","bosses":[{"mob":"x","spawnChance":1,"escorts":[{"mob":"PmcBot"}]}]},
            "c":{"id":"c","name":"c n","normalizedName":"customs","bosses":[{"mob":"PmcBot","spawnChance":0}]}}}}"#;
        let tasks = br#"{"data":{"tasks":{"q":{"id":"q","name":"q","objectives":[
            {"id":"1","type":"shoot","description":"kill","targetNames":["PmcBot"]},
            {"id":"2","type":"shoot","description":"any","targetNames":["Any"]},
            {"id":"3","type":"visit","description":"see"},
            {"id":"4","type":"giveQuestItem","description":"give"},
            {"id":"5","type":"shoot","description":"both","targetNames":["AnyPmc"]},
            {"id":"6","type":"extract","description":"leave"}]}}}}"#;
        let en = br#"{"data":{"PmcBot":"Raider","l n":"The Lab","d n":"The Lab (Dark)","c n":"Customs",
            "see":"Locate the passage leading to The Lab on Customs","give":"Hand over the package from Customs",
            "both":"Eliminate PMC operatives while completing the other objectives",
            "leave":"Survive and extract from the location"}}"#;
        let texts = Texts::new(vec![en]).unwrap();
        let data = GameData::parse(maps, tasks, &texts).unwrap();
        let maps = |i: usize| {
            let mut maps = data.quests[0].objectives[i].maps.clone();
            maps.sort();
            maps.join(" ")
        };
        let maps: Vec<_> = (0..6).map(maps).collect();
        assert_eq!(maps, ["d l", "", "c", "", "c d l", "c d l"]);
    }

    #[test]
    fn quest_conditions() {
        let data = parse();
        let quest = &data.quests[0];
        assert!(quest.uncertain && quest.restartable && quest.delay == 60);
        assert_eq!(quest.excluded_by, ["q9"]);
        assert_eq!(quest.unlocks, ["t2"]);
        assert_eq!(quest.standing, [("t".to_owned(), 0.1)]);
        let need = &quest.traders[0];
        let trader = |level| TraderRecord {
            level,
            ..TraderRecord::default()
        };
        assert!(need.met(trader(2)) && !need.met(trader(1)));
    }

    #[test]
    fn quest_rewards() {
        let data = parse();
        let quest = &data.quests[0];
        assert!(quest.kappa && quest.image.is_none());
        let key = |count| Stack {
            id: "k1".to_owned(),
            name: "Key".to_owned(),
            count,
        };
        assert_eq!(quest.given, [key(2)]);
        let reward = &quest.reward;
        assert_eq!((reward.experience, reward.items.len()), (500, 1));
        assert!(reward.items[0].is_money() && !key(1).is_money());
        assert_eq!(
            (reward.offers[0].level, &reward.offers[0].item),
            (3, &key(1))
        );
        assert_eq!(reward.skills, [("Surgery".to_owned(), 2)]);
        assert!(reward.crafts.is_empty());
    }

    #[test]
    fn maps_and_markers() {
        let data = parse();
        // Extraction sans position, conteneur inconnu, carte incomplète, objectif sans id.
        assert_eq!(data.skipped, 4);
        let map = &data.maps[0];
        assert_eq!(map.containers.len(), 1);
        assert_eq!(map.containers[0].loot, crate::Loot::Safe);
        assert_eq!(map.containers[0].name, "Coffre");
        assert_eq!(map.name, "Bois");
        let names: Vec<_> = map
            .markers
            .iter()
            .map(|m| (m.kind, m.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                (Kind::ExtractPmc, "ex"),
                (Kind::SpawnPmc, ""),
                (Kind::Boss, "Chef"),
                (Kind::Boss, "Chef"),
                (Kind::Lock, "Key"),
            ]
        );
        assert_eq!((map.markers[0].bottom, map.markers[0].top), (2.0, 4.0));
        // Sur un vrai point d'apparition, avec la chance de la zone et non celle de la carte.
        assert_eq!(map.markers[2].pos.z, 0.0);
        let spawn = map.markers[2].spawn.as_ref().unwrap();
        assert_eq!((spawn.center, spawn.spots.len()), ([5.0, 10.0], 2));
        assert!((spawn.chance - 0.3).abs() < 1e-9 && (spawn.radius - 125f64.sqrt()).abs() < 1e-9);
        assert_eq!((map.boss_places("Chef"), map.boss_places("raider")), (2, 0));
    }

    #[test]
    fn boss_chances() {
        let data = parse();
        let bosses = &data.maps[0].bosses;
        let names: Vec<_> = bosses.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["raider", "Chef", "sectantPriest"]);
        assert_eq!(
            (&bosses[0].day[..], &bosses[0].night[..]),
            (&[0.8, 0.3][..], &[0.8, 0.3][..])
        );
        assert_eq!(bosses[0].portrait, None);
        assert_eq!(
            bosses[1].portrait.as_deref(),
            Some("https://assets.tarkov.dev/b.png")
        );
        assert_eq!(
            (&bosses[2].day[..], &bosses[2].night[..]),
            (&[][..], &[0.2][..])
        );
    }

    #[test]
    fn factory_day_and_night() {
        let map = |name: &str, bosses: &str| {
            format!(
                r#"{{"id":"{name}","name":"{name}","normalizedName":"{name}","bosses":[{bosses}]}}"#
            )
        };
        let day = map("factory", r#"{"mob":"tagilla","spawnChance":0.35}"#);
        let night = map(
            "night-factory",
            r#"{"mob":"tagilla","spawnChance":0.6},{"mob":"sectantPriest","spawnChance":0.08}"#,
        );
        let maps = format!(r#"{{"data":{{"maps":[{day},{night}]}}}}"#);
        let texts = Texts::new(Vec::new()).unwrap();
        let data = GameData::parse(maps.as_bytes(), b"{}", &texts).unwrap();
        assert_eq!(data.maps[0].bosses, data.maps[1].bosses);
        let bosses = &data.maps[0].bosses;
        assert_eq!((bosses[0].day[0], bosses[0].night[0]), (0.35, 0.6));
        assert!(bosses[1].day.is_empty());
        assert_eq!(bosses[1].night, [0.08]);
    }

    #[test]
    fn quests_and_places() {
        let data = parse();
        let quest = &data.quests[0];
        assert_eq!((quest.name.as_str(), quest.wiki.as_ref()), ("Quest", None));
        assert_eq!(quest.requires[0].status, ["complete"]);
        let objective = &quest.objectives[0];
        assert_eq!(objective.places.len(), 3);
        assert_eq!((objective.count, objective.text.as_str()), (1, "o1"));
        let needs = |i: usize| {
            let needs = quest.objectives[i].needs.iter();
            let needs = needs.map(|n| (n.kind, n.ids.len(), n.count));
            needs.collect::<Vec<_>>()
        };
        assert_eq!(needs(0), [(NeedKind::Key, 1, 1)]);
        assert_eq!(needs(1), [(NeedKind::Item, 1, 1)]);
        assert_eq!(needs(2), [(NeedKind::Item, 2, 3)]);
        assert_eq!(needs(3), [(NeedKind::Find, 1, 1)]);
        assert_eq!(objective.needs[0].names, ["Key"]);
        assert!(objective.on_map("m1") && objective.on_map("m9") && !objective.on_map("m2"));
    }

    #[test]
    fn asked_exits_have_a_place() {
        let maps = br#"{"data":{"maps":[
            {"id":"c","name":"c Name","normalizedName":"customs","extracts":[
                {"name":"car","faction":"pmc","position":{"x":1,"y":0,"z":0}},
                {"name":"car","faction":"scav","position":{"x":2,"y":0,"z":0}}],
             "transits":[{"id":"7","map":"l","position":{"x":3,"y":0,"z":0}},
                {"id":"8","map":"y","position":{"x":4,"y":0,"z":0}}]},
            {"id":"l","name":"l Name","normalizedName":"the-lab"},
            {"id":"y","name":"y Name","normalizedName":"the-labyrinth"}]}}"#;
        let en = br#"{"data":{"c Name":"Customs","l Name":"The Lab","y Name":"The Labyrinth",
            "a":"Extract through the car","b":"Leave","d":"Survive and extract from Customs",
            "e":"Use the transit from Customs to The Labyrinth (In one raid)",
            "f":"Use the transit from Customs to The Lab"}}"#;
        let step = |key: &str, exit: &str| {
            format!(
                r#"{{"id":"{key}","description":"{key}","type":"extract","maps":["c"],"exitName":{exit}}}"#
            )
        };
        let steps = [
            step("a", "\"car\""),
            step("b", "\"CUS_TRANSIT_7\""),
            step("d", "null"),
            step("e", "null"),
            step("f", "null"),
        ];
        let tasks = format!(
            r#"{{"data":{{"tasks":[{{"id":"q","name":"q","trader":"t","objectives":[{}]}}]}}}}"#,
            steps.join(",")
        );
        let texts = Texts::new(vec![en]).unwrap();
        let data = GameData::parse(maps, tasks.as_bytes(), &texts).unwrap();
        let places = data.quests[0].objectives.iter();
        let places = places.map(|o| o.places.iter().map(|p| p.pos.x).collect::<Vec<_>>());
        let expected: [&[f64]; 5] = [&[1.0], &[3.0], &[], &[4.0], &[3.0]];
        assert_eq!(places.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn stray_places_are_dropped() {
        let maps = br#"{"data":{"maps":[
            {"id":"f","name":"f Name","normalizedName":"factory"},
            {"id":"n","name":"n Name","normalizedName":"night-factory"},
            {"id":"s","name":"s Name","normalizedName":"shoreline"},
            {"id":"y","name":"y Name","normalizedName":"the-labyrinth"},
            {"id":"l","name":"l Name","normalizedName":"the-lab"}]}}"#;
        let en = br#"{"data":{"f Name":"Factory","n Name":"Night Factory","s Name":"Shoreline",
            "y Name":"The Labyrinth","l Name":"The Lab","a":"Obtain the container on Factory",
            "b":"Look behind the door on Shoreline","c":"Shoot on Factory or Shoreline",
            "d":"Search The Labyrinth"}}"#;
        let fr = br#"{"data":{"f Name":"Usine","a":"Objet"}}"#;
        let on = |key: &str, maps: &[&str]| {
            let zones = maps
                .iter()
                .map(|m| format!(r#"{{"map":"{m}","position":{{"x":1,"y":1,"z":1}}}}"#));
            format!(
                r#"{{"id":"{key}","description":"{key}","type":"visit","maps":{maps:?},"zones":[{}]}}"#,
                zones.collect::<Vec<_>>().join(",")
            )
        };
        let steps = [
            on("a", &["f", "n", "s"]),
            on("b", &["y"]),
            on("c", &["f", "s"]),
            on("d", &["y", "l"]),
        ];
        let tasks = format!(
            r#"{{"data":{{"tasks":[{{"id":"q","name":"q","trader":"t","objectives":[{}]}}]}}}}"#,
            steps.join(",")
        );
        let texts = Texts::new(vec![fr, en]).unwrap();
        let data = GameData::parse(maps, tasks.as_bytes(), &texts).unwrap();
        let kept = data.quests[0].objectives.iter().map(|o| {
            let places: Vec<_> = o.places.iter().map(|p| p.map.as_str()).collect();
            assert_eq!(places, o.maps);
            places.join(" ")
        });
        assert_eq!(kept.collect::<Vec<_>>(), ["f n", "y", "f s", "y"]);
    }

    #[test]
    fn the_same_choice_in_another_order_is_the_same_need() {
        let tasks = br#"{"data":{"tasks":{"q":{"id":"q","name":"q","trader":"t","objectives":[
            {"id":"1","type":"findItem","description":"d","count":15,"foundInRaid":true,"items":["b","a","c"]},
            {"id":"2","type":"giveItem","description":"d","count":15,"foundInRaid":true,"items":["c","b","a"]}
            ]}}}}"#;
        let game = GameData::parse(b"{}", tasks, &Texts::default()).unwrap();
        let quest = &game.quests[0];
        let view = crate::quests::QuestView {
            quest,
            status: crate::profile::Status::Taken,
            objectives: quest.objectives.iter().map(|o| (o, false)).collect(),
            elsewhere: Vec::new(),
        };
        let all = crate::chain::gather(&[view], &crate::Profile::default());
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].count, all[0].key().as_str()), (15, "b+2!"));
    }
}
