//! Page « Cultistes » : recettes spéciales du cercle, et sacrifices de 14 heures les moins chers.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Stroke, Vec2,
};
use tmo_core::{
    AMULET, Catalog, Client, Good, Item, LONG, Lang, Offering, PLACES, Price, PriceList, QUESTS,
    Ritual, Rules, Status, Store, combos, now, rituals,
};

use crate::dashboard::{Dashboard, View, line};
use crate::dossier::column;
use crate::market::{find, rubles};
use crate::overlay::wake;
use crate::quest_card::{Mark, search_field, state_box};
use crate::state::Load;
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED};
use crate::widgets::{check, choice, cross, roman};

/// Combinaisons proposées.
const MOST: usize = 6;
/// Offres au marché en dessous desquelles un prix ne veut rien dire, et âge d'un relevé.
const OFFERS: u32 = 5;
const FRESH: u64 = 48 * 3_600_000;
/// Largeur à partir de laquelle recettes et sacrifices tiennent côte à côte.
const BOTH: f32 = 960.0;
const SIDE: f32 = 410.0;
const ROW: f32 = 62.0;
const ICON: f32 = 42.0;

/// Où acheter un objet : un marchand et son niveau, ou le marché.
type Shop = Option<(String, u32)>;

/// Objet d'un sacrifice : identifiant, nombre, prix à l'unité, vendeur.
struct Part {
    id: String,
    count: u32,
    cost: u64,
    shop: Shop,
}

struct Sacrifice {
    parts: Vec<Part>,
    value: u64,
    cost: u64,
}

/// État de la page.
pub struct Page {
    search: String,
    gainful: bool,
    hide_done: bool,
    /// Vise les 400 000 ₽ des objets de quête.
    quests: bool,
    amulet: bool,
    /// Objets écartés du calcul par l'utilisateur.
    left_out: BTreeSet<String>,
    /// Onglet des sacrifices, quand tout ne tient pas côte à côte.
    offers: bool,
    /// Dernier calcul, et de quoi savoir s'il vaut encore.
    found: Option<(u64, Arc<Vec<Sacrifice>>)>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            search: String::new(),
            gainful: false,
            hide_done: false,
            quests: false,
            amulet: false,
            left_out: BTreeSet::new(),
            offers: true,
            found: None,
        }
    }
}

/// Prix d'un exemplaire au marché : celui de plusieurs achats, pas de la seule offre la plus basse.
fn flea(price: &Price, now: u64) -> Option<u64> {
    let fresh = price.scanned.is_some_and(|at| at + FRESH >= now);
    let sold = !price.no_flea && price.offers >= OFFERS && fresh;
    price.average.max(price.low).filter(|_| sold)
}

/// Façon la moins chère d'acheter cet objet maintenant.
fn cheapest(view: &View, prices: &PriceList, item: &Item, now: u64) -> Option<(u64, Shop)> {
    let done = |quest: &Option<String>| {
        quest.as_ref().is_none_or(|id| {
            let quest = view.data.game.quest(id);
            quest.is_some_and(|q| view.rules.status(q) == Status::Done)
        })
    };
    let sales = item.sales.iter().filter(|sale| {
        let enough = sale.limit.is_none_or(|n| n as usize >= PLACES);
        enough && view.profile.trader(&sale.trader).level >= sale.level && done(&sale.quest)
    });
    let sales = sales.map(|sale| (sale.price, Some((sale.trader.clone(), sale.level))));
    let market = find(&prices.items, &item.id).and_then(|price| flea(price, now));
    let market = market.filter(|_| view.profile.level >= item.flea_level);
    sales
        .chain(market.map(|price| (price, None)))
        .filter(|(price, _)| *price > 0)
        .min_by_key(|(price, _)| *price)
}

fn known<'c>(catalog: &'c Catalog, offering: &Offering) -> Option<&'c Item> {
    let item = catalog.page_item(&offering.name);
    item.or_else(|| catalog.page_item(&offering.page))
}

/// Nom français, sauf si le wiki en précise la version.
fn label(catalog: &Catalog, offering: &Offering) -> String {
    match known(catalog, offering) {
        Some(item) if offering.name == offering.page => item.name.clone(),
        _ if offering.name != offering.page => offering.name.clone(),
        _ => offering.page.clone(),
    }
}

/// Ce que valent des objets : au marché, sinon chez un marchand. Aucune valeur s'il en manque un.
fn worth(catalog: &Catalog, prices: &PriceList, all: &[Offering]) -> Option<u64> {
    let one = |offering: &Offering| {
        let price = find(&prices.items, &known(catalog, offering)?.id)?;
        let each = price.average.or(price.low);
        let each = each.or(price.payout.as_ref().map(|p| p.rubles))?;
        Some(each * u64::from(offering.count))
    };
    all.iter().map(one).sum()
}

impl Dashboard {
    pub fn cultists(&mut self, ui: &mut egui::Ui) {
        self.refresh_market(ui.ctx());
        let (settings, data, profile, prices, catalog, recipes, error) = {
            let state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.market.list.clone(),
                state.catalog.clone(),
                state.rituals.clone(),
                state.data_error.clone(),
            )
        };
        let lang = settings.lang;
        let Some(data) = data else {
            let text = tr(lang, "Chargement des données…", "Loading data…");
            ui.centered_and_justified(|ui| match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(text),
            });
            return;
        };
        let catalog = match catalog {
            Some(Load::Ready(catalog)) => Some(catalog),
            Some(_) => None,
            None => {
                let ctx = ui.ctx().clone();
                let done = move || wake(&ctx);
                self.shared.load_catalog(&data, self.cache.clone(), done);
                None
            }
        };
        if recipes.is_none() {
            self.load_rituals(ui.ctx());
        }
        let (Some(catalog), Some(prices)) = (catalog, prices) else {
            let text = tr(
                lang,
                "Chargement des objets et des prix…",
                "Loading items and prices…",
            );
            ui.centered_and_justified(|ui| ui.label(text));
            return;
        };
        let rules = Rules::new(&data.game.quests, &profile, now());
        let view = View {
            settings: &settings,
            data: &data,
            profile: &profile,
            rules: &rules,
        };
        let recipes = recipes.unwrap_or(Load::Loading);
        let frame = Frame::new().inner_margin(Margin::symmetric(24, 16));
        frame.show(ui, |ui| {
            let width = ui.available_width();
            if width >= BOTH {
                let size = Vec2::new(width, ui.available_height());
                let layout = Layout::left_to_right(Align::Min);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    column(ui, width - SIDE - 28.0, |ui| {
                        self.recipes(ui, &view, &catalog, &prices, &recipes);
                    });
                    ui.add_space(28.0);
                    column(ui, SIDE, |ui| {
                        self.sacrifices(ui, &view, &catalog, &prices, &recipes);
                    });
                });
                return;
            }
            let tabs = [
                (true, tr(lang, "Sacrifice de 14 h", "14 h sacrifice")),
                (false, tr(lang, "Recettes spéciales", "Special recipes")),
            ];
            choice(ui, &mut self.circle.offers, &tabs);
            ui.add_space(6.0);
            if self.circle.offers {
                self.sacrifices(ui, &view, &catalog, &prices, &recipes);
            } else {
                self.recipes(ui, &view, &catalog, &prices, &recipes);
            }
        });
    }

    fn load_rituals(&self, ctx: &egui::Context) {
        self.shared.lock().rituals = Some(Load::Loading);
        let (shared, cache, ctx) = (self.shared.clone(), self.cache.clone(), ctx.clone());
        std::thread::spawn(move || {
            let loaded = match rituals(&Client::default(), &Store::new(cache)) {
                Ok(all) => Load::Ready(Arc::new(all)),
                Err(error) => Load::Failed(error.to_string()),
            };
            shared.lock().rituals = Some(loaded);
            wake(&ctx);
        });
    }

    fn recipes(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        prices: &PriceList,
        recipes: &Load<Vec<Ritual>>,
    ) {
        let lang = view.settings.lang;
        let title = tr(lang, "Recettes spéciales", "Special recipes");
        ui.label(theme::title(title, 22.0));
        let about = tr(
            lang,
            "Chaque recette ne marche qu'une fois, sauf celles à refaire. N'y ajouter aucun autre \
             objet.",
            "Each recipe works only once, except repeatable ones. Add no other item to it.",
        );
        ui.add(egui::Label::new(RichText::new(about).color(MUTED)).wrap());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let hint = tr(lang, "Objet donné ou reçu", "Item given or received");
            search_field(ui, &mut self.circle.search, hint, 210.0);
            ui.add_space(10.0);
            let text = tr(lang, "Rentables d'abord", "Most profitable first");
            check(ui, &mut self.circle.gainful, text);
            ui.add_space(10.0);
            let text = tr(lang, "Masquer les faites", "Hide done ones");
            check(ui, &mut self.circle.hide_done, text);
        });
        ui.add_space(6.0);
        let all = match recipes {
            Load::Ready(all) => all,
            Load::Loading => {
                ui.label(tr(lang, "Lecture du wiki…", "Reading the wiki…"));
                return;
            }
            Load::Failed(_) => {
                ui.label(tr(lang, "Wiki injoignable.", "Wiki unreachable."));
                if ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                    self.shared.lock().rituals = None;
                    ui.ctx().request_repaint();
                }
                return;
            }
        };
        let words = self.circle.search.trim().to_lowercase();
        let named = |ritual: &Ritual| {
            let mut all = ritual.gives.iter().chain(&ritual.gets);
            all.any(|o| {
                o.name.to_lowercase().contains(&words)
                    || label(catalog, o).to_lowercase().contains(&words)
            })
        };
        let done = |ritual: &Ritual| !ritual.repeat && view.profile.rituals.contains(&ritual.key());
        let mut shown: Vec<_> = all
            .iter()
            .filter(|r| words.is_empty() || named(r))
            .filter(|r| !self.circle.hide_done || !done(r))
            .map(|ritual| {
                let cost = worth(catalog, prices, &ritual.gives);
                let gain = worth(catalog, prices, &ritual.gets).filter(|_| !ritual.any);
                let gain = gain.filter(|_| !ritual.gets.is_empty());
                (ritual, cost, gain, done(ritual))
            })
            .collect();
        let gainful = self.circle.gainful;
        shown.sort_by_key(|(_, cost, gain, done)| {
            let profit = cost.zip(*gain).map(|(cost, gain)| {
                i64::try_from(gain).unwrap_or(0) - i64::try_from(cost).unwrap_or(0)
            });
            let profit = profit.filter(|_| gainful).unwrap_or(i64::MIN);
            (*done, std::cmp::Reverse(profit))
        });
        if shown.is_empty() {
            let text = tr(lang, "Aucune recette.", "No recipe.");
            ui.label(RichText::new(text).color(MUTED));
        }
        egui::ScrollArea::vertical()
            .id_salt("rituals")
            .auto_shrink(false)
            .show_rows(ui, ROW, shown.len(), |ui, range| {
                for (ritual, cost, gain, done) in &shown[range] {
                    self.recipe(ui, lang, catalog, ritual, (*cost, *gain), *done);
                }
            });
    }

    fn recipe(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        ritual: &Ritual,
        (cost, gain): (Option<u64>, Option<u64>),
        done: bool,
    ) {
        const MIDDLE: f32 = 92.0;
        const BOX: f32 = 30.0;
        // `show_rows` compte l'espace entre les lignes à part.
        let size = Vec2::new(ui.available_width() - 10.0, ROW);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let edge = Stroke::new(1.0, theme::EDGE);
        ui.painter().hline(rect.x_range(), rect.bottom(), edge);
        let spot = Rect::from_center_size(
            Pos2::new(rect.left() + 9.0, rect.center().y),
            Vec2::splat(18.0),
        );
        if ritual.repeat {
            let hint = tr(lang, "À refaire autant que voulu", "Repeatable");
            paint_loop(ui.painter(), spot.center(), MUTED);
            let id = ui.scope_id().with(("repeat", ritual.key()));
            ui.interact(spot, id, Sense::hover()).on_hover_text(hint);
        } else {
            let mark = if done { Mark::Done } else { Mark::Todo };
            let hint = if done {
                tr(lang, "Remettre à faire", "Put back to do")
            } else {
                tr(lang, "Marquer comme faite", "Mark as done")
            };
            let builder = egui::UiBuilder::new().max_rect(spot).id_salt(ritual.key());
            // Enfant à part : une zone ordinaire remonterait la ligne suivante.
            let mut child = ui.new_child(builder);
            let clicked = state_box(&mut child, mark).on_hover_text(hint).clicked();
            if clicked {
                let mut state = self.shared.lock();
                let mode = state.settings.mode;
                let known = &mut state.profiles.edit(mode).rituals;
                let key = ritual.key();
                if !known.remove(&key) {
                    known.insert(key);
                }
                drop(state);
                wake(ui.ctx());
            }
        }
        let half = (rect.width() - BOX - MIDDLE) / 2.0;
        let left = Rect::from_min_size(
            rect.min + Vec2::new(BOX, 0.0),
            Vec2::new(half, rect.height()),
        );
        let right = left.translate(Vec2::new(half + MIDDLE, 0.0));
        let ink = if done { MUTED } else { BONE };
        self.offerings(ui, catalog, left, &ritual.gives, (ink, ""), cost);
        let note = match (ritual.any, lang) {
            _ if !ritual.note.is_empty() => ritual.note.as_str(),
            (true, _) => tr(lang, "Au hasard parmi", "At random among"),
            _ => "",
        };
        self.offerings(ui, catalog, right, &ritual.gets, (ink, note), gain);
        let middle = Pos2::new(left.right() + MIDDLE / 2.0, rect.center().y);
        let painter = ui.painter();
        let font = FontId::proportional(12.5);
        let above = middle - Vec2::new(0.0, 6.0);
        painter.text(above, Align2::CENTER_BOTTOM, &ritual.time, font, MUTED);
        let stroke = Stroke::new(1.5, MUTED);
        let tip = middle + Vec2::new(24.0, 4.0);
        painter.line_segment([middle + Vec2::new(-24.0, 4.0), tip], stroke);
        for y in [-4.0, 4.0] {
            painter.line_segment([tip, tip + Vec2::new(-5.0, y)], stroke);
        }
    }

    /// Un côté d'une recette : icônes, puis nom et prix si la place reste.
    fn offerings(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &Catalog,
        area: Rect,
        all: &[Offering],
        (ink, note): (Color32, &str),
        price: Option<u64>,
    ) {
        let step = ICON + 4.0;
        // Trop étroit : les icônes se serrent.
        let step = step.min((area.width() - ICON) / (all.len().max(2) - 1) as f32);
        for (i, offering) in all.iter().enumerate() {
            let at = Pos2::new(area.left() + step * i as f32, area.center().y - ICON / 2.0);
            let rect = Rect::from_min_size(at, Vec2::splat(ICON));
            let item = known(catalog, offering);
            self.circle_icon(ui, rect, item.map(|i| i.id.as_str()), offering.count);
            let id = ui.scope_id().with(("offering", at.x as i32, at.y as i32));
            let hint = match offering.count {
                1 => label(catalog, offering),
                n => format!("{n} × {}", label(catalog, offering)),
            };
            let response = ui.interact(rect, id, Sense::click()).on_hover_text(hint);
            if let Some(item) = item
                && response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
            {
                self.shared.lock().open_item(&item.id);
                ui.ctx().request_repaint();
            }
        }
        let icons = if all.is_empty() {
            0.0
        } else {
            step * (all.len() - 1) as f32 + ICON + 10.0
        };
        let left = area.left() + icons;
        let room = area.right() - left;
        if room < 60.0 {
            return;
        }
        let text = match all {
            _ if !note.is_empty() => note.to_owned(),
            [one] => label(catalog, one),
            many => {
                let names = many.iter().map(|o| label(catalog, o));
                names.collect::<Vec<_>>().join(" + ")
            }
        };
        let mut job =
            egui::text::LayoutJob::simple(text, FontId::proportional(14.0), ink, room - 4.0);
        job.wrap.max_rows = if price.is_some() { 2 } else { 3 };
        let name = ui.painter().layout_job(job);
        let under = if price.is_some() { 16.0 } else { 0.0 };
        let top = area.center().y - (name.size().y + under) / 2.0;
        let low = top + name.size().y;
        ui.painter().galley(Pos2::new(left, top), name, ink);
        if let Some(price) = price {
            let at = Pos2::new(left, low);
            line(ui.painter(), at, &rubles(price), 12.5, MUTED, room);
        }
    }

    fn circle_icon(&mut self, ui: &egui::Ui, rect: Rect, item: Option<&str>, count: u32) {
        match item {
            Some(id) => self.item_icon(ui.painter(), rect, id),
            None => {
                crate::dossier::slot(ui.painter(), rect);
                let font = theme::heavy(18.0);
                ui.painter()
                    .text(rect.center(), Align2::CENTER_CENTER, "?", font, MUTED);
            }
        }
        if count > 1 {
            let text = format!("×{count}");
            let font = theme::heavy(13.0);
            let galley = ui.painter().layout_no_wrap(text, font, BRIGHT);
            let size = galley.size() + Vec2::new(6.0, 0.0);
            let plate = Rect::from_min_max(rect.max - size, rect.max).translate(Vec2::splat(-1.0));
            ui.painter()
                .rect_filled(plate, 0.0, Color32::from_black_alpha(200));
            let at = plate.min + Vec2::new(3.0, 0.0);
            ui.painter().galley(at, galley, BRIGHT);
        }
    }

    fn sacrifices(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        prices: &PriceList,
        recipes: &Load<Vec<Ritual>>,
    ) {
        let lang = view.settings.lang;
        let title = tr(lang, "Sacrifice de 14 h", "14 h sacrifice");
        ui.label(theme::title(title, 22.0));
        ui.horizontal_wrapped(|ui| {
            let goals = [
                (false, tr(lang, "Le moins cher", "Cheapest")),
                (true, tr(lang, "Objets de quête", "Quest items")),
            ];
            choice(ui, &mut self.circle.quests, &goals);
            ui.add_space(8.0);
            let text = tr(lang, "Amulette sacrée", "Sacred Amulet");
            check(ui, &mut self.circle.amulet, text);
        });
        let asked = if self.circle.quests { QUESTS } else { LONG };
        let about = match (self.circle.quests, lang) {
            (false, Lang::Fr) => format!(
                "À partir de {} de valeur : 14 heures, et plus de chances d'objets rares.",
                rubles(asked)
            ),
            (false, Lang::En) => format!(
                "From {} of value: 14 hours, and better chances of rare items.",
                rubles(asked)
            ),
            (true, Lang::Fr) => format!(
                "À partir de {} de valeur : une chance sur quatre de recevoir en 6 heures des \
                 objets demandés par les quêtes en cours et la planque. Sinon, 14 heures.",
                rubles(asked)
            ),
            (true, Lang::En) => format!(
                "From {} of value: one chance in four to get, in 6 hours, items needed by active \
                 quests and the hideout. Otherwise, 14 hours.",
                rubles(asked)
            ),
        };
        ui.add(egui::Label::new(RichText::new(about).color(MUTED)).wrap());
        ui.add_space(6.0);
        let special: Vec<BTreeMap<String, u32>> = match recipes {
            Load::Ready(all) => all.iter().map(|r| content(catalog, r)).collect(),
            _ => Vec::new(),
        };
        // L'amulette multiplie la valeur : il en faut d'autant moins.
        let target = if self.circle.amulet {
            (asked * 100).div_ceil(100 + AMULET)
        } else {
            asked
        };
        let found = self.search_sacrifices(view, catalog, prices, &special, target);
        let mut out = None;
        egui::ScrollArea::vertical()
            .id_salt("sacrifices")
            .auto_shrink(false)
            .show(ui, |ui| {
                for sacrifice in found.iter() {
                    let sure = self.circle.amulet || self.circle.quests;
                    let lucky = !sure && sacrifice.value >= QUESTS;
                    self.sacrifice(ui, lang, catalog, sacrifice, lucky, &mut out);
                }
                if found.is_empty() {
                    let text = tr(
                        lang,
                        "Aucune combinaison avec les objets en vente au niveau actuel.",
                        "No combination with the items on sale at the current level.",
                    );
                    ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
                }
                let count = self.circle.left_out.len();
                if count > 0 {
                    let text = match (count, lang) {
                        (1, Lang::Fr) => "Remettre l'objet écarté".to_owned(),
                        (n, Lang::Fr) => format!("Remettre les {n} objets écartés"),
                        (1, Lang::En) => "Bring back the removed item".to_owned(),
                        (n, Lang::En) => format!("Bring back the {n} removed items"),
                    };
                    if ui.button(text).clicked() {
                        self.circle.left_out.clear();
                        ui.ctx().request_repaint();
                    }
                }
                ui.add_space(6.0);
                let about = tr(
                    lang,
                    "Prix moyens du marché, ou d'un marchand au niveau atteint. Le cercle compte la \
                     valeur de base des objets, pas leur prix. Sans armes, protections ni \
                     munitions, dont la valeur dépend de l'état ou des pièces.",
                    "Average market prices, or those of a trader at the level reached. The circle \
                     counts the base value of items, not their price. Without weapons, armor or \
                     ammo, whose value depends on condition or parts.",
                );
                let about = RichText::new(about).size(12.5).color(MUTED);
                ui.add(egui::Label::new(about).wrap());
            });
        if let Some(id) = out {
            self.circle.left_out.insert(id);
            ui.ctx().request_repaint();
        }
    }

    /// Le calcul ne se refait que si les prix, le niveau ou les choix ont changé.
    fn search_sacrifices(
        &mut self,
        view: &View,
        catalog: &Catalog,
        prices: &PriceList,
        special: &[BTreeMap<String, u32>],
        target: u64,
    ) -> Arc<Vec<Sacrifice>> {
        let now = now();
        let mut shops = BTreeMap::new();
        let mut goods = Vec::new();
        for item in &catalog.items {
            // Moins cher que cinq fois rien : hors de portée de la cible.
            let small = item.base < target / 40;
            if small || !item.whole || self.circle.left_out.contains(&item.id) {
                continue;
            }
            if let Some((cost, shop)) = cheapest(view, prices, item, now) {
                goods.push(Good {
                    id: item.id.clone(),
                    value: item.base,
                    cost,
                });
                shops.insert(item.id.clone(), shop);
            }
        }
        let mut hasher = DefaultHasher::new();
        (&goods, special, target).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((old, found)) = &self.circle.found
            && *old == key
        {
            return Arc::clone(found);
        }
        let found = combos(&goods, target, special, MOST);
        let found = found.into_iter().map(|combo| {
            let sum = |of: fn(&Good) -> u64| combo.iter().map(|(g, n)| of(g) * u64::from(*n)).sum();
            Sacrifice {
                value: sum(|g| g.value),
                cost: sum(|g| g.cost),
                parts: combo
                    .iter()
                    .map(|(good, count)| Part {
                        id: good.id.clone(),
                        count: *count,
                        cost: good.cost,
                        shop: shops.get(&good.id).cloned().flatten(),
                    })
                    .collect(),
            }
        });
        let mut found: Vec<_> = found.collect();
        found.sort_by_key(|s| s.cost);
        let found = Arc::new(found);
        self.circle.found = Some((key, Arc::clone(&found)));
        found
    }

    fn sacrifice(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        sacrifice: &Sacrifice,
        lucky: bool,
        out: &mut Option<String>,
    ) {
        let frame = Frame::new()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0, theme::EDGE))
            .inner_margin(Margin::symmetric(14, 10));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.label(theme::title(rubles(sacrifice.cost), 19.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = if self.circle.amulet {
                        let value = rubles(sacrifice.value * (100 + AMULET) / 100);
                        match lang {
                            Lang::Fr => format!("valeur {value} avec l'amulette"),
                            Lang::En => format!("value {value} with the amulet"),
                        }
                    } else {
                        let value = tr(lang, "valeur", "value");
                        format!("{value} {}", rubles(sacrifice.value))
                    };
                    let ink = if lucky { GREEN } else { MUTED };
                    let shown = ui.label(RichText::new(text).size(13.0).color(ink));
                    if lucky {
                        shown.on_hover_text(tr(
                            lang,
                            "Assez pour une chance sur quatre d'objets de quête en 6 heures",
                            "Enough for one chance in four of quest items in 6 hours",
                        ));
                    }
                });
            });
            for part in &sacrifice.parts {
                self.sacrifice_part(ui, lang, catalog, part, out);
            }
        });
        ui.add_space(8.0);
    }

    fn sacrifice_part(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        part: &Part,
        out: &mut Option<String>,
    ) {
        let Some(item) = catalog.item(&part.id) else {
            return;
        };
        ui.horizontal(|ui| {
            let size = Vec2::new(ui.available_width() - 38.0, 42.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, theme::RAISED);
            }
            let icon = Rect::from_min_size(rect.min + Vec2::splat(1.0), Vec2::splat(40.0));
            self.circle_icon(ui, icon, Some(&part.id), part.count);
            let left = icon.right() + 10.0;
            let width = rect.right() - left - 4.0;
            let at = Pos2::new(left, rect.top() + 3.0);
            line(ui.painter(), at, &item.name, 14.5, BONE, width);
            let shop = match &part.shop {
                Some((trader, level)) => {
                    format!("{} {}", trader_name(lang, trader), roman(*level))
                }
                None => tr(lang, "Marché", "Flea market").to_owned(),
            };
            let each = if part.count > 1 {
                tr(lang, " pièce", " each")
            } else {
                ""
            };
            let text = format!("{shop}, {}{each}", rubles(part.cost));
            let at = Pos2::new(left, rect.top() + 22.0);
            line(ui.painter(), at, &text, 12.5, MUTED, width);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.on_hover_text(item.name.as_str()).clicked() {
                self.shared.lock().open_item(&part.id);
                ui.ctx().request_repaint();
            }
            let hint = tr(
                lang,
                "Écarter cet objet et proposer autre chose",
                "Remove this item and suggest something else",
            );
            if cross(ui).on_hover_text(hint).clicked() {
                *out = Some(part.id.clone());
            }
        });
    }
}

/// Contenu exact d'une recette, par identifiant.
fn content(catalog: &Catalog, ritual: &Ritual) -> BTreeMap<String, u32> {
    let gives = ritual.gives.iter();
    gives
        .filter_map(|o| Some((known(catalog, o)?.id.clone(), o.count)))
        .collect()
}

/// Flèche en boucle : à refaire autant que voulu.
fn paint_loop(painter: &egui::Painter, middle: Pos2, color: Color32) {
    let at = |turn: f32| middle + Vec2::angled(turn) * 6.5;
    let points = (0..=20).map(|i| at(i as f32 / 20.0 * 5.0)).collect();
    let stroke = Stroke::new(1.5, color);
    painter.add(egui::Shape::line(points, stroke));
    let tip = at(5.0);
    painter.line_segment([tip, tip + Vec2::new(-5.0, 0.5)], stroke);
    painter.line_segment([tip, tip + Vec2::new(0.5, -5.0)], stroke);
}
