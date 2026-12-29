//! Petite fenêtre par-dessus le jeu : le prix de l'objet inspecté (`prices.rs`). Elle existe
//! tant que l'option est active, cachée quand il n'y a rien à montrer : la créer et la détruire à
//! chaque objet la faisait surgir et clignoter.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::{
    self, Align, Color32, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use tmo_core::{GameMode, Lang, Payout, Price, PriceRange};

use crate::dossier::grouped;
use crate::platform;
use crate::prices::{Card, Prices};
use crate::quest_card::paint_trader;
use crate::settings::Settings;
use crate::state::Shared;
use crate::text::{mode_name, tr, trader_name};
use crate::theme::{self, BLACK, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, PANEL, RAISED};
use crate::tiles::Tiles;
use crate::widgets::cross;

pub const TITLE: &str = "Tarkov Raidbook - prix";
/// Hors des écrans : sa première image, vide, y est dessinée avant de la cacher.
const AWAY: Pos2 = Pos2::new(-32_000.0, -32_000.0);
const WIDTH: f32 = 350.0;
/// Marge intérieure.
const SIDE: f32 = 12.0;
/// Le jeu montre des roubles à côté des prix du marché.
const RUBLES: &str = "5449016a4bdc2d6f028b456f";

pub fn id() -> ViewportId {
    ViewportId::from_hash_of("prices")
}

pub fn wake(ctx: &egui::Context) {
    ctx.request_repaint_of(id());
}

/// Au premier affichage, à gauche au-dessus du menu du jeu : rien d'utile n'y est caché.
fn default_place(prices: &Prices, pixels_per_point: f32) -> Pos2 {
    let [left, top, width, height] = prices.area.unwrap_or([0, 0, 1920, 1080]).map(|v| v as f32);
    Pos2::new(left + width * 0.015, top + height * 0.7) / pixels_per_point
}

#[derive(Default)]
struct Inside {
    /// Créées à la première ouverture.
    tiles: Option<Tiles>,
    /// La fenêtre est créée, et a dessiné une image vide.
    ready: bool,
    shown: bool,
    /// Images dessinées depuis qu'elle est montrée.
    frames: u32,
    size: Vec2,
    /// La taille convient au contenu. Avant, rien n'est dessiné.
    fitted: bool,
    /// Où la souris la tient, pendant un déplacement.
    grab: Option<[i32; 2]>,
}

#[derive(Clone)]
pub struct PriceWindow {
    shared: Shared,
    cache: PathBuf,
    inside: Arc<Mutex<Inside>>,
}

impl PriceWindow {
    pub fn new(shared: Shared, cache: PathBuf) -> Self {
        Self {
            shared,
            cache,
            inside: Arc::default(),
        }
    }

    /// Fenêtre telle qu'à son ouverture.
    pub fn open(&self) -> ViewportBuilder {
        let mut inside = self.lock();
        *inside = Inside {
            tiles: inside.tiles.take(),
            size: Vec2::new(WIDTH, 170.0),
            ..Inside::default()
        };
        ViewportBuilder::default()
            .with_title(TITLE)
            .with_position(AWAY)
            .with_inner_size(inside.size)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_has_shadow(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false)
    }

    /// Montre la fenêtre s'il le faut. Appelé par la fenêtre principale : cachée, celle-ci ne
    /// dessine plus et ne peut pas se montrer elle-même.
    pub fn reveal(&self, ctx: &egui::Context, settings: &Settings, prices: &Prices) {
        let mut inside = self.lock();
        if !inside.ready || inside.shown {
            return;
        }
        (inside.shown, inside.frames, inside.fitted) = (true, 0, false);
        let place = settings.price_position.map(Pos2::from);
        let place = place.unwrap_or_else(|| default_place(prices, ctx.pixels_per_point()));
        ctx.send_viewport_cmd_to(id(), ViewportCommand::OuterPosition(place));
        ctx.send_viewport_cmd_to(id(), ViewportCommand::Visible(true));
        wake(ctx);
    }

    /// Rien à montrer : l'image vide qui vient d'être dessinée évite de revoir l'ancien prix.
    fn hide(&self, ctx: &egui::Context) {
        let mut inside = self.lock();
        if !inside.ready {
            platform::no_animation(TITLE);
            inside.ready = true;
            // Un prix attend peut-être déjà.
            ctx.request_repaint_of(ViewportId::ROOT);
        } else if !inside.shown {
            return;
        }
        inside.shown = false;
        inside.grab = None;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    pub fn show(&self, ctx: &egui::Context, window: ViewportBuilder) {
        let this = self.clone();
        ctx.show_viewport_deferred(id(), window, move |ui, _| this.ui(ui));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ui(&self, ui: &mut egui::Ui) {
        let (card, pinned, view, place) = {
            let mut state = self.shared.lock();
            let shown = self.lock().shown;
            let Some(card) = state.prices.card.clone().filter(|_| shown) else {
                state.prices.held = false;
                drop(state);
                self.hide(ui.ctx());
                return;
            };
            let settings = &state.settings;
            let view = View {
                lang: settings.lang,
                mode: settings.mode,
            };
            let place = default_place(&state.prices, ui.ctx().pixels_per_point());
            (card, state.prices.pinned, view, place)
        };
        let mut inside = self.lock();
        inside.frames += 1;
        // Un écran débranché depuis : la fenêtre serait perdue.
        if inside.frames == 2 && !platform::on_screen(TITLE) {
            let command = ViewportCommand::OuterPosition(place);
            ui.ctx().send_viewport_cmd(command);
        }
        if inside.tiles.is_none() {
            let ctx = ui.ctx().clone();
            inside.tiles = Some(Tiles::new(self.cache.clone(), move || wake(&ctx)));
        }
        // Avant le contenu, pour que les boutons restent au-dessus. Le déplacement de Windows
        // (`StartDrag`) dépend de sa barre de titre, que cette fenêtre n'a pas.
        let mut moved = false;
        let drag = ui
            .interact(ui.max_rect(), ui.scope_id().with("drag"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        if drag.drag_started() {
            inside.grab = platform::grab(TITLE);
            if inside.grab.is_none() {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
        if let Some(grab) = inside.grab {
            platform::drag_to_mouse(TITLE, grab);
            if !drag.dragged() {
                inside.grab = None;
                moved = true;
            }
        }
        let held = inside.grab.is_some();
        let fitted = inside.fitted;
        let Some(tiles) = &mut inside.tiles else {
            return;
        };

        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(WIDTH, 1000.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        if !fitted {
            child.set_opacity(0.0);
        }
        let mut click = None;
        let frame = Frame::new().fill(PANEL).show(&mut child, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            click = view.header(ui, tiles, &card, pinned);
            view.body(ui, tiles, &card);
        });
        let rect = frame.response.rect;
        let edge = Stroke::new(1.0, EDGE);
        child
            .painter()
            .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        tiles.draw(ui.painter(), &[], Default::default(), 1.0, 1.0, |_| {
            Pos2::ZERO
        });

        let size = rect.size().ceil();
        if inside.size != size {
            inside.size = size;
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        if !fitted {
            inside.fitted = true;
            ui.ctx().request_repaint();
        }
        let settled = inside.frames > 2 && !held;
        drop(inside);

        let mut state = self.shared.lock();
        state.prices.held = held;
        match click {
            Some(Click::Close) => state.prices.close(),
            Some(Click::Pin) => state.prices.pinned = !pinned,
            Some(Click::Open(item)) => state.open_item(&item),
            None => {}
        }
        let outer = ui.ctx().input(|i| i.viewport().outer_rect);
        // Pas avant que Windows l'ait placée.
        if let Some(outer) = outer.filter(|o| settled && o.min.x > -30_000.0) {
            let position = Some([outer.min.x, outer.min.y]);
            if state.settings.price_position != position && outer.min != place {
                state.settings.price_position = position;
                // C'est l'autre fenêtre qui enregistre.
                ui.ctx().request_repaint_of(ViewportId::ROOT);
            }
        }
        if moved || click_changed(&state.prices, pinned) {
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }
}

fn click_changed(prices: &Prices, pinned: bool) -> bool {
    prices.card.is_none() || prices.pinned != pinned
}

enum Click {
    Close,
    Pin,
    /// Ouvrir la fiche de cet objet.
    Open(String),
}

#[derive(Clone, Copy)]
struct View {
    lang: Lang,
    mode: GameMode,
}

impl View {
    /// Bandeau noir : l'objet, le mode de jeu, puis épingler et fermer.
    fn header(
        self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        card: &Card,
        pinned: bool,
    ) -> Option<Click> {
        let lang = self.lang;
        let mut click = None;
        let (item, title) = match card {
            Card::Items { items, .. } => match &items[..] {
                [item] => (Some(item), item.name.as_str()),
                _ => (
                    None,
                    tr(lang, "Plusieurs objets possibles", "Several possible items"),
                ),
            },
            Card::Loading => (None, tr(lang, "Chargement des prix…", "Loading prices…")),
            Card::Failed(_) => (None, tr(lang, "Prix indisponibles", "Prices unavailable")),
        };
        let band = Frame::new()
            .fill(BLACK)
            .inner_margin(Margin::symmetric(12, 8));
        band.show(ui, |ui| {
            ui.set_width(WIDTH - 2.0 * SIDE);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.set_min_height(20.0);
                let hint = tr(lang, "Fermer", "Close");
                if cross(ui).on_hover_text(hint).clicked() {
                    click = Some(Click::Close);
                }
                let hint = if pinned {
                    tr(lang, "Ne plus garder affiché", "Do not keep on screen")
                } else {
                    tr(lang, "Garder affiché", "Keep on screen")
                };
                let prices = matches!(card, Card::Items { .. });
                if prices && pin_button(ui, pinned).on_hover_text(hint).clicked() {
                    click = Some(Click::Pin);
                }
                ui.add_space(6.0);
                let mode = RichText::new(mode_name(self.mode)).size(12.0).color(MUTED);
                let mode = ui.add(egui::Label::new(mode).selectable(false));
                mode.on_hover_text(tr(
                    lang,
                    "Prix de ce mode de jeu",
                    "Prices of this game mode",
                ));
                ui.add_space(8.0);
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    if let Some(item) = item {
                        if picture(ui, tiles, &item.id, 40.0, lang).clicked() {
                            click = Some(Click::Open(item.id.clone()));
                        }
                        ui.add_space(10.0);
                    }
                    let title = theme::title(title, 15.0);
                    ui.add(egui::Label::new(title).selectable(false).wrap());
                });
            });
        });
        click
    }

    fn body(self, ui: &mut egui::Ui, tiles: &mut Tiles, card: &Card) {
        let (items, ranges, stale) = match card {
            Card::Loading => return,
            Card::Failed(error) => {
                let frame = Frame::new().inner_margin(Margin::symmetric(12, 8));
                frame.show(ui, |ui| {
                    let text = RichText::new(error).size(12.5).color(GOLD);
                    ui.add(egui::Label::new(text).wrap());
                });
                return;
            }
            Card::Items {
                items,
                ranges,
                stale,
            } => (items, ranges, *stale),
        };
        let lang = self.lang;
        if let [item] = &items[..] {
            self.places(ui, tiles, item);
            self.details(ui, item);
            if !ranges.is_empty() {
                range_table(ui, ranges, lang);
            }
        } else {
            for item in items {
                self.choice(ui, tiles, item, items);
            }
        }
        if stale {
            let text = tr(
                lang,
                "Hors ligne : derniers prix connus.",
                "Offline: last known prices.",
            );
            line(ui, |ui| {
                small(ui, text, GOLD);
            });
        }
    }

    /// Les deux endroits où vendre, côte à côte.
    fn places(self, ui: &mut egui::Ui, tiles: &mut Tiles, item: &Price) {
        let lang = self.lang;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, 58.0), Sense::hover());
        let middle = rect.center().x;
        let edge = Stroke::new(1.0, EDGE);
        let line = rect.top() + 9.0..=rect.bottom() - 9.0;
        ui.painter().vline(middle, line, edge);
        let payout = item.payout.as_ref();
        let flea = item.flea();
        // Sans la commission du marché, seul ce cas est certain.
        let best = payout.is_some_and(|p| flea.is_none_or(|f| p.rubles >= f));
        let name = payout.map_or(tr(lang, "Aucun marchand", "No trader"), |p| {
            trader_name(lang, &p.trader)
        });
        let half = Rect::from_min_max(rect.min, Pos2::new(middle, rect.bottom()));
        let ink = if best { GREEN } else { BRIGHT };
        let portrait = place(ui, half, name, payout.map(paid), ink);
        if let Some(payout) = payout {
            paint_trader(ui.painter(), portrait, tiles, &payout.trader);
        }
        let name = if item.no_flea {
            tr(lang, "Interdit au marché", "Banned from flea")
        } else {
            tr(lang, "Marché", "Flea market")
        };
        let half = Rect::from_min_max(Pos2::new(middle, rect.top()), rect.max);
        let price = flea.map(|p| format!("{} ₽", grouped(p)));
        let icon = place(ui, half, name, price, BRIGHT);
        paint(ui.painter(), icon, tiles, RUBLES);
    }

    /// Prix par case et moyenne, sur une ligne.
    fn details(self, ui: &mut egui::Ui, item: &Price) {
        let lang = self.lang;
        let slot = item.per_slot().filter(|_| item.slots > 1);
        if slot.is_none() && item.average.is_none() {
            return;
        }
        line(ui, |ui| {
            if let Some(price) = slot {
                small(ui, tr(lang, "Par case", "Per slot"), MUTED);
                ui.add_space(6.0);
                small(ui, &format!("{} ₽", grouped(price)), BONE);
                ui.add_space(18.0);
            }
            if let Some(price) = item.average {
                small(ui, tr(lang, "Moyenne 24 h", "24 h average"), MUTED);
                ui.add_space(6.0);
                small(ui, &format!("{} ₽", grouped(price)), BONE);
            }
        });
    }

    /// Un des objets possibles.
    fn choice(self, ui: &mut egui::Ui, tiles: &mut Tiles, item: &Price, all: &[Price]) {
        let twins = all.iter().filter(|i| i.name == item.name).count() > 1;
        let name = if twins {
            format!("{} ({})", item.name, item.slug.replace('-', " "))
        } else {
            item.name.clone()
        };
        line(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
            paint(ui.painter(), rect, tiles, &item.id);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let name = RichText::new(name).size(13.0).color(BONE);
                ui.add(egui::Label::new(name).selectable(false).truncate());
                ui.horizontal(|ui| {
                    if let Some(payout) = &item.payout {
                        small(ui, trader_name(self.lang, &payout.trader), MUTED);
                        ui.add_space(5.0);
                        small(ui, &paid(payout), BRIGHT);
                        ui.add_space(14.0);
                    }
                    if let Some(price) = item.flea() {
                        small(ui, tr(self.lang, "Marché", "Flea"), MUTED);
                        ui.add_space(5.0);
                        small(ui, &format!("{} ₽", grouped(price)), BRIGHT);
                    }
                });
            });
        });
    }
}

fn paid(payout: &Payout) -> String {
    let sign = match payout.currency.as_str() {
        "USD" => "$",
        "EUR" => "€",
        _ => "₽",
    };
    format!("{} {sign}", grouped(payout.price))
}

fn small(ui: &mut egui::Ui, text: &str, color: Color32) {
    let text = RichText::new(text).size(12.5).color(color);
    ui.add(egui::Label::new(text).selectable(false));
}

/// Ligne sous un filet.
fn line(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let x = SIDE..=WIDTH - SIDE;
    let edge = Stroke::new(1.0, EDGE.gamma_multiply(0.6));
    ui.painter().hline(x, ui.cursor().top(), edge);
    let frame = Frame::new().inner_margin(Margin::symmetric(12, 7));
    frame.show(ui, |ui| ui.horizontal(add));
}

/// Un endroit où vendre ; rend la place de son image.
fn place(ui: &egui::Ui, rect: Rect, name: &str, price: Option<String>, ink: Color32) -> Rect {
    let painter = ui.painter().with_clip_rect(rect);
    let at = Pos2::new(rect.left() + SIDE, rect.center().y - 18.0);
    let image = Rect::from_min_size(at, Vec2::splat(36.0));
    painter.rect(
        image,
        0.0,
        BLACK,
        Stroke::new(1.0, EDGE),
        StrokeKind::Outside,
    );
    let left = image.right() + 10.0;
    let font = egui::FontId::proportional(12.5);
    let at = Pos2::new(left, image.top());
    painter.text(at, egui::Align2::LEFT_TOP, name, font, MUTED);
    let at = Pos2::new(left, image.bottom() + 1.0);
    let (price, ink) = price.map_or(("—".to_owned(), MUTED), |p| (p, ink));
    painter.text(
        at,
        egui::Align2::LEFT_BOTTOM,
        price,
        theme::heavy(17.0),
        ink,
    );
    image
}

/// Min et max du marché, une colonne par période.
fn range_table(ui: &mut egui::Ui, ranges: &[PriceRange], lang: Lang) {
    line(ui, |ui| {
        let grid = egui::Grid::new("ranges").num_columns(ranges.len() + 1);
        grid.spacing([16.0, 3.0]).show(ui, |ui| {
            small(ui, tr(lang, "Marché", "Flea"), MUTED);
            for range in ranges {
                small(ui, &format!("{} h", range.hours), MUTED);
            }
            ui.end_row();
            for (name, price) in [
                ("Min", (|r| r.min) as fn(&PriceRange) -> u64),
                ("Max", |r| r.max),
            ] {
                small(ui, name, MUTED);
                for range in ranges {
                    small(ui, &format!("{} ₽", grouped(price(range))), BONE);
                }
                ui.end_row();
            }
        });
    });
}

fn paint(painter: &egui::Painter, rect: Rect, tiles: &mut Tiles, item: &str) {
    if let Some(texture) = tiles.icon(item) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(texture, rect, uv, Color32::WHITE);
    }
}

/// Image de l'objet : un clic ouvre sa fiche.
fn picture(
    ui: &mut egui::Ui,
    tiles: &mut Tiles,
    item: &str,
    side: f32,
    lang: Lang,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let edge = if response.hovered() { BRIGHT } else { EDGE };
    let painter = ui.painter();
    painter.rect(
        rect,
        0.0,
        RAISED,
        Stroke::new(1.0, edge),
        StrokeKind::Outside,
    );
    paint(painter, rect, tiles, item);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(lang, "Ouvrir la fiche", "Open the item page"))
}

/// Punaise, dorée quand les prix restent affichés.
fn pin_button(ui: &mut egui::Ui, pinned: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let color = match (pinned, response.hovered()) {
        (true, _) => GOLD,
        (_, true) => BRIGHT,
        _ => MUTED,
    };
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::CHOSEN);
    }
    let at = |x: f32, y: f32| rect.center() + Vec2::new(x, y);
    let stroke = Stroke::new(1.5, color);
    painter.rect_filled(Rect::from_min_max(at(-2.5, -6.0), at(2.5, 0.0)), 0.0, color);
    painter.line_segment([at(-4.0, -6.0), at(4.0, -6.0)], stroke);
    painter.line_segment([at(-5.0, 1.0), at(5.0, 1.0)], stroke);
    painter.line_segment([at(0.0, 1.0), at(0.0, 7.0)], stroke);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
