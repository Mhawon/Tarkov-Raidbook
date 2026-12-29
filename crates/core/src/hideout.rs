//! Planque : constructions, ce que demande chaque niveau, et où en est le joueur.

use serde_json::Value;

use crate::game::{Need, NeedKind, Texts, items, text};
use crate::profile::Profile;

/// Le joueur commence avec une réserve : son premier niveau n'est pas à construire.
const STASH: &str = "stash";

#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub id: String,
    pub name: String,
    /// Nom normalisé anglais, le même dans toutes les langues.
    pub key: String,
    pub image: String,
    /// Du premier au dernier.
    pub levels: Vec<StationLevel>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StationLevel {
    /// Durée de construction.
    pub seconds: u64,
    pub items: Vec<Need>,
    /// Autres constructions, et leur niveau.
    pub stations: Vec<(String, u32)>,
    pub traders: Vec<(String, u32)>,
    /// Compétences, par leur nom dans les données.
    pub skills: Vec<(String, u32)>,
}

/// Construction et niveaux demandés par le profil.
#[derive(Debug, Clone, PartialEq)]
pub enum Lack {
    Station(String, u32),
    Trader(String, u32),
}

impl Station {
    pub(crate) fn parse(bytes: &[u8], texts: &Texts) -> Vec<Self> {
        let value: Value = serde_json::from_slice(bytes).unwrap_or_default();
        let pairs = |list: &Value, id: &str, level: &str| -> Vec<(String, u32)> {
            let pair = |v: &Value| Some((text(&v[id])?, v[level].as_u64()? as u32));
            items(list).filter_map(pair).collect()
        };
        let level = |v: &Value| StationLevel {
            seconds: v["constructionTime"].as_u64().unwrap_or(0),
            items: items(&v["itemRequirements"])
                .filter_map(|v| {
                    let id = text(&v["item"])?;
                    Some(Need {
                        kind: NeedKind::Find,
                        names: vec![texts.item(&id)],
                        ids: vec![id],
                        count: v["count"].as_u64()? as u32,
                        raid: v["attributes"]["foundInRaid"].as_bool().unwrap_or(false),
                    })
                })
                .collect(),
            stations: pairs(&v["stationLevelRequirements"], "station", "level"),
            traders: pairs(&v["traderRequirements"], "trader", "value"),
            skills: pairs(&v["skillRequirements"], "skill", "level"),
        };
        let station = |v: &Value| {
            let id = text(&v["id"])?;
            let mut levels: Vec<_> = items(&v["levels"])
                .map(|l| (l["level"].as_u64().unwrap_or(0), level(l)))
                .collect();
            levels.sort_by_key(|(number, _)| *number);
            let mut levels: Vec<_> = levels.into_iter().map(|(_, level)| level).collect();
            for level in &mut levels {
                // Le niveau d'avant va de soi.
                level.stations.retain(|(other, _)| *other != id);
            }
            Some(Self {
                name: texts.get(v["name"].as_str()?),
                key: text(&v["normalizedName"])?,
                image: text(&v["imageLink"]).unwrap_or_default(),
                levels,
                id,
            })
        };
        let mut all: Vec<_> = items(&value["data"]).filter_map(station).collect();
        all.retain(|station| !station.levels.is_empty());
        all.sort_by_cached_key(|station| station.name.to_lowercase());
        all
    }

    pub fn highest(&self) -> u32 {
        self.levels.len() as u32
    }

    /// Niveau du joueur.
    pub fn level(&self, profile: &Profile) -> u32 {
        let least = u32::from(self.key == STASH);
        let level = profile.hideout.get(&self.id).copied().unwrap_or(0);
        level.clamp(least, self.highest())
    }

    /// Ce que demande le niveau suivant ; rien au dernier.
    pub fn next(&self, profile: &Profile) -> Option<&StationLevel> {
        self.levels.get(self.level(profile) as usize)
    }
}

impl StationLevel {
    /// Constructions et marchands qui manquent encore.
    pub fn lacks(&self, stations: &[Station], profile: &Profile) -> Vec<Lack> {
        let built = |id: &str| {
            let station = stations.iter().find(|s| s.id == id);
            station.map_or(0, |s| s.level(profile))
        };
        let places = self.stations.iter().filter(|(id, l)| built(id) < *l);
        let traders = self.traders.iter();
        let traders = traders.filter(|(id, l)| profile.trader(id).level < *l);
        places
            .map(|(id, level)| Lack::Station(id.clone(), *level))
            .chain(traders.map(|(id, level)| Lack::Trader(id.clone(), *level)))
            .collect()
    }

    /// Tous les objets sont réunis. L'argent n'est pas compté : l'outil ne connaît pas le solde.
    pub fn gathered(&self, profile: &Profile) -> bool {
        let mut items = self.items.iter().filter(|need| !need.is_money());
        items.all(|need| profile.owned(&need.key()) >= need.count)
    }
}

impl Need {
    pub fn is_money(&self) -> bool {
        const MONEY: [&str; 3] = [
            "5449016a4bdc2d6f028b456f",
            "5696686a4bdc2da3298b456a",
            "569668774bdc2da2298b4568",
        ];
        self.ids
            .first()
            .is_some_and(|id| MONEY.contains(&id.as_str()))
    }
}

impl Profile {
    /// Niveau relevé dans le jeu ou réglé à la main. Ce qu'il a fallu construire avant l'est
    /// forcément aussi. Dit si quelque chose a changé.
    pub fn set_station(&mut self, id: &str, level: u32, stations: &[Station]) -> bool {
        let before = self.hideout.clone();
        self.hideout.insert(id.to_owned(), level);
        self.raise(id, level, stations);
        self.hideout != before
    }

    fn raise(&mut self, id: &str, level: u32, stations: &[Station]) {
        let Some(station) = stations.iter().find(|s| s.id == id) else {
            return;
        };
        for step in station.levels.iter().take(level as usize) {
            for (other, least) in &step.stations {
                if self.hideout.get(other).is_none_or(|known| known < least) {
                    self.hideout.insert(other.clone(), *least);
                    self.raise(other, *least, stations);
                }
            }
        }
    }

    /// Construit le niveau suivant, avec les objets réunis pour lui.
    pub fn build(&mut self, id: &str, stations: &[Station]) {
        let Some(station) = stations.iter().find(|s| s.id == id) else {
            return;
        };
        let Some(next) = station.next(self) else {
            return;
        };
        for need in next.items.iter().filter(|need| !need.is_money()) {
            let key = need.key();
            self.set_owned(&key, self.owned(&key).saturating_sub(need.count));
        }
        self.set_station(id, station.level(self) + 1, stations);
    }
}

/// Objet demandé par les prochains niveaux, avec les constructions qui l'attendent.
#[derive(Debug, Clone)]
pub struct Supply<'a> {
    pub need: &'a Need,
    pub count: u32,
    pub stations: Vec<&'a Station>,
}

/// Objets du niveau suivant de chaque construction, additionnés, sans l'argent.
/// `ready` : seulement ce qui peut déjà être construit, une fois les objets réunis.
pub fn supplies<'a>(stations: &'a [Station], profile: &Profile, ready: bool) -> Vec<Supply<'a>> {
    let mut all: Vec<Supply> = Vec::new();
    for station in stations {
        let Some(next) = station.next(profile) else {
            continue;
        };
        if ready && !next.lacks(stations, profile).is_empty() {
            continue;
        }
        for need in next.items.iter().filter(|need| !need.is_money()) {
            match all.iter_mut().find(|s| s.need.same(need)) {
                Some(known) => {
                    known.count += need.count;
                    known.stations.push(station);
                }
                None => all.push(Supply {
                    need,
                    count: need.count,
                    stations: vec![station],
                }),
            }
        }
    }
    all.sort_by_cached_key(|s| s.need.names[0].to_lowercase());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stations() -> Vec<Station> {
        let json = br#"{"data":{
            "v":{"id":"v","name":"vents","normalizedName":"vents","levels":[
                {"level":1,"itemRequirements":[{"item":"bolt","count":2}]},
                {"level":2,"itemRequirements":[{"item":"bolt","count":3},
                    {"item":"5449016a4bdc2d6f028b456f","count":9000}],
                    "stationLevelRequirements":[{"station":"v","level":1},{"station":"g","level":1}]}]},
            "g":{"id":"g","name":"generator","normalizedName":"generator","levels":[
                {"level":1,"itemRequirements":[{"item":"bolt","count":1}]}]},
            "s":{"id":"s","name":"stash","normalizedName":"stash","levels":[{"level":1},
                {"level":2,"stationLevelRequirements":[{"station":"v","level":2}],
                    "traderRequirements":[{"trader":"t","value":3}]}]}}}"#;
        Station::parse(json, &Texts::default())
    }

    #[test]
    fn a_level_implies_what_it_needed() {
        let stations = stations();
        let mut profile = Profile::default();
        let level = |profile: &Profile, id: &str| {
            let station = stations.iter().find(|s| s.id == id).unwrap();
            station.level(profile)
        };
        assert_eq!((level(&profile, "s"), level(&profile, "v")), (1, 0));
        assert!(profile.set_station("s", 2, &stations));
        assert_eq!((level(&profile, "v"), level(&profile, "g")), (2, 1));
        assert!(!profile.set_station("s", 2, &stations));
    }

    #[test]
    fn next_levels_are_added_up() {
        let stations = stations();
        let mut profile = Profile::default();
        let count = |profile: &Profile| {
            let all = supplies(&stations, profile, true);
            all.first().map_or(0, |s| s.count)
        };
        assert_eq!(count(&profile), 3);
        profile.set_owned("bolt", 4);
        profile.build("v", &stations);
        assert_eq!((profile.owned("bolt"), count(&profile)), (2, 1));
        let vents = stations.iter().find(|s| s.id == "v").unwrap();
        let next = vents.next(&profile).unwrap();
        assert_eq!(
            next.lacks(&stations, &profile),
            [Lack::Station("g".into(), 1)]
        );
        assert!(!next.gathered(&profile));
        assert_eq!(supplies(&stations, &profile, false)[0].count, 4);
    }
}
