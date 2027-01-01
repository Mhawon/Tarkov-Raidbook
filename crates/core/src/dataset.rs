//! Chargement des données : réseau avec ETag, repli sur le cache, puis décodage.

use crate::api::{self, Error, Fetched, Fetcher, GameMode, Lang};
use crate::cache::Store;
use crate::extra::EXTRA;
use crate::game::{GameData, Kind, Texts, Trader};
use crate::hideout::Station;
use crate::maps::{self, MapConfig, Point};
use crate::plan;

const CONFIG_URL: &str =
    "https://raw.githubusercontent.com/the-hideout/tarkov-dev/main/src/data/maps.json";
/// Copie embarquée : utilisée si celle du site est injoignable ou a changé de format.
const BUNDLED_CONFIG: &[u8] = include_bytes!("../../../assets/maps.json");
/// Cartes que tarkov.dev n'a pas encore dessinées, au même format. End of the Line : plan à plat
/// tracé pour l'outil, d'après celui du jeu, à un ou deux mètres près.
const EXTRA_CONFIG: &[u8] = include_bytes!("../../../assets/extra_maps.json");

pub struct Dataset {
    pub configs: Vec<MapConfig>,
    pub game: GameData,
    pub mode: GameMode,
    /// Au moins une ressource vient du cache faute de réseau.
    pub stale: bool,
}

impl Dataset {
    /// Fond de carte d'une carte du jeu.
    pub fn config(&self, normalized_name: &str) -> Option<&MapConfig> {
        self.configs.iter().find(|c| c.matches(normalized_name))
    }
}

pub(crate) struct Resource {
    name: String,
    pub body: Vec<u8>,
    /// À écrire en cache une fois les données validées.
    fresh: Option<Option<String>>,
    pub stale: bool,
}

pub(crate) fn fetch(
    fetcher: &dyn Fetcher,
    store: &Store,
    name: &str,
    url: &str,
) -> Result<Resource, Error> {
    let cached = store.read(name);
    let etag = cached.as_ref().and_then(|c| c.etag.as_deref());
    let resource = |body, fresh, stale| Resource {
        name: name.to_owned(),
        body,
        fresh,
        stale,
    };
    match (fetcher.fetch(url, etag), cached) {
        (Ok(Fetched::Body { bytes, etag }), _) => Ok(resource(bytes, Some(etag), false)),
        (Ok(Fetched::NotModified), Some(entry)) => Ok(resource(entry.body, None, false)),
        (Err(_), Some(entry)) => Ok(resource(entry.body, None, true)),
        (Err(error), None) => Err(error),
        (Ok(Fetched::NotModified), None) => Err(Error::Status {
            status: 304,
            url: url.to_owned(),
        }),
    }
}

impl Resource {
    /// Met en cache une ressource reconnue lisible.
    pub fn keep(&self, store: &Store) {
        if let Some(etag) = &self.fresh {
            let _ = store.write(&self.name, &self.body, etag.as_deref());
        }
    }
}

/// Une page d'erreur ou un fichier coupé ne doit pas remplacer un bon fichier.
fn sound(url: &str, body: &[u8]) -> bool {
    if !url.ends_with(".svg") {
        return !body.is_empty() && !body.trim_ascii_start().starts_with(b"<");
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    std::str::from_utf8(body).is_ok_and(|text| {
        roxmltree::Document::parse_with_options(text, options)
            .is_ok_and(|d| d.root_element().tag_name().name() == "svg")
    })
}

/// Une ressource seule (un SVG, par exemple), mise en cache si elle est lisible ; sinon celle du
/// cache sert encore.
pub fn load_resource(fetcher: &dyn Fetcher, store: &Store, url: &str) -> Result<Vec<u8>, Error> {
    if url == plan::URL {
        return Ok(plan::load(fetcher, store));
    }
    let name = url.split("://").last().unwrap_or(url);
    let resource = fetch(fetcher, store, name, url)?;
    if sound(url, &resource.body) {
        resource.keep(store);
        return Ok(resource.body);
    }
    let bad = || Error::Unusable(url.to_owned());
    api::tell(&bad().to_string());
    if resource.fresh.is_some() {
        let old = store.read(name).filter(|old| sound(url, &old.body));
        return old.map(|old| old.body).ok_or_else(bad);
    }
    // C'est le cache qui est abîmé : sans l'effacer, le site répondrait toujours « inchangé ».
    match fetcher.fetch(url, None)? {
        Fetched::Body { bytes, etag } if sound(url, &bytes) => {
            let _ = store.write(name, &bytes, etag.as_deref());
            Ok(bytes)
        }
        _ => Err(bad()),
    }
}

/// Fichier traduit par `read` ; s'il n'est pas reconnu, celui du cache sert et n'est pas remplacé.
pub(crate) fn translated<T>(
    fetcher: &dyn Fetcher,
    store: &Store,
    url: &str,
    read: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    let name = url.split("://").last().unwrap_or(url);
    let fresh = fetch(fetcher, store, name, url).ok().and_then(|resource| {
        let done = read(&resource.body)?;
        resource.keep(store);
        Some(done)
    });
    fresh.or_else(|| read(&store.read(name)?.body))
}

/// Sans réseau : chaque ressource vient du cache.
struct Offline;

impl Fetcher for Offline {
    fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
        Err(Error::Network {
            url: url.to_owned(),
            message: "cache seul".to_owned(),
        })
    }
}

/// Des données reçues mais inutilisables ne remplacent pas celles du cache, qui servent encore.
pub fn load(
    fetcher: &dyn Fetcher,
    store: &Store,
    mode: GameMode,
    lang: Lang,
) -> Result<Dataset, Error> {
    let error = match assemble(fetcher, store, mode, lang) {
        Err(error @ (Error::Parse { .. } | Error::NoMaps | Error::NoQuests)) => error,
        result => return result,
    };
    let Ok(old) = assemble(&Offline, store, mode, lang) else {
        return Err(error);
    };
    api::tell(&format!("{error} : données du cache reprises"));
    Ok(old)
}

fn assemble(
    fetcher: &dyn Fetcher,
    store: &Store,
    mode: GameMode,
    lang: Lang,
) -> Result<Dataset, Error> {
    let mut names = vec!["maps".to_owned(), "tasks".to_owned()];
    // L'anglais sert de repli pour les textes pas encore traduits.
    let langs: &[Lang] = match lang {
        Lang::Fr => &[Lang::Fr, Lang::En],
        Lang::En => &[Lang::En],
    };
    for lang in langs {
        for kind in ["maps", "tasks", "items"] {
            names.push(format!("{kind}_{}", lang.as_str()));
        }
    }
    let paths: Vec<_> = names
        .iter()
        .map(|name| format!("{}/{name}", mode.as_str()))
        .collect();
    let traders_name = format!("{}/traders", mode.as_str());
    let traders_url = format!("https://json.tarkov.dev/{traders_name}");
    // La planque : facultative, avec ses noms.
    let mut hideout_names = vec!["hideout".to_owned()];
    hideout_names.extend(langs.iter().map(|l| format!("hideout_{}", l.as_str())));
    let hideout_paths: Vec<_> = hideout_names
        .iter()
        .map(|name| format!("{}/{name}", mode.as_str()))
        .collect();
    let (config, traders, hideout, resources) = std::thread::scope(|scope| {
        let hideout: Vec<_> = hideout_paths
            .iter()
            .map(|path| {
                scope.spawn(move || {
                    let url = format!("https://json.tarkov.dev/{path}");
                    fetch(fetcher, store, path, &url)
                })
            })
            .collect();
        let config = scope.spawn(|| fetch(fetcher, store, "maps-config", CONFIG_URL));
        let traders = scope.spawn(|| fetch(fetcher, store, &traders_name, &traders_url));
        let tasks: Vec<_> = paths
            .iter()
            .map(|path| {
                scope.spawn(move || {
                    let url = format!("https://json.tarkov.dev/{path}");
                    fetch(fetcher, store, path, &url)
                })
            })
            .collect();
        let resources: Result<Vec<_>, _> = tasks.into_iter().map(join).collect();
        let hideout: Result<Vec<_>, _> = hideout.into_iter().map(join).collect();
        (join(config), join(traders), hideout, resources)
    });
    let mut resources = resources?;
    let mut stale = resources.iter().any(|r| r.stale);

    let texts = Texts::new(resources[2..].iter().map(|r| r.body.as_slice()).collect())
        .map_err(|source| Error::Parse {
            what: "traductions",
            source,
        })?
        .with_lang(lang)
        .with_extra();
    let mut game =
        GameData::parse(&resources[0].body, &resources[1].body, &texts).map_err(|source| {
            Error::Parse {
                what: "cartes et quêtes",
                source,
            }
        })?;
    if game.maps.is_empty() {
        return Err(Error::NoMaps);
    }
    // Celles de l'outil (`extra.rs`) y sont toujours : elles ne prouvent rien.
    if game.quests.iter().all(|q| q.id.starts_with(EXTRA)) {
        return Err(Error::NoQuests);
    }

    // Facultatif : sans les paliers, les niveaux des marchands se règlent à la main.
    if let Ok(resource) = traders {
        game.traders = Trader::parse(&resource.body);
        if !game.traders.is_empty() {
            resources.push(resource);
        }
    }

    if let Ok(hideout) = hideout {
        let names = hideout[1..]
            .iter()
            .chain(&resources[2..2 + langs.len() * 3]);
        if let Ok(texts) = Texts::new(names.map(|r| r.body.as_slice()).collect()) {
            game.stations = Station::parse(&hideout[0].body, &texts);
        }
        if !game.stations.is_empty() {
            resources.extend(hideout);
        }
    }

    let parsed = config.ok().and_then(|resource| {
        let configs = maps::parse(&resource.body).ok().filter(|c| !c.is_empty())?;
        Some((configs, resource))
    });
    let mut configs = match parsed {
        Some((configs, resource)) => {
            stale |= resource.stale;
            resources.push(resource);
            configs
        }
        None => maps::parse(BUNDLED_CONFIG).map_err(|source| Error::Parse {
            what: "fonds de carte",
            source,
        })?,
    };
    drop_stray_exits(&mut game, &configs);
    add_blank_maps(&game, &mut configs);
    // Tout est lisible : le cache peut être remplacé.
    for resource in &resources {
        resource.keep(store);
    }
    Ok(Dataset {
        configs,
        game,
        mode,
        stale,
    })
}

/// Au-delà, en mètres, une sortie n'est pas de cette carte. Quelques vraies sorties dépassent du
/// cadre d'une vingtaine de mètres ; celles de Bois rangées dans Point zéro, de plus de 400.
const STRAY: f64 = 100.0;

fn drop_stray_exits(game: &mut GameData, configs: &[MapConfig]) {
    for map in &mut game.maps {
        let Some(config) = configs.iter().find(|c| c.matches(&map.normalized_name)) else {
            continue;
        };
        let area = config.bounds.expand(STRAY);
        map.markers.retain(|m| {
            use Kind::{ExtractPmc, ExtractScav, ExtractShared, Transit};
            let exit = matches!(m.kind, ExtractPmc | ExtractScav | ExtractShared | Transit);
            let at = Point {
                x: m.pos.x,
                y: m.pos.z,
            };
            !exit || area.contains(at)
        });
    }
}

/// En dessous, la carte n'est pas jouable ou pas encore renseignée (didacticiel).
const ENOUGH: usize = 10;

/// Une carte sans fond serait introuvable dans l'outil, avec ses boss et ses sorties.
fn add_blank_maps(game: &GameData, configs: &mut Vec<MapConfig>) {
    let extra = maps::parse(EXTRA_CONFIG).unwrap_or_default();
    for map in &game.maps {
        let known = configs.iter().any(|c| c.matches(&map.normalized_name));
        if known || map.markers.len() < ENOUGH {
            continue;
        }
        if let Some(config) = extra.iter().find(|c| c.matches(&map.normalized_name)) {
            configs.push(config.clone());
            continue;
        }
        let points = map.markers.iter().map(|m| (m.pos.x, m.pos.z));
        configs.extend(MapConfig::blank(&map.normalized_name, points));
    }
}

pub(crate) fn join<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Point zéro avec une sortie égarée de Bois, et une carte neuve, sans fond ni traductions.
    fn game() -> GameData {
        let spawns: Vec<_> = (0..12)
            .map(|i| {
                let x = i * 20;
                format!(
                    r#"{{"categories":["player"],"sides":["pmc"],"position":{{"x":{x},"y":0,"z":-50}}}}"#
                )
            })
            .collect();
        let exit = |name: &str, x: i32, z: i32| {
            format!(r#"{{"name":"{name}","faction":"pmc","position":{{"x":{x},"y":0,"z":{z}}}}}"#)
        };
        let way = |id: u8, to: &str, key: &str| {
            format!(
                r#"{{"id":"{id}","map":"{to}","description":"{key}","position":{{"x":0,"y":0,"z":0}}}}"#
            )
        };
        let maps = format!(
            r#"{{"data":{{"maps":{{
            "g":{{"id":"g","name":"g Name","normalizedName":"ground-zero",
              "extracts":[{},{},{}],"transits":[{},{},{}]}},
            "n":{{"id":"n","name":"n Name","normalizedName":"new-map","spawns":[{}],
              "bosses":[{{"mob":"bossPovadyr","spawnChance":1,"spawnLocations":[
                {{"chance":1,"positions":[{{"x":10,"y":0,"z":10}}]}}]}}]}},
            "t":{{"id":"t","name":"t Name","normalizedName":"tutorial"}}}}}}}}"#,
            exit("Near", 0, 0).replace(r#""faction":"pmc","#, ""),
            exit("Edge", -113, 65),
            exit("East Gate", 220, -705),
            way(1, "n", "tr_1_DESC"),
            way(2, "n", "tr_2_DESC"),
            way(3, "g", "tr_3_DESC"),
            spawns.join(","),
        );
        let words = br#"{"data":{"n Name":"End of the Line","g Name":"Point zero",
            "bossPovadyr":"bossPovadyr","tr_1_DESC":"tr_1_DESC","tr_2_DESC":"tr_2_DESC"}}"#;
        let texts = Texts::new(vec![words, words]).unwrap();
        GameData::parse(maps.as_bytes(), b"{}", &texts).unwrap()
    }

    #[test]
    fn stray_exits_are_dropped() {
        let mut game = game();
        drop_stray_exits(&mut game, &maps::parse(BUNDLED_CONFIG).unwrap());
        let names: Vec<_> = game.maps[0]
            .markers
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Near",
                "Edge",
                "Transit vers End of the Line (1)",
                "Transit vers End of the Line (2)",
                "Transit vers Point zero",
            ]
        );
    }

    #[test]
    fn missing_faction_comes_from_the_other_variant() {
        let gate = |faction: &str, x: f64| {
            format!(r#"{{"name":"Gate 3",{faction}"position":{{"x":{x},"y":0,"z":0}}}}"#)
        };
        let maps = format!(
            r#"{{"data":{{"maps":{{
            "d":{{"id":"d","name":"d","normalizedName":"factory","extracts":[{},{}]}},
            "n":{{"id":"n","name":"n","normalizedName":"night-factory","extracts":[{},{},{}]}}}}}}}}"#,
            gate(r#""faction":"scav","#, 0.0),
            gate(r#""faction":"pmc","#, 3.0),
            gate("", 0.001),
            gate("", 3.001),
            gate("", 50.0),
        );
        let game = GameData::parse(maps.as_bytes(), b"{}", &Texts::default()).unwrap();
        let kinds: Vec<_> = game.maps[1].markers.iter().map(|m| m.kind).collect();
        assert_eq!(
            kinds,
            [Kind::ExtractScav, Kind::ExtractPmc, Kind::ExtractShared]
        );
        assert_eq!(game.skipped, 0);
    }

    #[test]
    fn map_without_background_is_still_shown() {
        let game = game();
        let mut configs = maps::parse(BUNDLED_CONFIG).unwrap();
        let before = configs.len();
        add_blank_maps(&game, &mut configs);
        // Le didacticiel, vide, reste absent.
        assert_eq!(configs.len(), before + 1);
        let config = configs.last().unwrap();
        assert!(config.matches("new-map") && config.is_blank());
        for marker in &game.maps[1].markers {
            let at = config.project(marker.pos.x, marker.pos.z);
            assert!(config.world_rect().contains(at));
            assert!(config.is_on(None, marker.pos.x, marker.pos.z, marker.bottom, marker.top));
        }
        assert_eq!(game.maps[1].bosses[0].name, "Povodyr");
        // Celle-ci a un plan de secours, un étage au moins.
        let extra = maps::parse(EXTRA_CONFIG).unwrap();
        assert!(!extra.is_empty() && extra.iter().all(|c| c.first_layer.is_some()));
        // Le fond du site, dès qu'il existe, a la priorité.
        add_blank_maps(&game, &mut configs);
        assert_eq!(configs.len(), before + 1);
    }

    /// Répond par le premier texte dont la clé termine l'adresse ; sinon, « pas de réseau ».
    struct Site(Vec<(&'static str, String)>);

    impl Fetcher for Site {
        fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
            match self.0.iter().find(|(end, _)| url.ends_with(end)) {
                Some((_, body)) => Ok(Fetched::Body {
                    bytes: body.clone().into_bytes(),
                    etag: Some("x".into()),
                }),
                None => Offline.fetch(url, None),
            }
        }
    }

    #[test]
    fn unusable_answers_leave_the_cache_alone() {
        let good = || {
            let maps =
                r#"{"data":{"maps":{"g":{"id":"g","name":"g","normalizedName":"customs"}}}}"#;
            let quest =
                r#"{"data":{"tasks":{"q":{"id":"q","name":"q","trader":"t","objectives":[]}}}}"#;
            let mut all = vec![
                ("pve/maps", maps.to_owned()),
                ("pve/tasks", quest.to_owned()),
            ];
            for name in ["pve/maps_en", "pve/tasks_en", "pve/items_en"] {
                all.push((name, r#"{"data":{}}"#.to_owned()));
            }
            all
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let read = |site: &Site| load(site, &store, GameMode::Pve, Lang::En);
        let count = |data: &Dataset| data.game.quests.iter().filter(|q| q.id == "q").count();
        // Rien à reprendre : l'erreur est dite.
        let mut site = Site(good());
        site.0[1].1 = "{}".into();
        assert!(matches!(read(&site), Err(Error::NoQuests)));
        let data = read(&Site(good())).unwrap();
        assert_eq!((count(&data), data.stale), (1, false));
        for (place, body) in [
            (0, "<html>"),
            (0, "{}"),
            (1, "<html>"),
            (1, "{}"),
            (1, r#"{"data":{"tasks":{}}}"#),
            (3, "oops"),
        ] {
            let mut site = Site(good());
            site.0[place].1 = body.into();
            let data = read(&site).unwrap();
            assert_eq!((count(&data), data.stale), (1, true), "{place} {body}");
        }
        // Le cache est resté bon.
        assert_eq!(count(&read(&Site(Vec::new())).unwrap()), 1);
    }

    #[test]
    fn a_broken_drawing_does_not_replace_a_good_one() {
        const URL: &str = "https://example.org/a.svg";
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let site = |body: &str| Site(vec![("a.svg", body.to_owned())]);
        let read = |site: &Site| load_resource(site, &store, URL);
        assert!(read(&site("<html></html>")).is_err());
        let good = r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
        assert_eq!(read(&site(good)).unwrap(), good.as_bytes());
        for bad in ["", "<svg", "<html></html>"] {
            assert_eq!(read(&site(bad)).unwrap(), good.as_bytes());
        }
        assert_eq!(read(&Site(Vec::new())).unwrap(), good.as_bytes());

        // Abîmé par une ancienne version, et le site répond « inchangé ».
        struct Same(&'static str);
        impl Fetcher for Same {
            fn fetch(&self, _: &str, etag: Option<&str>) -> Result<Fetched, Error> {
                Ok(match etag {
                    Some(_) => Fetched::NotModified,
                    None => Fetched::Body {
                        bytes: self.0.into(),
                        etag: None,
                    },
                })
            }
        }
        store
            .write("example.org/a.svg", b"<svg", Some("x"))
            .unwrap();
        assert_eq!(
            load_resource(&Same(good), &store, URL).unwrap(),
            good.as_bytes()
        );
        assert!(sound("https://example.org/a.webp", b"RIFF") && !sound("a.webp", b" <html>"));
    }
}
