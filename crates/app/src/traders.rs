//! Lecture de la page des marchands (niveau du joueur, réputations et état des quêtes), puis de
//! l'onglet « Quêtes » du personnage (toutes les quêtes acceptées, puis les chapitres de l'histoire,
//! ouverts un par un).
//!
//! Seulement à la demande de l'utilisateur, hors partie, et si le jeu est la fenêtre active. Les
//! images restent en mémoire le temps de la lecture. Le jeu centre ces pages dans un cadre 16:9 :
//! les places ci-dessous sont celles d'un écran de 2560 × 1440, agrandies ou réduites.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use tmo_core::{
    Chapter, Dataset, GameMode, Lang, Reading, Row, Standing, StepState, StoryStep, named_quests,
    reputation, row, same_name,
};
use tmo_vision::{Image, Line, Reader};

use crate::diary;
use crate::platform;
use crate::scan_hud::FEED;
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

/// Bandeau d'un chapitre : « CHAPITRE » puis son nom.
const CHAPTER: [f32; 4] = [196.0, 180.0, 760.0, 112.0];
/// Case de son état, teintée comme une ligne de quête.
const CHAPTER_STATE: [f32; 4] = [1512.0, 140.0, 170.0, 60.0];
/// Journal du chapitre, sans le bas de l'écran, couvert par les notifications.
const JOURNAL: [f32; 4] = [186.0, 330.0, 1490.0, 1034.0];
/// Case d'une étape, dans le journal : gauche et côté.
const BOX: [f32; 2] = [72.0, 26.0];

/// Page du jeu reconnue.
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    /// Marchand choisi.
    Trader(String),
    /// Onglet « Quêtes » du personnage.
    Quests,
    /// Son onglet « Histoire », et le nom du chapitre ouvert.
    Story(String),
}

/// Ce que l'écran dit d'une ligne reconnue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    Done,
    Current,
    Failed,
    Locked,
    Plain,
}

/// Lecture en cours, ou finie et à vérifier.
#[derive(Debug, Clone)]
pub struct Session {
    pub mode: GameMode,
    /// L'écran est lu ; sinon le résultat est affiché.
    pub running: bool,
    /// Lecture des seuls chapitres de l'histoire, enregistrée au fur et à mesure.
    pub story: bool,
    pub reading: Reading,
    pub current: Option<Page>,
    /// Fenêtre du jeu, tant qu'il est devant.
    pub area: Option<[i32; 4]>,
    /// Dernières lignes reconnues sur la page ouverte, la plus récente à la fin.
    pub feed: Vec<(String, Sight)>,
    /// Page de ces lignes.
    fed: Option<Page>,
    /// Dernière fois que l'écran a appris quelque chose.
    pub progress: Option<Instant>,
}

impl Session {
    /// Chapitres de l'histoire seulement, hors du setup.
    pub fn story(mode: GameMode) -> Self {
        Self {
            story: true,
            ..Self::new(mode)
        }
    }

    pub fn new(mode: GameMode) -> Self {
        Self {
            mode,
            running: true,
            story: false,
            reading: Reading::default(),
            current: None,
            area: None,
            feed: Vec::new(),
            fed: None,
            progress: None,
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
    /// Sous-onglet de « Quêtes » ouvert.
    quests: Option<Sub>,
    names: u64,
    journal: u64,
    chapter: String,
}

fn print(image: &Image) -> u64 {
    let mut hasher = DefaultHasher::new();
    image.rgb.hash(&mut hasher);
    hasher.finish()
}

/// Sous-onglets de l'onglet « Quêtes » du personnage. « Opérationnelles » n'est pas au catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sub {
    /// Quêtes des marchands.
    Side,
    Story,
}

/// Sous-onglet ouvert, si c'est bien cette page. L'onglet choisi a un fond clair.
fn quest_tab(reader: &Reader, image: &Image, frame: Frame) -> Option<Sub> {
    let lines = reader.read_lines(&frame.cut(image, HEADER));
    let lines = lines.unwrap_or_default();
    let chosen = lines.iter().filter(|l| l.back.iter().all(|v| *v > 120));
    let (mut quests, mut sub) = (false, None);
    for line in chosen {
        let (x, y) = (line.x as f32 / frame.scale, line.y as f32 / frame.scale);
        let text = line.text.to_lowercase();
        let is = |words: &[&str]| words.iter().any(|word| text.contains(word));
        if y < 50.0 {
            // La page des marchands a aussi un onglet « Quêtes », à gauche.
            quests |= x > 1200.0 && is(&["quêtes", "quetes", "tasks", "quests"]);
        } else if x < 1200.0 && text.chars().count() > 3 {
            sub = if is(&["histoire", "story"]) {
                Some(Sub::Story)
            } else if is(&["rationn", "operat"]) {
                None
            } else {
                Some(Sub::Side)
            };
        }
    }
    sub.filter(|_| quests)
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

/// Cases entières des étapes, du haut vers le bas, dans l'image du journal : haut de la case, et ce
/// qu'elle dit. Une case coupée par le défilement est ignorée, son texte le serait aussi.
fn boxes(journal: &Image, scale: f32) -> Vec<(usize, StepState)> {
    let size = |v: f32| (v * scale).round() as usize;
    let (left, side) = (size(BOX[0]), size(BOX[1]));
    let mut found = Vec::new();
    if left + side >= journal.width {
        return found;
    }
    let light = |x: usize, y: usize| {
        let pixel = journal.pixel(x, y);
        i32::from(pixel.into_iter().max().unwrap_or(0))
    };
    let edge = size(4.0).max(2);
    // Le bord dépasse le fond juste à gauche de la case, presque uni.
    let lit = |x: usize, y: usize| light(x, y) > light(left - edge * 2, y) + 32;
    let line = |y: usize| (left + edge..left + side - edge).all(|x| lit(x, y));
    let mut y = 0;
    while y + side + 1 < journal.height {
        // Les bords haut et bas, à un pixel près, reliés par le bord gauche.
        let low = (y + side - edge..=y + side + 1)
            .rev()
            .find(|low| line(*low));
        let Some(low) = low.filter(|_| line(y)) else {
            y += 1;
            continue;
        };
        let linked = (y..low).all(|y| (left - edge / 2..left + edge).any(|x| lit(x, y)));
        // Un texte ou une image n'est pas vide autour de son milieu.
        if !linked {
            y += 1;
            continue;
        }
        let [red, green, _] = journal.pixel(left + side / 2, y).map(i32::from);
        let inside = |part: std::ops::Range<usize>| {
            let rows =
                part.flat_map(|y| (left + side / 4..left + side - side / 4).map(move |x| (x, y)));
            rows.filter(|(x, y)| lit(*x, *y)).count()
        };
        let quarter = side / 4;
        let state = if red > green * 2 {
            // Une croix remplit la case, un tiret n'en a que le milieu.
            if inside(y + quarter..y + side * 2 / 5) > 0 {
                StepState::Failed
            } else {
                StepState::Skipped
            }
        } else if inside(y + quarter..y + side - quarter) > 0 {
            StepState::Done
        } else {
            StepState::Todo
        };
        found.push((y, state));
        y = low + 1;
    }
    found
}

/// Avancement écrit après une étape : « 8 000/8 000 ».
fn counter(text: &str) -> Option<(u32, u32)> {
    let number = |s: &str| {
        let digits: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        digits.parse().ok()
    };
    let (done, asked) = text.split_once('/')?;
    Some((number(done)?, number(asked)?))
}

/// Une apostrophe est parfois lue comme un guillemet : « l"entrée ».
fn apostrophes(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let inside = |i: usize| {
        let letter = |i: usize| letters.get(i).is_some_and(|c| c.is_alphabetic());
        i > 0 && letter(i - 1) && letter(i + 1)
    };
    let one = |(i, c): (usize, &char)| match c {
        '"' | '’' if inside(i) => '\'',
        c => *c,
    };
    letters.iter().enumerate().map(one).collect()
}

/// Étapes visibles dans le journal ouvert d'un chapitre.
fn steps(reader: &Reader, mut journal: Image, scale: f32) -> Vec<StoryStep> {
    let boxes = boxes(&journal, scale);
    if boxes.is_empty() {
        return Vec::new();
    }
    // Les cases sont effacées : elles seraient lues comme des lettres collées au texte.
    let (left, right) = (BOX[0] * scale, (BOX[0] + BOX[1]) * scale);
    let edge = 4.0 * scale;
    let (left, right) = ((left - edge) as usize, (right + edge * 0.5).ceil() as usize);
    for y in 0..journal.height {
        let row = y * journal.width;
        let back = journal.pixel(left - 1, y);
        for x in left..right.min(journal.width) {
            journal.rgb[(row + x) * 3..][..3].copy_from_slice(&back);
        }
    }
    let lines = reader.read_lines(&journal).unwrap_or_default();
    let side = BOX[1] * scale;
    let middle = |line: &tmo_vision::Line| line.y as f32 + line.height as f32 / 2.0;
    let light = |line: &tmo_vision::Line| line.color.iter().map(|v| u32::from(*v)).sum::<u32>();
    // Titre de la liste au-dessus d'une étape, plus à gauche que les cases.
    let heading = |top: f32| {
        let titles = lines
            .iter()
            .filter(|l| (l.x as f32) < BOX[0] * scale * 0.75);
        let kinds = titles.filter_map(|l| {
            let text = l.text.to_lowercase();
            let option = ["option", "facult"].iter().any(|w| text.contains(w));
            let list = option || text.contains("princip") || text.contains("main");
            list.then_some((middle(l), option))
        });
        let mut kinds: Vec<_> = kinds.collect();
        kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
        let above = kinds.iter().rev().find(|(y, _)| *y < top);
        // Les étapes principales précèdent toujours les autres.
        let below = kinds.iter().find(|(y, option)| *y > top && *option);
        above.map(|(_, option)| *option).or(below.map(|_| false))
    };
    let mut found = Vec::new();
    for (i, (top, state)) in boxes.iter().enumerate() {
        let top = *top as f32;
        let center = top + side / 2.0;
        let next = boxes.get(i + 1).map_or(f32::MAX, |(y, _)| *y as f32);
        let mut row: Vec<_> = lines
            .iter()
            .filter(|l| (middle(l) - center).abs() < side * 0.6)
            .collect();
        row.sort_by_key(|l| l.x);
        let mut step = StoryStep {
            state: *state,
            optional: heading(center),
            ..StoryStep::default()
        };
        let mut words = Vec::new();
        for line in &row {
            match counter(&line.text) {
                Some(count) if !words.is_empty() => step.count = Some(count),
                _ => words.push(line.text.trim().to_owned()),
            }
        }
        let Some(first) = row.first().filter(|l| (l.x as f32) < BOX[0] * scale * 1.9) else {
            continue;
        };
        // En dessous : la suite d'un texte long, de la même couleur, ou une remarque plus sombre.
        let under = lines.iter().filter(|l| {
            let y = middle(l);
            y > center + side * 0.6
                && y < next.min(top + side * 3.6)
                && (l.x as f32 - first.x as f32).abs() < side
        });
        let mut hint = Vec::new();
        for line in under {
            if hint.is_empty() && light(line) * 4 > light(first) * 3 {
                words.push(line.text.trim().to_owned());
            } else {
                hint.push(line.text.trim().to_owned());
            }
        }
        let text = words.join(" ");
        // Le jeu écrit « (ÉCHOUÉE) » devant : la case le dit déjà.
        let text = match text.strip_prefix('(').and_then(|t| t.split_once(')')) {
            Some((_, after)) if *state == StepState::Failed => after.trim().to_owned(),
            _ => text,
        };
        if text.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            continue;
        }
        step.text = apostrophes(&text);
        step.hint = apostrophes(&hint.join(" "));
        found.push(step);
    }
    found
}

/// Nom du chapitre, sous « CHAPITRE ». L'illustration derrière lui donne parfois des lignes qui n'en
/// sont pas : seule compte celle qui est à sa place et de sa taille.
fn chapter_title(lines: &[Line], scale: f32) -> Option<String> {
    let placed = lines.iter().filter(|l| {
        let [x, y, height] = [l.x, l.y, l.height].map(|v| v as f32 / scale);
        (10.0..60.0).contains(&x) && (26.0..62.0).contains(&y) && height >= 34.0
    });
    let title = placed.max_by_key(|l| l.height)?;
    Some(title.text.trim().to_owned())
}

/// Ajoute le chapitre ouvert ; rend son nom.
fn chapter(
    reader: &Reader,
    image: &Image,
    frame: Frame,
    memory: &mut Memory,
    reading: &mut Reading,
) -> Option<String> {
    let journal = frame.cut(image, JOURNAL);
    let seen = print(&journal);
    if seen == memory.journal {
        return Some(memory.chapter.clone()).filter(|name| !name.is_empty());
    }
    let title = reader.read_lines(&frame.cut(image, CHAPTER));
    let name = chapter_title(&title.unwrap_or_default(), frame.scale)?;
    // Le contenu vient de changer de chapitre : attendre qu'il soit affiché en entier.
    if !same_name(&name, &memory.chapter) {
        let known = Chapter::named(&name).is_some() || name.chars().count() >= 3;
        memory.chapter = if known { name } else { String::new() };
        return None;
    }
    memory.journal = seen;
    let state = row(frame.cut(image, CHAPTER_STATE).back());
    let done = state.map(|row| row == Row::Done);
    let steps = steps(reader, journal, frame.scale);
    if steps.is_empty() && done.is_none() {
        return None;
    }
    reading.chapter(&memory.chapter, done, &steps);
    Some(memory.chapter.clone())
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
        match memory.quests? {
            Sub::Story => return chapter(reader, image, frame, memory, reading).map(Page::Story),
            Sub::Side => {}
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

/// Lignes que la dernière lecture a ajoutées : quêtes, puis étapes de l'histoire.
fn news(old: &Reading, new: &Reading, data: &Dataset) -> Vec<(String, Sight)> {
    let quests = new.news(old, &data.game).into_iter();
    let mut all: Vec<_> = quests.map(|(name, row)| (name, row.into())).collect();
    for (id, record) in &new.story {
        let before = old.story.get(id).map_or(&[][..], |r| &r.steps);
        let fresh = record.steps.iter().filter(|step| {
            let same = |s: &&StoryStep| s.text == step.text && s.state == step.state;
            before.iter().find(same).is_none()
        });
        // Le jeu met la plus récente en haut : elle finit en tête du fil.
        all.extend(fresh.rev().map(|step| {
            let sight = match step.state {
                StepState::Done => Sight::Done,
                StepState::Todo => Sight::Current,
                StepState::Failed => Sight::Failed,
                StepState::Skipped => Sight::Plain,
            };
            (step.text.clone(), sight)
        }));
    }
    all
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    // Chargé seulement le temps d'une lecture.
    let mut reader = None;
    let mut memory = Memory::default();
    loop {
        std::thread::sleep(if reader.is_some() { PERIOD } else { IDLE });
        let (data, mut reading, story, mode) = {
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
                session.story,
                session.mode,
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
            reader = diary::reader("quêtes du jeu");
        }
        let current = match (&reader, &image, &data) {
            (Some(reader), Some(image), Some(data)) => {
                read(reader, image, data, &mut memory, &mut reading)
            }
            _ => None,
        };
        let mut state = shared.lock();
        // Lire une page prend quelques secondes : « Terminer » ou « Vérifier » a pu arriver
        // entre-temps, et cette page serait perdue.
        let Some(session) = state.session.as_mut() else {
            if story {
                state.profiles.edit(mode).add_story(&reading.story);
                drop(state);
                repaint();
            }
            continue;
        };
        if session.mode != mode || session.story != story {
            continue;
        }
        let changed = session.current != current || session.reading != reading;
        let save = story && session.story && session.reading.story != reading.story;
        // Le fil des lignes ne concerne que la page ouverte.
        // Perdue un instant, la même page garde son fil.
        if current.is_some() && session.fed != current {
            session.feed.clear();
            session.fed.clone_from(&current);
        }
        if session.reading != reading {
            session.progress = Some(Instant::now());
            if let Some(data) = &data {
                let fresh = news(&session.reading, &reading, data);
                session.feed.extend(fresh);
                let extra = session.feed.len().saturating_sub(FEED);
                session.feed.drain(..extra);
            }
        }
        session.current = current;
        session.reading = reading;
        // Un seul chapitre à la fois : rien à vérifier d'avance, tout se corrige dans sa fiche.
        if save {
            let read = session.reading.story.clone();
            state.profiles.edit(mode).add_story(&read);
        }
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
    fn chapter_title_over_its_picture() {
        let line = |x, y, height, text: &str| Line {
            text: text.to_owned(),
            x,
            y,
            height,
            width: 100,
            color: [230; 3],
            back: [20; 3],
        };
        let mut lines = vec![
            line(32, 13, 31, "CHAPITRE"),
            line(33, 42, 49, "They Are Already Here"),
            line(158, 88, 23, "4事"),
        ];
        let title = chapter_title(&lines, 1.0);
        assert_eq!(title.as_deref(), Some("They Are Already Here"));
        lines.remove(1);
        assert_eq!(chapter_title(&lines, 1.0), None);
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
            // Un chapitre n'est lu qu'à la deuxième image, une fois affiché.
            for (id, chapter) in &reading.story {
                println!("  chapitre {id}, terminé : {}", chapter.done);
                for step in &chapter.steps {
                    println!("    {step:?}");
                }
            }
        }
    }
}
