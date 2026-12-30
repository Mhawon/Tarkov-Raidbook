//! Chapitres de l'histoire, à côté des marchands : l'avancement lu dans le jeu, et le guide du wiki.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use tmo_core::{
    BANNER, Block, CHAPTERS, Catalog, Chapter, ChapterRecord, Client, Lang, Span, StepState, Store,
    StoryPage, StoryStep, same_name, story_art, story_page,
};

use crate::dashboard::{Dashboard, ROW, View, line, row};
use crate::dossier::{MARGIN, TWO_COLUMNS, column, section};
use crate::items::Go;
use crate::overlay::wake;
use crate::quest_card::{GREY, Mark, paint_image, paint_mark, state_box};
use crate::reading::{STORY_STEPS, chapters_read};
use crate::setup::panel;
use crate::state::{Load, Page, Shared, Wiki};
use crate::text::{chapter_name, tr};
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED, RED};
use crate::traders::{Page as Reading, Session};
use crate::widgets::{choice, primary};
use crate::wiki_text;

/// Étapes passées montrées d'office : les dernières.
const RECENT: usize = 6;

/// Ce qui est ouvert dans la fiche d'un chapitre.
#[derive(Default)]
pub struct Sheet {
    /// Onglet « Guide » à la place d'« Avancement ».
    guide: bool,
    /// Partie du guide affichée, par chapitre.
    parts: BTreeMap<String, usize>,
    /// Chapitre dont tout le journal est déplié.
    whole: Option<String>,
    /// La partie vient de changer : revenir à son début.
    turned: bool,
}

/// Icônes et bannières, parmi les images du wiki.
const ART: &str = "story";

/// Livre ouvert : la case « Histoire », avant que le wiki ait répondu et sans lui.
pub fn paint_book(painter: &egui::Painter, middle: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new((size * 0.07).max(1.4), color);
    let at = |x: f32, y: f32| middle + Vec2::new(x, y) * size;
    for side in [-1.0, 1.0] {
        let page = vec![
            at(0.0, -0.24),
            at(side * 0.22, -0.34),
            at(side * 0.5, -0.3),
            at(side * 0.5, 0.28),
            at(side * 0.22, 0.24),
            at(0.0, 0.34),
        ];
        painter.add(Shape::line(page, stroke));
        for y in [-0.12, 0.04] {
            let ends = [at(side * 0.14, y - 0.02), at(side * 0.37, y - 0.05)];
            painter.line_segment(ends, stroke);
        }
    }
    painter.line_segment([at(0.0, -0.24), at(0.0, 0.34)], stroke);
}

/// Tiret ou croix rouge, comme dans le jeu ; les autres états ont le dessin des quêtes.
fn paint_state(painter: &egui::Painter, rect: Rect, state: StepState) {
    let middle = rect.center();
    let arm = rect.width() * 0.22;
    let stroke = Stroke::new(1.8, RED);
    match state {
        StepState::Todo => paint_mark(painter, rect, Mark::Todo, GREY),
        StepState::Done => paint_mark(painter, rect, Mark::Done, GREEN),
        StepState::Skipped | StepState::Failed => {
            painter.circle_stroke(middle, rect.width() / 2.0 - 1.0, Stroke::new(1.5, RED));
            let slopes: &[f32] = match state {
                StepState::Failed => &[1.0, -1.0],
                _ => &[0.0],
            };
            for slope in slopes {
                let arm = Vec2::new(arm, arm * slope);
                painter.line_segment([middle - arm, middle + arm], stroke);
            }
        }
    }
}

/// Chapitres à montrer, avec ce que le profil en sait : en cours, puis pas encore lus, puis finis.
fn chapters<'p>(view: &View<'p>) -> Vec<(String, Option<&'p ChapterRecord>)> {
    let story = &view.profile.story;
    let known = CHAPTERS.iter().map(|c| c.id.to_owned());
    // Un chapitre ajouté au jeu depuis cette version.
    let new = story.keys().filter(|id| Chapter::known(id).is_none());
    let mut all: Vec<_> = known
        .chain(new.cloned())
        .map(|id| {
            let record = story.get(&id);
            (id, record)
        })
        .collect();
    all.sort_by_key(|(_, record)| match record {
        Some(record) if !record.done => 0,
        None => 1,
        Some(_) => 2,
    });
    all
}

fn state_text(lang: Lang, record: Option<&ChapterRecord>) -> (String, Color32) {
    match record {
        None => (
            tr(lang, "Pas lu dans le jeu", "Not read in the game").into(),
            GREY,
        ),
        Some(record) if record.done => (tr(lang, "Terminé", "Completed").into(), GREEN),
        Some(record) => {
            let (done, all) = record.progress();
            let text = match (all - done, lang) {
                (0, _) => tr(lang, "En cours", "In progress").into(),
                (1, Lang::Fr) => "1 étape à faire".into(),
                (n, Lang::Fr) => format!("{n} étapes à faire"),
                (1, Lang::En) => "1 step to do".into(),
                (n, Lang::En) => format!("{n} steps to do"),
            };
            (text, GOLD)
        }
    }
}

/// Un segment par étape principale, dans l'ordre où elles arrivent : la dernière à droite.
fn segments(record: &ChapterRecord) -> Vec<Mark> {
    let main = record.steps.iter().rev();
    let main = main.filter(|s| s.optional != Some(true));
    main.filter_map(|s| match s.state {
        StepState::Todo => Some(Mark::Todo),
        StepState::Done => Some(Mark::Done),
        StepState::Skipped | StepState::Failed => None,
    })
    .collect()
}

impl Shared {
    /// Lit les chapitres ouverts dans le jeu, et les enregistre au fur et à mesure.
    fn read_story(&self) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        state.session = Some(Session::story(mode));
        // La carte cacherait la page.
        state.visible = false;
    }

    /// Lecture de l'histoire en cours dans ce mode.
    fn story_session(&self) -> Option<Session> {
        let state = self.lock();
        let session = state.session.as_ref();
        let own = session.filter(|s| s.story && s.mode == state.settings.mode);
        own.cloned()
    }

    fn load_story(
        &self,
        chapter: &'static Chapter,
        cache: std::path::PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        self.lock().story.insert(chapter.id, Load::Loading);
        let shared = self.clone();
        std::thread::spawn(move || {
            let loaded = story_page(&Client::default(), &Store::new(cache), chapter);
            let loaded = loaded.map_or_else(
                |error| Load::Failed(error.to_string()),
                |page| Load::Ready(Arc::new(page)),
            );
            shared.lock().story.insert(chapter.id, loaded);
            repaint();
        });
    }
}

impl Dashboard {
    /// Icône (`end` vide) ou bannière d'un chapitre.
    fn story_image(&self, ctx: &egui::Context, id: &str, end: &str) -> Option<String> {
        let art = self.shared.lock().wiki.get(ART).cloned();
        match art {
            Some(Wiki::Ready(images)) => {
                let caption = format!("{id}{end}");
                let image = images.iter().find(|i| i.caption == caption)?;
                Some(image.preview.clone())
            }
            Some(_) => None,
            None => {
                let (ctx, cache) = (ctx.clone(), self.cache.clone());
                let done = move || wake(&ctx);
                self.shared.load_images(ART.to_owned(), done, move || {
                    story_art(&Client::default(), &Store::new(cache))
                });
                None
            }
        }
    }

    /// Case « Histoire » du bandeau, toujours affichée.
    pub(crate) fn story_tab(&mut self, ui: &mut egui::Ui, view: &View, side: f32, name: f32) {
        let lang = view.settings.lang;
        let size = Vec2::new(side, side + name);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let bright = self.story || response.hovered();
        let painter = ui.painter();
        let fill = if self.story {
            theme::CHOSEN
        } else {
            theme::PANEL
        };
        painter.rect_filled(rect, 0.0, fill);
        let (picture, label) = rect.split_top_bottom_at_y(rect.top() + side);
        let ink = if bright { BRIGHT } else { BONE };
        paint_book(painter, picture.center(), side * 0.56, ink);
        let title = tr(lang, "Histoire", "Story");
        let font = FontId::proportional(13.0);
        let at = Pos2::new(label.center().x, label.top() + 1.0);
        painter.text(at, Align2::CENTER_TOP, title, font, ink);
        let edge = match (self.story, response.hovered()) {
            (true, _) => BRIGHT,
            (_, true) => GREY,
            _ => theme::EDGE,
        };
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        if self.story {
            theme::fold(painter, rect, 11.0);
        }
        let open = view.profile.story.values().filter(|r| !r.done).count();
        if open > 0 {
            let galley = painter.layout_no_wrap(open.to_string(), theme::heavy(13.5), theme::BLACK);
            let size = Vec2::new((galley.size().x + 9.0).max(20.0), 18.0);
            let badge = Rect::from_min_size(rect.min, size);
            painter.rect_filled(badge, 0.0, BONE);
            painter.galley(badge.center() - galley.size() / 2.0, galley, theme::BLACK);
        }
        let hint = match lang {
            Lang::Fr => format!("{title}\nChapitres en cours : {open}"),
            Lang::En => format!("{title}\nChapters in progress: {open}"),
        };
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.on_hover_text(hint).clicked() {
            self.story = true;
        }
    }

    /// Liste des chapitres, à la place de celle des quêtes.
    pub(crate) fn story_list(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let ctx = ui.ctx().clone();
        self.card(&ctx, view).raid_bar(ui, view.data);
        ui.label(theme::title(tr(lang, "Histoire", "Story"), 22.0));
        ui.add_space(4.0);
        let all = chapters(view);
        // La fiche suit le chapitre ouvert dans le jeu.
        let read = self.shared.story_session().and_then(|s| s.current);
        if read != self.reading {
            if let Some(Reading::Story(name)) = &read {
                let own = |(id, record): &&(String, Option<&ChapterRecord>)| {
                    Chapter::named(name).is_some_and(|c| c.id == id)
                        || record.is_some_and(|r| r.name == *name)
                };
                if let Some((id, _)) = all.iter().find(own) {
                    self.chapter = Some(id.clone());
                }
            }
            self.reading = read;
        }
        if self.chapter.is_none() {
            self.chapter = all.first().map(|(id, _)| id.clone());
        }
        if self.shared.story_session().is_none() {
            let text = tr(lang, "Lire dans le jeu", "Read in the game");
            let size = Vec2::new(ui.available_width(), 30.0);
            let hint = tr(
                lang,
                "Relève les étapes de chaque chapitre ouvert dans le jeu",
                "Reads the steps of every chapter opened in the game",
            );
            let button = primary(text).min_size(size);
            if ui.add(button).on_hover_text(hint).clicked() {
                self.shared.read_story();
                wake(ui.ctx());
            }
            ui.add_space(6.0);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical()
            .id_salt("chapters")
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut group = "";
                for (id, record) in all {
                    let name = match record {
                        Some(record) if record.done => tr(lang, "Terminés", "Completed"),
                        Some(_) => tr(lang, "En cours", "In progress"),
                        None => tr(lang, "Pas lus dans le jeu", "Not read in the game"),
                    };
                    if name != group {
                        ui.add_space(if group.is_empty() { 2.0 } else { 12.0 });
                        ui.label(RichText::new(name).size(12.5).color(MUTED));
                        group = name;
                    }
                    self.chapter_row(ui, lang, &id, record);
                }
            });
    }

    fn chapter_row(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        id: &str,
        record: Option<&ChapterRecord>,
    ) {
        let selected = self.chapter.as_deref() == Some(id);
        let (rect, response) = row(ui, ROW, selected);
        let icon = Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::splat(ROW - 12.0));
        match self.story_image(ui.ctx(), id, "") {
            Some(url) => paint_image(ui.painter(), icon, &mut self.tiles, &url),
            None => paint_book(ui.painter(), icon.center(), 22.0, GREY),
        }
        if record.is_none() && !selected {
            let veil = Color32::from_black_alpha(110);
            ui.painter().rect_filled(icon, 0.0, veil);
        }
        let ink = match (selected, record) {
            (true, _) => BRIGHT,
            (_, Some(record)) if !record.done => BONE,
            _ => GREY,
        };
        let left = icon.right() + 10.0;
        let width = rect.right() - left - 12.0;
        let marks = record.map(segments).unwrap_or_default();
        let alone = marks.is_empty() && record.is_none_or(|r| r.done);
        let at = Pos2::new(left, rect.top() + if alone { 17.0 } else { 7.0 });
        let name = chapter_name(lang, id, record);
        line(ui.painter(), at, &name, 15.0, ink, width);
        let mut under = Pos2::new(left, rect.top() + 29.0);
        let mut room = width;
        if !marks.is_empty() {
            let length = (width * 0.35).clamp(28.0, 64.0);
            let bar = Rect::from_min_size(under + Vec2::new(0.0, 4.0), Vec2::new(length, 9.0));
            theme::segments(ui.painter(), bar, &marks);
            under.x += length + 10.0;
            room -= length + 10.0;
        }
        // Le titre du groupe dit déjà le reste.
        if record.is_some_and(|r| !r.done) {
            let (text, color) = state_text(lang, record);
            line(ui.painter(), under, &text, 12.5, color, room);
        }
        if response.clicked() {
            self.chapter = Some(id.to_owned());
        }
    }

    /// Fiche du chapitre choisi.
    pub(crate) fn story_sheet(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let Some(id) = self.chapter.clone() else {
            return;
        };
        let record = view.profile.story.get(&id);
        let banner = self.story_image(ui.ctx(), &id, BANNER);
        self.scene(Page::Quests, banner.as_ref());
        let chapter = Chapter::known(&id);
        let page = chapter.map(|chapter| {
            let known = self.shared.lock().story.get(chapter.id).cloned();
            known.unwrap_or_else(|| {
                let ctx = ui.ctx().clone();
                let done = move || wake(&ctx);
                self.shared.load_story(chapter, self.cache.clone(), done);
                Load::Loading
            })
        });
        let mut go = Go::default();
        egui::ScrollArea::vertical()
            .id_salt(("chapter", &id))
            .auto_shrink(false)
            .show(ui, |ui| {
                let frame = Frame::new().inner_margin(Margin::same(MARGIN as i8));
                frame.show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    let name = chapter_name(lang, &id, record);
                    self.chapter_head(ui, lang, &name, record, banner.as_deref());
                    ui.add_space(10.0);
                    self.story_reading(ui, lang);
                    self.chapter_tabs(ui, lang, &id, record, chapter.is_some());
                    match (chapter.zip(page.as_ref()), self.sheet.guide) {
                        (Some((chapter, page)), true) => {
                            self.guide(ui, view, chapter, page, record.is_none(), &mut go);
                        }
                        (page, _) => {
                            let ready = page.and_then(|(_, page)| match page {
                                Load::Ready(page) => Some(Arc::clone(page)),
                                _ => None,
                            });
                            self.progress(ui, view, &id, record, ready.as_deref(), &mut go);
                        }
                    }
                });
            });
        if let Some(item) = go.item {
            self.shared.lock().open_item(&item);
            ui.ctx().request_repaint();
        }
        if let Some(quest) = go.quest {
            self.story = false;
            self.selected = Some(quest);
            ui.ctx().request_repaint();
        }
    }

    /// Bannière du jeu, avec le nom à gauche et l'état à droite.
    fn chapter_head(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        name: &str,
        record: Option<&ChapterRecord>,
        banner: Option<&str>,
    ) {
        let width = ui.available_width();
        let size = Vec2::new(width, (width / 6.6).clamp(100.0, 150.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0.0, theme::BLACK);
        if let Some(url) = banner
            && let crate::tiles::Image::Ready(texture, real) = self.tiles.image(url)
        {
            painter.image(texture, rect, theme::cover(real, size), Color32::WHITE);
        }
        // Le nom reste lisible sur une image claire.
        let mut veil = egui::Mesh::default();
        let (dark, clear) = (Color32::from_black_alpha(215), Color32::TRANSPARENT);
        let end = rect.left() + width * 0.6;
        for (x, color) in [(rect.left(), dark), (end, clear)] {
            veil.colored_vertex(Pos2::new(x, rect.top()), color);
            veil.colored_vertex(Pos2::new(x, rect.bottom()), color);
        }
        veil.add_triangle(0, 1, 2);
        veil.add_triangle(1, 2, 3);
        painter.add(Shape::mesh(veil));
        let (text, color) = match record {
            Some(record) if !record.done => (tr(lang, "En cours", "In progress").into(), GOLD),
            _ => state_text(lang, record),
        };
        let font = theme::heavy(14.0);
        let galley = painter.layout_no_wrap(text, font, color);
        let side = (galley.size().x + 32.0).max(110.0);
        let plate = rect.with_min_x(rect.right() - side);
        painter.rect_filled(plate, 0.0, Color32::from_black_alpha(190));
        painter.rect_filled(plate.with_max_x(plate.left() + 3.0), 0.0, color);
        painter.galley(plate.center() - galley.size() / 2.0, galley, color);
        let marks = record.map(segments).unwrap_or_default();
        // La progression prend place sous le nom.
        let lift = if marks.is_empty() { 0.0 } else { -14.0 };
        if let Some(record) = record.filter(|_| !marks.is_empty()) {
            let at = rect.left_center() + Vec2::new(22.0, 20.0);
            let length = (marks.len() as f32 * 16.0).clamp(80.0, 220.0);
            let bar = Rect::from_min_size(at, Vec2::new(length, 11.0));
            theme::segments(&painter, bar, &marks);
            let (done, all) = record.progress();
            let text = match lang {
                Lang::Fr => format!("{done} sur {all} étapes connues"),
                Lang::En => format!("{done} of {all} known steps"),
            };
            let at = bar.right_center() + Vec2::new(12.0, 0.0);
            let font = FontId::proportional(13.5);
            painter.text(at, Align2::LEFT_CENTER, text, font, BONE);
        }
        let at = rect.left_center() + Vec2::new(22.0, -20.0 + lift);
        let label = tr(lang, "Chapitre", "Chapter");
        painter.text(
            at,
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            MUTED,
        );
        let at = rect.left_center() + Vec2::new(22.0, 8.0 + lift);
        painter.text(at, Align2::LEFT_CENTER, name, theme::heavy(30.0), BRIGHT);
        let edge = Stroke::new(1.0, theme::EDGE);
        painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
    }

    /// Lecture en cours : quoi faire dans le jeu, et ce qui est déjà lu.
    fn story_reading(&self, ui: &mut egui::Ui, lang: Lang) {
        let Some(session) = self.shared.story_session() else {
            return;
        };
        let raid = self.shared.lock().raid.is_some();
        panel(ui, |ui| {
            ui.horizontal(|ui| {
                let title = tr(lang, "Lecture du jeu en cours", "Reading the game");
                ui.label(theme::title(title, 17.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary(tr(lang, "Terminer", "Finish"))).clicked() {
                        self.shared.lock().session = None;
                        wake(ui.ctx());
                    }
                });
            });
            if raid {
                let text = tr(
                    lang,
                    "En pause : une partie est en cours.",
                    "Paused: a raid is running.",
                );
                ui.label(RichText::new(text).color(GOLD));
            }
            let open = tr(
                lang,
                "Dans le jeu, ouvrir « Personnage », onglet « Quêtes », puis « Histoire ».",
                "In the game, open “Character”, the “Tasks” tab, then the story.",
            );
            let steps = STORY_STEPS.map(|(fr, en)| tr(lang, fr, en));
            for text in [open].into_iter().chain(steps) {
                ui.add(egui::Label::new(RichText::new(text).color(BONE)).wrap());
            }
            let read = chapters_read(lang, &session);
            if !read.is_empty() {
                let text = format!("{} {read}", tr(lang, "Déjà lus :", "Already read:"));
                ui.add(egui::Label::new(RichText::new(text).color(GREEN)).wrap());
            }
        });
        ui.add_space(6.0);
    }

    fn edit_chapter(&self, ctx: &egui::Context, edit: impl FnOnce(&mut tmo_core::Profile)) {
        let mut state = self.shared.lock();
        let mode = state.settings.mode;
        edit(state.profiles.edit(mode));
        drop(state);
        wake(ctx);
    }

    /// Avancement ou guide, et les actions rares.
    fn chapter_tabs(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        id: &str,
        record: Option<&ChapterRecord>,
        guided: bool,
    ) {
        ui.horizontal(|ui| {
            if guided {
                let tabs = [
                    (false, tr(lang, "Avancement", "Progress")),
                    (true, tr(lang, "Guide", "Guide")),
                ];
                choice(ui, &mut self.sheet.guide, &tabs);
            }
            let Some(record) = record else {
                return;
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("…", |ui| {
                    let text = if record.done {
                        tr(lang, "Marquer en cours", "Mark in progress")
                    } else {
                        tr(lang, "Marquer terminé", "Mark completed")
                    };
                    if ui.button(text).clicked() {
                        self.edit_chapter(ui.ctx(), |profile| {
                            if let Some(record) = profile.story.get_mut(id) {
                                record.done = !record.done;
                            }
                        });
                    }
                    let text = tr(lang, "Effacer ce qui a été lu", "Erase what was read");
                    if ui.button(text).clicked() {
                        self.edit_chapter(ui.ctx(), |profile| {
                            profile.story.remove(id);
                        });
                        // Une lecture en route le remettrait aussitôt.
                        if let Some(session) = &mut self.shared.lock().session {
                            session.reading.story.remove(id);
                        }
                    }
                })
                .response
                .on_hover_text(tr(lang, "Autres actions", "More actions"));
            });
        });
    }

    /// Ce qui est à faire, puis ce qui s'est passé.
    fn progress(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        id: &str,
        record: Option<&ChapterRecord>,
        page: Option<&StoryPage>,
        go: &mut Go,
    ) {
        let lang = view.settings.lang;
        let Some(record) = record else {
            let text = tr(
                lang,
                "Ce chapitre n'a pas encore été lu dans le jeu, ou n'y est pas commencé.",
                "This chapter has not been read in the game yet, or is not started there.",
            );
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
            if let Some(page) = page.filter(|page| !page.start.is_empty()) {
                ui.add_space(10.0);
                let catalog = self.story_catalog(ui.ctx(), view);
                panel(ui, |ui| {
                    let title = tr(lang, "Comment le commencer", "How to start it");
                    ui.label(theme::title(title, 17.0));
                    self.blocks(ui, lang, &catalog, &page.start, go);
                });
            }
            return;
        };
        let all = || record.steps.iter().enumerate();
        let open = |s: &StoryStep| s.state == StepState::Todo;
        let mut asked = None;
        let mut any = false;
        for (title, optional) in [
            (tr(lang, "À faire maintenant", "To do now"), false),
            (tr(lang, "Facultatif", "Optional"), true),
        ] {
            let mine = all().filter(|(_, s)| open(s) && (s.optional == Some(true)) == optional);
            let mine: Vec<_> = mine.collect();
            if mine.is_empty() {
                continue;
            }
            any = true;
            section(ui, title);
            for (i, step) in mine {
                let part = page.and_then(|page| part_about(page, &step.text));
                if self.step_card(ui, lang, id, i, step, part.is_some()) {
                    asked = part;
                }
            }
        }
        if let Some(part) = asked {
            self.sheet.guide = true;
            self.sheet.parts.insert(id.to_owned(), part);
        }
        if !any && !record.done {
            ui.add_space(8.0);
            let text = tr(
                lang,
                "Aucune étape à faire connue. Relire ce chapitre dans le jeu.",
                "No known step to do. Read this chapter in the game again.",
            );
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
        }
        let past: Vec<_> = all().filter(|(_, s)| !open(s)).collect();
        if past.is_empty() {
            return;
        }
        section(ui, tr(lang, "Journal", "Journal"));
        let whole = self.sheet.whole.as_deref() == Some(id) || past.len() <= RECENT + 1;
        let shown = if whole { past.len() } else { RECENT };
        // Frise : les marques sont reliées, la plus récente en haut.
        let mut above: Option<Rect> = None;
        for (i, step) in &past[..shown] {
            let mark = self.step(ui, lang, id, *i, step);
            if let Some(above) = above {
                let x = mark.center().x;
                let ends = [
                    Pos2::new(x, above.bottom() + 2.0),
                    Pos2::new(x, mark.top() - 2.0),
                ];
                ui.painter()
                    .line_segment(ends, Stroke::new(1.5, theme::EDGE));
            }
            above = Some(mark);
            ui.add_space(9.0);
        }
        if past.len() > RECENT + 1 {
            ui.add_space(4.0);
            let text = match (whole, lang) {
                (true, _) => tr(lang, "Réduire", "Show less").to_owned(),
                (_, Lang::Fr) => {
                    format!("Afficher les {} étapes précédentes", past.len() - shown)
                }
                (_, Lang::En) => format!("Show the {} earlier steps", past.len() - shown),
            };
            if ui.button(text).clicked() {
                self.sheet.whole = (!whole).then(|| id.to_owned());
            }
        }
    }

    /// Étape à faire, dans son cadre. Vrai si sa partie du guide est demandée.
    fn step_card(
        &self,
        ui: &mut egui::Ui,
        lang: Lang,
        id: &str,
        index: usize,
        step: &StoryStep,
        guided: bool,
    ) -> bool {
        let optional = step.optional == Some(true);
        let frame = Frame::new()
            .fill(theme::PANEL)
            .stroke(Stroke::new(1.0, theme::EDGE))
            .inner_margin(Margin::symmetric(16, 12));
        let mut asked = false;
        let shown = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if guided {
                    let hint = tr(lang, "Ouvrir cette étape du guide", "Open it in the guide");
                    let button = ui.button(tr(lang, "Guide", "Guide"));
                    asked = button.on_hover_text(hint).clicked();
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    self.step(ui, lang, id, index, step);
                });
            });
        });
        let rect = shown.response.rect;
        let side = rect.with_max_x(rect.left() + 3.0);
        ui.painter()
            .rect_filled(side, 0.0, if optional { GREY } else { GOLD });
        ui.add_space(6.0);
        asked
    }

    fn step(
        &self,
        ui: &mut egui::Ui,
        lang: Lang,
        id: &str,
        index: usize,
        step: &StoryStep,
    ) -> Rect {
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let (hint, change) = match step.state {
                StepState::Todo => (tr(lang, "Marquer comme faite", "Mark as done"), true),
                StepState::Done => (tr(lang, "Remettre à faire", "Put back to do"), true),
                StepState::Skipped => (tr(lang, "Laissée de côté", "Left aside"), false),
                StepState::Failed => (tr(lang, "Échouée", "Failed"), false),
            };
            let (clicked, mark) = if change {
                let mark = if step.state == StepState::Done {
                    Mark::Done
                } else {
                    Mark::Todo
                };
                let response = state_box(ui, mark).on_hover_text(hint);
                (response.clicked(), response.rect)
            } else {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                paint_state(ui.painter(), rect.shrink(1.0), step.state);
                response.on_hover_text(hint);
                (false, rect)
            };
            if clicked {
                self.edit_chapter(ui.ctx(), |profile| {
                    let steps = profile.story.get_mut(id).map(|r| &mut r.steps);
                    if let Some(step) = steps.and_then(|s| s.get_mut(index)) {
                        step.state = match step.state {
                            StepState::Todo => StepState::Done,
                            _ => StepState::Todo,
                        };
                    }
                });
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let todo = step.state == StepState::Todo;
                let (size, ink) = if todo { (16.5, BRIGHT) } else { (14.5, MUTED) };
                let text = RichText::new(&step.text).size(size).color(ink);
                ui.add(egui::Label::new(text).wrap());
                if !step.hint.is_empty() {
                    let hint = RichText::new(&step.hint).size(13.0).color(MUTED);
                    ui.add(egui::Label::new(hint).wrap());
                }
                if let Some((done, asked)) = step.count.filter(|(_, n)| todo && *n > 1) {
                    ui.add_space(4.0);
                    count_bar(ui, done, asked);
                }
            });
            mark
        });
        row.inner
    }

    /// Guide du wiki : son sommaire, et une seule partie à la fois. La liste complète des étapes
    /// est à la fin : elle dévoile l'histoire.
    fn guide(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        chapter: &'static Chapter,
        page: &Load<StoryPage>,
        unread: bool,
        go: &mut Go,
    ) {
        let lang = view.settings.lang;
        ui.add_space(10.0);
        let page = match page {
            Load::Ready(page) => Arc::clone(page),
            Load::Loading => {
                let text = tr(lang, "Lecture du wiki…", "Reading the wiki…");
                ui.label(RichText::new(text).color(MUTED));
                return;
            }
            Load::Failed(_) => {
                let text = tr(lang, "Wiki injoignable.", "Wiki unreachable.");
                ui.label(RichText::new(text).color(MUTED));
                if ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                    self.shared.lock().story.remove(chapter.id);
                    ui.ctx().request_repaint();
                }
                return;
            }
        };
        let catalog = self.story_catalog(ui.ctx(), view);
        let words = |spans: &[Span]| -> String {
            let words = wiki_text::line(lang, &catalog, spans);
            words.into_iter().map(|w| w.text).collect()
        };
        let start = tr(lang, "Commencer le chapitre", "Start the chapter");
        let steps = tr(
            lang,
            "Toutes les étapes (dévoile la suite)",
            "Every step (spoilers)",
        );
        let entry = |title: String, ending: &str, blocks| Entry {
            title,
            ending: ending.to_owned(),
            blocks,
        };
        let mut parts = vec![entry(start.to_owned(), "", page.start.as_slice())];
        let guide = page.guide.iter();
        parts.extend(guide.map(|part| entry(words(&part.title), &part.ending, &part.blocks)));
        parts.push(entry(steps.to_owned(), "", &page.steps));
        let last = parts.len() - 1;
        let first = usize::from((!unread || page.start.is_empty()) && last > 1);
        let before = self.sheet.parts.get(chapter.id).copied();
        let mut chosen = before.unwrap_or(first).min(last);
        let was = chosen;
        let width = ui.available_width();
        if width >= TWO_COLUMNS {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                column(ui, INDEX, |ui| index(ui, lang, &parts, &mut chosen));
                ui.add_space(24.0);
                column(ui, width - INDEX - 24.0, |ui| {
                    self.guide_part(ui, lang, &catalog, &parts, &mut chosen, go);
                    source(ui, lang, chapter);
                });
            });
        } else {
            let title = &parts[chosen].title;
            ui.menu_button(
                format!("{} {title}", tr(lang, "Sommaire :", "Contents:")),
                |ui| {
                    ui.set_width(INDEX);
                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| index(ui, lang, &parts, &mut chosen));
                },
            );
            ui.add_space(8.0);
            self.guide_part(ui, lang, &catalog, &parts, &mut chosen, go);
            source(ui, lang, chapter);
        }
        if chosen != was {
            self.sheet.parts.insert(chapter.id.to_owned(), chosen);
            self.sheet.turned = true;
            ui.ctx().request_repaint();
        }
    }

    fn guide_part(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        parts: &[Entry],
        chosen: &mut usize,
        go: &mut Go,
    ) {
        let Entry { title, blocks, .. } = &parts[*chosen];
        let title = egui::Label::new(theme::title(title.as_str(), 20.0)).wrap();
        let head = ui.add(title);
        if std::mem::take(&mut self.sheet.turned) && !ui.clip_rect().contains(head.rect.min) {
            head.scroll_to_me(Some(Align::Min));
        }
        ui.add_space(6.0);
        if blocks.is_empty() {
            let text = tr(lang, "Rien sur le wiki.", "Nothing on the wiki.");
            ui.label(RichText::new(text).color(MUTED));
        }
        self.blocks(ui, lang, catalog, blocks, go);
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Sans passer d'une fin à une autre.
            let ending = &parts[*chosen].ending;
            let fits = |i: &usize| {
                let part = &parts[*i];
                let other = !ending.is_empty() && !part.ending.is_empty();
                !part.blocks.is_empty() && !(other && part.ending != *ending)
            };
            let before = (0..*chosen).rev().find(fits);
            // Pas la liste complète des étapes : elle ne s'ouvre que depuis le sommaire.
            let after = (*chosen + 1..parts.len() - 1).find(fits);
            for (text, to) in [
                (tr(lang, "Précédent", "Previous"), before),
                (tr(lang, "Suivant", "Next"), after),
            ] {
                let button = ui.add_enabled(to.is_some(), egui::Button::new(text));
                if let Some(to) = to.filter(|_| button.clicked()) {
                    *chosen = to;
                }
            }
        });
    }

    /// Noms français des objets cités ; vide en attendant.
    fn story_catalog(&self, ctx: &egui::Context, view: &View) -> Arc<Catalog> {
        let (catalog, data) = {
            let state = self.shared.lock();
            (state.catalog.clone(), state.data.clone())
        };
        match (catalog, data) {
            (Some(Load::Ready(catalog)), _) => return catalog,
            (None, Some(data)) if view.settings.lang == Lang::Fr => {
                let ctx = ctx.clone();
                let done = move || wake(&ctx);
                self.shared.load_catalog(&data, self.cache.clone(), done);
            }
            _ => {}
        }
        Arc::default()
    }
}

/// Largeur du sommaire du guide.
const INDEX: f32 = 250.0;

/// Partie du guide qui parle de cette étape : seulement quand le jeu l'écrit en anglais, comme le
/// wiki. Compte aussi « Commencer le chapitre », la première.
fn part_about(page: &StoryPage, step: &str) -> Option<usize> {
    let is = |spans: &[Span]| {
        let title: String = spans.iter().map(|s| s.text.as_str()).collect();
        let title = title.trim().trim_start_matches("(Optional)").trim();
        title.split('/').any(|name| same_name(name, step))
    };
    let about = page.guide.iter().position(|part| {
        let inside = part.blocks.iter().any(|block| match block {
            Block::Heading(spans) => is(spans),
            _ => false,
        });
        is(&part.title) || inside
    });
    about.map(|i| i + 1)
}

/// Fait et demandé : une case par unité tant qu'elles se distinguent.
fn count_bar(ui: &mut egui::Ui, done: u32, asked: u32) {
    let text = format!("{done}/{asked}");
    let font = FontId::proportional(13.5);
    let galley = ui.painter().layout_no_wrap(text, font, BONE);
    let size = Vec2::new(150.0 + 10.0 + galley.size().x, 16.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let bar = Rect::from_min_size(rect.min + Vec2::new(0.0, 3.0), Vec2::new(150.0, 10.0));
    let cells = asked.min(20);
    let full = u64::from(done.min(asked)) * u64::from(cells) / u64::from(asked.max(1));
    let marks: Vec<_> = (0..u64::from(cells))
        .map(|i| if i < full { Mark::Done } else { Mark::Todo })
        .collect();
    theme::segments(ui.painter(), bar, &marks);
    let at = Pos2::new(bar.right() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, BONE);
}

/// Ligne du sommaire, et ce qu'elle ouvre.
struct Entry<'a> {
    title: String,
    ending: String,
    blocks: &'a [Block],
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// Sommaire du guide.
fn index(ui: &mut egui::Ui, lang: Lang, parts: &[Entry], chosen: &mut usize) {
    const NUMBER: f32 = 26.0;
    ui.spacing_mut().item_spacing.y = 1.0;
    let open = parts[*chosen].ending.as_str();
    let mut group = "";
    let mut count = 0;
    for (i, part) in parts.iter().enumerate() {
        let (title, ending) = (&part.title, part.ending.as_str());
        if part.blocks.is_empty() {
            continue;
        }
        if ending != group {
            (group, count) = (ending, 0);
            ui.add_space(8.0);
            let name = match (ending, lang) {
                ("", _) => tr(lang, "Pour toutes les fins", "For every ending").to_owned(),
                (name, Lang::Fr) => format!("Fin « {} »", capital(name)),
                (name, Lang::En) => format!("{} ending", capital(name)),
            };
            if ending.is_empty() {
                ui.label(RichText::new(name).size(12.5).color(MUTED));
            } else {
                // Une seule fin dépliée : le wiki répète pour chacune une trentaine d'étapes.
                let (rect, response) = row(ui, 30.0, false);
                let at = rect.left_center() + Vec2::new(10.0, 0.0);
                let ink = if ending == open { GOLD } else { BONE };
                let font = theme::heavy(14.0);
                ui.painter().text(at, Align2::LEFT_CENTER, name, font, ink);
                if response.clicked() {
                    *chosen = i;
                }
            }
        }
        if !ending.is_empty() && ending != open {
            continue;
        }
        // La première et la dernière encadrent les parties, elles n'en sont pas.
        let number = (i > 0 && i + 1 < parts.len()).then(|| {
            count += 1;
            count.to_string()
        });
        if i > 0 && i + 1 == parts.len() {
            ui.add_space(10.0);
        }
        let left = if number.is_some() { NUMBER } else { 0.0 };
        let width = ui.available_width();
        let font = FontId::proportional(13.5);
        let mut job = egui::text::LayoutJob::simple(
            title.clone(),
            font.clone(),
            Color32::PLACEHOLDER,
            width - left - 22.0,
        );
        job.wrap.max_rows = 2;
        let galley = ui.painter().layout_job(job);
        let selected = i == *chosen;
        let (rect, response) = row(ui, galley.size().y + 14.0, selected);
        let ink = if selected || response.hovered() {
            BRIGHT
        } else {
            BONE
        };
        let at = rect.min + Vec2::new(10.0, 7.0);
        if let Some(number) = number {
            ui.painter().text(at, Align2::LEFT_TOP, number, font, MUTED);
        }
        ui.painter().galley(at + Vec2::new(left, 0.0), galley, ink);
        if response.on_hover_text(title.as_str()).clicked() {
            *chosen = i;
            ui.close();
        }
    }
}

fn source(ui: &mut egui::Ui, lang: Lang, chapter: &Chapter) {
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        let source = tr(
            lang,
            "Textes et images du wiki, en anglais, CC BY-NC-SA.",
            "Text and images from the wiki, CC BY-NC-SA.",
        );
        ui.label(RichText::new(source).size(11.0).color(MUTED));
        let text = tr(lang, "Ouvrir la page", "Open the page");
        ui.hyperlink_to(RichText::new(text).size(11.0), chapter.wiki());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmo_core::StoryPart;

    #[test]
    fn the_guide_part_of_a_step() {
        let spans = |text: &str| {
            vec![Span {
                text: text.to_owned(),
                link: None,
            }]
        };
        let part = |title, inside| StoryPart {
            ending: String::new(),
            title: spans(title),
            blocks: vec![Block::Heading(spans(inside))],
        };
        let page = StoryPage {
            guide: vec![
                part("Locate the fallen plane", "Rewards"),
                part(
                    "(Optional) Find any clues/Retrieve the case",
                    "Visit Prapor",
                ),
            ],
            ..StoryPage::default()
        };
        assert_eq!(part_about(&page, "Locate the fallen plane"), Some(1));
        assert_eq!(part_about(&page, "Retrieve the case"), Some(2));
        assert_eq!(part_about(&page, "Visit Prapor"), Some(2));
        assert_eq!(part_about(&page, "Attendez les informations"), None);
    }
}
