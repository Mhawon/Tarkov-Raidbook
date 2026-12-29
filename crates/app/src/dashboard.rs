//! Tableau de bord : la fenêtre principale, avec les quêtes, le profil et les réglages. Le dossier
//! d'une quête est dans `dossier.rs`.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Pos2, RichText, Sense, Stroke, Vec2, ViewportId,
    text::LayoutJob,
};
use tmo_core::{Dataset, Lang, Profile, Quest, QuestView, Rect, Rules, Status, now, whole};

use crate::chain::reward_hint;
use crate::dossier::{Viewer, marks, portrait};
use crate::engine::Command;
use crate::goals::Goal;
use crate::overlay::wake;
use crate::quest_card::{
    Card, GREY, focus_mark, paint_trader, quest_state, reason_text, search_field,
};
use crate::raid_sheet::photo_of;
use crate::report;
use crate::settings::Settings;
use crate::state::{Page, Shared, TrackerStatus};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT};
use crate::tiles::Tiles;
use crate::tree::Graph;
use crate::widgets::{cross, paint_padlock, roman};

pub const TITLE: &str = "Tarkov Raidbook";

/// Quêtes de la liste.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Taken,
    Available,
    Locked,
    Closed,
    All,
}

impl List {
    fn holds(self, status: Status) -> bool {
        match self {
            Self::Taken => status == Status::Taken,
            Self::Available => matches!(status, Status::Available | Status::Unsure),
            Self::Locked => status == Status::Locked,
            Self::Closed => matches!(status, Status::Done | Status::Failed),
            Self::All => true,
        }
    }

    /// Même couleur que l'état de la quête dans son dossier.
    fn color(self) -> Color32 {
        match self {
            Self::Taken => theme::GOLD,
            Self::Available => theme::CYAN,
            Self::Locked => GREY,
            Self::Closed => theme::GREEN,
            Self::All => BONE,
        }
    }

    /// Point visé, point d'exclamation, cadenas, coche ou liste.
    fn paint(self, painter: &egui::Painter, middle: Pos2, color: Color32) {
        let stroke = Stroke::new(1.6, color);
        let line = |points: &[(f32, f32)]| {
            let points = points.iter().map(|p| middle + Vec2::from(*p)).collect();
            painter.add(egui::Shape::line(points, stroke));
        };
        match self {
            Self::Taken => {
                painter.circle_stroke(middle, 5.5, stroke);
                painter.circle_filled(middle, 2.3, color);
            }
            Self::Available => {
                let bar = Vec2::new(2.6, 8.0);
                let bar = egui::Rect::from_center_size(middle - Vec2::new(0.0, 2.0), bar);
                painter.rect_filled(bar, 1.0, color);
                painter.circle_filled(middle + Vec2::new(0.0, 5.0), 1.6, color);
            }
            Self::Locked => paint_padlock(painter, middle, color),
            Self::Closed => line(&[(-5.0, 0.5), (-1.5, 4.0), (5.0, -4.0)]),
            Self::All => {
                for y in [-4.0, 0.0, 4.0] {
                    painter.circle_filled(middle + Vec2::new(-5.0, y), 1.1, color);
                    line(&[(-2.0, y), (6.0, y)]);
                }
            }
        }
    }

    fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Taken => tr(lang, "Prises", "Taken"),
            Self::Available => tr(lang, "Disponibles", "Available"),
            Self::Locked => tr(lang, "Verrouillées", "Locked"),
            Self::Closed => tr(lang, "Terminées", "Closed"),
            Self::All => tr(lang, "Toutes", "All"),
        }
    }
}

pub struct Dashboard {
    pub(crate) shared: Shared,
    pub(crate) cache: PathBuf,
    pub tiles: Tiles,
    /// `None` jusqu'au premier affichage : dépend de ce que contient le profil.
    list: Option<List>,
    /// Type de quêtes choisi ; aucun : toutes.
    goal: Option<Goal>,
    trader: Option<String>,
    search: String,
    pub(crate) selected: Option<String>,
    /// Chapitres de l'histoire à la place des quêtes, et celui qui est choisi.
    pub(crate) story: bool,
    pub(crate) chapter: Option<String>,
    pub(crate) sheet: crate::story::Sheet,
    /// Page du jeu vue en dernier par la lecture de l'histoire.
    pub(crate) reading: Option<crate::traders::Page>,
    /// Carte choisie dans le dossier d'une quête.
    pub(crate) map: Option<(String, String)>,
    pub(crate) viewer: Option<Viewer>,
    /// Arbre ouvert à la place de la liste et du dossier.
    pub(crate) graph: Option<Graph>,
    pub(crate) items: crate::items::Browser,
    pub(crate) needs: crate::needs::Needs,
    pub(crate) market: crate::market::Page,
    pub(crate) hideout: crate::hideout::Page,
    pub(crate) circle: crate::cultists::Page,
    pub(crate) history: crate::top_bar::History,
    pub(crate) scenery: crate::scenery::Scenery,
    /// Le dossier a dessiné une carte : ses tuiles sont déjà demandées.
    pub(crate) drawn: bool,
}

/// De quoi dessiner une page, copié pour ne pas garder le verrou.
pub struct View<'a> {
    pub settings: &'a Settings,
    pub data: &'a Dataset,
    pub profile: &'a Profile,
    pub rules: &'a Rules<'a>,
}

impl Dashboard {
    pub fn new(shared: Shared, cache: PathBuf, ctx: egui::Context) -> Self {
        let tiles = Tiles::new(cache.clone(), move || {
            ctx.request_repaint_of(ViewportId::ROOT);
        });
        Self {
            shared,
            cache,
            tiles,
            list: None,
            goal: None,
            trader: None,
            search: String::new(),
            selected: None,
            story: false,
            chapter: None,
            sheet: Default::default(),
            reading: None,
            map: None,
            viewer: None,
            graph: None,
            items: Default::default(),
            needs: Default::default(),
            market: Default::default(),
            hideout: Default::default(),
            circle: Default::default(),
            history: Default::default(),
            scenery: Default::default(),
            drawn: false,
        }
    }

    /// Barre du bas, comme dans le jeu : les pages, et rien d'autre. Le reste est en haut.
    pub fn navigation(&self, ui: &mut egui::Ui) {
        let (lang, page) = {
            let state = self.shared.lock();
            (state.settings.lang, state.page)
        };
        let alerts = self.market_alerts(ui.ctx());
        let market = match alerts {
            0 => tr(lang, "MARCHÉ", "MARKET").to_owned(),
            n => format!("{} ({n})", tr(lang, "MARCHÉ", "MARKET")),
        };
        let frame = Frame::new()
            .fill(theme::BLACK)
            .inner_margin(Margin::symmetric(12, 0));
        let bar = egui::Panel::bottom("navigation").frame(frame);
        bar.exact_size(44.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (value, text) in [
                    (Page::Quests, tr(lang, "QUÊTES", "QUESTS")),
                    (Page::Needs, tr(lang, "BESOINS", "NEEDS")),
                    (Page::Items, tr(lang, "ENCYCLOPÉDIE", "ENCYCLOPEDIA")),
                    (Page::Market, &market),
                    (Page::Hideout, tr(lang, "PLANQUE", "HIDEOUT")),
                    (Page::Cultists, tr(lang, "CULTISTES", "CULTISTS")),
                    (Page::Profile, tr(lang, "PERSONNAGE", "CHARACTER")),
                ] {
                    if tab(ui, text, page == value).clicked() {
                        self.shared.lock().page = value;
                        ui.ctx().request_repaint();
                    }
                }
            });
        });
    }

    /// Ce qui a échoué, sur toutes les pages.
    pub fn notices(&self, ui: &mut egui::Ui) {
        let (lang, tracker, notice, setup, reset) = {
            let state = self.shared.lock();
            let notice = state.profile_notice.clone().or(state.notice.clone());
            (
                state.settings.lang,
                state.tracker.clone(),
                notice,
                state.setting_up(),
                state.profile().looks_reset() && !state.setting_up(),
            )
        };
        let failed = match tracker {
            // Le setup le dit lui-même.
            TrackerStatus::Failed(error) if !setup => Some(error),
            _ => None,
        };
        if failed.is_none() && notice.is_none() && !reset {
            return;
        }
        let frame = Frame::new()
            .fill(Color32::from_rgb(44, 37, 20))
            .inner_margin(Margin::symmetric(12, 5));
        egui::Panel::top("notices").frame(frame).show(ui, |ui| {
            if let Some(error) = failed {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::GOLD, error);
                    if ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                        self.shared.send(Command::Connect);
                    }
                });
            }
            if reset {
                ui.horizontal_wrapped(|ui| {
                    let text = tr(
                        lang,
                        "Des quêtes déjà terminées viennent d'être reprises : wipe ou prestige ?",
                        "Quests already completed were just taken again: wipe or prestige?",
                    );
                    ui.colored_label(theme::GOLD, text);
                    let text = tr(lang, "Refaire le profil", "Redo the profile");
                    if ui.button(text).clicked() {
                        self.shared.start_setup();
                    }
                    let text = tr(lang, "Garder le profil", "Keep the profile");
                    if ui.button(text).clicked() {
                        let mut state = self.shared.lock();
                        let mode = state.settings.mode;
                        state.profiles.edit(mode).retaken.clear();
                    }
                });
            }
            if let Some(notice) = notice {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::GOLD, notice);
                    if cross(ui).clicked() {
                        let mut state = self.shared.lock();
                        state.notice = None;
                        state.profile_notice = None;
                    }
                });
            }
        });
    }

    pub fn quests(&mut self, ui: &mut egui::Ui) {
        let (settings, data, profile, error) = {
            let state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.data_error.clone(),
            )
        };
        let Some(data) = data else {
            let text = tr(settings.lang, "Chargement des quêtes…", "Loading quests…");
            ui.centered_and_justified(|ui| match error {
                Some(error) => ui.colored_label(theme::GOLD, error),
                None => ui.label(text),
            });
            return;
        };
        let rules = Rules::new(&data.game.quests, &profile, now());
        let view = View {
            settings: &settings,
            data: &data,
            profile: &profile,
            rules: &rules,
        };
        let faction = profile.faction.as_deref();
        let all = data.game.quests.iter().filter(|q| q.suits(faction));
        let all: Vec<_> = all.map(|q| (q, rules.status(q))).collect();
        self.list.get_or_insert_with(|| {
            let any = all.iter().any(|(_, status)| *status == Status::Taken);
            if any { List::Taken } else { List::Available }
        });
        let report = self.shared.lock().report.clone();
        if let Some(report) = report.filter(|r| r.start.mode == settings.mode) {
            // La page entière prend l'ambiance de la carte jouée.
            let raid = self.shared.lock().ended_raid().cloned();
            let photo = raid.and_then(|raid| photo_of(&raid));
            self.scene(Page::Quests, photo.as_ref());
            let ctx = ui.ctx().clone();
            let card = Card {
                shared: &self.shared,
                ctx: &ctx,
                settings: &settings,
                profile: &profile,
                rules: Some(&rules),
                cache: &self.cache,
            };
            report::show(ui, &self.shared, &card, &mut self.tiles, &data, &report);
            return;
        }
        if let Some(quest) = self.shared.lock().tree.take() {
            self.graph = Some(Graph::new(quest));
        }
        let shown = self.graph.as_ref().map(|g| &g.quest);
        let shown = shown.or(self.selected.as_ref());
        let shown = data.game.quests.iter().find(|q| Some(&q.id) == shown);
        if !self.story || self.graph.is_some() {
            self.scene(Page::Quests, shown.and_then(|q| q.image.as_ref()));
        }
        if self.graph.is_some() {
            self.chain(ui, &view);
            self.tree(ui, &view);
            return;
        }
        let column = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::symmetric(14, 10));
        egui::Panel::top("traders")
            .frame(column)
            .resizable(false)
            .show(ui, |ui| self.traders(ui, &view, &all));
        let column = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::same(14));
        egui::Panel::left("quests")
            .frame(column)
            .default_size(370.0)
            .size_range(LIST_WIDTH)
            .show(ui, |ui| {
                if self.story {
                    self.story_list(ui, &view);
                } else {
                    self.list(ui, &view, &all);
                }
            });
        if self.story {
            self.story_sheet(ui, &view);
        } else {
            self.dossier(ui, &view);
        }
    }

    /// Marchands en bandeau, comme dans le jeu : portrait, niveau, réputation, quêtes prises.
    fn traders(&mut self, ui: &mut egui::Ui, view: &View, all: &[(&Quest, Status)]) {
        const GAP: f32 = 8.0;
        let mut traders: Vec<&str> = all.iter().map(|(q, _)| q.trader.as_str()).collect();
        traders.sort_unstable();
        traders.dedup();
        // Même ordre que dans le jeu quand les données le donnent.
        traders.sort_by_key(|id| data_rank(view.data, id));
        let count = traders.len() as f32 + 2.0;
        let side = ((ui.available_width() + GAP) / count - GAP).floor();
        let side = side.clamp(68.0, 100.0);
        let area = egui::ScrollArea::horizontal().auto_shrink([false, true]);
        area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for id in std::iter::once(None).chain(traders.into_iter().map(Some)) {
                    self.trader(ui, view, all, id, side);
                    if id.is_none() {
                        self.story_tab(ui, view, side, NAME);
                    }
                }
            });
        });
    }

    /// Cadre d'un marchand ; `None` : tous.
    fn trader(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        all: &[(&Quest, Status)],
        id: Option<&str>,
        side: f32,
    ) {
        let lang = view.settings.lang;
        let size = Vec2::new(side, side + NAME);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let chosen = !self.story && self.trader.as_deref() == id;
        let bright = chosen || response.hovered();
        let count = |list: List| {
            let mine = all
                .iter()
                .filter(|(q, _)| id.is_none_or(|id| q.trader == id));
            mine.filter(|(_, status)| list.holds(*status)).count()
        };
        let (taken, open) = (count(List::Taken), count(List::Available));
        let (picture, label) = rect.split_top_bottom_at_y(rect.top() + side);
        let painter = ui.painter();
        let fill = if chosen { theme::CHOSEN } else { theme::PANEL };
        painter.rect_filled(rect, 0.0, fill);
        let name = match id {
            Some(id) => {
                paint_trader(painter, picture.shrink(1.0), &mut self.tiles, id);
                if !bright {
                    let veil = Color32::from_black_alpha(if taken > 0 { 30 } else { 95 });
                    painter.rect_filled(picture.shrink(1.0), 0.0, veil);
                }
                // Niveau et réputation sur le bas du portrait, comme dans le jeu.
                let band = picture.with_min_y(picture.bottom() - 22.0);
                painter.rect_filled(band.shrink2(Vec2::new(1.0, 0.0)), 0.0, theme::glass());
                let record = view.profile.trader(id);
                if view.data.game.trader(id).is_some_and(|t| t.highest() > 1) {
                    let at = egui::Rect::from_min_size(band.min, Vec2::new(24.0, 22.0));
                    painter.rect_filled(at, 0.0, theme::EDGE);
                    let (middle, level) = (Align2::CENTER_CENTER, roman(record.level));
                    painter.text(at.center(), middle, level, theme::heavy(15.0), BRIGHT);
                }
                let at = band.right_center() - Vec2::new(5.0, 0.0);
                let color = if record.reputation < 0.0 {
                    theme::RED
                } else {
                    BONE
                };
                let reputation = signed(lang, record.reputation);
                let font = theme::heavy(12.5);
                painter.text(at, Align2::RIGHT_CENTER, reputation, font, color);
                trader_name(lang, id)
            }
            None => {
                let at = picture.center();
                let total = taken.to_string();
                let up = at - Vec2::new(0.0, 8.0);
                painter.text(up, Align2::CENTER_CENTER, total, theme::heavy(30.0), BRIGHT);
                let text = tr(lang, "en cours", "in progress");
                let down = at + Vec2::new(0.0, 18.0);
                let font = FontId::proportional(12.5);
                painter.text(down, Align2::CENTER_CENTER, text, font, GREY);
                tr(lang, "Tous", "All")
            }
        };
        let ink = if bright { BRIGHT } else { BONE };
        let galley = painter.layout_no_wrap(name.to_owned(), FontId::proportional(13.0), ink);
        let offset = ((label.width() - galley.size().x) / 2.0).max(4.0);
        let at = Pos2::new(label.left() + offset, label.top() + 1.0);
        line(painter, at, name, 13.0, ink, label.width() - 8.0);
        let edge = match (chosen, response.hovered()) {
            (true, _) => BRIGHT,
            (_, true) => GREY,
            _ => theme::EDGE,
        };
        let inside = egui::StrokeKind::Inside;
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, edge), inside);
        if chosen {
            theme::fold(painter, rect, 11.0);
        }
        if taken > 0 && id.is_some() {
            let text = taken.to_string();
            let galley = painter.layout_no_wrap(text, theme::heavy(13.5), theme::BLACK);
            let size = Vec2::new((galley.size().x + 9.0).max(20.0), 18.0);
            let badge = egui::Rect::from_min_size(rect.min, size);
            painter.rect_filled(badge, 0.0, BONE);
            let at = badge.center() - galley.size() / 2.0;
            painter.galley(at, galley, theme::BLACK);
        }
        let quests = match lang {
            Lang::Fr => {
                let s = if taken > 1 { "s" } else { "" };
                format!("{taken} prise{s}, {open} à prendre")
            }
            Lang::En => format!("{taken} taken, {open} available"),
        };
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{name}\n{quests}"));
        if response.clicked() {
            self.trader = id.map(str::to_owned);
            self.story = false;
        }
    }

    fn list(&mut self, ui: &mut egui::Ui, view: &View, all: &[(&Quest, Status)]) {
        let lang = view.settings.lang;
        let ctx = ui.ctx().clone();
        self.card(&ctx, view).raid_bar(ui, view.data);
        let trader = self.trader.as_deref();
        let mine: Vec<_> = all
            .iter()
            .filter(|(q, _)| trader.is_none_or(|t| q.trader == t))
            .collect();
        let mut list = self.list.unwrap_or(List::All);
        let title = trader.map_or(tr(lang, "Quêtes", "Quests"), |id| trader_name(lang, id));
        ui.label(theme::title(title, 22.0));
        ui.add_space(4.0);
        let kinds = [
            List::Taken,
            List::Available,
            List::Locked,
            List::Closed,
            List::All,
        ];
        let count = |kind: List| mine.iter().filter(|(_, s)| kind.holds(*s)).count();
        let kinds = kinds.map(|kind| (kind, count(kind)));
        let cells: Vec<_> = kinds
            .iter()
            .map(|(kind, count)| Category {
                count: *count,
                name: kind.name(lang),
                hint: kind.name(lang),
                color: kind.color(),
                on: *kind == list,
                paint: Box::new(|painter, middle, color| kind.paint(painter, middle, color)),
            })
            .collect();
        if let Some(i) = categories(ui, "status", &cells) {
            list = kinds[i].0;
        }
        ui.add_space(4.0);
        // Le type se combine avec l'état ; un second clic le retire.
        let count = |goal: Goal| {
            let held = |(q, s): &&&(&Quest, Status)| list.holds(*s) && goal.holds(q);
            mine.iter().filter(held).count()
        };
        let cells = Goal::ALL.map(|goal| Category {
            count: count(goal),
            name: goal.name(lang),
            hint: goal.hint(lang),
            color: BONE,
            on: self.goal == Some(goal),
            paint: Box::new(move |painter, middle, color| goal.paint(painter, middle, color)),
        });
        if let Some(i) = categories(ui, "goal", &cells) {
            let goal = Some(Goal::ALL[i]);
            self.goal = goal.filter(|_| self.goal != goal);
        }
        ui.add_space(4.0);
        self.list = Some(list);
        let hint = tr(
            lang,
            "Rechercher une quête ou un objectif",
            "Search a quest or an objective",
        );
        let width = ui.available_width();
        search_field(ui, &mut self.search, hint, width);
        ui.add_space(4.0);

        let words = self.search.trim().to_lowercase();
        let mut found: Vec<_> = mine
            .into_iter()
            .filter(|(quest, status)| {
                let named = || {
                    quest.name.to_lowercase().contains(&words)
                        || quest
                            .objectives
                            .iter()
                            .any(|o| o.text.to_lowercase().contains(&words))
                };
                list.holds(*status)
                    && self.goal.is_none_or(|goal| goal.holds(quest))
                    && (words.is_empty() || named())
            })
            .collect();
        let rank = |status| match status {
            Status::Taken => 0,
            Status::Available => 1,
            Status::Unsure => 2,
            Status::Locked => 3,
            Status::Done | Status::Failed => 4,
        };
        found.sort_by_cached_key(|(q, status)| (rank(*status), q.level, q.name.to_lowercase()));
        if self.selected.is_none() {
            self.selected = found.first().map(|(quest, _)| quest.id.clone());
        }
        if found.is_empty() {
            let text = if !words.is_empty() {
                tr(lang, "Aucun résultat.", "No result.")
            } else if self.goal.is_some() {
                tr(lang, "Aucune quête de ce type.", "No quest of this type.")
            } else if list == List::Taken {
                tr(
                    lang,
                    "Aucune quête prise. Celles acceptées dans le jeu apparaissent ici ; les autres \
                     se marquent depuis « Disponibles ».",
                    "No taken quest. Those accepted in the game appear here; the others can be \
                     marked from \"Available\".",
                )
            } else {
                tr(lang, "Aucune quête.", "No quest.")
            };
            ui.label(RichText::new(text).color(GREY));
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            ROW,
            found.len(),
            |ui, range| {
                for (quest, _) in &found[range] {
                    self.quest_row(ui, view, &whole(quest, view.rules));
                }
            },
        );
    }

    fn quest_row(&mut self, ui: &mut egui::Ui, view: &View, quest: &QuestView) {
        let lang = view.settings.lang;
        let id = &quest.quest.id;
        let selected = self.selected.as_ref() == Some(id);
        let (rect, response) = row(ui, ROW, selected);
        let icon = egui::Rect::from_min_size(rect.min + Vec2::splat(8.0), Vec2::splat(ROW - 16.0));
        portrait(ui.painter(), icon, |painter, rect| {
            paint_trader(painter, rect, &mut self.tiles, &quest.quest.trader);
        });
        let open = matches!(quest.status, Status::Taken | Status::Available);
        let color = match (selected, open) {
            (true, _) => BRIGHT,
            (_, true) => BONE,
            _ => GREY,
        };
        let text = icon.right_top() + Vec2::new(10.0, -2.0);
        let focused = open && view.settings.focus.as_ref() == Some(id);
        let right = rect.right() - if focused { 38.0 } else { 12.0 };
        // Dans une colonne très étroite, le nom passe avant les gains.
        let [first, second] = if right - text.x > 170.0 {
            let dim = !open && !selected;
            let top = egui::Pos2::new(right, icon.top());
            quest_gains(ui.painter(), &mut self.tiles, quest.quest, lang, top, dim)
        } else {
            [0.0; 2]
        };
        let width = right - first - text.x;
        line(ui.painter(), text, &quest.quest.name, 15.0, color, width);
        let gains = egui::Rect::from_min_max(
            egui::Pos2::new(right - first.max(second), rect.top()),
            egui::Pos2::new(right, rect.bottom()),
        );
        let width = right - second - text.x;
        let under = icon.left_bottom() + Vec2::new(icon.width() + 10.0, -14.0);
        if quest.status == Status::Locked {
            let reasons = view.rules.reasons(quest.quest);
            let reasons = reasons.iter().map(|r| reason_text(lang, view.rules, r));
            let reasons = reasons.collect::<Vec<_>>().join(", ");
            line(ui.painter(), under, &reasons, 12.5, GREY, width);
        } else {
            // Colonne étroite : la barre laisse la place au lieu.
            let length = (width * 0.35).clamp(28.0, 64.0);
            let bar =
                egui::Rect::from_min_size(under + Vec2::new(0.0, 3.0), Vec2::new(length, 9.0));
            theme::segments(ui.painter(), bar, &marks(view, quest));
            let maps = map_names(view.data, quest.quest);
            let mut about = if maps.is_empty() {
                tr(lang, "Hors partie", "Out of raid").to_owned()
            } else {
                maps.join(", ")
            };
            let mut color = GREY;
            // Ce que l'onglet ne dit pas déjà.
            if !matches!(quest.status, Status::Taken | Status::Available)
                || quest.status == Status::Taken && quest.remaining().next().is_none()
            {
                let (state, tint) = quest_state(view.settings, quest);
                about = format!("{state}, {about}");
                color = tint;
            }
            let at = under + Vec2::new(length + 10.0, 0.0);
            line(ui.painter(), at, &about, 12.5, color, width - length - 10.0);
        }
        if focused {
            let at = rect.right_center() - Vec2::new(20.0, 6.0);
            let at = egui::Rect::from_center_size(at, Vec2::splat(24.0));
            let place = ui.scope_id().with(("focus", id));
            if focus_mark(ui, at, place, lang).clicked() {
                self.shared.lock().settings.toggle_focus(id);
                wake(ui.ctx());
            }
        }
        let ctx = ui.ctx().clone();
        self.card(&ctx, view).context(&response, quest);
        let over = ui.rect_contains_pointer(gains) && gains.width() > 0.0;
        let response = if over {
            let tiles = &mut self.tiles;
            response.on_hover_ui(|ui| {
                ui.set_max_width(320.0);
                ui.label(theme::title(tr(lang, "Récompenses", "Rewards"), 15.0));
                for (trader, amount) in &quest.quest.standing {
                    let text = format!("{} {}", trader_name(lang, trader), signed(lang, *amount));
                    ui.label(text);
                }
                reward_hint(ui, tiles, quest.quest, lang);
            })
        } else {
            response
        };
        if response.clicked() {
            self.selected = Some(id.clone());
        }
    }

    pub(crate) fn card<'a>(&'a self, ctx: &'a egui::Context, view: &'a View<'a>) -> Card<'a> {
        Card {
            shared: &self.shared,
            ctx,
            settings: view.settings,
            profile: view.profile,
            rules: Some(view.rules),
            cache: &self.cache,
        }
    }

    /// Les images demandées pendant le dessin se chargent d'ici.
    pub fn load_images(&mut self, painter: &egui::Painter) {
        if std::mem::take(&mut self.drawn) {
            return;
        }
        self.tiles
            .draw(painter, &[], Rect::default(), 1.0, 1.0, |_| {
                egui::Pos2::ZERO
            });
    }
}

/// Place d'un marchand dans les données ; les inconnus à la fin.
fn data_rank(data: &Dataset, id: &str) -> usize {
    let mut traders = data.game.traders.iter();
    traders.position(|t| t.id == id).unwrap_or(usize::MAX)
}

fn map_names<'d>(data: &'d Dataset, quest: &Quest) -> Vec<&'d str> {
    let on = |id: &str| quest.objectives.iter().any(|o| o.on_map(id));
    let maps = data.game.maps.iter().filter(|m| on(&m.id));
    let mut names: Vec<_> = maps.map(|m| m.name.as_str()).collect();
    names.dedup();
    names
}

/// Nombre signé, avec la virgule en français.
/// Argent et réputation d'une quête, à droite de sa ligne : la place prise en haut et en bas.
fn quest_gains(
    painter: &egui::Painter,
    tiles: &mut Tiles,
    quest: &Quest,
    lang: Lang,
    corner: egui::Pos2,
    dim: bool,
) -> [f32; 2] {
    const ICON: f32 = 16.0;
    const GAP: f32 = 10.0;
    let ink = |color: Color32| {
        if dim {
            color.gamma_multiply(0.6)
        } else {
            color
        }
    };
    let write = |text: String, color: Color32, top: f32| {
        let galley = painter.layout_no_wrap(text, theme::heavy(13.0), ink(color));
        let left = corner.x - galley.size().x;
        painter.galley(egui::Pos2::new(left, top), galley, ink(color));
        // Le dessin, à gauche du nombre.
        egui::Rect::from_min_size(egui::Pos2::new(left - ICON - 4.0, top), Vec2::splat(ICON))
    };
    let mut taken = [0.0; 2];
    if let Some(money) = quest.reward.items.iter().find(|i| i.is_money()) {
        let icon = write(short(lang, money.count), theme::BONE, corner.y);
        if let Some(texture) = tiles.icon(&money.id) {
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
            let tint = Color32::from_white_alpha(if dim { 130 } else { 255 });
            painter.image(texture, icon, uv, tint);
        }
        taken[0] = corner.x - icon.left() + GAP;
    }
    let mine = quest.standing.iter().find(|(id, _)| *id == quest.trader);
    if let Some((_, amount)) = mine.or(quest.standing.first()) {
        let color = if *amount < 0.0 {
            theme::RED
        } else {
            theme::GREEN
        };
        let icon = write(signed(lang, *amount), color, corner.y + 20.0);
        // Buste : ce que le marchand pense du joueur.
        let middle = icon.center();
        painter.circle_filled(middle - Vec2::new(0.0, 3.5), 3.0, ink(color));
        let body = egui::Rect::from_center_size(middle + Vec2::new(0.0, 4.0), Vec2::new(11.0, 6.0));
        let round = egui::CornerRadius {
            nw: 5,
            ne: 5,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(body, round, ink(color));
        taken[1] = corner.x - icon.left() + GAP;
    }
    taken
}

/// « 45k », « 1,2M » : une ligne de liste n'a pas la place du nombre entier.
fn short(lang: Lang, count: u32) -> String {
    let text = match count {
        0..1_000 => return count.to_string(),
        1_000..1_000_000 => return format!("{}k", (count + 500) / 1_000),
        _ => format!("{:.1}M", f64::from(count) / 1e6),
    };
    match lang {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

pub fn signed(lang: Lang, amount: f64) -> String {
    // Une somme vide vaut « -0 ».
    let text = format!("{amount:+.2}").replace("-0.00", "+0.00");
    match lang {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// Hauteur du nom sous le portrait d'un marchand.
const NAME: f32 = 20.0;

/// Largeur de la liste, à gauche.
pub const LIST_WIDTH: std::ops::RangeInclusive<f32> = 220.0..=560.0;

/// Hauteur d'une quête dans la liste.
pub const ROW: f32 = 52.0;

/// Ligne cliquable sur toute la largeur.
pub fn row(ui: &mut egui::Ui, height: f32, selected: bool) -> (egui::Rect, egui::Response) {
    let size = Vec2::new(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = match (selected, response.hovered()) {
        (true, _) => theme::CHOSEN,
        (_, true) => theme::RAISED,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    if selected {
        theme::fold(ui.painter(), rect, 12.0);
    }
    (
        rect,
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
    )
}

/// Onglet de la barre du bas.
fn tab(ui: &mut egui::Ui, text: &str, chosen: bool) -> egui::Response {
    let color = if chosen { BRIGHT } else { GREY };
    let font = theme::heavy(16.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 32.0, ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if response.hovered() { BRIGHT } else { color };
    if chosen {
        ui.painter().rect_filled(rect, 0.0, theme::RAISED);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

type Drawing<'a> = dyn Fn(&egui::Painter, Pos2, Color32) + 'a;

/// Case de `categories`.
struct Category<'a> {
    count: usize,
    name: &'a str,
    hint: &'a str,
    color: Color32,
    on: bool,
    paint: Box<Drawing<'a>>,
}

/// Catégories de quêtes, en cases égales sur toute la largeur : icône et nombre, puis le nom si
/// tous tiennent. Trop étroit, seul le nom de la choisie est écrit, sous les cases.
fn categories(ui: &mut egui::Ui, id: &str, cells: &[Category]) -> Option<usize> {
    let width = ui.available_width();
    let side = (width + 1.0) / cells.len() as f32;
    let names: Vec<_> = cells
        .iter()
        .map(|cell| {
            let (text, font) = (cell.name.to_owned(), FontId::proportional(11.0));
            let painter = ui.painter();
            painter.layout_no_wrap(text, font, Color32::PLACEHOLDER)
        })
        .collect();
    let named = names.iter().all(|name| name.size().x + 5.0 <= side);
    // Encore plus étroit : le nombre passe sous l'icône.
    let stacked = side < 52.0;
    let height = if named || stacked { 46.0 } else { 30.0 };
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut clicked = None;
    for (i, (cell, name)) in cells.iter().zip(names).enumerate() {
        // Bords communs, d'où le pixel de recouvrement.
        let left = (area.left() + side * i as f32).round();
        let right = (area.left() + side * (i + 1) as f32).round();
        let rect = egui::Rect::from_x_y_ranges(left..=right, area.y_range());
        let rect = rect.with_max_x(right.min(area.right()));
        let response = ui.interact(rect, ui.scope_id().with((id, i)), Sense::click());
        let on = cell.on;
        let (fill, ink) = match (on, response.hovered()) {
            (true, _) => (theme::CHOSEN, BRIGHT),
            (_, true) => (theme::RAISED, BRIGHT),
            _ => (theme::BLACK, GREY),
        };
        let painter = ui.painter();
        let edge = Stroke::new(1.0, theme::EDGE);
        painter.rect(rect, 0.0, fill, edge, egui::StrokeKind::Inside);
        if on {
            theme::fold(painter, rect, 7.0);
        }
        let number =
            painter.layout_no_wrap(cell.count.to_string(), FontId::proportional(13.5), ink);
        let tint = if cell.count == 0 && !on {
            GREY
        } else {
            cell.color
        };
        let y = rect.top() + 15.0;
        let middle = rect.center().x;
        let (icon, at) = if stacked {
            (middle, Pos2::new(middle - number.size().x / 2.0, y + 10.0))
        } else {
            let start = middle - (19.0 + number.size().x) / 2.0;
            let at = Pos2::new(start + 19.0, y - number.size().y / 2.0);
            (start + 7.0, at)
        };
        (cell.paint)(painter, Pos2::new(icon, y), tint);
        painter.galley(at, number, ink);
        if named {
            let at = Pos2::new(rect.center().x - name.size().x / 2.0, rect.top() + 27.0);
            painter.galley(at, name, ink);
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.on_hover_text(cell.hint).clicked() {
            clicked = Some(i);
        }
    }
    if let Some(chosen) = cells.iter().find(|cell| cell.on && !named) {
        ui.label(RichText::new(chosen.name).size(12.5).color(BONE));
    }
    clicked
}

/// Choix de la liste : souligné quand il est actif, avec le nombre de quêtes.
pub fn filter(ui: &mut egui::Ui, text: &str, count: usize, chosen: bool) -> egui::Response {
    let text = if chosen {
        format!("{text} {count}")
    } else {
        text.to_owned()
    };
    let font = FontId::proportional(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text, font, Color32::PLACEHOLDER);
    let size = galley.size() + Vec2::new(0.0, 8.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if chosen || response.hovered() {
        BRIGHT
    } else {
        GREY
    };
    ui.painter().galley(rect.min, galley, color);
    if chosen {
        let line = rect.with_min_y(rect.bottom() - 2.0);
        ui.painter().rect_filled(line, 0.0, BONE);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(count.to_string())
}

/// Texte sur une seule ligne, coupé s'il dépasse.
pub fn line(
    painter: &egui::Painter,
    at: egui::Pos2,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
) {
    lines(painter, at, text, size, color, width, 1);
}

/// Texte sur quelques lignes au plus ; renvoie la place occupée.
pub fn lines(
    painter: &egui::Painter,
    at: egui::Pos2,
    text: &str,
    size: f32,
    color: Color32,
    width: f32,
    most: usize,
) -> egui::Rect {
    let mut job = LayoutJob::simple(
        text.to_owned(),
        FontId::proportional(size),
        color,
        width.max(10.0),
    );
    job.wrap.max_rows = most;
    job.wrap.break_anywhere = most == 1;
    let galley = painter.layout_job(job);
    let place = egui::Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, color);
    place
}
