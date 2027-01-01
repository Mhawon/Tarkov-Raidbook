//! Prix de l'objet inspecté dans le jeu : lit le titre de sa fenêtre et cherche son prix. Ce qui
//! s'affiche est dans `price_window.rs`.
//!
//! Désactivé par défaut. L'écran n'est regardé que si le jeu est la fenêtre active, et le texte
//! n'est lu que quand le titre change.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use tmo_core::{
    Client, GameMode, Lang, Match, Matcher, Price, PriceList, PriceRange, Store, load_prices,
    price_ranges,
};
use tmo_vision::{Image, Reader, find_title_bars};

use crate::diary;
use crate::platform;
use crate::price_window::TITLE;
use crate::state::Shared;

const PERIOD: Duration = Duration::from_millis(500);
/// tarkov.dev renouvelle ses prix toutes les quelques minutes.
pub const REFRESH: Duration = Duration::from_secs(15 * 60);
pub const RETRY: Duration = Duration::from_secs(60);
const HISTORY: Duration = Duration::from_secs(30 * 60);

/// Ce que montre la fenêtre de prix.
#[derive(Debug, Clone, PartialEq)]
pub enum Card {
    /// Un objet est inspecté, mais les prix ne sont pas encore là.
    Loading,
    Failed(String),
    Items {
        /// Plusieurs si le nom lu ne permet pas de trancher.
        items: Vec<Price>,
        /// Min et max du marché, une fois reçus ; pour un seul objet.
        ranges: Vec<PriceRange>,
        stale: bool,
    },
}

/// Fenêtre de prix, dans `State`.
#[derive(Default)]
pub struct Prices {
    pub card: Option<Arc<Card>>,
    /// Garder les prix même quand l'objet n'est plus inspecté.
    pub pinned: bool,
    /// Cachés par le raccourci, jusqu'au prochain appui.
    pub hidden: bool,
    /// La fenêtre est en train d'être déplacée : ne pas la fermer.
    pub held: bool,
    /// Zone du jeu, pour y placer la fenêtre la première fois.
    pub area: Option<[i32; 4]>,
}

impl Prices {
    pub fn close(&mut self) {
        self.card = None;
        self.pinned = false;
    }

    /// Plus rien à montrer : la fenêtre se ferme, sauf épinglée.
    fn lose(&mut self) {
        if !self.pinned {
            self.card = None;
        }
    }

    /// Un message ne remplace pas des prix épinglés.
    fn show(&mut self, card: Card) {
        if !self.pinned || matches!(card, Card::Items { .. }) {
            self.card = Some(Arc::new(card));
        }
    }
}

struct List {
    /// Partagé avec la page « Marché ».
    prices: Arc<PriceList>,
    matcher: Matcher,
}

enum News {
    List(Result<List, String>),
    History(String, Option<Vec<PriceRange>>),
}

struct Engine {
    mode: GameMode,
    lang: Lang,
    cache: PathBuf,
    reader: Option<Reader>,
    list: Option<List>,
    error: Option<String>,
    /// Prochain téléchargement ; `None` pendant qu'il tourne.
    next: Option<Instant>,
    /// Titres à l'écran à la dernière lecture.
    titles: Vec<Image>,
    history: HashMap<String, (Instant, Option<Vec<PriceRange>>)>,
    sender: Sender<News>,
    news: Receiver<News>,
}

impl Engine {
    fn new(mode: GameMode, lang: Lang, cache: &Path) -> Self {
        let (sender, news) = channel();
        Self {
            mode,
            lang,
            cache: cache.to_owned(),
            reader: diary::reader("prix"),
            list: None,
            error: None,
            next: Some(Instant::now()),
            titles: Vec::new(),
            history: HashMap::new(),
            sender,
            news,
        }
    }

    /// Télécharge les prix sur un fil à part, quand c'est l'heure.
    fn refresh(&mut self) {
        if self.next.is_none_or(|at| Instant::now() < at) {
            return;
        }
        self.next = None;
        let (mode, lang) = (self.mode, self.lang);
        let (store, sender) = (Store::new(&self.cache), self.sender.clone());
        std::thread::spawn(move || {
            let list = load_prices(&Client::default(), &store, mode, lang).map(|list| List {
                matcher: Matcher::new(list.items.iter().map(|i| i.name.as_str())),
                prices: Arc::new(list),
            });
            let _ = sender.send(News::List(list.map_err(|e| e.to_string())));
        });
    }

    /// Prend ce que les téléchargements ont rapporté ; vrai si l'affichage change.
    fn receive(&mut self, prices: &mut Prices) -> bool {
        let mut changed = false;
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::List(Ok(list)) => {
                    let wait = if list.prices.stale { RETRY } else { REFRESH };
                    self.next = Some(Instant::now() + wait);
                    (self.list, self.error) = (Some(list), None);
                    // L'objet affiché est relu avec les nouveaux prix, sauf s'il a été fermé.
                    if prices.card.is_some() {
                        self.titles.clear();
                    }
                }
                News::List(Err(error)) => {
                    self.next = Some(Instant::now() + RETRY);
                    // Des prix un peu anciens valent mieux qu'un message.
                    if self.list.is_none() {
                        self.error = Some(error);
                        if prices.card.is_some() {
                            self.titles.clear();
                        }
                    }
                }
                News::History(id, found) => {
                    let found = self
                        .history
                        .entry(id.clone())
                        .insert_entry((Instant::now(), found));
                    let Some(new) = &found.get().1 else { continue };
                    if let Some(card) = &mut prices.card
                        && let Card::Items { items, ranges, .. } = Arc::make_mut(card)
                        && let [item] = &items[..]
                        && item.id == id
                    {
                        ranges.clone_from(new);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Prix pour le premier titre reconnu.
    fn find(&mut self, titles: &[Image]) -> Option<Card> {
        let Some(list) = &self.list else {
            return Some(match &self.error {
                Some(error) => Card::Failed(error.clone()),
                None => Card::Loading,
            });
        };
        let reader = self.reader.as_ref()?;
        let found = titles.iter().find_map(|title| {
            match list.matcher.find(&reader.read_line(title).ok()?) {
                Match::None => None,
                Match::One(i) => Some(vec![i]),
                Match::Several(all) => Some(all),
            }
        })?;
        let items: Vec<_> = found
            .iter()
            .map(|i| list.prices.items[*i].clone())
            .collect();
        let stale = list.prices.stale;
        let ranges = match &items[..] {
            [item] => self.ranges(&item.id.clone(), item.low),
            _ => Vec::new(),
        };
        Some(Card::Items {
            items,
            ranges,
            stale,
        })
    }

    /// Min et max déjà connus ; demandés sinon, et reçus plus tard.
    fn ranges(&mut self, id: &str, low: Option<u64>) -> Vec<PriceRange> {
        if let Some((at, known)) = self.history.get(id) {
            let limit = if known.is_some() { HISTORY } else { RETRY };
            if at.elapsed() < limit {
                return known.clone().unwrap_or_default();
            }
        }
        // Jamais vendu : rien à demander.
        if low.is_none() {
            return Vec::new();
        }
        // Noté tout de suite, pour ne pas le redemander à chaque lecture.
        self.history.insert(id.to_owned(), (Instant::now(), None));
        let (id, mode, sender) = (id.to_owned(), self.mode, self.sender.clone());
        std::thread::spawn(move || {
            let ranges = price_ranges(&Client::default(), mode, &id, low).ok();
            let _ = sender.send(News::History(id, ranges));
        });
        Vec::new()
    }

    /// Regarde l'écran ; vrai si l'affichage change.
    fn look(&mut self, shared: &Shared) -> bool {
        if shared.lock().prices.held {
            return false;
        }
        if !platform::game_in_front() {
            // Un clic dans la fenêtre de prix ne doit pas la fermer.
            if platform::in_front(TITLE) {
                return false;
            }
            self.titles.clear();
            return change(shared, Prices::lose);
        }
        let area = platform::front_area();
        let Some(image) = area.and_then(platform::capture) else {
            return false;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            return false;
        }
        let bars = find_title_bars(&image);
        let titles: Vec<_> = bars.into_iter().map(|bar| bar.title).collect();
        if titles == self.titles {
            return false;
        }
        let card = self.find(&titles).filter(|_| !titles.is_empty());
        self.titles = titles;
        change(shared, |prices| {
            prices.area = area;
            // Saisie pendant la lecture.
            if prices.held {
                return;
            }
            match card {
                Some(card) => prices.show(card),
                None => prices.lose(),
            }
        })
    }
}

/// Modifie la fenêtre de prix ; vrai si ce qu'elle montre a changé.
fn change(shared: &Shared, edit: impl FnOnce(&mut Prices)) -> bool {
    let mut state = shared.lock();
    let before = state.prices.card.clone();
    edit(&mut state.prices);
    before != state.prices.card
}

pub fn run(shared: &Shared, cache: &Path, repaint: impl Fn()) {
    let mut engine: Option<Engine> = None;
    loop {
        std::thread::sleep(PERIOD);
        let (on, hidden, mode, lang) = {
            let state = shared.lock();
            let settings = &state.settings;
            // Avant la fin du setup, le mode de jeu n'est pas choisi : PvP et PvE ont leurs prix.
            let on = settings.prices && !state.setting_up();
            (on, state.prices.hidden, settings.mode, settings.lang)
        };
        // Ne jamais laisser à l'écran un prix de l'autre mode.
        if engine
            .as_ref()
            .is_some_and(|e| !on || (e.mode, e.lang) != (mode, lang))
        {
            engine = None;
            if change(shared, Prices::close) {
                repaint();
            }
        }
        if !on {
            continue;
        }
        let engine = engine.get_or_insert_with(|| Engine::new(mode, lang, cache));
        let mut changed = {
            let mut state = shared.lock();
            let changed = engine.receive(&mut state.prices);
            if let Some(list) = &engine.list {
                // Le réglage a pu changer depuis le début du tour.
                if (state.settings.mode, state.settings.lang) == (mode, lang) {
                    state.market.publish((mode, lang), &list.prices);
                }
            }
            changed
        };
        if hidden {
            engine.titles.clear();
            changed |= change(shared, Prices::close);
        } else {
            engine.refresh();
            changed |= engine.look(shared);
        }
        if changed {
            repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(id: &str) -> Price {
        Price {
            id: id.into(),
            name: id.into(),
            slug: id.into(),
            low: Some(10),
            average: None,
            no_flea: false,
            payout: None,
            slots: 1,
            preset: false,
            change: None,
            offers: 0,
            scanned: None,
        }
    }

    fn card(id: &str) -> Card {
        Card::Items {
            items: vec![price(id)],
            ranges: Vec::new(),
            stale: false,
        }
    }

    #[test]
    fn a_pinned_price_stays_until_the_next_item() {
        let mut prices = Prices::default();
        prices.show(card("a"));
        prices.lose();
        assert!(prices.card.is_none());
        prices.show(card("a"));
        prices.pinned = true;
        prices.lose();
        prices.show(Card::Loading);
        assert_eq!(prices.card.as_deref(), Some(&card("a")));
        prices.show(card("b"));
        assert_eq!(prices.card.as_deref(), Some(&card("b")));
        prices.close();
        assert!(prices.card.is_none() && !prices.pinned);
    }

    #[test]
    fn ranges_only_reach_the_item_they_belong_to() {
        let mut engine = Engine::new(GameMode::Pve, Lang::Fr, Path::new(""));
        let mut prices = Prices::default();
        prices.show(card("a"));
        let range = PriceRange {
            hours: 24,
            min: 1,
            max: 2,
        };
        let send = |engine: &Engine, id: &str| {
            let news = News::History(id.into(), Some(vec![range]));
            engine.sender.send(news).unwrap();
        };
        send(&engine, "b");
        assert!(!engine.receive(&mut prices));
        send(&engine, "a");
        assert!(engine.receive(&mut prices));
        assert_eq!(engine.ranges("a", Some(10)), [range]);
    }

    /// Titres de vraies captures, à plusieurs tailles : `TMO_TITLES` est un dossier de PNG et
    /// `TMO_CACHE` un cache. Sans attendu : à relire à l'œil.
    #[test]
    #[ignore]
    fn titles_of_screenshots() {
        let var = |name| std::env::var(name).unwrap();
        let store = Store::new(var("TMO_CACHE"));
        let reader = Reader::new().unwrap();
        let lists = [Lang::Fr, Lang::En].map(|lang| {
            let list = load_prices(&Client::default(), &store, GameMode::Regular, lang).unwrap();
            let names = list.items.iter().map(|i| i.name.as_str());
            (Matcher::new(names), list.items)
        });
        for file in std::fs::read_dir(var("TMO_TITLES")).unwrap().flatten() {
            let full = image::open(file.path()).unwrap().to_rgb8();
            for scale in [0.5, 0.67, 0.75, 1.0, 1.5] {
                let size = |v: u32| (v as f32 * scale) as u32;
                let (w, h) = (size(full.width()), size(full.height()));
                let filter = image::imageops::FilterType::Triangle;
                let small = image::imageops::resize(&full, w, h, filter);
                let bars = find_title_bars(&Image {
                    width: w as usize,
                    height: h as usize,
                    rgb: small.into_raw(),
                });
                for bar in bars {
                    let text = reader.read_line(&bar.title).unwrap();
                    let found = lists.each_ref().map(|(matcher, items)| {
                        let names = |all: &[usize]| -> Vec<_> {
                            all.iter().map(|i| items[*i].name.clone()).collect()
                        };
                        match matcher.find(&text) {
                            Match::None => Vec::new(),
                            Match::One(i) => names(&[i]),
                            Match::Several(all) => names(&all),
                        }
                    });
                    println!("{:?} x{scale} {text:?} : {found:?}", file.file_name());
                }
            }
        }
    }
}
