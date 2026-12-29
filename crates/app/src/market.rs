//! Page « Marché » : ce qui monte et descend, bonnes affaires, objets suivis, et coût des besoins
//! des quêtes. Les prix sont ceux de la fenêtre de prix (`prices.rs`), quand elle les a.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Shape, Stroke,
    UiBuilder, Vec2,
};
use tmo_core::{
    Client, Floor, GameMode, Lang, NeedKind, Price, PriceList, Rules, Store, Wanted, bargains, gap,
    gather, load_prices, margin, now, price_curve, resales, trends, whole,
};

use crate::dashboard::Dashboard;
use crate::dossier::{grouped, section, slot};
use crate::needs::Span;
use crate::overlay::wake;
use crate::prices::{REFRESH, RETRY};
use crate::quest_card::search_field;
use crate::settings::{Settings, Watch};
use crate::state::{Load, Shared};
use crate::text::{mode_name, tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, RED};
use crate::widgets::{check, choice};

/// Lignes montrées par classement.
const MOST: usize = 30;
const ROW: f32 = 52.0;
/// Avec la courbe et l'alerte.
const TALL: f32 = 124.0;
const GAP: f32 = 24.0;
/// Sans hauteur fixe, les commandes d'une même ligne se décalent.
const LINE: f32 = 27.0;
/// Jours de la courbe.
const DAYS: u64 = 7;
const RUBLES: &str = "5449016a4bdc2d6f028b456f";
/// Dollars et euros : jamais au marché, le prix d'un marchand en tient lieu.
const MONEY: [&str; 2] = ["5696686a4bdc2da3298b456a", "569668774bdc2da2298b4568"];

type Curve = Vec<(u64, u64)>;

/// Prix de la page, dans `State`.
#[derive(Default)]
pub struct Market {
    /// Mode et langue de ce qui suit.
    of: Option<(GameMode, Lang)>,
    pub list: Option<Arc<PriceList>>,
    error: Option<String>,
    loading: bool,
    /// Prochain téléchargement.
    next: Option<Instant>,
    curves: HashMap<String, Load<Curve>>,
}

impl Market {
    /// Oublie les prix d'un autre mode : ils ne doivent jamais se mélanger.
    fn turn(&mut self, of: (GameMode, Lang)) {
        if self.of != Some(of) {
            *self = Self {
                of: Some(of),
                ..Self::default()
            };
        }
    }

    /// Prix reçus, par cette page ou par la fenêtre de prix.
    pub fn publish(&mut self, of: (GameMode, Lang), list: &Arc<PriceList>) {
        self.turn(of);
        if self.list.as_ref().is_some_and(|old| Arc::ptr_eq(old, list)) {
            return;
        }
        let wait = if list.stale { RETRY } else { REFRESH };
        self.next = Some(Instant::now() + wait);
        self.list = Some(Arc::clone(list));
        self.error = None;
        self.curves.clear();
    }

    fn fail(&mut self, error: String) {
        self.next = Some(Instant::now() + RETRY);
        self.error = Some(error);
    }
}

/// Objets suivis dont le prix est passé sous l'alerte.
fn alerts<'a>(settings: &'a Settings, items: &'a [Price]) -> impl Iterator<Item = &'a Price> {
    let mine = settings.watched.iter().filter(|w| w.mode == settings.mode);
    mine.filter_map(|w| find(items, &w.item).filter(|price| reached(w, price)))
}

fn reached(watch: &Watch, price: &Price) -> bool {
    let low = price.low;
    watch.below.is_some_and(|b| low.is_some_and(|low| low <= b))
}

/// La liste est triée par identifiant.
pub fn find<'a>(items: &'a [Price], id: &str) -> Option<&'a Price> {
    let at = items.binary_search_by(|p| p.id.as_str().cmp(id)).ok()?;
    items.get(at)
}

impl Shared {
    /// Télécharge les prix, quand c'est l'heure.
    fn load_market(&self, cache: PathBuf, repaint: impl FnOnce() + Send + 'static) {
        let of = {
            let mut state = self.lock();
            let of = (state.settings.mode, state.settings.lang);
            let market = &mut state.market;
            market.turn(of);
            if market.loading || market.next.is_some_and(|at| Instant::now() < at) {
                return;
            }
            market.loading = true;
            of
        };
        let shared = self.clone();
        std::thread::spawn(move || {
            let loaded = load_prices(&Client::default(), &Store::new(cache), of.0, of.1);
            let mut state = shared.lock();
            // Mode ou langue changés entre-temps : ces prix ne valent plus.
            if state.market.of == Some(of) {
                state.market.loading = false;
                match loaded {
                    Ok(list) => state.market.publish(of, &Arc::new(list)),
                    Err(error) => state.market.fail(error.to_string()),
                }
            }
            drop(state);
            repaint();
        });
    }

    /// Courbe d'un objet, demandée à la première fois.
    fn curve(&self, item: &str, repaint: impl FnOnce() + Send + 'static) -> Load<Curve> {
        let of = {
            let mut state = self.lock();
            if let Some(known) = state.market.curves.get(item) {
                return known.clone();
            }
            let loading = Load::Loading;
            state.market.curves.insert(item.to_owned(), loading);
            state.market.of
        };
        let (shared, item) = (self.clone(), item.to_owned());
        std::thread::spawn(move || {
            let mode = of.map(|of| of.0).unwrap_or_default();
            let curve = match price_curve(&Client::default(), mode, &item, DAYS) {
                Ok(curve) => Load::Ready(Arc::new(curve)),
                Err(error) => Load::Failed(error.to_string()),
            };
            let mut state = shared.lock();
            if state.market.of == of {
                state.market.curves.insert(item, curve);
            }
            drop(state);
            repaint();
        });
        Load::Loading
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Trends,
    Deals,
    Watched,
    Needs,
}

/// État de la page.
pub struct Page {
    tab: Tab,
    search: String,
    span: Span,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            tab: Tab::Trends,
            search: String::new(),
            span: Span::Next,
        }
    }
}

/// Une ligne : un objet, et ce qui compte dans son classement.
struct Row<'a> {
    price: &'a Price,
    /// À droite, en grand puis en petit.
    main: String,
    main_color: Color32,
    side: String,
    side_color: Color32,
    about: String,
}

struct Paint<'a> {
    settings: &'a Settings,
    lang: Lang,
    now: u64,
}

pub fn rubles(amount: u64) -> String {
    format!("{}\u{a0}₽", grouped(amount))
}

/// « +12 % ».
fn percent(value: f32) -> String {
    let sign = if value > 0.0 { "+" } else { "" };
    format!("{sign}{value:.0}\u{a0}%").replace('-', "−")
}

fn age(lang: Lang, at: u64, now: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    let (count, unit) = match minutes {
        0..60 => (minutes, "min"),
        60..2880 => (minutes / 60, "h"),
        _ => (minutes / 1440, tr(lang, "j", "d")),
    };
    match lang {
        Lang::Fr => format!("il y a {count} {unit}"),
        Lang::En => format!("{count} {unit} ago"),
    }
}

fn color(change: f32) -> Color32 {
    if change > 0.0 { GREEN } else { RED }
}

impl<'a> Paint<'a> {
    /// « moyenne 12 000 ₽, 40 offres, il y a 2 h ».
    fn about(&self, price: &Price, average: bool) -> String {
        let mut parts = Vec::new();
        if let Some(average) = price.average.filter(|_| average) {
            let text = tr(self.lang, "moyenne", "average");
            parts.push(format!("{text} {}", rubles(average)));
        }
        parts.push(match (self.lang, price.offers) {
            (Lang::Fr, n) => format!("{n} offre{}", if n > 1 { "s" } else { "" }),
            (Lang::En, n) => format!("{n} offer{}", if n == 1 { "" } else { "s" }),
        });
        parts.extend(price.scanned.map(|at| age(self.lang, at, self.now)));
        parts.join(", ")
    }

    /// Prix du moment et variation sur 48 heures.
    fn trend(&self, price: &'a Price) -> Row<'a> {
        let change = price.change.unwrap_or(0.0);
        let unsold = tr(self.lang, "pas au marché", "not on the market");
        Row {
            price,
            main: price.flea().map_or(unsold.to_owned(), rubles),
            main_color: if price.flea().is_some() {
                BRIGHT
            } else {
                MUTED
            },
            side: match price.change {
                Some(change) if price.flea().is_some() => percent(change),
                _ => String::new(),
            },
            side_color: color(change),
            about: match price.flea() {
                Some(_) => self.about(price, true),
                None => String::new(),
            },
        }
    }

    /// Acheté au marché, revendu à un marchand.
    fn resale(&self, price: &'a Price) -> Row<'a> {
        let payout = price.payout.as_ref();
        let trader = payout.map_or("", |p| trader_name(self.lang, &p.trader));
        let paid = payout.map_or(0, |p| p.rubles);
        let low = tr(self.lang, "au marché", "on the market");
        Row {
            price,
            main: format!("+{}", rubles(margin(price).unwrap_or(0))),
            main_color: GREEN,
            side: format!("{trader} {}", rubles(paid)),
            side_color: MUTED,
            about: format!(
                "{} {low}, {}",
                rubles(price.low.unwrap_or(0)),
                self.about(price, false)
            ),
        }
    }

    fn bargain(&self, price: &'a Price) -> Row<'a> {
        Row {
            side: percent(gap(price).unwrap_or(0.0) * 100.0),
            side_color: GREEN,
            ..self.trend(price)
        }
    }
}

/// Coût d'un besoin : l'objet le moins cher parmi ceux qui conviennent, et son prix à l'unité.
/// `None` si aucun ne se vend au marché.
fn unit<'a>(items: &'a [Price], wanted: &Wanted) -> Option<(&'a Price, u64)> {
    let all = wanted.need.ids.iter().filter_map(|id| find(items, id));
    all.filter_map(|item| {
        let price = match item.id.as_str() {
            RUBLES => Some(1),
            id if MONEY.contains(&id) => item.payout.as_ref().map(|p| p.rubles),
            // Moyenne : plusieurs exemplaires ne partent pas tous à l'offre la plus basse.
            _ => item.average.or(item.low),
        };
        Some((item, price?))
    })
    .min_by_key(|(_, price)| *price)
}

impl Dashboard {
    /// Nombre d'alertes, pour la barre du bas. Tient les prix à jour s'il y en a à surveiller.
    pub fn market_alerts(&self, ctx: &egui::Context) -> usize {
        let watching = {
            let state = self.shared.lock();
            let settings = &state.settings;
            let mut mine = settings.watched.iter().filter(|w| w.mode == settings.mode);
            !state.setting_up() && mine.any(|w| w.below.is_some())
        };
        if !watching {
            return 0;
        }
        self.refresh_market(ctx);
        let state = self.shared.lock();
        let list = state.market.list.as_ref();
        list.map_or(0, |list| alerts(&state.settings, &list.items).count())
    }

    pub(crate) fn refresh_market(&self, ctx: &egui::Context) {
        let done = ctx.clone();
        self.shared
            .load_market(self.cache.clone(), move || wake(&done));
        ctx.request_repaint_after(Duration::from_secs(60));
    }

    pub fn market(&mut self, ui: &mut egui::Ui) {
        self.refresh_market(ui.ctx());
        let (settings, list, error) = {
            let state = self.shared.lock();
            let market = &state.market;
            (
                state.settings.clone(),
                market.list.clone(),
                market.error.clone(),
            )
        };
        let lang = settings.lang;
        let Some(list) = list else {
            ui.centered_and_justified(|ui| match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(tr(lang, "Chargement des prix…", "Loading prices…")),
            });
            return;
        };
        let paint = Paint {
            settings: &settings,
            lang,
            now: now(),
        };
        let frame = Frame::new().inner_margin(Margin::symmetric(24, 16));
        frame.show(ui, |ui| {
            self.market_head(ui, &paint, &list);
            let words = self.market.search.trim().to_lowercase();
            let area = egui::ScrollArea::vertical().auto_shrink(false);
            let area = area.id_salt((self.market.tab as u8, words.is_empty()));
            area.show(ui, |ui| {
                if !words.is_empty() {
                    return self.market_found(ui, &paint, &list.items, &words);
                }
                match self.market.tab {
                    Tab::Trends => self.market_trends(ui, &paint, &list.items),
                    Tab::Deals => self.market_deals(ui, &paint, &list.items),
                    Tab::Watched => self.market_watched(ui, &paint, &list.items),
                    Tab::Needs => self.market_needs(ui, &paint, &list.items),
                }
            });
        });
    }

    fn market_head(&mut self, ui: &mut egui::Ui, paint: &Paint, list: &PriceList) {
        let (lang, settings) = (paint.lang, paint.settings);
        ui.horizontal(|ui| {
            ui.label(theme::title(tr(lang, "Marché", "Market"), 22.0));
            let mode = RichText::new(mode_name(settings.mode)).color(MUTED);
            ui.label(mode);
            if list.stale {
                ui.colored_label(
                    GOLD,
                    tr(lang, "Hors ligne : anciens prix", "Offline: old prices"),
                );
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(LINE);
            let hint = tr(lang, "Rechercher un objet", "Search an item");
            search_field(ui, &mut self.market.search, hint, 240.0);
            ui.add_space(12.0);
            let options = [
                (Tab::Trends, tr(lang, "Tendances", "Trends")),
                (Tab::Deals, tr(lang, "Bonnes affaires", "Deals")),
                (Tab::Watched, tr(lang, "Suivis", "Watched")),
                (Tab::Needs, tr(lang, "Coût des quêtes", "Quest costs")),
            ];
            if choice(ui, &mut self.market.tab, &options) {
                self.market.search.clear();
            }
        });
        if !matches!(self.market.tab, Tab::Trends | Tab::Deals) {
            return;
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(LINE);
            let (mut offers, mut price) = (settings.market_offers, settings.market_price);
            ui.label(RichText::new(tr(lang, "Offres, au moins", "Offers, at least")).color(MUTED));
            choice(
                ui,
                &mut offers,
                &[(5, "5"), (10, "10"), (20, "20"), (50, "50")],
            );
            ui.add_space(12.0);
            ui.label(
                RichText::new(tr(lang, "Prix moyen, au moins", "Average, at least")).color(MUTED),
            );
            let options = [
                (0, "0"),
                (10_000, "10\u{a0}000"),
                (50_000, "50\u{a0}000"),
                (200_000, "200\u{a0}000"),
            ];
            choice(ui, &mut price, &options);
            if (offers, price) != (settings.market_offers, settings.market_price) {
                let mut state = self.shared.lock();
                state.settings.market_offers = offers;
                state.settings.market_price = price;
                ui.ctx().request_repaint();
            }
        });
    }

    fn market_found(&mut self, ui: &mut egui::Ui, paint: &Paint, items: &[Price], words: &str) {
        let named = |p: &&Price| !p.preset && p.name.to_lowercase().contains(words);
        let mut found: Vec<_> = items.iter().filter(named).collect();
        // Ceux qui commencent par le texte cherché d'abord.
        found.sort_by_cached_key(|p| {
            let name = p.name.to_lowercase();
            (!name.starts_with(words), name)
        });
        found.truncate(MOST * 2);
        let rows: Vec<_> = found.into_iter().map(|p| paint.trend(p)).collect();
        let empty = tr(
            paint.lang,
            "Aucun objet de ce nom.",
            "No item by that name.",
        );
        ui.add_space(6.0);
        self.market_grid(ui, paint, &rows, empty);
    }

    fn market_trends(&mut self, ui: &mut egui::Ui, paint: &Paint, items: &[Price]) {
        let floor = floor(paint.settings);
        let rows = trends(items, floor, paint.now).map(|all| {
            let all = all.into_iter().take(MOST);
            all.map(|p| paint.trend(p)).collect()
        });
        let lang = paint.lang;
        let titles = [
            tr(lang, "En hausse sur 48 h", "Up over 48 h"),
            tr(lang, "En baisse sur 48 h", "Down over 48 h"),
        ];
        self.market_pair(ui, paint, titles, rows);
    }

    fn market_deals(&mut self, ui: &mut egui::Ui, paint: &Paint, items: &[Price]) {
        let lang = paint.lang;
        let text = tr(
            lang,
            "D'après le dernier relevé de chaque objet : l'offre peut être déjà partie.",
            "From each item's last survey: the offer may already be gone.",
        );
        ui.add_space(4.0);
        ui.label(RichText::new(text).color(MUTED));
        let floor = floor(paint.settings);
        let resold = resales(items, floor, paint.now).into_iter().take(MOST);
        let cheap = bargains(items, floor, paint.now).into_iter().take(MOST);
        let rows = [
            resold.map(|p| paint.resale(p)).collect(),
            cheap.map(|p| paint.bargain(p)).collect(),
        ];
        let titles = [
            tr(lang, "À revendre à un marchand", "Resell to a trader"),
            tr(lang, "Sous le prix moyen", "Below average"),
        ];
        self.market_pair(ui, paint, titles, rows);
    }

    /// Deux classements côte à côte, ou l'un sous l'autre s'il n'y a pas la place.
    fn market_pair(
        &mut self,
        ui: &mut egui::Ui,
        paint: &Paint,
        titles: [&str; 2],
        rows: [Vec<Row>; 2],
    ) {
        let empty = tr(
            paint.lang,
            "Rien avec ces minimums.",
            "Nothing with these minimums.",
        );
        let mut one = |ui: &mut egui::Ui, title: &str, rows: &[Row]| {
            section(ui, title);
            if rows.is_empty() {
                ui.label(RichText::new(empty).color(MUTED));
            }
            for row in rows {
                self.market_row(ui, paint, row, ROW);
            }
        };
        let width = ui.available_width() - 12.0;
        if width < 820.0 {
            for (title, rows) in titles.iter().zip(&rows) {
                one(ui, title, rows);
            }
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (title, rows) in titles.iter().zip(&rows) {
                let size = Vec2::new((width - GAP) / 2.0, 0.0);
                let layout = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.set_width(size.x);
                    one(ui, title, rows);
                });
            }
        });
    }

    fn market_watched(&mut self, ui: &mut egui::Ui, paint: &Paint, items: &[Price]) {
        let settings = paint.settings;
        let mine = settings.watched.iter().filter(|w| w.mode == settings.mode);
        let mut mine: Vec<_> = mine
            .filter_map(|w| Some((w, find(items, &w.item)?)))
            .collect();
        mine.sort_by_cached_key(|(_, p)| p.name.to_lowercase());
        ui.add_space(8.0);
        if mine.is_empty() {
            let text = tr(
                paint.lang,
                "Aucun objet suivi. L'étoile à droite d'un objet l'ajoute ici, avec sa courbe et \
                 une alerte de prix.",
                "No watched item. The star on the right of an item adds it here, with its curve \
                 and a price alert.",
            );
            ui.label(RichText::new(text).color(MUTED));
            return;
        }
        let (columns, side) = grid(ui);
        for line in mine.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (watch, price) in line {
                    let layout = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(Vec2::new(side, TALL), layout, |ui| {
                        ui.set_width(side);
                        self.watched_row(ui, paint, watch, price);
                    });
                }
            });
        }
    }

    fn watched_row(&mut self, ui: &mut egui::Ui, paint: &Paint, watch: &Watch, price: &Price) {
        let lang = paint.lang;
        let mut row = paint.trend(price);
        if reached(watch, price) {
            row.main_color = GOLD;
        }
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), TALL), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let place = UiBuilder::new().max_rect(rect).id_salt(&watch.item);
        let place = place.layout(egui::Layout::top_down(egui::Align::Min));
        let ui = &mut ui.new_child(place);
        ui.spacing_mut().item_spacing.y = 4.0;
        self.market_row(ui, paint, &row, ROW);
        let ctx = ui.ctx().clone();
        let curve = self.shared.curve(&watch.item, move || wake(&ctx));
        let (area, over) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
        paint_curve(ui, area, &over, paint, &curve);
        let mut below = watch.below;
        ui.horizontal(|ui| {
            let mut on = below.is_some();
            if check(ui, &mut on, tr(lang, "Alerte sous", "Alert below")).changed() {
                // Un peu sous le prix du moment : une alerte déjà atteinte ne sert à rien.
                let start = price.flea().map_or(10_000, |p| p * 9 / 10);
                below = on.then_some(start.max(1));
            }
            if let Some(limit) = &mut below {
                let speed = (*limit as f64 / 200.0).max(1.0);
                let field = egui::DragValue::new(limit)
                    .range(1..=999_999_999)
                    .speed(speed)
                    .custom_formatter(|value, _| rubles(value as u64))
                    .custom_parser(|text| {
                        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                        digits.parse().ok()
                    });
                ui.add(field);
            }
            if reached(watch, price) {
                ui.colored_label(GOLD, tr(lang, "Prix atteint", "Price reached"));
            }
        });
        if below != watch.below {
            self.shared.lock().settings.alert(&watch.item, below);
            wake(ui.ctx());
        }
    }

    fn market_needs(&mut self, ui: &mut egui::Ui, paint: &Paint, items: &[Price]) {
        let lang = paint.lang;
        let (data, profile) = {
            let state = self.shared.lock();
            (state.data.clone(), state.profile().clone())
        };
        let Some(data) = data else {
            ui.label(tr(lang, "Chargement des quêtes…", "Loading quests…"));
            return;
        };
        ui.add_space(8.0);
        let options = [
            (Span::Taken, tr(lang, "En cours", "In progress")),
            (Span::Next, tr(lang, "+ disponibles", "+ available")),
            (Span::All, tr(lang, "+ toutes à venir", "+ all upcoming")),
        ];
        choice(ui, &mut self.market.span, &options);
        let rules = Rules::new(&data.game.quests, &profile, now());
        let faction = profile.faction.as_deref();
        let quests = data.game.quests.iter().filter(|q| q.suits(faction));
        let quests: Vec<_> = quests
            .filter(|q| self.market.span.holds(rules.status(q)))
            .map(|q| whole(q, &rules))
            .collect();
        // Rien de déjà réuni, rien qui ne s'achète pas.
        let (mut total, mut raid, mut unsold) = (0, 0, 0);
        let mut rows = Vec::new();
        for wanted in gather(&quests, &profile) {
            let left = wanted.count.saturating_sub(profile.owned(&wanted.key()));
            if left == 0 || wanted.need.kind == NeedKind::Weapon {
                continue;
            }
            if wanted.need.raid {
                raid += 1;
                continue;
            }
            let Some((price, each)) = unit(items, &wanted) else {
                unsold += 1;
                continue;
            };
            let cost = each * u64::from(left);
            total += cost;
            let quest = wanted.quests.first().map_or("", |q| &q.name);
            let row = Row {
                price,
                main: rubles(cost),
                main_color: BRIGHT,
                side: match left {
                    1 => String::new(),
                    _ => format!("{} × {}", grouped(left.into()), rubles(each)),
                },
                side_color: MUTED,
                about: quest.to_owned(),
            };
            rows.push((cost, row));
        }
        rows.sort_by_key(|(cost, _)| std::cmp::Reverse(*cost));
        let rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(theme::title(rubles(total), 24.0));
            let text = tr(
                lang,
                "pour tout acheter, au prix moyen",
                "to buy it all, at average price",
            );
            ui.label(RichText::new(text).color(MUTED));
        });
        let text = match lang {
            Lang::Fr => format!(
                "Non comptés : {raid} à trouver en partie, {unsold} sans prix au marché, et les \
                 armes à utiliser. Ce qui est déjà réuni dans « Besoins » est retiré."
            ),
            Lang::En => format!(
                "Not counted: {raid} to find in raid, {unsold} not sold on the market, and \
                 weapons to use. What is already gathered in \"Needs\" is left out."
            ),
        };
        ui.label(RichText::new(text).color(MUTED));
        ui.add_space(6.0);
        self.market_grid(
            ui,
            paint,
            &rows,
            tr(lang, "Rien à acheter.", "Nothing to buy."),
        );
    }

    fn market_grid(&mut self, ui: &mut egui::Ui, paint: &Paint, rows: &[Row], empty: &str) {
        if rows.is_empty() {
            ui.label(RichText::new(empty).color(MUTED));
        }
        let (columns, side) = grid(ui);
        for line in rows.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for row in line {
                    let layout = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(Vec2::new(side, ROW), layout, |ui| {
                        ui.set_width(side);
                        self.market_row(ui, paint, row, ROW);
                    });
                }
            });
        }
    }

    fn market_row(&mut self, ui: &mut egui::Ui, paint: &Paint, row: &Row, height: f32) {
        let size = Vec2::new(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        // Hors de l'écran : ni dessin, ni icône à télécharger.
        if !ui.is_rect_visible(rect) {
            return;
        }
        let price = row.price;
        let star = Rect::from_center_size(
            rect.right_center() - Vec2::new(16.0, 0.0),
            Vec2::splat(28.0),
        );
        let star_hit = ui.interact(star, response.id.with("star"), Sense::click());
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(rect, 0.0, theme::RAISED);
        }
        painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, EDGE));
        let icon = Rect::from_min_size(rect.min + Vec2::new(4.0, 6.0), Vec2::splat(40.0));
        slot(painter, icon);
        if let Some(texture) = self.tiles.icon(&price.id) {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(texture, icon.shrink(2.0), uv, Color32::WHITE);
        }

        let right = star.left() - 8.0;
        let main = painter.layout_no_wrap(row.main.clone(), theme::heavy(16.0), row.main_color);
        let small = FontId::proportional(12.5);
        let side = painter.layout_no_wrap(row.side.clone(), small.clone(), row.side_color);
        let taken = main.size().x.max(side.size().x);
        let top = |size: f32| rect.top() + 16.0 - size / 2.0;
        let low = |size: f32| rect.top() + 36.0 - size / 2.0;
        let at = Pos2::new(right - main.size().x, top(main.size().y));
        painter.galley(at, main, row.main_color);
        let at = Pos2::new(right - side.size().x, low(side.size().y));
        painter.galley(at, side, row.side_color);

        let left = icon.right() + 10.0;
        let room = (right - taken - 12.0 - left).max(20.0);
        let line = |text: &str, font: FontId, color: Color32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            painter.layout_job(job)
        };
        let name = line(&price.name, FontId::proportional(15.0), BONE);
        let about = line(&row.about, small, MUTED);
        painter.galley(Pos2::new(left, top(name.size().y)), name, BONE);
        painter.galley(Pos2::new(left, low(about.size().y)), about, MUTED);

        let on = paint.settings.watches(&price.id);
        paint_star(painter, star.center(), on, star_hit.hovered());
        let lang = paint.lang;
        let hint = if on {
            tr(lang, "Ne plus suivre", "Stop watching")
        } else {
            tr(lang, "Suivre cet objet", "Watch this item")
        };
        let hand = egui::CursorIcon::PointingHand;
        if star_hit.on_hover_cursor(hand).on_hover_text(hint).clicked() {
            self.shared.lock().settings.toggle_watched(&price.id);
            wake(ui.ctx());
        } else if response
            .on_hover_cursor(hand)
            .on_hover_text(&price.name)
            .clicked()
        {
            self.shared.lock().open_item(&price.id);
            ui.ctx().request_repaint();
        }
    }
}

fn floor(settings: &Settings) -> Floor {
    Floor {
        offers: settings.market_offers,
        price: settings.market_price,
    }
}

/// Nombre de colonnes, et largeur d'une.
fn grid(ui: &egui::Ui) -> (usize, f32) {
    let width = ui.available_width() - 12.0;
    if width < 820.0 {
        (1, width)
    } else {
        (2, (width - GAP) / 2.0)
    }
}

/// Étoile à cinq branches : aucune de nos polices n'en a.
fn paint_star(painter: &egui::Painter, middle: Pos2, on: bool, hovered: bool) {
    let color = match (on, hovered) {
        (true, _) => GOLD,
        (_, true) => BRIGHT,
        _ => MUTED,
    };
    let points: Vec<_> = (0..10)
        .map(|i| {
            let radius = if i % 2 == 0 { 8.0 } else { 3.6 };
            let turn = (i as f32 / 10.0 - 0.25) * std::f32::consts::TAU;
            middle + Vec2::angled(turn) * radius
        })
        .collect();
    if on {
        // Une étoile n'est pas convexe : branche par branche, puis le milieu.
        for i in (0..10).step_by(2) {
            let arm = vec![points[(i + 9) % 10], points[i], points[i + 1]];
            painter.add(Shape::convex_polygon(arm, color, Stroke::NONE));
        }
        let heart = points.iter().skip(1).step_by(2).copied().collect();
        painter.add(Shape::convex_polygon(heart, color, Stroke::NONE));
    }
    painter.add(Shape::closed_line(points, Stroke::new(1.2, color)));
}

/// Prix moyen sur `DAYS` jours ; le point survolé donne son prix et son âge.
fn paint_curve(
    ui: &egui::Ui,
    rect: Rect,
    over: &egui::Response,
    paint: &Paint,
    curve: &Load<Curve>,
) {
    let painter = ui.painter();
    let small = FontId::proportional(12.0);
    let lang = paint.lang;
    let note = |text: &str| {
        painter.text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            text,
            small.clone(),
            MUTED,
        );
    };
    let points = match curve {
        Load::Loading => return note(tr(lang, "Chargement de la courbe…", "Loading the curve…")),
        Load::Failed(_) => return note(tr(lang, "Courbe indisponible", "Curve unavailable")),
        Load::Ready(points) if points.len() < 2 => {
            return note(tr(lang, "Pas assez de relevés", "Not enough data"));
        }
        Load::Ready(points) => points,
    };
    let prices = points.iter().map(|p| p.1);
    let (min, max) = (prices.clone().min().unwrap_or(0), prices.max().unwrap_or(0));
    let label = format!("{} – {}", rubles(min), rubles(max));
    let days = match lang {
        Lang::Fr => format!("{DAYS} jours"),
        Lang::En => format!("{DAYS} days"),
    };
    let text = painter.layout_no_wrap(format!("{days}\n{label}"), small.clone(), MUTED);
    let area = Rect::from_min_max(
        rect.min + Vec2::new(4.0, 3.0),
        Pos2::new(rect.right() - text.size().x - 14.0, rect.bottom() - 3.0),
    );
    painter.galley(Pos2::new(area.right() + 10.0, rect.top()), text, MUTED);
    let (first, last) = (points[0].0, points[points.len() - 1].0);
    let span = (last - first).max(1) as f32;
    let height = (max - min).max(1) as f32;
    let place = |&(at, price): &(u64, u64)| {
        let x = (at - first) as f32 / span;
        let y = if max == min {
            0.5
        } else {
            (price - min) as f32 / height
        };
        Pos2::new(
            area.left() + x * area.width(),
            area.bottom() - y * area.height(),
        )
    };
    let line: Vec<_> = points.iter().map(place).collect();
    painter.add(Shape::line(line, Stroke::new(1.5, theme::CYAN)));
    let Some(mouse) = over.hover_pos().filter(|p| p.x <= area.right() + 4.0) else {
        return;
    };
    let near = |p: &&(u64, u64)| ((place(p).x - mouse.x).abs() * 10.0) as i64;
    if let Some(point) = points.iter().min_by_key(near) {
        painter.circle_filled(place(point), 3.0, BRIGHT);
        let text = format!("{}, {}", rubles(point.1), age(lang, point.0, paint.now));
        over.clone().on_hover_text_at_pointer(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(stale: bool) -> Arc<PriceList> {
        Arc::new(PriceList {
            items: Vec::new(),
            stale,
        })
    }

    #[test]
    fn prices_of_another_mode_are_forgotten() {
        let (pvp, pve) = ((GameMode::Regular, Lang::Fr), (GameMode::Pve, Lang::Fr));
        let mut market = Market::default();
        market.publish(pvp, &list(false));
        market.curves.insert("a".into(), Load::Loading);
        market.turn(pvp);
        assert!(market.list.is_some() && market.curves.len() == 1);
        market.turn(pve);
        assert!(market.list.is_none() && market.curves.is_empty() && market.next.is_none());
    }

    #[test]
    fn a_failure_keeps_the_prices() {
        let of = (GameMode::Regular, Lang::Fr);
        let mut market = Market::default();
        market.publish(of, &list(false));
        market.fail("x".into());
        assert!(market.list.is_some() && market.error.is_some());
        market.publish(of, &list(true));
        assert!(market.error.is_none());
    }

    #[test]
    fn words() {
        assert_eq!(percent(12.4), "+12\u{a0}%");
        assert_eq!(percent(-30.0), "−30\u{a0}%");
        assert_eq!(age(Lang::Fr, 0, 5 * 60_000), "il y a 5 min");
        assert_eq!(age(Lang::En, 0, 3 * 3_600_000), "3 h ago");
        assert_eq!(age(Lang::Fr, 0, 72 * 3_600_000), "il y a 3 j");
    }
}
