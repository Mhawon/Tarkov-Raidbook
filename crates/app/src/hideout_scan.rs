//! Niveaux des constructions, lus sur la vue d'ensemble de la planque.
//!
//! Hors partie, et si le jeu est la fenêtre active. Tant que le titre « Planque » n'est pas là, seul
//! un petit morceau d'écran est regardé. L'image reste en mémoire le temps de la lecture.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tmo_core::{Client, Dataset, Station, Store, load_resource, same_name};
use tmo_vision::{Glyph, Image, Reader, find_badges};

use crate::diary;
use crate::platform;
use crate::state::Shared;
use crate::tiles::decode;
use crate::traders::Frame;

const IDLE: Duration = Duration::from_secs(2);
const PERIOD: Duration = Duration::from_millis(700);
/// Titre de la page, dans le cadre.
const TITLE: [f32; 4] = [90.0, 40.0, 190.0, 70.0];
/// Niveau d'une pastille, par rapport à son milieu.
const LEVEL: [f32; 4] = [14.0, 22.0, 38.0, 28.0];

/// Le jeu montre une coupe, tarkov.dev une étoile.
const HALL: &str = "hall-of-fame";
const CUP: &str = "\
..................................
..................................
..................................
..................................
..................................
..................................
........###################.......
........###################.......
.......#####################......
.....##########################...
.....#..#########.#########..##...
.....#..#########.########...##...
.....#..########...#######...#....
.....##..#####.......#####..##....
......#..######.....######..#.....
.......#.######.....######.#......
.......########.....########......
.........######.###.######........
..........###############.........
...........#############..........
............###########...........
.............#########............
..............#######.............
...............#####..............
...............#####..............
...............#####..............
..............#######.............
..............#######.............
..................................
..................................
..................................
..................................
..................................
..................................";

/// Dessins à reconnaître, avec la construction de chacun.
struct Known {
    data: Arc<Dataset>,
    ids: Vec<(String, u32)>,
    glyphs: Vec<Glyph>,
}

impl Known {
    fn new(data: Arc<Dataset>, picture: impl Fn(&Station) -> Option<Vec<u8>>) -> Option<Self> {
        let (mut ids, mut glyphs) = (Vec::new(), Vec::new());
        for station in &data.game.stations {
            let glyph = if station.key == HALL {
                Glyph::drawn(CUP)
            } else {
                let image = decode(&picture(station)?)?;
                let [width, height] = image.resolution();
                let bytes: Vec<_> = image
                    .pixels()
                    .iter()
                    .flat_map(|p| p.to_srgba_unmultiplied())
                    .collect();
                (width == height).then(|| Glyph::new(width, &bytes))?
            };
            glyphs.push(glyph?);
            ids.push((station.id.clone(), station.highest()));
        }
        (!ids.is_empty()).then_some(Self { data, ids, glyphs })
    }
}

fn is_title(line: &str) -> bool {
    ["planque", "hideout"]
        .iter()
        .any(|name| same_name(line, name))
}

/// Deux chiffres, toujours : « 03 ». Le zéro peut être lu « O », jamais comme un autre chiffre.
fn level_of(text: &str, highest: u32) -> Option<u32> {
    let mut signs = text.trim().chars();
    let (zero, digit) = (signs.next()?, signs.next()?.to_digit(10)?);
    let whole = signs.next().is_none() && matches!(zero.to_digit(10), None | Some(0));
    (whole && (1..=highest).contains(&digit)).then_some(digit)
}

/// Niveaux visibles. Une pastille allumée sans niveau lisible ne compte que si la construction n'en
/// a qu'un.
fn read(reader: &Reader, image: &Image, frame: Frame, known: &Known) -> HashMap<String, u32> {
    let mut found = HashMap::new();
    for badge in find_badges(image, frame.scale(), &known.glyphs) {
        let (id, highest) = &known.ids[badge.glyph];
        let level = if !badge.lit {
            Some(0)
        } else if *highest == 1 {
            Some(1)
        } else {
            let size = |v: f32| (v * frame.scale()).round() as usize;
            let [x, y, w, h] = LEVEL.map(size);
            let number = image.part(badge.x + x, badge.y + y, w, h);
            let text = reader.read_line(&number).unwrap_or_default();
            level_of(&text, *highest)
        };
        if let Some(level) = level {
            found.insert(id.clone(), level);
        }
    }
    found
}

pub fn run(shared: &Shared, cache: PathBuf, repaint: impl Fn()) {
    let store = Store::new(cache.join("svg"));
    let mut reader = None;
    let mut known: Option<Known> = None;
    let mut before = HashMap::new();
    let mut open = false;
    loop {
        std::thread::sleep(if open { PERIOD } else { IDLE });
        let was = std::mem::take(&mut open);
        let (data, mode) = {
            let state = shared.lock();
            let wanted = state.settings.read_hideout && state.raid.is_none();
            (state.data.clone().filter(|_| wanted), state.settings.mode)
        };
        let data = data.filter(|data| data.mode == mode && !data.game.stations.is_empty());
        let Some(data) = data.filter(|_| platform::game_in_front()) else {
            // Rien à garder en mémoire pendant une partie.
            if !was {
                (reader, known) = (None, None);
            }
            before.clear();
            continue;
        };
        if reader.is_none() {
            reader = diary::reader("planque");
        }
        let (Some(reader), Some([left, top, width, height])) = (&reader, platform::front_area())
        else {
            continue;
        };
        let frame = Frame::new(width as usize, height as usize);
        let [x, y, w, h] = frame.place(TITLE);
        let Some(title) = platform::capture([left + x, top + y, w, h]) else {
            continue;
        };
        let title = reader.read(&title).unwrap_or_default();
        if !title.iter().any(|line| is_title(line)) {
            before.clear();
            continue;
        }
        if known.as_ref().is_none_or(|k| !Arc::ptr_eq(&k.data, &data)) {
            let client = Client::default();
            let picture = |s: &Station| load_resource(&client, &store, &s.image).ok();
            known = Known::new(data.clone(), picture);
        }
        let Some(known) = &known else { continue };
        let Some(image) = platform::capture([left, top, width, height]) else {
            continue;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            continue;
        }
        open = true;
        let found = read(reader, &image, frame, known);
        // Lu deux fois de suite pareil : une pastille à moitié cachée peut tromper une fois.
        let sure: Vec<_> = found
            .iter()
            .filter(|(id, level)| before.get(*id) == Some(*level))
            .map(|(id, level)| (id.clone(), *level))
            .collect();
        before = found;
        let mut state = shared.lock();
        if sure.is_empty() || state.settings.mode != mode {
            continue;
        }
        let changed = state.read_stations(&sure, &data);
        drop(state);
        if changed {
            repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_have_a_leading_zero() {
        let read = ["03", " 02 ", "O1", "13", "04", "00", "3", "003", ""];
        let levels = read.map(|text| level_of(text, 3));
        let none = [None; 6];
        assert_eq!(levels[..3], [Some(3), Some(2), Some(1)]);
        assert_eq!(levels[3..], none);
    }

    /// Sur de vraies captures, absentes du dépôt, et le cache de l'outil :
    /// `TMO_HIDEOUT="<cache> <image>…" cargo test --release -p tmo-app stations_of -- --ignored --nocapture`
    #[test]
    #[ignore = "captures du jeu nécessaires"]
    fn stations_of_screenshots() {
        use tmo_core::{GameMode, Lang};
        let args = std::env::var("TMO_HIDEOUT").expect("TMO_HIDEOUT");
        let mut args = args.split_whitespace();
        let store = Store::new(args.next().expect("cache"));
        let client = Client::default();
        let data = tmo_core::load(&client, &store, GameMode::Pve, Lang::Fr).unwrap();
        let picture = |s: &Station| load_resource(&client, &store, &s.image).ok();
        let known = Known::new(Arc::new(data), picture).expect("icônes");
        let reader = Reader::new().unwrap();
        let mut all: Vec<Vec<(String, u32)>> = Vec::new();
        let paths: Vec<_> = args.collect();
        for (width, height) in [(3440, 1440), (2560, 1440), (1920, 1080), (3840, 2160)] {
            let mut levels = HashMap::new();
            for path in &paths {
                let image = image::open(path).unwrap().to_rgb8();
                // Le jeu montre plus ou moins de décor sur les côtés, à la même échelle.
                let real = image.height() * width / height;
                let left = (image.width() - real) / 2;
                let image = image::imageops::crop_imm(&image, left, 0, real, image.height());
                let filter = image::imageops::FilterType::Triangle;
                let image = image::imageops::resize(&image.to_image(), width, height, filter);
                let image = Image {
                    width: width as usize,
                    height: height as usize,
                    rgb: image.into_raw(),
                };
                let frame = Frame::new(image.width, image.height);
                let title = reader.read(&frame.cut(&image, TITLE)).unwrap();
                assert!(title.iter().any(|line| is_title(line)), "{title:?}");
                for (id, level) in read(&reader, &image, frame, &known) {
                    let old = levels.insert(id, level);
                    assert!(old.is_none_or(|old| old == level));
                }
            }
            let name = |id: &str| {
                let stations = &known.data.game.stations;
                stations.iter().find(|s| s.id == id).unwrap().name.clone()
            };
            let mut levels: Vec<_> = levels.iter().map(|(id, l)| (name(id), *l)).collect();
            levels.sort();
            println!("{width} × {height} : {} {levels:?}", levels.len());
            all.push(levels);
        }
        // Des écrans moins larges voient moins de constructions, jamais d'autres niveaux.
        for levels in &all[1..] {
            assert!(levels.iter().all(|level| all[0].contains(level)));
        }
    }
}
