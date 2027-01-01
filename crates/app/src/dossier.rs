//! Dossier d'une quête, à droite du tableau de bord : tout ce qu'il faut savoir avant de partir.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Frame, Margin, Pos2, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use tmo_core::{
    Dataset, EXTRA, GameMap, Lang, MapConfig, NeedKind, Objective, Point, Quest, QuestView, Rect,
    Stack, Status, WikiImage, whole,
};

use crate::dashboard::{Dashboard, View, signed};
use crate::overlay::{floor_of, wake};
use crate::quest_card::{
    Mark, Scope, drawable, need_icon, numbers_of, paint_image, paint_mark, paint_trader,
    quest_state,
};
use crate::state::{Focus, Wiki};
use crate::strip::{Pick, family};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, CYAN, EDGE, GOLD, GREEN, MUTED, RED};
use crate::tiles::{Image, sheets};
use crate::widgets::cell;

/// Illustration du jeu, à sa taille : agrandie, elle serait floue.
const PICTURE: Vec2 = Vec2::new(314.0, 177.0);
pub const MARGIN: f32 = 22.0;
/// En dessous, tout passe sur une colonne.
pub const TWO_COLUMNS: f32 = 680.0;
pub const SIDE: f32 = 316.0;
pub const SLOT: f32 = 44.0;

/// Point d'un aperçu de carte.
pub struct Dot {
    pub at: Point,
    pub number: Option<usize>,
    pub radius: f32,
    pub fill: Color32,
    pub ink: Color32,
    /// Par-dessus les autres.
    pub over: bool,
}

/// Images du wiki ouvertes en grand.
pub struct Viewer {
    images: Arc<Vec<WikiImage>>,
    index: usize,
}

impl Dashboard {
    pub(crate) fn dossier(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let game = &view.data.game;
        let Some(quest) = self.selected.as_deref().and_then(|id| game.quest(id)) else {
            let text = tr(
                lang,
                "Choisir une quête pour ouvrir son dossier.",
                "Choose a quest to open its file.",
            );
            ui.centered_and_justified(|ui| ui.label(RichText::new(text).color(MUTED)));
            return;
        };
        let shown = whole(quest, view.rules);
        let mut next = None;
        egui::ScrollArea::vertical()
            .id_salt(&quest.id)
            .auto_shrink(false)
            .show(ui, |ui| {
                let frame = Frame::new().inner_margin(Margin::same(MARGIN as i8));
                frame.show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    self.head(ui, view, &shown);
                    ui.add_space(16.0);
                    let width = ui.available_width();
                    let maps = maps_of(view.data, quest);
                    let map = self.map_shown(&shown, &maps);
                    if width >= TWO_COLUMNS {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            column(ui, width - SIDE - 28.0, |ui| {
                                self.objectives(ui, view, &shown, map);
                                if let Some(link) = &quest.wiki {
                                    self.gallery(ui, lang, &quest.id, link);
                                }
                            });
                            ui.add_space(28.0);
                            column(ui, SIDE, |ui| {
                                self.map(ui, view, &shown, &maps, map);
                                self.carried(ui, view, &shown);
                                self.rewards(ui, view, quest);
                            });
                        });
                    } else {
                        self.objectives(ui, view, &shown, map);
                        if let Some(link) = &quest.wiki {
                            self.gallery(ui, lang, &quest.id, link);
                        }
                        self.map(ui, view, &shown, &maps, map);
                        self.carried(ui, view, &shown);
                        self.rewards(ui, view, quest);
                    }
                    chain(ui, view, quest, &mut next);
                });
            });
        if next.is_some() {
            self.selected = next;
            ui.ctx().request_repaint();
        }
    }

    /// Illustration, nom, état, progression et actions.
    fn head(&mut self, ui: &mut egui::Ui, view: &View, shown: &QuestView) {
        let lang = view.settings.lang;
        let quest = shown.quest;
        ui.horizontal_top(|ui| {
            let width = ui.available_width();
            if width >= TWO_COLUMNS - 80.0 {
                let (rect, _) = ui.allocate_exact_size(PICTURE, Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::BLACK);
                if let Some(url) = &quest.image {
                    match self.tiles.image(url) {
                        Image::Ready(..) => {
                            paint_image(ui.painter(), rect, &mut self.tiles, url);
                        }
                        // Le wiki refuse parfois la première demande : l'attente peut durer.
                        Image::Loading => pending(ui.painter(), rect, false, lang),
                        Image::Missing => pending(ui.painter(), rect, true, lang),
                    }
                }
                let edge = Stroke::new(1.0, MUTED);
                ui.painter()
                    .rect_stroke(rect, 0.0, edge, StrokeKind::Outside);
                ui.add_space(14.0);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let name = theme::title(&quest.name, 28.0);
                ui.add(egui::Label::new(name).wrap());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    portrait(ui.painter(), rect, |painter, rect| {
                        paint_trader(painter, rect, &mut self.tiles, &quest.trader);
                    });
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(trader_name(lang, &quest.trader)).color(BRIGHT));
                        let mut facts = Vec::new();
                        if quest.level > 1 {
                            let text = tr(lang, "À partir du niveau", "From level");
                            facts.push(format!("{text} {}", quest.level));
                        }
                        if quest.faction != "Any" {
                            facts.push(quest.faction.clone());
                        }
                        if quest.kappa {
                            let text = tr(lang, "Requise pour Kappa", "Needed for Kappa");
                            facts.push(text.to_owned());
                        }
                        let facts = RichText::new(facts.join(", ")).color(MUTED);
                        ui.add(egui::Label::new(facts).truncate());
                    });
                });
                let marks = marks(view, shown);
                let done = marks.iter().filter(|m| **m == Mark::Done).count();
                let (state, color) = quest_state(view.settings, shown);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(state).color(color));
                    let count = match lang {
                        Lang::Fr => format!("{done} objectifs faits sur {}", marks.len()),
                        Lang::En => format!("{done} of {} objectives done", marks.len()),
                    };
                    ui.label(RichText::new(count).color(MUTED));
                });
                let width = ui.available_width().min(420.0);
                let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 12.0), Sense::hover());
                theme::segments(ui.painter(), bar, &marks);
                let ctx = ui.ctx().clone();
                let card = self.card(&ctx, view);
                ui.horizontal_wrapped(|ui| {
                    card.quest_buttons(ui, shown);
                    card.show_button(ui, view.data, quest);
                    card.focus_button(ui, quest);
                    card.more(ui, shown);
                });
                card.conditions(ui, shown);
                if quest.id.starts_with(EXTRA) {
                    let text = tr(
                        lang,
                        "Pas encore chez tarkov.dev, décrite d'après le wiki : les journaux ne la \
                         suivent pas, à marquer prise et terminée à la main. Points approximatifs.",
                        "Not on tarkov.dev yet, described from the wiki: logs do not track it, \
                         mark it taken and completed by hand. Markers are approximate.",
                    );
                    let text = RichText::new(text).size(12.5).color(MUTED);
                    ui.add(egui::Label::new(text).wrap());
                }
            });
        });
    }

    pub(crate) fn objectives(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        shown: &QuestView,
        map: Option<&GameMap>,
    ) {
        section(ui, tr(view.settings.lang, "Objectifs", "Objectives"));
        ui.spacing_mut().item_spacing.y = 8.0;
        let ctx = ui.ctx().clone();
        // Pas `self.card` : les images sont prêtées en même temps.
        let card = crate::quest_card::Card {
            shared: &self.shared,
            ctx: &ctx,
            settings: view.settings,
            profile: view.profile,
            rules: Some(view.rules),
            cache: &self.cache,
        };
        let scope = Scope::All(view.data, map);
        let clicked = card.objectives(ui, &mut self.tiles, shown, scope);
        if let Some(objective) = clicked {
            let mut maps = objective.places.iter();
            if let Some(map) = maps.find_map(|p| drawable(view.data, &p.map)) {
                self.open_map(&ctx, map, shown.quest, Some(objective));
            }
        }
    }

    fn open_map(
        &self,
        ctx: &egui::Context,
        map: &GameMap,
        quest: &Quest,
        objective: Option<&Objective>,
    ) {
        self.shared.lock().open_map(Some(Focus {
            map: map.normalized_name.clone(),
            quest: quest.id.clone(),
            objective: objective.map(|o| o.id.clone()),
        }));
        wake(ctx);
    }

    /// Carte choisie, sinon la première où il reste quelque chose à faire.
    fn map_shown<'d>(&self, shown: &QuestView, maps: &[&'d GameMap]) -> Option<&'d GameMap> {
        if let Some((quest, map)) = &self.map
            && *quest == shown.quest.id
            && let Some(map) = maps.iter().find(|m| m.id == *map)
        {
            return Some(map);
        }
        let on = |map: &GameMap, all: bool| {
            let mut objectives = shown.objectives.iter().filter(|(_, done)| all || !done);
            objectives.any(|(o, _)| o.places.iter().any(|p| p.map == map.id))
        };
        let find = |all| maps.iter().find(|m| on(m, all)).copied();
        // Liste d'une carte : le dossier s'ouvre sur elle.
        if let Pick::Map(key) = &self.pick
            && let Some(map) = maps.iter().find(|m| family(&m.normalized_name) == key)
        {
            return Some(map);
        }
        find(false).or_else(|| find(true)).or(maps.first().copied())
    }

    /// Aperçu de la carte, cadré sur les points de la quête.
    fn map(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        shown: &QuestView,
        maps: &[&GameMap],
        map: Option<&GameMap>,
    ) {
        let lang = view.settings.lang;
        let Some(map) = map else { return };
        let Some(config) = view.data.config(&map.normalized_name) else {
            return;
        };
        section(ui, tr(lang, "Sur le terrain", "On the ground"));
        ui.horizontal_wrapped(|ui| {
            for other in maps {
                if cell(ui, &other.name, other.id == map.id).clicked() {
                    self.map = Some((shown.quest.id.clone(), other.id.clone()));
                }
            }
        });
        let mut dots = Vec::new();
        let mut floor = None;
        let numbers = numbers_of(shown, map);
        for (objective, done) in &shown.objectives {
            for place in objective.places.iter().filter(|p| p.map == map.id) {
                if !done && floor.is_none() {
                    let (x, z) = (place.pos.x, place.pos.z);
                    floor = Some(floor_of(config, x, z, place.bottom, place.top));
                }
                let (fill, ink) = if *done {
                    (theme::CHOSEN, MUTED)
                } else {
                    (GOLD, theme::BLACK)
                };
                dots.push(Dot {
                    at: config.project(place.pos.x, place.pos.z),
                    number: numbers.get(objective.id.as_str()).copied(),
                    radius: 9.0,
                    fill,
                    ink,
                    over: !done,
                });
            }
        }
        let area = framed(dots.iter().map(|d| d.at), config.world_rect(), 0.2);
        let response = self.ground(ui, view, config, floor.flatten(), area, dots);
        let hint = tr(lang, "Ouvrir la carte", "Open the map");
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.on_hover_text(hint).clicked() {
            self.open_map(ui.ctx(), map, shown.quest, None);
        }
        if let Some(credit) = config.credit() {
            let text = RichText::new(credit).size(11.0);
            ui.label(text.color(MUTED));
        }
    }

    /// Morceau de carte avec des points. Une seule fois par image : voir `drawn`.
    pub(crate) fn ground(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        config: &MapConfig,
        floor: Option<usize>,
        area: Rect,
        mut dots: Vec<Dot>,
    ) -> egui::Response {
        let size = Vec2::new(ui.available_width(), 210.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let scale = (f64::from(size.x) / area.width()).min(f64::from(size.y) / area.height());
        let center = area.center();
        let to_screen = |p: Point| {
            rect.center()
                + Vec2::new(
                    ((p.x - center.x) * scale) as f32,
                    ((p.y - center.y) * scale) as f32,
                )
        };
        let (x, y) = (
            f64::from(size.x) / scale / 2.0,
            f64::from(size.y) / scale / 2.0,
        );
        let corner = |side: f64| Point {
            x: center.x + x * side,
            y: center.y + y * side,
        };
        let seen = Rect::from_corners(corner(-1.0), corner(1.0));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::BLACK);
        let sheets = sheets(config, view.settings.style, floor);
        self.tiles
            .draw(&painter, &sheets, seen, scale, 1.0, to_screen);
        self.drawn = true;
        dots.sort_by_key(|dot| dot.over);
        for dot in dots {
            let at = to_screen(dot.at);
            painter.circle(at, dot.radius, dot.fill, Stroke::new(1.5, theme::BLACK));
            if let Some(number) = dot.number {
                let font = theme::heavy(12.0);
                painter.text(at, Align2::CENTER_CENTER, number, font, dot.ink);
            }
        }
        let edge = Stroke::new(1.0, if response.hovered() { BRIGHT } else { EDGE });
        ui.painter()
            .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        response
    }

    /// Clés, objets à poser et armes de tous les objectifs restants, réunis.
    fn carried(&mut self, ui: &mut egui::Ui, view: &View, shown: &QuestView) {
        let lang = view.settings.lang;
        let ctx = ui.ctx().clone();
        let mut all: Vec<(&tmo_core::Need, u32)> = Vec::new();
        for (objective, _) in shown.objectives.iter().filter(|(_, done)| !done) {
            for (need, count) in self.card(&ctx, view).needs_of(objective) {
                if need.kind == NeedKind::Find {
                    continue;
                }
                match all.iter_mut().find(|(n, _)| n.ids == need.ids) {
                    // Une clé ou une arme sert à tous les objectifs, un objet posé à un seul.
                    Some((_, total)) if need.kind == NeedKind::Item => *total += count,
                    Some(_) => {}
                    None => all.push((need, count)),
                }
            }
        }
        if all.is_empty() {
            return;
        }
        section(ui, tr(lang, "À emmener", "To bring"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for (need, count) in all {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(SLOT + 6.0), Sense::click());
                need_icon(ui.painter(), rect, &mut self.tiles, need, count);
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let response = response.on_hover_text(names(&need.names, lang));
                if let Some(id) = need.ids.first().filter(|_| response.clicked()) {
                    self.shared.lock().open_item(id);
                    ctx.request_repaint();
                }
            }
        });
    }

    fn rewards(&mut self, ui: &mut egui::Ui, view: &View, quest: &Quest) {
        let lang = view.settings.lang;
        let reward = &quest.reward;
        if !quest.given.is_empty() {
            let text = tr(lang, "Reçu en la prenant", "Given when taken");
            section(ui, text);
            for item in &quest.given {
                self.stack(ui, item, None, lang);
            }
        }
        section(ui, tr(lang, "Récompenses", "Rewards"));
        let line = |ui: &mut egui::Ui, value: String, color, text: &str| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(value).font(theme::heavy(15.0)).color(color));
                ui.add(egui::Label::new(RichText::new(text).color(BONE)).truncate());
            });
        };
        if reward.experience > 0 {
            let text = tr(lang, "d'expérience", "experience");
            line(ui, grouped(reward.experience.into()), BRIGHT, text);
        }
        for (trader, amount) in &quest.standing {
            let color = if *amount < 0.0 { RED } else { GREEN };
            let text = tr(lang, "de réputation,", "reputation,");
            let text = format!("{text} {}", trader_name(lang, trader));
            line(ui, signed(lang, *amount), color, &text);
        }
        for (skill, levels) in &reward.skills {
            line(ui, format!("+{levels}"), GREEN, skill);
        }
        for item in &reward.items {
            self.stack(ui, item, None, lang);
        }
        for trader in &quest.unlocks {
            let text = tr(lang, "Marchand débloqué :", "Trader unlocked:");
            let text = format!("{text} {}", trader_name(lang, trader));
            ui.label(RichText::new(text).color(GREEN));
        }
        for offer in &reward.offers {
            let level = tr(lang, "niveau", "level");
            let text = tr(lang, "En vente chez", "Sold by");
            let trader = trader_name(lang, &offer.trader);
            let text = format!("{text} {trader}, {level} {}", offer.level);
            self.stack(ui, &offer.item, Some(text), lang);
        }
        for item in &reward.crafts {
            let text = tr(
                lang,
                "Fabrication débloquée dans la planque",
                "Hideout craft unlocked",
            );
            self.stack(ui, item, Some(text.to_owned()), lang);
        }
    }

    /// Case d'inventaire, avec le nom et la quantité, ou une précision.
    pub(crate) fn stack(
        &mut self,
        ui: &mut egui::Ui,
        item: &Stack,
        about: Option<String>,
        lang: Lang,
    ) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(SLOT), Sense::hover());
            slot(ui.painter(), rect);
            if let Some(texture) = self.tiles.icon(&item.id) {
                let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let inside = rect.shrink(3.0);
                ui.painter().image(texture, inside, uv, Color32::WHITE);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let name = RichText::new(&item.name).color(BONE);
                // Coupé, il s'affiche en entier au survol.
                ui.add(egui::Label::new(name).truncate());
                let (text, color) = match about {
                    Some(text) => (text, MUTED),
                    None if item.is_money() => (grouped(item.count.into()), BRIGHT),
                    None => {
                        let text = tr(lang, "Quantité", "Quantity");
                        (format!("{text} {}", item.count), MUTED)
                    }
                };
                ui.add(egui::Label::new(RichText::new(text).size(13.0).color(color)).wrap());
            });
        });
    }

    /// Captures d'une page du wiki, gardées sous la clé `key`, en vignettes ; un clic les ouvre en
    /// grand.
    pub(crate) fn gallery(&mut self, ui: &mut egui::Ui, lang: Lang, key: &str, link: &str) {
        let wiki = self.shared.lock().wiki.get(key).cloned();
        let load = |ctx: &egui::Context| {
            let (ctx, cache) = (ctx.clone(), self.cache.clone());
            self.shared
                .load_wiki(key.to_owned(), link.to_owned(), cache, move || wake(&ctx));
        };
        let title = tr(lang, "Repérages", "Screenshots");
        let images = match wiki {
            None => {
                load(ui.ctx());
                return;
            }
            Some(Wiki::Loading) => {
                section(ui, title);
                let text = tr(lang, "Recherche sur le wiki…", "Searching the wiki…");
                ui.label(RichText::new(text).color(MUTED));
                return;
            }
            Some(Wiki::Failed) => {
                section(ui, title);
                let text = tr(
                    lang,
                    "Wiki injoignable, réessayer",
                    "Wiki unreachable, retry",
                );
                if ui.button(text).clicked() {
                    load(ui.ctx());
                }
                return;
            }
            Some(Wiki::Ready(images)) if images.is_empty() => return,
            Some(Wiki::Ready(images)) => images,
        };
        section(ui, title);
        self.thumbnails(ui, &images, lang);
        let source = tr(
            lang,
            "Images et légendes du wiki, CC BY-NC-SA",
            "Images and captions from the wiki, CC BY-NC-SA",
        );
        ui.label(RichText::new(source).size(11.0).color(MUTED));
    }

    /// Vignettes en grille ; un clic ouvre l'image en grand.
    pub(crate) fn thumbnails(
        &mut self,
        ui: &mut egui::Ui,
        images: &Arc<Vec<WikiImage>>,
        lang: Lang,
    ) {
        let gap = 12.0;
        let width = ui.available_width();
        let columns = ((width + gap) / (250.0 + gap)).floor().clamp(1.0, 3.0);
        // Une ou deux images : plus grandes, sans remplir toute la page.
        let columns = columns.min((images.len() as f32).max(2.0));
        let side = (width - gap * (columns - 1.0)) / columns;
        for (row, line) in images.chunks(columns as usize).enumerate() {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, image) in line.iter().enumerate() {
                    column(ui, side, |ui| {
                        if self.thumbnail(ui, image, side, lang) {
                            self.viewer = Some(Viewer {
                                images: Arc::clone(images),
                                index: row * columns as usize + i,
                            });
                        }
                    });
                }
            });
            ui.add_space(6.0);
        }
    }

    /// Vrai si l'image a été cliquée.
    fn thumbnail(&mut self, ui: &mut egui::Ui, image: &WikiImage, side: f32, lang: Lang) -> bool {
        let size = Vec2::new(side, side * 9.0 / 16.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, theme::BLACK);
        // Hors de l'écran, rien n'est téléchargé.
        if ui.is_rect_visible(rect) {
            match self.tiles.image(&image.preview) {
                Image::Ready(texture, real) => {
                    let uv = theme::cover(real, size);
                    painter.image(texture, rect, uv, Color32::WHITE);
                }
                Image::Loading => pending(painter, rect, false, lang),
                Image::Missing => pending(painter, rect, true, lang),
            }
        }
        let edge = Stroke::new(1.0, if response.hovered() { BRIGHT } else { EDGE });
        painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        let caption = RichText::new(&image.caption).size(13.0).color(BONE);
        ui.add(egui::Label::new(caption).wrap());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response.clicked()
    }

    /// Image ouverte, par-dessus toute la fenêtre. À appeler avant le chargement des images.
    pub fn viewer(&mut self, ctx: &egui::Context, lang: Lang) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let count = viewer.images.len();
        let (mut close, mut step) = (false, 0);
        ctx.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            close = i.consume_key(none, egui::Key::Escape);
            if i.consume_key(none, egui::Key::ArrowRight) {
                step = 1;
            } else if i.consume_key(none, egui::Key::ArrowLeft) {
                step = count - 1;
            }
        });
        viewer.index = (viewer.index + step) % count;
        let image = viewer.images[viewer.index].clone();
        let bounds = ctx.content_rect();
        let area = egui::Area::new(egui::Id::unique("viewer"))
            .order(egui::Order::Foreground)
            .fixed_pos(bounds.min);
        area.show(ctx, |ui| {
            let back = ui.allocate_rect(bounds, Sense::click());
            ui.painter()
                .rect_filled(bounds, 0.0, Color32::from_black_alpha(250));
            let room = bounds.shrink2(Vec2::new(24.0, 20.0));
            let (picture, foot) = room.split_top_bottom_at_y(room.bottom() - 64.0);
            // La grande version si elle est arrivée, la petite en attendant.
            let large = self.tiles.image(&larger(&image.preview));
            let ready = match large {
                Image::Ready(..) => large,
                _ => self.tiles.image(&image.preview),
            };
            if let Image::Ready(texture, real) = ready {
                let scale = (picture.width() / real.x).min(picture.height() / real.y);
                let rect = egui::Rect::from_center_size(picture.center(), real * scale.min(2.0));
                let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                ui.painter().image(texture, rect, uv, Color32::WHITE);
            } else {
                let text = tr(lang, "Chargement…", "Loading…");
                let font = egui::FontId::proportional(15.0);
                let at = picture.center();
                ui.painter()
                    .text(at, Align2::CENTER_CENTER, text, font, MUTED);
            }
            let place = egui::UiBuilder::new().max_rect(foot.with_min_y(foot.top() + 10.0));
            let mut ui = ui.new_child(place);
            let caption = RichText::new(&image.caption).size(16.0).color(BRIGHT);
            ui.add(egui::Label::new(caption).truncate());
            ui.horizontal(|ui| {
                if count > 1 {
                    if ui.button(tr(lang, "Précédente", "Previous")).clicked() {
                        viewer.index = (viewer.index + count - 1) % count;
                    }
                    if ui.button(tr(lang, "Suivante", "Next")).clicked() {
                        viewer.index = (viewer.index + 1) % count;
                    }
                    let text = format!("{} / {count}", viewer.index + 1);
                    ui.label(RichText::new(text).color(MUTED));
                }
                let text = tr(lang, "Ouvrir l'original", "Open the original");
                if ui.button(text).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&image.url));
                }
                close |= ui.button(tr(lang, "Fermer", "Close")).clicked();
            });
            close |= back.clicked();
        });
        if close {
            self.viewer = None;
            ctx.request_repaint();
        }
    }
}

/// À la place d'une image qui n'est pas là, ou pas encore.
fn pending(painter: &egui::Painter, rect: egui::Rect, missing: bool, lang: Lang) {
    let text = match missing {
        false => tr(lang, "Chargement…", "Loading…"),
        true => tr(lang, "Image indisponible", "Image unavailable"),
    };
    let font = egui::FontId::proportional(13.0);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, MUTED);
}

/// Même image du wiki, assez grande pour tout l'écran sans charger l'original.
pub fn larger(preview: &str) -> String {
    preview.replace("scale-to-width-down/900", "scale-to-width-down/1600")
}

/// État de chaque objectif, pour la barre de progression.
pub fn marks(view: &View, shown: &QuestView) -> Vec<Mark> {
    let pending = view.settings.pending(view.settings.mode);
    let all = pending.quests.contains(&shown.quest.id);
    let objectives = shown.objectives.iter().chain(&shown.elsewhere);
    let mark = |(objective, done): &(&Objective, bool)| match done {
        true => Mark::Done,
        false if all || pending.objectives.contains(&objective.id) => Mark::Waiting,
        false => Mark::Todo,
    };
    objectives.map(mark).collect()
}

/// Cartes dessinables où la quête a quelque chose à montrer.
fn maps_of<'d>(data: &'d Dataset, quest: &Quest) -> Vec<&'d GameMap> {
    let on = |id: &str| quest.objectives.iter().any(|o| o.on_map(id));
    let maps = data.game.maps.iter().filter(|m| on(&m.id));
    let mut maps: Vec<_> = maps.filter_map(|m| drawable(data, &m.id)).collect();
    maps.dedup_by(|a, b| a.name == b.name);
    maps
}

/// Zone du monde à montrer : tous les points, avec assez d'espace pour situer l'endroit.
/// `least` : part de la carte à montrer au moins.
pub fn framed(mut points: impl Iterator<Item = Point>, whole: Rect, least: f64) -> Rect {
    let Some(first) = points.next() else {
        return whole;
    };
    let (mut min, mut max) = (first, first);
    for p in points {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let least = whole.width().min(whole.height()) * least;
    let half = |from: f64, to: f64| ((to - from) * 0.65).max(least);
    let (x, y) = (half(min.x, max.x), half(min.y, max.y));
    let center = Rect::from_corners(min, max).center();
    Rect::from_corners(
        Point {
            x: center.x - x,
            y: center.y - y,
        },
        Point {
            x: center.x + x,
            y: center.y + y,
        },
    )
}

/// Colonne de largeur fixe dans une rangée.
pub fn column(ui: &mut egui::Ui, width: f32, content: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.set_width(width);
        content(ui);
    });
}

pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(theme::title(text, 17.0));
    ui.add_space(2.0);
}

/// Case d'inventaire vide.
pub fn slot(painter: &egui::Painter, rect: egui::Rect) {
    let edge = Stroke::new(1.0, EDGE);
    painter.rect(rect, 0.0, theme::BLACK, edge, StrokeKind::Inside);
}

/// Portrait encadré.
pub fn portrait(
    painter: &egui::Painter,
    rect: egui::Rect,
    paint: impl FnOnce(&egui::Painter, egui::Rect),
) {
    slot(painter, rect);
    paint(painter, rect.shrink(1.0));
}

/// Noms d'objets équivalents.
pub fn names(all: &[String], lang: Lang) -> String {
    const MAX: usize = 8;
    let mut names = all.to_vec();
    names.dedup();
    let more = names.len() > MAX;
    names.truncate(MAX);
    let text = names.join(tr(lang, "\nou ", "\nor "));
    if more { format!("{text}…") } else { text }
}

/// Milliers séparés par une espace insécable.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(digit);
    }
    out
}

/// Ce qui précède la quête et ce qu'elle ouvre.
fn chain(ui: &mut egui::Ui, view: &View, quest: &Quest, next: &mut Option<String>) {
    let lang = view.settings.lang;
    let game = &view.data.game;
    let before = quest.requires.iter().filter_map(|r| game.quest(&r.task));
    let needs = |q: &&Quest| q.requires.iter().any(|r| r.task == quest.id);
    let after = game.quests.iter().filter(needs);
    let after = after.filter(|q| q.suits(view.profile.faction.as_deref()));
    let others = quest.excluded_by.iter().filter_map(|id| game.quest(id));
    let lists: [(&str, Vec<&Quest>); 3] = [
        (tr(lang, "Avant", "Before"), before.collect()),
        (
            tr(lang, "Débloque ensuite", "Unlocks next"),
            after.collect(),
        ),
        (tr(lang, "Exclue par", "Excluded by"), others.collect()),
    ];
    let lists: Vec<_> = lists.into_iter().filter(|(_, q)| !q.is_empty()).collect();
    if lists.is_empty() {
        return;
    }
    let width = ui.available_width();
    let wide = width >= TWO_COLUMNS;
    let side = if wide { (width - 48.0) / 3.0 } else { width };
    let mut show = |ui: &mut egui::Ui| {
        for (title, quests) in &lists {
            column(ui, side, |ui| {
                section(ui, title);
                for quest in quests {
                    link(ui, view, quest, next);
                }
            });
        }
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            show(ui);
        });
    } else {
        show(ui);
    }
}

/// Quête liée, avec son état ; un clic ouvre son dossier.
pub fn link(ui: &mut egui::Ui, view: &View, quest: &Quest, to: &mut Option<String>) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        match view.rules.status(quest) {
            Status::Done => paint_mark(ui.painter(), rect, Mark::Done, GREEN),
            Status::Taken => paint_mark(ui.painter(), rect, Mark::Waiting, GOLD),
            Status::Failed => {
                let at = rect.shrink(4.0);
                let stroke = Stroke::new(2.0, RED);
                let painter = ui.painter();
                painter.line_segment([at.left_top(), at.right_bottom()], stroke);
                painter.line_segment([at.right_top(), at.left_bottom()], stroke);
            }
            _ => paint_mark(ui.painter(), rect, Mark::Todo, MUTED),
        }
        let text = RichText::new(&quest.name).color(CYAN);
        let label = egui::Label::new(text).sense(Sense::click());
        let label = ui.add(label.truncate());
        let label = label.on_hover_cursor(egui::CursorIcon::PointingHand);
        if label.clicked() {
            *to = Some(quest.id.clone());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(grouped(500), "500");
        assert_eq!(grouped(30_000), "30\u{a0}000");
        assert_eq!(grouped(1_234_567), "1\u{a0}234\u{a0}567");
    }

    #[test]
    fn preview_shows_every_point() {
        let at = |x, y| Point { x, y };
        let whole = Rect::from_corners(at(0.0, 0.0), at(100.0, 100.0));
        assert_eq!(framed([].into_iter(), whole, 0.2), whole);
        let points = [at(10.0, 10.0), at(90.0, 20.0)];
        let area = framed(points.into_iter(), whole, 0.2);
        assert!(area.contains(at(10.0, 10.0)) && area.contains(at(90.0, 20.0)));
        assert_eq!(framed([at(5.0, 5.0)].into_iter(), whole, 0.2).width(), 40.0);
    }
}
