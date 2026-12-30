//! Barre du haut du tableau de bord, à la place de celle de Windows : retour, accueil, carte,
//! réglages, et les boutons de la fenêtre. Sans bordure, les bords se tirent d'ici aussi.

use eframe::egui::{
    self, Align, CursorIcon, Frame, Layout, Margin, PointerButton, Pos2, Rect, ResizeDirection,
    Response, RichText, Sense, Shape, Stroke, Vec2, ViewportCommand,
};

use tmo_core::Shelf;

use crate::dashboard::{Dashboard, TITLE};
use crate::hotkey::Action;
use crate::state::Page;
use crate::text::{mode_name, tr};
use crate::theme::{self, BRIGHT, CHOSEN, EDGE, MUTED};
use crate::tree::Graph;
use crate::update::Update;
use crate::widgets::primary;

/// Pages gardées pour « Retour ».
const DEPTH: usize = 50;
/// Largeur des bords qui redimensionnent la fenêtre.
const BORDER: f32 = 5.0;

/// Ce que montre le tableau de bord.
#[derive(Debug, Clone, PartialEq, Default)]
struct Place {
    page: Page,
    /// Quête, objet ou boss ouvert.
    id: Option<String>,
    tree: bool,
    foe: bool,
    /// Chapitre de l'histoire.
    story: bool,
}

#[derive(Default)]
pub struct History {
    now: Place,
    before: Vec<Place>,
}

impl History {
    fn visit(&mut self, place: Place) {
        if self.now == place {
            return;
        }
        // La première fiche d'une page s'ouvre souvent seule : ce n'est pas une étape.
        let filled = self.now.page == place.page && self.now.id.is_none();
        let left = std::mem::replace(&mut self.now, place);
        if !filled {
            self.before.push(left);
            if self.before.len() > DEPTH {
                self.before.remove(0);
            }
        }
    }

    fn back(&mut self) -> Option<&Place> {
        self.now = self.before.pop()?;
        Some(&self.now)
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Back,
    Home,
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Dashboard {
    pub fn top_bar(&mut self, ui: &mut egui::Ui) {
        let (lang, mode, faction, level, page, visible, key, new, ready) = {
            let state = self.shared.lock();
            let (settings, profile) = (&state.settings, state.profile());
            (
                settings.lang,
                settings.mode,
                profile.faction.clone(),
                profile.level,
                state.page,
                state.visible,
                settings.hotkey_toggle.clone(),
                match &state.update {
                    Update::Available(release) => Some(release.version),
                    _ => None,
                },
                profile.ready,
            )
        };
        let maximized = ui.input(|i| i.viewport().maximized == Some(true));
        let frame = Frame::new()
            .fill(theme::BLACK)
            .inner_margin(Margin::symmetric(8, 0));
        let bar = egui::Panel::top("top_bar").frame(frame);
        bar.exact_size(38.0).show(ui, |ui| {
            // Avant les boutons, pour qu'ils restent au-dessus.
            let place = ui.scope_id().with("drag");
            let drag = ui.interact(ui.max_rect(), place, Sense::click_and_drag());
            if drag.double_clicked() {
                let command = ViewportCommand::Maximized(!maximized);
                ui.ctx().send_viewport_cmd(command);
            } else if drag.drag_started_by(PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let any = !self.history.before.is_empty();
                let button = ui.add_enabled_ui(any, |ui| icon(ui, Icon::Back)).inner;
                // Bouton « précédent » de la souris.
                let side = ui.input(|i| i.pointer.button_pressed(PointerButton::Extra1));
                if button.on_hover_text(tr(lang, "Retour", "Back")).clicked() || side {
                    self.go_back();
                    ui.ctx().request_repaint();
                }
                let hint = tr(lang, "Accueil : les quêtes", "Home: the quests");
                if icon(ui, Icon::Home).on_hover_text(hint).clicked() {
                    self.go_home();
                    ui.ctx().request_repaint();
                }
                ui.add_space(8.0);
                let title = theme::title(TITLE, 14.0).color(MUTED);
                ui.add(egui::Label::new(title).selectable(false));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let hint = tr(lang, "Quitter", "Quit");
                    if icon(ui, Icon::Close).on_hover_text(hint).clicked() {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                    }
                    let (shape, hint) = if maximized {
                        (Icon::Restore, tr(lang, "Restaurer", "Restore"))
                    } else {
                        (Icon::Maximize, tr(lang, "Agrandir", "Maximize"))
                    };
                    if icon(ui, shape).on_hover_text(hint).clicked() {
                        let command = ViewportCommand::Maximized(!maximized);
                        ui.ctx().send_viewport_cmd(command);
                    }
                    let hint = tr(lang, "Réduire", "Minimize");
                    if icon(ui, Icon::Minimize).on_hover_text(hint).clicked() {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                    split(ui);
                    let mut button = egui::Button::new("⚙").min_size(SIZE);
                    if page == Page::Settings {
                        button = button.fill(CHOSEN);
                    }
                    let hint = tr(lang, "Réglages", "Settings");
                    if ui.add(button).on_hover_text(hint).clicked() {
                        self.shared.lock().page = Page::Settings;
                        ui.ctx().request_repaint();
                    }
                    let hint = tr(
                        lang,
                        "Resynchroniser les journaux, la carte de la partie et TarkovTracker",
                        "Resync the logs, the raid map and TarkovTracker",
                    );
                    let button = egui::Button::new("⟳").min_size(SIZE);
                    if ui.add(button).on_hover_text(hint).clicked() {
                        self.shared.resync();
                    }
                    let text = if visible {
                        tr(lang, "Fermer la carte", "Close the map")
                    } else {
                        tr(lang, "Ouvrir la carte", "Open the map")
                    };
                    let button = egui::Button::new(theme::title(text, 14.0));
                    if ui.add(button.min_size(SIZE)).on_hover_text(key).clicked() {
                        self.shared.lock().actions.push_back(Action::Toggle);
                        ui.ctx().request_repaint();
                    }
                    if let Some(version) = new {
                        let text = tr(lang, "Mise à jour", "Update");
                        let button = primary(&format!("{text} {version}")).min_size(SIZE);
                        if ui.add(button).clicked() {
                            self.shared.lock().show_update = true;
                            ui.ctx().request_repaint();
                        }
                    }
                    // Rien à dire avant la fin du premier setup.
                    if !ready {
                        return;
                    }
                    split(ui);
                    let mut text = mode_name(mode).to_owned();
                    if let Some(faction) = faction {
                        text = format!("{faction}, {text}");
                    }
                    let text = RichText::new(text).color(MUTED);
                    ui.add(egui::Label::new(text).selectable(false));
                    let level = theme::title(level.to_string(), 17.0);
                    ui.add(egui::Label::new(level).selectable(false))
                        .on_hover_text(tr(lang, "Niveau", "Level"));
                });
            });
        });
    }

    /// Retient ce qui est affiché. À appeler une fois la page dessinée.
    pub fn remember(&mut self) {
        let place = {
            let state = self.shared.lock();
            // Une demande pas encore servie compte déjà.
            let tree = state.tree.as_ref();
            let tree = tree.or(self.graph.as_ref().map(|g| &g.quest));
            let item = state.item.as_ref().or(self.items.selected.as_ref());
            let foe =
                state.page == Page::Items && item.is_none() && self.items.shelf == Shelf::Bosses;
            let story = state.page == Page::Quests && tree.is_none() && self.story;
            let id = match state.page {
                Page::Quests if story => self.chapter.as_ref(),
                Page::Quests => tree.or(self.selected.as_ref()),
                Page::Items if foe => self.items.foe.as_ref(),
                Page::Items => item,
                _ => None,
            };
            Place {
                page: state.page,
                id: id.cloned(),
                tree: state.page == Page::Quests && tree.is_some(),
                foe,
                story,
            }
        };
        self.history.visit(place);
    }

    fn go_back(&mut self) {
        let Some(place) = self.history.back().cloned() else {
            return;
        };
        {
            let mut state = self.shared.lock();
            state.page = place.page;
            state.tree = None;
            state.item = None;
            state.foe = None;
        }
        match place.page {
            Page::Quests if place.story => {
                self.graph = None;
                self.story = true;
                self.chapter = place.id;
            }
            Page::Quests => {
                self.story = false;
                self.graph = place.id.clone().filter(|_| place.tree).map(Graph::new);
                self.selected = place.id;
            }
            Page::Items if place.foe => {
                self.items.browse(Shelf::Bosses);
                self.items.foe = place.id;
            }
            Page::Items => self.items.show(place.id),
            _ => {}
        }
    }

    fn go_home(&mut self) {
        self.story = false;
        if let Some(graph) = self.graph.take() {
            self.selected = Some(graph.quest);
        }
        let mut state = self.shared.lock();
        state.tree = None;
        state.page = Page::Quests;
    }
}

const SIZE: Vec2 = Vec2::new(28.0, 26.0);

/// Trait entre deux groupes de boutons.
fn split(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 18.0), Sense::hover());
    let edge = Stroke::new(1.0, EDGE);
    ui.painter().vline(rect.center().x, rect.y_range(), edge);
}

/// Bouton au symbole dessiné : la police ne les a pas tous.
fn icon(ui: &mut egui::Ui, icon: Icon) -> Response {
    let response = ui.add(egui::Button::new("").min_size(SIZE));
    let color = ui.style().interact(&response).text_color();
    let stroke = Stroke::new(1.5, color);
    let middle = response.rect.center();
    let line = |points: &[(f32, f32)]| {
        let points: Vec<Pos2> = points.iter().map(|p| middle + Vec2::from(*p)).collect();
        ui.painter().add(Shape::line(points, stroke));
    };
    let square = |x: f32, y: f32, side: f32| {
        let (right, low) = (x + side, y + side);
        line(&[(x, y), (right, y), (right, low), (x, low), (x, y)]);
    };
    match icon {
        Icon::Back => line(&[(2.5, -5.0), (-2.5, 0.0), (2.5, 5.0)]),
        Icon::Home => {
            line(&[(-7.0, 0.0), (0.0, -6.0), (7.0, 0.0)]);
            line(&[(-4.5, -1.0), (-4.5, 5.5), (4.5, 5.5), (4.5, -1.0)]);
        }
        Icon::Minimize => line(&[(-5.0, 4.0), (5.0, 4.0)]),
        Icon::Maximize => square(-4.5, -4.5, 9.0),
        Icon::Restore => {
            square(-5.0, -2.0, 7.0);
            line(&[(-2.0, -5.0), (5.0, -5.0), (5.0, 2.0)]);
        }
        Icon::Close => {
            line(&[(-4.5, -4.5), (4.5, 4.5)]);
            line(&[(-4.5, 4.5), (4.5, -4.5)]);
        }
    }
    response
}

/// Bords et coins qui redimensionnent, et le trait qui détache la fenêtre du reste. En dernier,
/// pour passer devant la page.
pub fn borders(ui: &mut egui::Ui) {
    if ui.input(|i| i.viewport().maximized == Some(true)) {
        return;
    }
    let all = ui.ctx().content_rect();
    let edge = Stroke::new(1.0, EDGE);
    ui.painter()
        .rect_stroke(all, 0.0, edge, egui::StrokeKind::Inside);
    use ResizeDirection as To;
    let side = |min: Pos2, max: Pos2| Rect::from_min_max(min, max);
    let corner = |at: Pos2| Rect::from_center_size(at, Vec2::splat(BORDER * 4.0)).intersect(all);
    // Les coins après les côtés, qu'ils recouvrent.
    let grips = [
        (
            To::North,
            side(all.min, all.right_top() + Vec2::new(0.0, BORDER)),
            CursorIcon::ResizeNorth,
        ),
        (
            To::South,
            side(all.left_bottom() - Vec2::new(0.0, BORDER), all.max),
            CursorIcon::ResizeSouth,
        ),
        (
            To::West,
            side(all.min, all.left_bottom() + Vec2::new(BORDER, 0.0)),
            CursorIcon::ResizeWest,
        ),
        (
            To::East,
            side(all.right_top() - Vec2::new(BORDER, 0.0), all.max),
            CursorIcon::ResizeEast,
        ),
        (
            To::NorthWest,
            corner(all.left_top()),
            CursorIcon::ResizeNorthWest,
        ),
        (
            To::NorthEast,
            corner(all.right_top()),
            CursorIcon::ResizeNorthEast,
        ),
        (
            To::SouthWest,
            corner(all.left_bottom()),
            CursorIcon::ResizeSouthWest,
        ),
        (
            To::SouthEast,
            corner(all.right_bottom()),
            CursorIcon::ResizeSouthEast,
        ),
    ];
    for (i, (direction, rect, cursor)) in grips.into_iter().enumerate() {
        let grip = ui.interact(rect, ui.scope_id().with(("border", i)), Sense::drag());
        if grip.drag_started_by(PointerButton::Primary) {
            let command = ViewportCommand::BeginResize(direction);
            ui.ctx().send_viewport_cmd(command);
        }
        grip.on_hover_cursor(cursor);
    }
    let corner = all.right_bottom();
    let fold = [(3.0, 11.0), (3.0, 3.0), (11.0, 3.0)].map(|p| corner - Vec2::from(p));
    let fold = Shape::convex_polygon(fold.to_vec(), BRIGHT.gamma_multiply(0.5), Stroke::NONE);
    ui.painter().add(fold);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(page: Page, id: Option<&str>) -> Place {
        Place {
            page,
            id: id.map(str::to_owned),
            tree: false,
            foe: false,
            story: false,
        }
    }

    #[test]
    fn back_follows_the_visited_places() {
        let mut history = History::default();
        // La première quête s'ouvre seule.
        history.visit(place(Page::Quests, Some("a")));
        assert!(history.back().is_none());
        history.visit(place(Page::Quests, Some("b")));
        history.visit(place(Page::Items, None));
        history.visit(place(Page::Items, Some("key")));
        history.visit(place(Page::Items, Some("key")));
        assert_eq!(history.back(), Some(&place(Page::Quests, Some("b"))));
        // Revenir n'ajoute pas d'étape.
        history.visit(place(Page::Quests, Some("b")));
        assert_eq!(history.back(), Some(&place(Page::Quests, Some("a"))));
        assert!(history.back().is_none());
    }
}
