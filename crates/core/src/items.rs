//! Catalogue des objets : ce que l'outil sait dire de chacun, à partir des données publiques.
//!
//! Chargé à la première ouverture de la page « Objets » : la liste pèse 17 Mo une fois décompressée.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::api::{Error, Fetcher, Lang};
use crate::cache::Store;
use crate::dataset::{Dataset, fetch, join};
use crate::game::{GameData, NeedKind, Pos, Quest, Stack, Texts, items, position, text};

const KEYCARD: &str = "5c164d2286f774194c5e69fa";
const MAP: &str = "567849dd4bdc2d150f8b456e";
/// Quête « Collectionneur ».
const COLLECTOR: &str = "5c51aac186f77432ea65c552";
/// Au-delà, « n'importe quel soin » : l'objet n'est pas propre à la quête.
const CHOICES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Key,
    Card,
    Map,
    /// N'existe que pour une quête.
    Quest,
    Other,
}

/// Achat chez un marchand, en roubles.
#[derive(Debug, Clone, PartialEq)]
pub struct Sale {
    pub trader: String,
    pub level: u32,
    pub price: u64,
    /// Quête qui débloque la vente.
    pub quest: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// Nom anglais, s'il est différent.
    pub english: Option<String>,
    pub short: String,
    pub about: String,
    pub group: Group,
    pub wiki: Option<String>,
    /// Nombre d'utilisations d'une clé.
    pub uses: Option<u32>,
    /// Prix moyen au marché sur 24 heures.
    pub flea: Option<u64>,
    /// Interdit au marché.
    pub no_flea: bool,
    /// Meilleur marchand à qui le vendre.
    pub sell: Option<(String, u64)>,
    pub sales: Vec<Sale>,
    /// Noms réduits, pour la recherche.
    words: String,
}

/// Endroit d'une carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// Nom normalisé.
    pub map: String,
    pub pos: Pos,
}

/// Troc chez un marchand.
#[derive(Debug, Clone, PartialEq)]
pub struct Barter {
    pub trader: String,
    pub level: u32,
    pub quest: Option<String>,
    pub gives: Stack,
    pub wants: Vec<Stack>,
}

/// Fabrication dans la planque.
#[derive(Debug, Clone, PartialEq)]
pub struct Craft {
    pub station: String,
    pub level: u32,
    pub seconds: u64,
    pub gives: Stack,
    pub wants: Vec<Stack>,
}

/// Amélioration de la planque qui demande l'objet.
#[derive(Debug, Clone, PartialEq)]
pub struct Upgrade {
    pub station: String,
    pub level: u32,
    pub count: u32,
}

/// Quête qui demande l'objet.
#[derive(Debug, Clone, PartialEq)]
pub struct Use {
    pub quest: String,
    pub kind: NeedKind,
    pub count: u32,
    pub raid: bool,
    /// Nombre d'objets qui conviennent ; 1 s'il faut celui-ci.
    pub choices: usize,
}

/// Listes de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    All,
    Keys,
    /// Cartes d'accès et plans.
    Cards,
    Quests,
    Collector,
    Hideout,
}

#[derive(Debug, Default)]
pub struct Catalog {
    /// Par ordre alphabétique.
    pub items: Vec<Item>,
    index: HashMap<String, usize>,
    doors: HashMap<String, Vec<Spot>>,
    spawns: HashMap<String, Vec<Spot>>,
    uses: HashMap<String, Vec<Use>>,
    /// Quêtes qui donnent l'objet.
    rewards: HashMap<String, Vec<String>>,
    upgrades: HashMap<String, Vec<Upgrade>>,
    pub barters: Vec<Barter>,
    pub crafts: Vec<Craft>,
    collector: HashSet<String>,
    /// Nom dans la langue de l'outil, d'après le titre d'une page du wiki.
    titles: HashMap<String, String>,
    /// Objet dont une page du wiki parle.
    pages: HashMap<String, usize>,
    /// Quête dont une page du wiki parle.
    quests: HashMap<String, String>,
}

/// Objets par morceaux : tout décoder d'un coup prendrait des centaines de mégaoctets.
#[derive(Deserialize)]
struct Raw<'a> {
    #[serde(borrow)]
    data: RawItems<'a>,
}

#[derive(Deserialize)]
struct RawItems<'a> {
    #[serde(borrow)]
    items: HashMap<String, &'a RawValue>,
}

pub fn load_catalog(
    fetcher: &dyn Fetcher,
    store: &Store,
    lang: Lang,
    data: &Dataset,
) -> Result<Catalog, Error> {
    let mut names: Vec<String> = ["items", "maps", "tasks", "hideout", "barters", "crafts"]
        .map(str::to_owned)
        .into();
    let first = names.len();
    let langs: &[Lang] = match lang {
        Lang::Fr => &[Lang::Fr, Lang::En],
        Lang::En => &[Lang::En],
    };
    for lang in langs {
        for kind in ["items", "maps", "tasks", "hideout"] {
            names.push(format!("{kind}_{}", lang.as_str()));
        }
    }
    let resources: Result<Vec<_>, _> = std::thread::scope(|scope| {
        let tasks: Vec<_> = names
            .iter()
            .map(|name| {
                let path = format!("{}/{name}", data.mode.as_str());
                scope.spawn(move || {
                    fetch(
                        fetcher,
                        store,
                        &path,
                        &format!("https://json.tarkov.dev/{path}"),
                    )
                })
            })
            .collect();
        tasks.into_iter().map(join).collect()
    });
    let resources = resources?;
    let parse = |what| move |source| Error::Parse { what, source };
    let texts = resources[first..]
        .iter()
        .map(|r| r.body.as_slice())
        .collect();
    let texts = Texts::new(texts).map_err(parse("traductions"))?;
    let bodies: Vec<_> = resources[..first]
        .iter()
        .map(|r| r.body.as_slice())
        .collect();
    let catalog = Catalog::parse(&bodies, &texts, &data.game).map_err(parse("objets"))?;
    for resource in &resources {
        resource.keep(store);
    }
    Ok(catalog)
}

impl Catalog {
    /// `bodies` : objets, cartes, quêtes, planque, trocs et fabrications, dans cet ordre.
    fn parse(bodies: &[&[u8]], texts: &Texts, game: &GameData) -> Result<Self, serde_json::Error> {
        let mut catalog = Self::default();
        let raw: Raw = serde_json::from_slice(bodies[0])?;
        for value in raw.data.items.values() {
            let value: Value = serde_json::from_str(value.get())?;
            catalog.items.extend(item(&value, texts, false));
        }
        let tasks: Value = serde_json::from_slice(bodies[2])?;
        let quest_items = items(&tasks["data"]["questItems"]);
        catalog
            .items
            .extend(quest_items.filter_map(|v| item(v, texts, true)));
        catalog.items.sort_by_cached_key(|i| simplify(&i.name));
        for (i, item) in catalog.items.iter().enumerate() {
            catalog.index.insert(item.id.clone(), i);
        }

        let maps: Value = serde_json::from_slice(bodies[1])?;
        catalog.places(&maps["data"]);
        catalog.name_pages(&maps["data"], texts, game);
        catalog.quest_uses(game);

        let hideout: Value = serde_json::from_slice(bodies[3])?;
        let stations = &hideout["data"];
        let station = |id: &Value| {
            let name = stations[id.as_str()?]["name"].as_str()?;
            Some(texts.get(name))
        };
        for place in items(stations) {
            let Some(name) = station(&place["id"]) else {
                continue;
            };
            for level in items(&place["levels"]) {
                for need in items(&level["itemRequirements"]) {
                    let Some(id) = text(&need["item"]) else {
                        continue;
                    };
                    catalog.upgrades.entry(id).or_default().push(Upgrade {
                        station: name.clone(),
                        level: number(&level["level"], 1),
                        count: number(&need["count"], 1),
                    });
                }
            }
        }
        let stack = |v: &Value| {
            let id = text(&v["item"])?;
            Some(Stack {
                name: texts.item(&id),
                id,
                count: number(&v["count"], 1),
            })
        };
        let stacks = |v: &Value| -> Vec<Stack> { items(v).filter_map(stack).collect() };
        let barters: Value = serde_json::from_slice(bodies[4])?;
        let barters = items(&barters["data"]).filter_map(|v| {
            Some(Barter {
                trader: text(&v["trader"])?,
                level: number(&v["minTraderLevel"], 1),
                quest: text(&v["taskUnlock"]),
                gives: stack(&v["offeredItem"])?,
                wants: stacks(&v["requiredItems"]),
            })
        });
        catalog.barters = barters.collect();
        let crafts: Value = serde_json::from_slice(bodies[5])?;
        let crafts = items(&crafts["data"]).filter_map(|v| {
            Some(Craft {
                station: station(&v["station"])?,
                level: number(&v["level"], 1),
                seconds: v["duration"].as_u64().unwrap_or(0),
                gives: stack(&v["productItem"])?,
                wants: stacks(&v["requiredItems"]),
            })
        });
        catalog.crafts = crafts.collect();
        Ok(catalog)
    }

    /// Portes et points d'apparition.
    fn places(&mut self, maps: &Value) {
        for map in items(&maps["maps"]) {
            let Some(name) = text(&map["normalizedName"]) else {
                continue;
            };
            let spot = |v: &Value| {
                Some(Spot {
                    map: name.clone(),
                    pos: position(&v["position"])?,
                })
            };
            for lock in items(&map["locks"]) {
                if let (Some(key), Some(spot)) = (text(&lock["key"]), spot(lock)) {
                    self.doors.entry(key).or_default().push(spot);
                }
            }
            for loot in items(&map["lootLoose"]) {
                let Some(spot) = spot(loot) else { continue };
                for id in items(&loot["items"]).filter_map(Value::as_str) {
                    let known = self.spawns.entry(id.to_owned()).or_default();
                    known.push(spot.clone());
                }
            }
        }
    }

    /// Relie les titres des pages du wiki, en anglais, aux noms du jeu dans la langue de l'outil.
    fn name_pages(&mut self, maps: &Value, texts: &Texts, game: &GameData) {
        let mut name = |key: &str| {
            if let Some(english) = texts.english(key) {
                self.titles.insert(english.to_owned(), texts.get(key));
            }
        };
        for list in ["maps", "lootContainers"] {
            for v in items(&maps[list]) {
                if let Some(key) = v["name"].as_str() {
                    name(key);
                }
            }
        }
        if let Some(mobs) = maps["mobs"].as_object() {
            mobs.keys().for_each(|key| name(key));
        }
        for (i, item) in self.items.iter().enumerate() {
            let english = item.english.as_ref().unwrap_or(&item.name);
            // Le wiki ne peut pas mettre de « # » dans un titre.
            let title = english.replace('#', "");
            self.titles.insert(title.clone(), item.name.clone());
            self.pages.insert(title, i);
        }
        for quest in &game.quests {
            let Some(english) = quest.names.last() else {
                continue;
            };
            // Une quête s'appelle « Reserve », comme la carte : la page de ce nom est la carte.
            if self.titles.contains_key(english) {
                continue;
            }
            self.titles.insert(english.clone(), quest.name.clone());
            self.quests.insert(english.clone(), quest.id.clone());
        }
    }

    fn quest_uses(&mut self, game: &GameData) {
        let map_name = |id: &str| {
            let map = game.maps.iter().find(|m| m.id == id)?;
            Some(map.normalized_name.clone())
        };
        for quest in &game.quests {
            for objective in &quest.objectives {
                if objective.kind == "findQuestItem"
                    && let Some(id) = objective.needs.first().and_then(|n| n.ids.first())
                {
                    let spots = objective.places.iter().filter_map(|place| {
                        let (map, pos) = (map_name(&place.map)?, place.pos);
                        Some(Spot { map, pos })
                    });
                    self.spawns.entry(id.clone()).or_default().extend(spots);
                }
                for need in &objective.needs {
                    let choices = need.ids.len();
                    for id in &need.ids {
                        if quest.id == COLLECTOR {
                            self.collector.insert(id.clone());
                        }
                        let uses = self.uses.entry(id.clone()).or_default();
                        // Trouver puis remettre le même objet : une seule ligne.
                        let same = |u: &&mut Use| u.quest == quest.id && u.kind == need.kind;
                        if let Some(known) = uses.iter_mut().find(same) {
                            known.count = known.count.max(need.count);
                            known.raid |= need.raid;
                            known.choices = known.choices.min(choices);
                            continue;
                        }
                        uses.push(Use {
                            quest: quest.id.clone(),
                            kind: need.kind,
                            count: need.count,
                            raid: need.raid,
                            choices,
                        });
                    }
                }
            }
            for id in given(quest) {
                let quests = self.rewards.entry(id.to_owned()).or_default();
                if !quests.contains(&quest.id) {
                    quests.push(quest.id.clone());
                }
            }
        }
        for uses in self.uses.values_mut() {
            uses.sort_by_key(|u| u.choices);
        }
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.index.get(id).map(|i| &self.items[*i])
    }

    /// Portes ouvertes par une clé.
    pub fn doors(&self, id: &str) -> &[Spot] {
        self.doors.get(id).map_or(&[], Vec::as_slice)
    }

    /// Points où l'objet peut apparaître, posé dans le décor ; pour un objet de quête, ceux où il
    /// se trouve.
    pub fn spawns(&self, id: &str) -> &[Spot] {
        self.spawns.get(id).map_or(&[], Vec::as_slice)
    }

    /// Les quêtes qui demandent précisément l'objet d'abord.
    pub fn uses(&self, id: &str) -> &[Use] {
        self.uses.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn rewards(&self, id: &str) -> &[String] {
        self.rewards.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn upgrades(&self, id: &str) -> &[Upgrade] {
        self.upgrades.get(id).map_or(&[], Vec::as_slice)
    }

    /// Nom, dans la langue de l'outil, de ce que décrit une page du wiki.
    pub fn title(&self, page: &str) -> Option<&str> {
        self.titles.get(page).map(String::as_str)
    }

    /// Objet que décrit une page du wiki.
    pub fn page_item(&self, page: &str) -> Option<&Item> {
        self.pages.get(page).map(|i| &self.items[*i])
    }

    /// Identifiant de la quête que décrit une page du wiki.
    pub fn page_quest(&self, page: &str) -> Option<&str> {
        self.quests.get(page).map(String::as_str)
    }

    pub fn on_shelf(&self, item: &Item, shelf: Shelf) -> bool {
        match shelf {
            Shelf::All => true,
            Shelf::Keys => item.group == Group::Key,
            Shelf::Cards => matches!(item.group, Group::Card | Group::Map),
            Shelf::Quests => {
                let asked = |u: &Use| u.choices <= CHOICES && u.quest != COLLECTOR;
                item.group == Group::Quest || self.uses(&item.id).iter().any(asked)
            }
            Shelf::Collector => self.collector.contains(&item.id),
            Shelf::Hideout => {
                let crafted = |c: &Craft| c.gives.id == item.id;
                self.upgrades.contains_key(&item.id) || self.crafts.iter().any(crafted)
            }
        }
    }

    /// Objets d'une liste qui répondent à la recherche, les plus proches d'abord.
    pub fn search(&self, query: &str, shelf: Shelf) -> Vec<usize> {
        let words: Vec<_> = query.split_whitespace().map(simplify).collect();
        let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
        let whole = words.concat();
        let rank = |item: &Item| {
            let mut names = item.words.split('\n');
            if names.clone().any(|n| n == whole) {
                0
            } else if names.any(|n| n.starts_with(&whole)) {
                1
            } else {
                2
            }
        };
        let holds = |item: &Item| words.iter().all(|w| item.words.contains(w.as_str()));
        let found = self.items.iter().enumerate();
        let found = found.filter(|(_, item)| holds(item) && self.on_shelf(item, shelf));
        let mut found: Vec<_> = found.map(|(i, item)| (rank(item), i)).collect();
        found.sort_unstable();
        found.into_iter().map(|(_, i)| i).collect()
    }
}

/// Objets reçus d'une quête, en la prenant ou en la rendant.
fn given(quest: &Quest) -> impl Iterator<Item = &str> {
    let all = quest.given.iter().chain(&quest.reward.items);
    all.map(|s| s.id.as_str())
}

fn number(value: &Value, default: u32) -> u32 {
    value.as_u64().map_or(default, |n| n as u32)
}

fn item(v: &Value, texts: &Texts, quest: bool) -> Option<Item> {
    let is = |kind: &str| items(&v["types"]).any(|t| t == kind);
    // Une arme montée d'avance répète l'arme.
    if is("preset") {
        return None;
    }
    let id = text(&v["id"])?;
    let key = v["name"].as_str()?;
    let name = texts.get(key);
    let english = texts.english(key).filter(|n| *n != name).map(str::to_owned);
    let short_key = v["shortName"].as_str().unwrap_or_default();
    let short = texts.get(short_key);
    let category = |id: &str| items(&v["categories"]).any(|c| c == id);
    let group = if quest {
        Group::Quest
    } else if category(KEYCARD) {
        Group::Card
    } else if category(MAP) {
        Group::Map
    } else if is("keys") {
        Group::Key
    } else {
        Group::Other
    };
    let sales = items(&v["buyFromTrader"]).filter_map(|s| {
        Some(Sale {
            trader: text(&s["trader"])?,
            level: number(&s["minTraderLevel"], 1),
            price: s["priceRUB"].as_u64()?,
            quest: text(&s["taskUnlock"]),
        })
    });
    let sell = items(&v["sellToTrader"])
        .filter_map(|s| Some((text(&s["trader"])?, s["priceRUB"].as_u64()?)));
    let mut words: Vec<String> = [Some(name.as_str()), english.as_deref()]
        .into_iter()
        .chain([Some(short.as_str()), texts.english(short_key)])
        .flatten()
        .map(simplify)
        .collect();
    words.dedup();
    let about = v["description"].as_str().map(|k| texts.get(k));
    Some(Item {
        id,
        name,
        english,
        short,
        about: about.unwrap_or_default(),
        group,
        wiki: text(&v["wikiLink"]).filter(|url| url.starts_with("https://")),
        uses: v["properties"]["uses"]
            .as_u64()
            .map(|n| n as u32)
            .filter(|n| *n > 0),
        flea: v["avg24hPrice"].as_u64().filter(|p| *p > 0),
        no_flea: is("noFlea"),
        sell: sell.max_by_key(|(_, price)| *price),
        sales: sales.collect(),
        words: words.join("\n"),
    })
}

/// Minuscules sans accents ni ponctuation : « RB-VO » se trouve avec « rbvo ».
fn simplify(text: &str) -> String {
    let plain = |c: char| match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    let text = text.to_lowercase().replace('œ', "oe");
    text.chars()
        .map(plain)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        let all = br#"{"data":{"items":{
            "k":{"id":"k","name":"k Name","shortName":"k ShortName","types":["keys"],"categories":["x"],
                "wikiLink":"https://w/wiki/RB-VO_marked_key","properties":{"uses":10},"avg24hPrice":5,
                "sellToTrader":[{"trader":"a","priceRUB":3},{"trader":"b","priceRUB":9}],
                "buyFromTrader":[{"trader":"a","priceRUB":7,"minTraderLevel":2,"taskUnlock":"q"}]},
            "c":{"id":"c","name":"c Name","shortName":"c ShortName","types":["keys"],"categories":["5c164d2286f774194c5e69fa"]},
            "p":{"id":"p","name":"k Name","shortName":"k ShortName","types":["preset"]},
            "o":{"id":"o","name":"o Name","shortName":"o ShortName","types":["barter","noFlea"]}}}}"#;
        let maps = br#"{"data":{"maps":{"r":{"id":"r","name":"r Name","normalizedName":"reserve",
            "locks":[{"key":"k","position":{"x":1,"y":2,"z":3}}],
            "lootLoose":[{"position":{"x":4,"y":5,"z":6},"items":["k","o"]},{"items":["o"]}]}},
            "lootContainers":{"j":{"name":"j Name"}},"mobs":{"bossX":{}}}}"#;
        let tasks = br#"{"data":{"tasks":{"r":{"id":"r","name":"r name","trader":"a","objectives":[]},"q":{"id":"q","name":"q name","trader":"a","wikiLink":"",
            "objectives":[
              {"id":"1","description":"d","type":"visit","requiredKeys":[["k"]]},
              {"id":"2","description":"d","type":"findItem","items":["o"],"count":2,"foundInRaid":true},
              {"id":"3","description":"d","type":"giveItem","items":["o"],"count":3}],
            "finishRewards":{"items":[{"item":"c","count":1}]}}},
            "questItems":{"w":{"id":"w","name":"w Name","shortName":"w ShortName"}}}}"#;
        let hideout = br#"{"data":{"h":{"id":"h","name":"area","levels":[
            {"level":2,"itemRequirements":[{"item":"o","count":4}]}]}}}"#;
        let barters =
            br#"{"data":[{"trader":"a","minTraderLevel":3,"requiredItems":[{"item":"o","count":2}],
            "offeredItem":{"item":"k","count":1}}]}"#;
        let crafts = br#"{"data":[{"station":"h","level":1,"duration":60,"requiredItems":[],
            "productItem":{"item":"o","count":1}},{"station":"zz","productItem":{"item":"o"}}]}"#;
        let fr = r#"{"data":{"k Name":"Clé marquée RB-VO","k ShortName":"RB-VO mrq.","r Name":"Réserve",
            "j Name":"Veste","r name":"Garde-manger","q name":"La quête","area":"Atelier"}}"#;
        let en = br#"{"data":{"k Name":"RB-VO marked key","k ShortName":"RB-VO","c Name":"Object #11 card",
            "c ShortName":"Obj","o Name":"Bolts","o ShortName":"Bolts","w Name":"Watch","w ShortName":"Watch",
            "r Name":"Reserve","j Name":"Jacket","r name":"Reserve","q name":"The quest","bossX":"Boss"}}"#;
        let texts = Texts::new(vec![fr.as_bytes(), en]).unwrap();
        let game = GameData::parse(maps, tasks, &texts).unwrap();
        Catalog::parse(&[all, maps, tasks, hideout, barters, crafts], &texts, &game).unwrap()
    }

    #[test]
    fn a_key_leads_to_its_door() {
        let catalog = catalog();
        let key = catalog.item("k").unwrap();
        assert_eq!(
            (key.group, key.uses, key.flea),
            (Group::Key, Some(10), Some(5))
        );
        assert_eq!(key.sell, Some(("b".into(), 9)));
        assert_eq!(key.sales[0].quest.as_deref(), Some("q"));
        assert_eq!(catalog.doors("k")[0].map, "reserve");
        assert_eq!(catalog.spawns("k").len(), 1);
        assert_eq!(catalog.uses("k")[0].kind, NeedKind::Key);
        assert_eq!(catalog.barters[0].gives.id, "k");
        assert_eq!(catalog.rewards("c"), ["q"]);
        assert!(catalog.doors("o").is_empty());
    }

    #[test]
    fn search_ignores_case_accents_and_dashes() {
        let catalog = catalog();
        let found = |query: &str, shelf| -> Vec<&str> {
            let found = catalog.search(query, shelf).into_iter();
            found.map(|i| catalog.items[i].id.as_str()).collect()
        };
        for query in ["rb-vo", "RBVO", "cle rb", "marked key", "vo  marquée"] {
            assert_eq!(found(query, Shelf::All), ["k"], "{query}");
        }
        assert_eq!(found("", Shelf::All).len(), 4);
        assert_eq!(found("", Shelf::Keys), ["k"]);
        assert_eq!(found("", Shelf::Cards), ["c"]);
        assert_eq!(found("", Shelf::Hideout), ["o"]);
        assert_eq!(found("", Shelf::Quests), ["o", "k", "w"]);
        assert!(found("zzz", Shelf::All).is_empty());
    }

    #[test]
    fn found_then_given_counts_once() {
        let catalog = catalog();
        let uses = catalog.uses("o");
        assert_eq!(uses.len(), 1);
        assert_eq!((uses[0].count, uses[0].raid, uses[0].choices), (3, true, 1));
        assert_eq!(catalog.upgrades("o")[0].station, "Atelier");
        // Un atelier inconnu est ignoré.
        assert_eq!(catalog.crafts.len(), 1);
    }

    #[test]
    fn wiki_titles_give_local_names() {
        let catalog = catalog();
        assert_eq!(catalog.title("Jacket"), Some("Veste"));
        // La carte, pas la quête du même nom.
        assert_eq!(catalog.title("Reserve"), Some("Réserve"));
        assert_eq!(catalog.page_quest("Reserve"), None);
        assert_eq!(catalog.page_item("RB-VO marked key").unwrap().id, "k");
        assert_eq!(catalog.page_item("Object 11 card").unwrap().id, "c");
        assert_eq!(catalog.page_quest("The quest"), Some("q"));
        assert_eq!(catalog.title("Loot#Valuables"), None);
    }
}
