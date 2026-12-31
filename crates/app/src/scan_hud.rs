//! Petit panneau par-dessus le jeu pendant la lecture des quêtes : ce qui est lu en ce moment, les
//! dernières lignes reconnues, ce qui a déjà été vu et quoi ouvrir ensuite.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId,
};
use tmo_core::{Chapter, ChapterRecord, Dataset, Lang, Row, StepState};

use crate::dashboard::{line, lines, signed};
use crate::platform;
use crate::quest_card::{Mark, paint_mark, paint_trader};
use crate::reading::expected;
use crate::state::Shared;
use crate::text::{chapter_name, tr, trader_name};
use crate::theme::{self, BLACK, BONE, BRIGHT, CYAN, EDGE, GOLD, GREEN, MUTED, RED};
use crate::tiles::Tiles;
use crate::traders::{Page, Session, Sight};
use crate::widgets::roman;

const TITLE: &str = "Tarkov Raidbook - lecture";
const SIZE: Vec2 = Vec2::new(420.0, 292.0);
const MARGIN: f32 = 14.0;
/// Après la dernière ligne nouvelle, l'outil est encore dit « en lecture » ce temps-là.
const BUSY: Duration = Duration::from_millis(1600);
/// Lignes reconnues affichées.
pub const FEED: usize = 3;
/// Assez de quêtes vues pour s'étonner qu'aucune ne soit terminée.
const ENOUGH: usize = 4;

fn id() -> ViewportId {
    ViewportId::from_hash_of("reading")
}

/// À redessiner à chaque ligne lue.
pub fn wake(ctx: &egui::Context) {
    ctx.request_repaint_of(id());
}

/// Place du panneau, en bas à droite de la page, là où rien n'est lu.
pub fn window(area: [i32; 4], pixels_per_point: f32) -> ViewportBuilder {
    let [left, top, width, height] = area.map(|v| v as f32);
    let scale = (height / 1440.0).min(width / 2560.0);
    let right = left + width / 2.0 + 1250.0 * scale;
    let bottom = top + 1335.0 * scale;
    // Le journal de l'histoire, lu lui aussi, s'arrête 840 pixels plus à gauche.
    let room = 840.0 * scale / pixels_per_point;
    let size = Vec2::new(SIZE.x.min(room), SIZE.y);
    let at = egui::pos2(right, bottom) / pixels_per_point - size;
    ViewportBuilder::default()
        .with_title(TITLE)
        .with_position(at)
        .with_inner_size(size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
}

#[derive(Clone)]
pub struct ScanHud {
    shared: Shared,
    cache: PathBuf,
    /// Portraits, chargés au premier affichage.
    tiles: Arc<Mutex<Option<Tiles>>>,
}

impl ScanHud {
    pub fn new(shared: Shared, cache: PathBuf) -> Self {
        Self {
            shared,
            cache,
            tiles: Arc::default(),
        }
    }

    pub fn show(&self, ctx: &egui::Context, window: ViewportBuilder) {
        let this = self.clone();
        ctx.show_viewport_deferred(id(), window, move |ui, _| {
            if ui.ctx().cumulative_frame_nr() < 5 {
                platform::no_frame(TITLE);
            }
            this.ui(ui);
        });
    }

    fn ui(&self, ui: &mut egui::Ui) {
        let (lang, session, data) = {
            let state = self.shared.lock();
            (
                state.settings.lang,
                state.session.clone(),
                state.data.clone(),
            )
        };
        let (Some(session), Some(data)) = (session, data) else {
            return;
        };
        let mut tiles = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        let ctx = ui.ctx().clone();
        let tiles = tiles.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Tiles::new(self.cache.clone(), move || wake(&ctx))
        });
        let scan = Scan {
            lang,
            session: &session,
            data: &data,
        };
        let height = scan.paint(ui, tiles);
        fit(&ctx, height);
        // Récupère les portraits arrivés, et demande les autres.
        tiles.draw(ui.painter(), &[], Default::default(), 1.0, 1.0, |_| {
            Pos2::ZERO
        });
    }
}

/// Donne à la fenêtre la hauteur du panneau, sans déplacer son bas : Windows l'entoure d'une ombre,
/// qui se verrait autour d'une zone vide.
fn fit(ctx: &egui::Context, height: f32) {
    let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
    let (Some(outer), Some(inner)) = (outer, inner) else {
        return;
    };
    if (inner.height() - height).abs() < 1.5 {
        return;
    }
    let top = Pos2::new(outer.left(), outer.bottom() - height);
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(inner.width(), height)));
    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(top));
}

/// Où en est la lecture : dit par la couleur du panneau.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    /// La page à lire n'est pas ouverte.
    Waiting,
    /// Des lignes nouvelles arrivent.
    Busy,
    /// Page reconnue, plus rien de nouveau à l'écran.
    Still,
}

impl Pace {
    fn color(self) -> Color32 {
        match self {
            Self::Waiting => GOLD,
            Self::Busy => CYAN,
            Self::Still => GREEN,
        }
    }
}

#[derive(Clone, Copy)]
struct Scan<'a> {
    lang: Lang,
    session: &'a Session,
    data: &'a Dataset,
}

impl Scan<'_> {
    fn pace(self) -> Pace {
        let busy = |at: Instant| at.elapsed() < BUSY;
        match self.session.current {
            None => Pace::Waiting,
            Some(_) if self.session.progress.is_some_and(busy) => Pace::Busy,
            Some(_) => Pace::Still,
        }
    }

    /// Dessine le panneau et renvoie sa hauteur.
    fn paint(self, ui: &egui::Ui, tiles: &mut Tiles) -> f32 {
        const HEAD: f32 = 78.0;
        const NUMBERS: f32 = 48.0;
        const LINE: f32 = 21.0;
        const STRIP: f32 = 42.0;
        const HINT: f32 = 32.0;
        let open = self.session.current.is_some();
        let numbers = if open { NUMBERS } else { 0.0 };
        let feed = if open { LINE * FEED as f32 + 8.0 } else { 0.0 };
        let strip = if self.session.story { 0.0 } else { STRIP };
        let height = HEAD + numbers + feed + strip + HINT + 8.0;
        let full = ui.max_rect();
        // Posé en bas de la fenêtre, transparente au-dessus.
        let rect = full.with_min_y(full.bottom() - height);
        let painter = ui.painter();
        let pace = self.pace();
        painter.rect_filled(rect, 0.0, Color32::from_rgb(9, 14, 15));
        let glow = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 46.0));
        let tint = pace.color().gamma_multiply(0.16);
        theme::fade(painter, glow, tint, Color32::TRANSPARENT);
        let edge = Stroke::new(1.0, EDGE);
        painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
        let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0));
        painter.rect_filled(top, 0.0, pace.color());

        let inside = rect.shrink2(Vec2::new(MARGIN, 0.0));
        let part = |y: f32, height: f32| {
            let min = Pos2::new(inside.left(), rect.top() + y);
            Rect::from_min_size(min, Vec2::new(inside.width(), height))
        };
        self.head(ui, tiles, part(0.0, HEAD), pace);
        let mut y = HEAD;
        if open {
            self.numbers(painter, part(y, numbers));
            y += numbers;
            self.feed(painter, part(y, feed), LINE);
            y += feed;
        }
        if strip > 0.0 {
            self.strip(painter, tiles, part(y, strip));
            y += strip;
        }
        self.hint(painter, part(y, HINT));
        if pace == Pace::Busy {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        height
    }

    /// Qui ou quoi est lu, dans un viseur que balaie une ligne tant que la lecture avance.
    fn head(self, ui: &egui::Ui, tiles: &mut Tiles, area: Rect, pace: Pace) {
        let (lang, session, painter) = (self.lang, self.session, ui.painter());
        let corner = area.min + Vec2::new(0.0, 14.0);
        let icon = Rect::from_min_size(corner, Vec2::splat(52.0));
        painter.rect_filled(icon, 0.0, BLACK);
        let picture = icon.shrink(4.0);
        match &session.current {
            Some(Page::Trader(id)) => paint_trader(painter, picture, tiles, id),
            Some(Page::Quests) => list_icon(painter, picture.shrink(9.0), BRIGHT),
            Some(Page::Story(_)) => book_icon(painter, picture.shrink(9.0), BRIGHT),
            None => list_icon(painter, picture.shrink(9.0), MUTED),
        }
        if pace == Pace::Busy {
            // Un aller-retour en deux secondes.
            let time = ui.input(|i| i.time) as f32;
            let part = 0.5 - 0.5 * (time * std::f32::consts::PI).cos();
            let y = egui::lerp(picture.y_range(), part);
            let trail = Rect::from_min_max(
                Pos2::new(picture.left(), (y - 12.0).max(picture.top())),
                Pos2::new(picture.right(), y),
            );
            let light = CYAN.gamma_multiply(0.35);
            theme::fade(painter, trail, Color32::TRANSPARENT, light);
            painter.hline(picture.x_range(), y, Stroke::new(1.5, CYAN));
        }
        brackets(painter, icon, pace.color());

        let state = match pace {
            Pace::Waiting => tr(lang, "En attente", "Waiting"),
            Pace::Busy => tr(lang, "Lecture", "Reading"),
            Pace::Still => tr(lang, "À jour", "Up to date"),
        };
        let at = Pos2::new(area.right(), icon.top() + 12.0);
        let font = theme::heavy(13.0);
        let state = painter.text(at, Align2::RIGHT_CENTER, state, font, pace.color());
        let dot = Pos2::new(state.left() - 9.0, state.center().y);
        painter.circle_filled(dot, 3.5, pace.color());
        if let Some(level) = session.reading.level {
            let text = match lang {
                Lang::Fr => format!("Niveau {level}"),
                Lang::En => format!("Level {level}"),
            };
            let at = Pos2::new(area.right(), icon.top() + 38.0);
            painter.text(
                at,
                Align2::RIGHT_CENTER,
                text,
                FontId::proportional(13.0),
                MUTED,
            );
        }

        let (title, about) = self.titles();
        let left = icon.right() + 12.0;
        let room = dot.x - 12.0 - left;
        let galley = painter.layout_no_wrap(title.clone(), theme::heavy(20.0), BRIGHT);
        // Un nom de chapitre peut être long : réduit plutôt que coupé.
        let size = (20.0 * room / galley.size().x).clamp(13.0, 20.0);
        let at = Pos2::new(left, icon.top() + 12.0);
        painter
            .with_clip_rect(Rect::from_min_max(
                area.min,
                Pos2::new(dot.x - 8.0, area.bottom()),
            ))
            .text(at, Align2::LEFT_CENTER, title, theme::heavy(size), BRIGHT);
        let at = Pos2::new(left, icon.top() + 29.0);
        line(painter, at, &about, 13.5, BONE, room);
    }

    fn titles(self) -> (String, String) {
        let (lang, session) = (self.lang, self.session);
        match &session.current {
            Some(Page::Trader(id)) => {
                let known = session.reading.traders.get(id);
                let level = known.and_then(|s| s.level).map(|level| match lang {
                    Lang::Fr => format!("Niveau {}", roman(level)),
                    Lang::En => format!("Level {}", roman(level)),
                });
                let reputation = known.and_then(|s| s.reputation).map(|r| match lang {
                    Lang::Fr => format!("réputation {}", signed(lang, r)),
                    Lang::En => format!("reputation {}", signed(lang, r)),
                });
                let about: Vec<_> = level.into_iter().chain(reputation).collect();
                (trader_name(lang, id).to_owned(), about.join(", "))
            }
            Some(Page::Quests) => (
                tr(lang, "Quêtes acceptées", "Accepted quests").to_owned(),
                tr(lang, "« Personnage », « Quêtes »", "“Character”, “Tasks”").to_owned(),
            ),
            Some(Page::Story(name)) => {
                let id = Chapter::named(name).map(|c| c.id);
                let title = id.map_or(name.clone(), |id| chapter_name(lang, id, self.chapter()));
                (
                    title,
                    tr(lang, "Chapitre de l'histoire", "Story chapter").to_owned(),
                )
            }
            None => (
                tr(lang, "Rien à lire ici", "Nothing to read here").to_owned(),
                tr(lang, "Page du jeu non reconnue", "Game page not recognized").to_owned(),
            ),
        }
    }

    /// Chapitre ouvert, tel que lu jusqu'ici.
    fn chapter(&self) -> Option<&ChapterRecord> {
        let Some(Page::Story(name)) = &self.session.current else {
            return None;
        };
        let all = &self.session.reading.story;
        let known = Chapter::named(name).and_then(|c| all.get(c.id));
        known.or_else(|| all.values().find(|r| r.name == *name))
    }

    fn numbers(self, painter: &Painter, area: Rect) {
        let (lang, reading) = (self.lang, &self.session.reading);
        let all: Vec<(usize, &str, Color32)> = match &self.session.current {
            Some(Page::Trader(id)) => {
                let [done, current] = reading.tally(&self.data.game, id);
                let seen = reading.count(&self.data.game, id);
                vec![
                    (seen, tr(lang, "quêtes lues", "quests read"), BRIGHT),
                    (done, tr(lang, "terminées", "completed"), GREEN),
                    (current, tr(lang, "en cours", "in progress"), GOLD),
                ]
            }
            Some(Page::Quests) => {
                let mut all = vec![(
                    reading.accepted(),
                    tr(lang, "quêtes lues", "quests read"),
                    BRIGHT,
                )];
                if reading.unlisted() > 0 {
                    let name = tr(lang, "hors catalogue", "not in the catalog");
                    all.push((reading.unlisted(), name, GOLD));
                }
                all
            }
            Some(Page::Story(_)) => {
                let steps = self.chapter().map_or(&[][..], |r| &r.steps);
                let count = |state| steps.iter().filter(|s| s.state == state).count();
                vec![
                    (steps.len(), tr(lang, "étapes lues", "steps read"), BRIGHT),
                    (
                        count(StepState::Done),
                        tr(lang, "terminées", "completed"),
                        GREEN,
                    ),
                    (count(StepState::Todo), tr(lang, "à faire", "to do"), GOLD),
                ]
            }
            None => Vec::new(),
        };
        let width = area.width() / 3.0;
        for (i, (value, name, color)) in all.into_iter().enumerate() {
            let left = area.left() + width * i as f32;
            if i > 0 {
                let y = area.top() + 4.0..=area.top() + 36.0;
                painter.vline(left - 10.0, y, Stroke::new(1.0, EDGE));
            }
            let color = if value == 0 { MUTED } else { color };
            let at = Pos2::new(left, area.top());
            painter.text(at, Align2::LEFT_TOP, value, theme::heavy(22.0), color);
            let at = Pos2::new(left, area.top() + 25.0);
            line(painter, at, name, 12.5, MUTED, width - 14.0);
        }
    }

    /// Dernières lignes reconnues, la plus récente en haut.
    fn feed(self, painter: &Painter, area: Rect, height: f32) {
        painter.rect_filled(area, 0.0, Color32::from_black_alpha(150));
        let feed = &self.session.feed;
        if feed.is_empty() {
            let text = tr(
                self.lang,
                "Les quêtes reconnues s'affichent ici.",
                "Recognized quests show up here.",
            );
            let font = FontId::proportional(13.0);
            painter.text(area.center(), Align2::CENTER_CENTER, text, font, MUTED);
            return;
        }
        for (i, (text, sight)) in feed.iter().rev().take(FEED).enumerate() {
            let y = area.top() + 4.0 + height * i as f32;
            let strength = [1.0, 0.72, 0.5][i.min(2)];
            let corner = Pos2::new(area.left() + 8.0, y + 3.5);
            let mark = Rect::from_min_size(corner, Vec2::splat(14.0));
            let (shape, color) = match sight {
                Sight::Done => (Some(Mark::Done), GREEN),
                Sight::Current => (Some(Mark::Todo), GOLD),
                Sight::Failed => (None, RED),
                Sight::Locked | Sight::Plain => (None, MUTED),
            };
            let color = color.gamma_multiply(strength);
            match shape {
                Some(shape) => paint_mark(painter, mark, shape, color),
                None => {
                    let square = Rect::from_center_size(mark.center(), Vec2::splat(6.0));
                    painter.rect_filled(square, 0.0, color);
                }
            }
            let at = Pos2::new(mark.right() + 9.0, y + 1.5);
            let ink = if i == 0 { BRIGHT } else { BONE };
            let room = area.right() - 8.0 - at.x;
            line(painter, at, text, 13.5, ink.gamma_multiply(strength), room);
        }
    }

    /// Ce qui est déjà lu : un portrait par marchand, puis l'onglet « Quêtes ».
    fn strip(self, painter: &Painter, tiles: &mut Tiles, area: Rect) {
        const GAP: f32 = 5.0;
        let session = self.session;
        let traders = expected(self.data, session);
        let count = traders.len() as f32 + 1.0;
        let side = ((area.width() - GAP * (count - 1.0) - 8.0) / count).min(28.0);
        let cell = |i: usize, extra: f32| {
            let left = area.left() + (side + GAP) * i as f32 + extra;
            Rect::from_min_size(Pos2::new(left, area.top() + 9.0), Vec2::splat(side))
        };
        let finish = |rect: Rect, current: bool, read: bool| {
            if !current && !read {
                painter.rect_filled(rect, 0.0, Color32::from_black_alpha(165));
            }
            let edge = if current { CYAN } else { EDGE };
            let edge = Stroke::new(if current { 1.5 } else { 1.0 }, edge);
            painter.rect_stroke(rect, 0.0, edge, StrokeKind::Outside);
            if read {
                let bar = Rect::from_min_max(
                    Pos2::new(rect.left(), rect.bottom() - 3.0),
                    rect.right_bottom(),
                );
                painter.rect_filled(bar, 0.0, GREEN);
            }
        };
        for (i, id) in traders.iter().enumerate() {
            let rect = cell(i, 0.0);
            painter.rect_filled(rect, 0.0, BLACK);
            paint_trader(painter, rect, tiles, id);
            let current = matches!(&session.current, Some(Page::Trader(t)) if t == id);
            let read = session.reading.count(&self.data.game, id) > 0;
            finish(rect, current, read);
        }
        // Un peu à l'écart : ce n'est plus la page des marchands.
        let rect = cell(traders.len(), 8.0);
        painter.rect_filled(rect, 0.0, BLACK);
        list_icon(painter, rect.shrink(side * 0.25), BONE);
        let current = session.current == Some(Page::Quests);
        finish(rect, current, session.reading.accepted() > 0);
    }

    /// Quoi faire maintenant dans le jeu.
    fn hint(self, painter: &Painter, area: Rect) {
        let (lang, session) = (self.lang, self.session);
        let tab = tr(
            lang,
            "Ensuite : « Personnage », « Quêtes », « Annexes ».",
            "Next: “Character”, “Tasks” tab.",
        );
        let traders = expected(self.data, session);
        let next = traders.iter().find(|id| {
            let current = matches!(&session.current, Some(Page::Trader(t)) if t == *id);
            !current && session.reading.count(&self.data.game, id) == 0
        });
        let mut color = BONE;
        let text = match &session.current {
            Some(Page::Trader(id)) => {
                let seen = session.reading.count(&self.data.game, id);
                let [done, _] = session.reading.tally(&self.data.game, id);
                if seen >= ENOUGH && done == 0 {
                    color = GOLD;
                    tr(
                        lang,
                        "Aucune quête terminée vue : « Voir complétées » est-il coché\u{a0}?",
                        "No completed quest seen: is “Show completed” ticked?",
                    )
                    .to_owned()
                } else if let Some(next) = next {
                    let name = trader_name(lang, next);
                    match lang {
                        Lang::Fr => format!("Défiler jusqu'en bas. Ensuite : {name}."),
                        Lang::En => format!("Scroll to the bottom. Next: {name}."),
                    }
                } else if session.reading.accepted() == 0 {
                    tab.to_owned()
                } else {
                    finish(lang)
                }
            }
            Some(Page::Quests) => {
                let then = match (next, lang) {
                    (Some(next), Lang::Fr) => format!("Ensuite : {}.", trader_name(lang, next)),
                    (Some(next), Lang::En) => format!("Next: {}.", trader_name(lang, next)),
                    (None, _) => finish(lang),
                };
                match lang {
                    Lang::Fr => format!("Défiler jusqu'en bas. {then}"),
                    Lang::En => format!("Scroll to the bottom. {then}"),
                }
            }
            Some(Page::Story(_)) => tr(
                lang,
                "Déplier la liste, défiler, puis ouvrir le chapitre suivant.",
                "Unfold the list, scroll, then open the next chapter.",
            )
            .to_owned(),
            None if session.story => tr(
                lang,
                "Ouvrir « Personnage », « Quêtes », « Histoire ».",
                "Open “Character”, “Tasks” tab, then the story.",
            )
            .to_owned(),
            None => match next {
                Some(next) => {
                    let name = trader_name(lang, next);
                    match lang {
                        Lang::Fr => format!("Ouvrir « Marchands », {name}, onglet « Quêtes »."),
                        Lang::En => format!("Open “Traders”, {name}, “Tasks” tab."),
                    }
                }
                None if session.reading.accepted() == 0 => tab.to_owned(),
                None => finish(lang),
            },
        };
        let at = area.min + Vec2::new(0.0, 8.0);
        lines(painter, at, &text, 13.5, color, area.width(), 1);
    }
}

fn finish(lang: Lang) -> String {
    tr(
        lang,
        "Puis terminer dans Tarkov Raidbook.",
        "Then finish in Tarkov Raidbook.",
    )
    .to_owned()
}

/// Coins d'un viseur.
fn brackets(painter: &Painter, rect: Rect, color: Color32) {
    const LENGTH: f32 = 11.0;
    let ink = Stroke::new(2.0, color);
    for (corner, x, y) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([corner, corner + Vec2::new(x * LENGTH, 0.0)], ink);
        painter.line_segment([corner, corner + Vec2::new(0.0, y * LENGTH)], ink);
    }
}

/// Liste : trois lignes précédées d'un point.
fn list_icon(painter: &Painter, rect: Rect, color: Color32) {
    let ink = Stroke::new((rect.height() * 0.11).max(1.5), color);
    for part in [0.15, 0.5, 0.85] {
        let y = egui::lerp(rect.y_range(), part);
        let x = |part: f32| egui::lerp(rect.x_range(), part);
        painter.line_segment([Pos2::new(x(0.0), y), Pos2::new(x(0.14), y)], ink);
        painter.line_segment([Pos2::new(x(0.3), y), Pos2::new(x(1.0), y)], ink);
    }
}

/// Livre ouvert.
fn book_icon(painter: &Painter, rect: Rect, color: Color32) {
    let ink = Stroke::new(2.0, color);
    let at = |x: f32, y: f32| rect.min + Vec2::new(x, y) * rect.size();
    for side in [0.0, 1.0] {
        let page = vec![
            at(0.5, 0.22),
            at(side, 0.1),
            at(side, 0.8),
            at(0.5, 0.92),
            at(0.5, 0.22),
        ];
        painter.add(egui::Shape::line(page, ink));
    }
}

/// État d'une ligne de quête dans le jeu.
impl From<Option<Row>> for Sight {
    fn from(row: Option<Row>) -> Self {
        match row {
            Some(Row::Done) => Self::Done,
            Some(Row::Current) => Self::Current,
            Some(Row::Locked) => Self::Locked,
            None => Self::Plain,
        }
    }
}
