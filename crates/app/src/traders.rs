//! Lecture de la page des marchands (niveau du joueur, réputations et état des quêtes), puis de
//! l'onglet « Quêtes » du personnage (toutes les quêtes acceptées).
//!
//! Seulement à la demande de l'utilisateur, hors partie, et si le jeu est la fenêtre active. Les
//! images restent en mémoire le temps de la lecture. Le jeu centre ces pages dans un cadre 16:9 :
//! les places ci-dessous sont celles d'un écran de 2560 × 1440, agrandies ou réduites.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use tmo_core::{
    Dataset, GameMode, Lang, Reading, Standing, named_quests, reputation, row, same_name,
};
use tmo_vision::{Image, Reader};

use crate::platform;
use crate::state::Shared;
use crate::text::trader_name;

const IDLE: Duration = Duration::from_millis(500);
/// Entre deux lectures : la liste peut défiler.
const PERIOD: Duration = Duration::from_millis(150);
/// En dessous, ce n'est pas la page des marchands.
const MIN_TRADERS: usize = 4;

/// Bandeau des marchands : noms et réputations, sans les minuteurs.
const STRIP: [f32; 4] = [0.0, 180.0, 1720.0, 82.0];
const LIST: [f32; 4] = [10.0, 480.0, 730.0, 905.0];
const LEVEL: [f32; 4] = [2322.0, 78.0, 41.0, 32.0];

/// Page du personnage : ses onglets, puis ceux de « Quêtes ».
const HEADER: [f32; 4] = [0.0, 0.0, 2560.0, 120.0];
/// Noms des quêtes de l'onglet, sans la dernière ligne, assombrie par le bas de l'écran.
const NAMES: [f32; 4] = [346.0, 186.0, 670.0, 1150.0];
/// Début des noms dans cette colonne. Le texte d'une quête dépliée commence ailleurs.
const INDENT: std::ops::RangeInclusive<f32> = 8.0..=24.0;
/// Cellule « Statut », teintée sur une ligne de quête : gauche et largeur.
const STATUS: [f32; 2] = [1226.0, 180.0];

/// Page du jeu reconnue.
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    /// Marchand choisi.
    Trader(String),
    /// Onglet « Quêtes » du personnage.
    Quests,
}

/// Lecture en cours, ou finie et à vérifier.
#[derive(Debug, Clone)]
pub struct Session {
    pub mode: GameMode,
    /// L'écran est lu ; sinon le résultat est affiché.
    pub running: bool,
    pub reading: Reading,
    pub current: Option<Page>,
    /// Fenêtre du jeu, tant qu'il est devant.
    pub area: Option<[i32; 4]>,
}

impl Session {
    pub fn new(mode: GameMode) -> Self {
        Self {
            mode,
            running: true,
            reading: Reading::default(),
            current: None,
            area: None,
        }
    }
}

/// Un marchand du bandeau.
#[derive(Debug, Clone, PartialEq)]
struct Tab {
    id: String,
    standing: Standing,
    selected: bool,
}

/// Coordonnées de la page dans une image de l'écran entier.
#[derive(Clone, Copy)]
pub struct Frame {
    scale: f32,
    left: f32,
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Self {
        // Plus étroit que 16:9 : la page prend toute la largeur.
        let scale = (height as f32 / 1440.0).min(width as f32 / 2560.0);
        let left = (width as f32 - 2560.0 * scale) / 2.0;
        Self { scale, left }
    }

    pub fn scale(self) -> f32 {
        self.scale
    }

    /// Même place, en pixels de l'écran.
    pub fn place(self, [x, y, width, height]: [f32; 4]) -> [i32; 4] {
        let size = |v: f32| (v * self.scale).round() as i32;
        let x = (self.left + x * self.scale).round() as i32;
        [x, size(y), size(width), size(height)]
    }

    pub fn cut(self, image: &Image, [x, y, width, height]: [f32; 4]) -> Image {
        let size = |v: f32| (v * self.scale).round().max(0.0) as usize;
        let x = (self.left + x * self.scale).round().max(0.0) as usize;
        image.part(x, size(y), size(width), size(height))
    }
}

/// Niveau d'un marchand d'après son insigne : autant de barres sombres que le chiffre romain,
/// ou une couronne pour le dernier.
fn badge(image: &Image) -> Option<u32> {
    if image.width < 8 || image.height == 0 {
        return None;
    }
    let light = |x: usize| {
        let sum = |y| image.pixel(x, y).iter().map(|v| u32::from(*v)).sum::<u32>();
        (0..image.height).map(sum).sum::<u32>() / (image.height as u32 * 3)
    };
    let columns: Vec<_> = (0..image.width).map(light).collect();
    let (dark, bright) = (*columns.iter().min()?, *columns.iter().max()?);
    // Pas d'insigne clair à cet endroit.
    if bright < 120 || bright - dark < 50 {
        return None;
    }
    let middle = (dark + bright) / 2;
    let runs = columns.chunk_by(|a, b| (*a < middle) == (*b < middle));
    let mut bars: Vec<_> = runs.map(|run| (run[0] < middle, run.len())).collect();
    // Aux bords : le portrait qui dépasse, pas le chiffre.
    if bars.first().is_some_and(|(dark, _)| *dark) {
        bars.remove(0);
    }
    bars.pop_if(|(dark, _)| *dark);
    let bars: Vec<_> = bars.into_iter().filter(|b| b.0).map(|b| b.1).collect();
    if bars.iter().any(|length| length * 4 > image.width) {
        return Some(4);
    }
    (1..=3).contains(&bars.len()).then_some(bars.len() as u32)
}

/// Le jeu écrit toujours deux décimales, et trois chez Fence. Collé à un « 1 », le point échappe
/// parfois à la lecture : « 175 » est 1.75.
fn standing(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.trim_start_matches(['-', '+', '−', '–']);
    let bare = digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit());
    let value = if bare {
        let split = text.len() - 2;
        reputation(&format!("{}.{}", &text[..split], &text[split..]))
    } else {
        reputation(text)
    };
    value.filter(|value| value.abs() <= 10.0)
}

/// Marchands du bandeau ; vide si ce n'est pas cette page.
fn tabs(reader: &Reader, image: &Image, frame: Frame, traders: &[&str]) -> Vec<Tab> {
    let strip = frame.cut(image, STRIP);
    let mut found: Vec<Tab> = Vec::new();
    for line in reader.read_lines(&strip).unwrap_or_default() {
        let named = |id: &&&str| {
            let names = [Lang::Fr, Lang::En].map(|lang| trader_name(lang, id));
            names.iter().any(|name| same_name(name, &line.text))
        };
        let Some(id) = traders.iter().find(named) else {
            continue;
        };
        if found.iter().any(|tab| tab.id == **id) {
            continue;
        }
        let middle = (line.x as f32 + line.width as f32 / 2.0) / frame.scale;
        let number = frame.cut(image, [middle - 20.0, 236.0, 84.0, 26.0]);
        let text = reader.read_line(&number).unwrap_or_default();
        let level = frame.cut(image, [middle - 70.0, 90.0, 28.0, 6.0]);
        let back = frame.cut(image, [middle - 40.0, 226.0, 80.0, 10.0]).back();
        found.push(Tab {
            id: (**id).to_owned(),
            standing: Standing {
                level: badge(&level),
                reputation: standing(&text),
            },
            // Seul le marchand choisi a un fond clair.
            selected: back.iter().all(|v| *v > 100),
        });
    }
    if found.len() < MIN_TRADERS {
        found.clear();
    }
    found
}

fn player_level(reader: &Reader, image: &Image, frame: Frame) -> Option<u32> {
    let text = reader.read_line(&frame.cut(image, LEVEL)).ok()?;
    let level = text.trim().parse().ok()?;
    (1..=tmo_core::MAX_LEVEL).contains(&level).then_some(level)
}

/// Relit seulement ce qui a changé à l'écran.
#[derive(Default)]
struct Memory {
    strip: u64,
    list: u64,
    tabs: Vec<Tab>,
    header: u64,
    quests: bool,
    names: u64,
}

fn print(image: &Image) -> u64 {
    let mut hasher = DefaultHasher::new();
    image.rgb.hash(&mut hasher);
    hasher.finish()
}

/// L'onglet « Quêtes » du personnage est-il ouvert sur les quêtes des marchands ? L'onglet choisi
/// a un fond clair. « Histoire » et « Opérationnelles » ne sont pas au catalogue.
fn quest_tab(reader: &Reader, image: &Image, frame: Frame) -> bool {
    let lines = reader.read_lines(&frame.cut(image, HEADER));
    let lines = lines.unwrap_or_default();
    let chosen = lines.iter().filter(|l| l.back.iter().all(|v| *v > 120));
    let (mut quests, mut other) = (false, true);
    for line in chosen {
        let (x, y) = (line.x as f32 / frame.scale, line.y as f32 / frame.scale);
        let text = line.text.to_lowercase();
        let is = |words: &[&str]| words.iter().any(|word| text.contains(word));
        if y < 50.0 {
            // La page des marchands a aussi un onglet « Quêtes », à gauche.
            quests |= x > 1200.0 && is(&["quêtes", "quetes", "tasks", "quests"]);
        } else if x < 1200.0 && text.chars().count() > 3 {
            other = is(&["histoire", "story", "rationn", "operat"]);
        }
    }
    quests && !other
}

/// Teinte nette, contrairement au gris du texte déplié et de son fond.
fn tinted(back: [u8; 3]) -> bool {
    let (low, high) = (back.iter().min(), back.iter().max());
    high.zip(low).is_some_and(|(high, low)| high - low >= 12)
}

/// Ajoute les quêtes acceptées visibles dans l'onglet. Une quête dépliée montre aussi sa
/// description, ses objectifs et les quêtes liées : ce ne sont pas des quêtes acceptées.
fn accepted(
    reader: &Reader,
    image: &Image,
    names: &Image,
    frame: Frame,
    data: &Dataset,
    reading: &mut Reading,
) {
    for line in reader.read_lines(names).unwrap_or_default() {
        if !INDENT.contains(&(line.x as f32 / frame.scale)) {
            continue;
        }
        // Coupée par le bord : elle sera lue entière en défilant.
        if line.y <= 2 || line.y + line.height + 2 >= names.height {
            continue;
        }
        let found = named_quests(&data.game.quests, &line.text);
        // Un nom inconnu n'est cru que sur une vraie ligne du tableau.
        let middle = NAMES[1] + (line.y as f32 + line.height as f32 / 2.0) / frame.scale;
        let status = [STATUS[0], middle - 6.0, STATUS[1], 12.0];
        if !found.is_empty() || tinted(frame.cut(image, status).back()) {
            reading.accept(&found, &line.text);
        }
    }
}

/// Ajoute à `reading` ce que montre l'écran ; rend la page affichée.
fn read(
    reader: &Reader,
    image: &Image,
    data: &Dataset,
    memory: &mut Memory,
    reading: &mut Reading,
) -> Option<Page> {
    let frame = Frame::new(image.width, image.height);
    let mut traders: Vec<_> = data.game.quests.iter().map(|q| q.trader.as_str()).collect();
    traders.sort_unstable();
    traders.dedup();
    let strip = print(&frame.cut(image, STRIP));
    if strip != memory.strip {
        memory.tabs = tabs(reader, image, frame, &traders);
        memory.strip = strip;
        // La même liste peut appartenir à un autre marchand.
        memory.list = 0;
        if !memory.tabs.is_empty()
            && let Some(level) = player_level(reader, image, frame)
        {
            reading.level = Some(level);
        }
        for tab in &memory.tabs {
            let known = reading.traders.entry(tab.id.clone()).or_default();
            known.level = tab.standing.level.or(known.level);
            known.reputation = tab.standing.reputation.or(known.reputation);
        }
    }
    if memory.tabs.is_empty() {
        let header = print(&frame.cut(image, HEADER));
        if header != memory.header {
            memory.header = header;
            memory.quests = quest_tab(reader, image, frame);
        }
        if !memory.quests {
            return None;
        }
        let part = frame.cut(image, NAMES);
        let names = print(&part);
        if names != memory.names {
            memory.names = names;
            accepted(reader, image, &part, frame, data, reading);
        }
        return Some(Page::Quests);
    }
    let current = memory.tabs.iter().find(|tab| tab.selected)?.id.clone();
    let part = frame.cut(image, LIST);
    let list = print(&part);
    if list != memory.list {
        memory.list = list;
        let quests: Vec<_> = data
            .game
            .quests
            .iter()
            .filter(|q| q.trader == current)
            .collect();
        for line in reader.read_lines(&part).unwrap_or_default() {
            let found = named_quests(quests.iter().copied(), &line.text);
            reading.add(&found, row(line.back));
        }
    }
    Some(Page::Trader(current))
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    // Chargé seulement le temps d'une lecture.
    let mut reader = None;
    let mut memory = Memory::default();
    loop {
        std::thread::sleep(if reader.is_some() { PERIOD } else { IDLE });
        let (data, mut reading) = {
            let state = shared.lock();
            let session = state.session.as_ref().filter(|s| s.running);
            let Some(session) = session else {
                (reader, memory) = (None, Memory::default());
                continue;
            };
            // Jamais en partie, et pas avec le catalogue d'un autre mode.
            let ready = state.raid.is_none() && session.mode == state.settings.mode;
            (
                state.data.clone().filter(|_| ready),
                session.reading.clone(),
            )
        };
        let area = data.as_ref().filter(|_| platform::game_in_front());
        let area = area.and_then(|_| platform::front_area());
        let image = area.and_then(platform::capture);
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        let image = image.filter(|_| platform::game_in_front());
        let area = image.as_ref().and(area);
        // Avant la lecture, qui peut être longue : le panneau paraît dès que le jeu est devant.
        let moved = {
            let mut state = shared.lock();
            let session = state.session.as_mut().filter(|s| s.running);
            session.is_some_and(|s| std::mem::replace(&mut s.area, area) != area)
        };
        if moved {
            repaint();
        }
        if reader.is_none() {
            reader = Reader::new().ok();
        }
        let current = match (&reader, &image, &data) {
            (Some(reader), Some(image), Some(data)) => {
                read(reader, image, data, &mut memory, &mut reading)
            }
            _ => None,
        };
        let mut state = shared.lock();
        let Some(session) = state.session.as_mut().filter(|s| s.running) else {
            continue;
        };
        let changed = session.current != current || session.reading != reading;
        session.current = current;
        session.reading = reading;
        drop(state);
        if changed {
            repaint();
        }
        if area.is_none() {
            std::thread::sleep(IDLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate(columns: &str) -> Image {
        let line: Vec<u8> = columns
            .bytes()
            .flat_map(|c| [if c == b'#' { 40 } else { 220 }; 3])
            .collect();
        Image {
            width: columns.len(),
            height: 3,
            rgb: line.repeat(3),
        }
    }

    #[test]
    fn badges() {
        assert_eq!(badge(&plate("..........##..........")), Some(1));
        assert_eq!(badge(&plate("......##....##........")), Some(2));
        assert_eq!(badge(&plate("...##....##....##.....")), Some(3));
        assert_eq!(badge(&plate(".....###########......")), Some(4));
        assert_eq!(badge(&plate("#.........##........###")), Some(1));
        assert_eq!(badge(&plate("......................")), None);
    }

    #[test]
    fn standings() {
        assert_eq!(standing("3.35"), Some(3.35));
        assert_eq!(standing("175"), Some(1.75));
        assert_eq!(standing("−140"), Some(-1.4));
        assert_eq!(standing("2.594"), Some(2.594));
        for text in ["4175", "14", "35.20", "A75", ""] {
            assert_eq!(standing(text), None, "{text}");
        }
    }

    /// Sur une vraie capture, absente du dépôt :
    /// `TMO_PAGE=<image> TMO_CACHE=<cache> cargo test --release -p tmo-app page -- --ignored --nocapture`
    #[test]
    #[ignore = "capture du jeu nécessaire"]
    fn page_of_a_screenshot() {
        let path = |name| std::env::var(name).expect(name);
        let image = image::open(path("TMO_PAGE")).unwrap().to_rgb8();
        let store = tmo_core::Store::new(path("TMO_CACHE"));
        let client = tmo_core::Client::default();
        let data = tmo_core::load(&client, &store, GameMode::Pve, Lang::Fr).unwrap();
        let reader = Reader::new().unwrap();
        for height in [image.height(), 1080, 2160] {
            let width = image.width() * height / image.height();
            let filter = image::imageops::FilterType::Triangle;
            let image = image::imageops::resize(&image, width, height, filter);
            let image = Image {
                width: width as usize,
                height: height as usize,
                rgb: image.into_raw(),
            };
            let (mut memory, mut reading) = (Memory::default(), Reading::default());
            let start = std::time::Instant::now();
            let current = read(&reader, &image, &data, &mut memory, &mut reading);
            println!(
                "{height} : {:?}, {current:?}, niveau {:?}",
                start.elapsed(),
                reading.level
            );
            for (id, standing) in &reading.traders {
                println!("  {} {standing:?}", trader_name(Lang::Fr, id));
            }
            let start = std::time::Instant::now();
            read(&reader, &image, &data, &mut memory, &mut reading);
            println!("  inchangée : {:?}", start.elapsed());
            let result = reading.apply(&tmo_core::Profile::default(), &data.game, 1);
            let names = |ids: &[String]| -> Vec<String> {
                let quest = |id: &str| data.game.quest(id).unwrap();
                ids.iter().map(|id| quest(id).name.clone()).collect()
            };
            println!("  faites {:?}", names(&result.done));
            println!("  prises {:?}", names(&result.taken));
            println!("  déduites {:?}", names(&result.deduced));
            println!("  à vérifier {:?}", names(&result.doubtful));
            println!("  acceptées {}", reading.accepted());
            println!("  hors catalogue {:?}", result.unknown);
        }
    }
}
