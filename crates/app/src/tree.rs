//! Arbre d'une quête dans le tableau de bord : prérequis à gauche, suites à droite.

use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use tmo_core::{Lang, Node, Quest, Reason, Status, Tree, whole};

use crate::chain::{reward_hint, reward_strip};
use crate::dashboard::{Dashboard, View, line, lines};
use crate::dossier::portrait;
use crate::quest_card::{Mark, paint_mark, paint_trader, quest_state, reason_text};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED};

const CARD: Vec2 = Vec2::new(236.0, 118.0);
const STEP: Vec2 = Vec2::new(294.0, 134.0);
const ZOOMS: std::ops::RangeInclusive<f32> = 0.45..=1.4;

/// Arbre ouvert.
pub struct Graph {
    pub quest: String,
    /// Point de l'arbre au milieu de la vue ; `None` : à cadrer.
    center: Option<Vec2>,
    zoom: f32,
    /// Le tiroir compte aussi les suites.
    pub whole_line: bool,
}

impl Graph {
    pub fn new(quest: String) -> Self {
        Self {
            quest,
            center: None,
            zoom: 1.0,
            whole_line: false,
        }
    }
}

impl Dashboard {
    pub(crate) fn tree(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let game = &view.data.game;
        let Some(graph) = &mut self.graph else { return };
        let faction = view.profile.faction.as_deref();
        let tree = Tree::new(&game.quests, &graph.quest, faction);
        let area = ui.available_rect_before_wrap();
        let canvas = ui.allocate_rect(area, Sense::click_and_drag());
        let place = |column: i32, row: f32| Vec2::new(column as f32, row) * STEP;

        let mut bounds = Rect::from_center_size(Pos2::ZERO, CARD);
        for node in &tree.nodes {
            let at = place(node.column, node.row).to_pos2();
            bounds = bounds.union(Rect::from_center_size(at, CARD));
            if gated(view, &tree, node) {
                let at = place(node.column - 1, node.row).to_pos2();
                bounds = bounds.union(Rect::from_center_size(at, CARD));
            }
        }
        if graph.center.is_none() {
            // Tout l'arbre s'il reste lisible, sinon la quête au milieu.
            let room = area.size() - Vec2::new(60.0, 230.0);
            let fit = (room / bounds.size()).min_elem();
            graph.zoom = fit.clamp(0.85, 1.0);
            // Au plus près de la quête, sans montrer de vide au-delà des bords de l'arbre.
            let half = room / graph.zoom / 2.0;
            let near = |min: f32, max: f32, half: f32| {
                if max - min <= half * 2.0 {
                    (min + max) / 2.0
                } else {
                    0f32.clamp(min + half, max - half)
                }
            };
            graph.center = Some(Vec2::new(
                near(bounds.left(), bounds.right(), half.x),
                near(bounds.top(), bounds.bottom(), half.y),
            ));
        }
        let mut center = graph.center.unwrap_or_default();
        if canvas.dragged() {
            center -= canvas.drag_delta() / graph.zoom;
        }
        let wheel = ui.input(|i| i.smooth_scroll_delta().y);
        if let Some(pointer) = canvas.hover_pos().filter(|_| wheel != 0.0) {
            let old = graph.zoom;
            graph.zoom = (old * (wheel * 0.0015).exp()).clamp(*ZOOMS.start(), *ZOOMS.end());
            // Ce qui est sous la souris y reste.
            let from = pointer - area.center();
            center += from / old - from / graph.zoom;
        }
        // L'arbre ne peut pas être perdu de vue.
        let center = center.clamp(bounds.min.to_vec2(), bounds.max.to_vec2());
        graph.center = Some(center);
        let zoom = graph.zoom;
        let middle = area.center() + Vec2::new(0.0, 22.0);
        let on_screen = |p: Vec2| middle + (p - center) * zoom;

        let painter = ui.painter_at(area);
        for (from, to) in &tree.links {
            let lane = tree.lane(*from, *to);
            let (from, to) = (&tree.nodes[*from], &tree.nodes[*to]);
            let half = Vec2::new(CARD.x / 2.0, 0.0);
            let start = on_screen(place(from.column, from.row) + half);
            let end = on_screen(place(to.column, to.row) - half);
            let lane = on_screen(place(from.column, lane)).y;
            let gap = (STEP.x - CARD.x) / 2.0 * zoom;
            let (left, right) = (start.x + gap, end.x - gap);
            let points = vec![
                start,
                Pos2::new(left, start.y),
                Pos2::new(left, lane),
                Pos2::new(right, lane),
                Pos2::new(right, end.y),
                end,
            ];
            let done = view.rules.status(from.quest) == Status::Done;
            let stroke = if done {
                Stroke::new(2.0, BONE)
            } else {
                Stroke::new(1.5, EDGE)
            };
            painter.add(Shape::line(points, stroke));
        }
        for node in tree.nodes.iter().filter(|n| gated(view, &tree, n)) {
            let half = Vec2::new(CARD.x / 2.0, 0.0);
            let at = place(node.column - 1, node.row);
            let ends = [
                on_screen(at + half),
                on_screen(place(node.column, node.row) - half),
            ];
            let met = view.rules.conditions(node.quest).iter().all(|c| c.met);
            let color = if met && node.quest.note.is_none() {
                BONE
            } else {
                EDGE
            };
            painter.line_segment(ends, Stroke::new(1.5, color));
            let rect = Rect::from_center_size(on_screen(at), CARD * zoom);
            if area.intersects(rect) {
                let id = ui.scope_id().with(("conditions", &node.quest.id));
                let response = ui.interact(rect.intersect(area), id, Sense::hover());
                conditions(&painter, rect, view, node.quest, zoom);
                if let Some(text) = counting(view, node.quest) {
                    response.on_hover_text(text);
                }
            }
        }
        let mut chosen = None;
        for node in &tree.nodes {
            let quest = node.quest;
            let at = on_screen(place(node.column, node.row));
            let rect = Rect::from_center_size(at, CARD * zoom);
            if !area.intersects(rect) {
                continue;
            }
            let id = ui.scope_id().with(("tree", &quest.id));
            let response = ui.interact(rect.intersect(area), id, Sense::click());
            let current = node.column == 0;
            let shown = whole(quest, view.rules);
            let (state, color) = quest_state(view.settings, &shown);
            let fill = match (current, response.hovered()) {
                (true, _) => theme::CHOSEN,
                (_, true) => theme::RAISED,
                _ => theme::PANEL,
            };
            let edge = match (current, quest_edge(shown.status)) {
                (true, _) => BRIGHT,
                (_, edge) => edge,
            };
            painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
            if current {
                theme::fold(&painter, rect, 12.0 * zoom);
            }
            let icon =
                Rect::from_min_size(rect.min + Vec2::splat(7.0 * zoom), Vec2::splat(46.0 * zoom));
            portrait(&painter, icon, |painter, rect| {
                paint_trader(painter, rect, &mut self.tiles, &quest.trader);
            });
            let text = icon.right_top() + Vec2::new(9.0, 0.0) * zoom;
            let width = rect.right() - 8.0 * zoom - text.x;
            let bright = current || matches!(shown.status, Status::Taken | Status::Available);
            let name = if bright { BRIGHT } else { BONE };
            // Sur deux lignes : la fin du nom, « Partie 3 », est ce qui distingue les quêtes.
            let lines = lines(&painter, text, &quest.name, 14.0 * zoom, name, width, 2);
            let under = Pos2::new(text.x, lines.bottom() + 1.0);
            let reasons = view.rules.reasons(quest);
            let locked = shown.status == Status::Locked;
            // Le lien montre déjà la quête qui manque ; un niveau, non.
            let blocked = reasons.iter().find(|r| !matches!(r, Reason::Quest(..)));
            let blocked = blocked.filter(|_| locked && !gated(view, &tree, node));
            let blocked = blocked.map(|r| reason_text(lang, view.rules, r));
            let (state, color) = match &blocked {
                Some(text) => (text.as_str(), GOLD),
                None => (state, color),
            };
            line(&painter, under, state, 12.5 * zoom, color, width);
            let foot = Rect::from_min_max(
                Pos2::new(icon.left(), rect.bottom() - 51.0 * zoom),
                rect.right_bottom() - Vec2::splat(7.0 * zoom),
            );
            let dim = shown.status == Status::Done;
            reward_strip(&painter, foot, &mut self.tiles, quest, lang, zoom, dim);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            let response = response.on_hover_ui(|ui| {
                ui.set_max_width(320.0);
                ui.label(theme::title(&quest.name, 15.0));
                ui.label(RichText::new(trader_name(lang, &quest.trader)).color(MUTED));
                if locked {
                    for reason in &reasons {
                        let text = reason_text(lang, view.rules, reason);
                        ui.add(egui::Label::new(RichText::new(text).color(GOLD)).wrap());
                    }
                }
                ui.add_space(4.0);
                reward_hint(ui, &mut self.tiles, quest, lang);
            });
            if response.clicked() {
                chosen = Some((quest.id.clone(), current));
            }
        }
        self.tree_head(ui, view, &tree, area);
        let band = area.with_min_y(area.bottom() - 46.0);
        ui.painter().rect_filled(band, 0.0, theme::BLACK);
        let place = egui::UiBuilder::new().max_rect(band.shrink2(Vec2::new(22.0, 0.0)));
        ui.scope_builder(place, |ui| {
            let line = egui::ScrollArea::horizontal();
            line.auto_shrink(false).show(ui, |ui| {
                ui.horizontal_centered(|ui| self.totals(ui, view, &tree));
            });
        });
        match chosen {
            // La quête au centre s'ouvre ; une autre prend sa place.
            Some((_, true)) => self.close_tree(ui.ctx()),
            Some((quest, false)) => {
                self.selected = Some(quest.clone());
                let whole_line = self.graph.as_ref().is_some_and(|g| g.whole_line);
                self.graph = Some(Graph {
                    whole_line,
                    ..Graph::new(quest)
                });
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }

    /// Titre et boutons, par-dessus l'arbre.
    fn tree_head(&mut self, ui: &mut egui::Ui, view: &View, tree: &Tree, area: Rect) {
        let lang = view.settings.lang;
        let Some(quest) = tree.nodes.iter().find(|n| n.column == 0) else {
            self.graph = None;
            return;
        };
        let band = Rect::from_min_size(area.min, Vec2::new(area.width(), 96.0));
        ui.painter().rect_filled(band, 0.0, theme::PANEL);
        let edge = Stroke::new(1.0, EDGE);
        ui.painter().hline(band.x_range(), band.bottom(), edge);
        let place = egui::UiBuilder::new().max_rect(band.shrink2(Vec2::new(22.0, 14.0)));
        let mut ui = ui.new_child(place);
        let title = theme::title(&quest.quest.name, 22.0);
        ui.add(egui::Label::new(title).truncate());
        ui.add_space(4.0);
        let mut close = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        ui.horizontal(|ui| {
            let text = tr(lang, "Ouvrir le dossier", "Open the file");
            close |= ui.button(text).clicked();
            let text = tr(lang, "Recadrer", "Reset view");
            if ui.button(text).clicked()
                && let Some(graph) = &mut self.graph
            {
                graph.center = None;
                ui.ctx().request_repaint();
            }
            let before = tree.nodes.iter().filter(|n| n.column < 0);
            let done = before
                .clone()
                .filter(|n| view.rules.status(n.quest) == Status::Done);
            let (done, before) = (done.count(), before.count());
            let after = tree.nodes.iter().filter(|n| n.column > 0).count();
            let text = match lang {
                Lang::Fr if before == 0 => format!("Suites : {after}."),
                Lang::En if before == 0 => format!("Follow-ups: {after}."),
                Lang::Fr => format!("Prérequis faits : {done} sur {before}. Suites : {after}."),
                Lang::En => format!("Prerequisites done: {done} of {before}. Follow-ups: {after}."),
            };
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).truncate());
        });
        if close {
            self.close_tree(ui.ctx());
        }
    }

    fn close_tree(&mut self, ctx: &egui::Context) {
        if let Some(graph) = self.graph.take() {
            self.selected = Some(graph.quest);
        }
        ctx.request_repaint();
    }
}

/// Quête sans prérequis à montrer, mais avec une condition : elle a sa carte, à gauche.
fn gated(view: &View, tree: &Tree, node: &Node) -> bool {
    let linked = tree
        .links
        .iter()
        .any(|(_, to)| tree.nodes[*to].quest.id == node.quest.id);
    !linked && (node.quest.note.is_some() || !view.rules.conditions(node.quest).is_empty())
}

/// Ce que la quête demande à défaut d'une autre quête : niveaux, réputation, nombre de quêtes.
fn conditions(painter: &egui::Painter, rect: Rect, view: &View, quest: &Quest, zoom: f32) {
    let lang = view.settings.lang;
    let painter = &painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.rect(
        rect,
        0.0,
        theme::BLACK,
        Stroke::new(1.0, EDGE),
        StrokeKind::Inside,
    );
    let mut at = rect.min + Vec2::new(10.0, 8.0) * zoom;
    let width = rect.width() - 20.0 * zoom;
    let title = tr(lang, "Conditions", "Requirements");
    painter.text(
        at,
        Align2::LEFT_TOP,
        title,
        theme::heavy(14.0 * zoom),
        BRIGHT,
    );
    at.y += 21.0 * zoom;
    let mut write = |text: &str, met: Option<bool>| {
        let (mark, color) = match met {
            Some(true) => (Mark::Done, GREEN),
            Some(false) => (Mark::Todo, GOLD),
            None => (Mark::Waiting, GOLD),
        };
        let icon = Rect::from_min_size(at + Vec2::new(0.0, 1.0) * zoom, Vec2::splat(14.0 * zoom));
        paint_mark(painter, icon, mark, color);
        let ink = if met == Some(true) { MUTED } else { BONE };
        let from = at + Vec2::new(20.0 * zoom, 0.0);
        let place = lines(
            painter,
            from,
            text,
            12.5 * zoom,
            ink,
            width - 20.0 * zoom,
            4,
        );
        at.y = place.bottom() + 3.0 * zoom;
    };
    for condition in view.rules.conditions(quest) {
        write(
            &reason_text(lang, view.rules, &condition.reason),
            Some(condition.met),
        );
    }
    if let Some([fr, en]) = &quest.note {
        write(tr(lang, fr, en), None);
    }
}

/// Quêtes qui comptent pour le nombre demandé, celles qui restent d'abord.
fn counting(view: &View, quest: &Quest) -> Option<String> {
    const MAX: usize = 14;
    let lang = view.settings.lang;
    let tier = quest.quota?.tier;
    let faction = view.profile.faction.as_deref();
    let all = view.data.game.quests.iter();
    let mine = all.filter(|q| q.trader == quest.trader && q.tier == Some(tier));
    let mut mine: Vec<_> = mine
        .filter(|q| q.id != quest.id && q.suits(faction))
        .map(|q| (view.rules.status(q) == Status::Done, &q.name))
        .collect();
    mine.sort_unstable();
    let more = mine.len().saturating_sub(MAX);
    let names = mine.iter().take(MAX).map(|(done, name)| {
        let done = if *done {
            tr(lang, " (faite)", " (done)")
        } else {
            ""
        };
        format!("{name}{done}")
    });
    let title = tr(lang, "Quêtes qui comptent :", "Quests that count:");
    let mut text = format!("{title}\n{}", names.collect::<Vec<_>>().join("\n"));
    if more > 0 {
        text.push_str(&format!("\n+ {more}"));
    }
    Some(text)
}

fn quest_edge(status: Status) -> Color32 {
    match status {
        Status::Done => GREEN,
        Status::Taken => BONE,
        Status::Failed => theme::RED,
        _ => EDGE,
    }
}

/// Bouton d'accès à l'arbre : une quête et ses deux suites.
pub fn tree_button(ui: &mut egui::Ui, rect: Rect, id: egui::Id, lang: Lang) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let color = if response.hovered() { BRIGHT } else { MUTED };
    let painter = ui.painter();
    let at = |x: f32, y: f32| rect.center() + Vec2::new(x, y);
    let stroke = Stroke::new(1.3, color);
    for side in [-4.5, 4.5] {
        let link = vec![at(-4.0, 0.0), at(0.0, 0.0), at(0.0, side), at(4.0, side)];
        painter.add(Shape::line(link, stroke));
        let end = Rect::from_center_size(at(5.5, side), Vec2::splat(4.5));
        painter.rect_filled(end, 0.0, color);
    }
    let start = Rect::from_center_size(at(-5.5, 0.0), Vec2::splat(5.0));
    painter.rect_filled(start, 0.0, color);
    let hint = tr(
        lang,
        "Arbre : prérequis et suites",
        "Tree: prerequisites and follow-ups",
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
}
