//! Bandeau de la page « Quêtes » : « Tous » et « Histoire » toujours affichés, un bouton qui
//! échange marchands et cartes, puis les cases des uns ou des autres.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};
use tmo_core::{Dataset, GameMap, Lang, Quest, Status};

use crate::dashboard::{Dashboard, List, View, line, signed};
use crate::overlay::wake;
use crate::quest_card::{GREY, paint_trader};
use crate::raid_sheet::photo_url;
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT};
use crate::tiles::Image;
use crate::widgets::roman;

/// Hauteur du nom sous l'image d'une case.
const NAME: f32 = 20.0;
const GAP: f32 = 8.0;
/// Largeur du bouton qui échange marchands et cartes.
const SWITCH: f32 = 24.0;
/// Côté du raccourci vers la carte, dans le coin de son image.
const OPEN: f32 = 24.0;

/// Ce que montre la liste des quêtes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    All,
    Trader(String),
    /// Nom de famille d'une carte, voir `family`.
    Map(String),
}

impl Pick {
    pub fn holds(&self, data: &Dataset, quest: &Quest) -> bool {
        match self {
            Self::All => true,
            Self::Trader(id) => quest.trader == *id,
            Self::Map(key) => {
                let mut maps = data.game.maps.iter();
                maps.any(|m| {
                    family(&m.normalized_name) == key
                        && quest.objectives.iter().any(|o| o.on_map(&m.id))
                })
            }
        }
    }
}

/// Les variantes d'une carte (Usine de nuit, Ground Zero 21+, tutoriel) n'ont qu'une case.
pub fn family(map: &str) -> &str {
    let map = map.strip_prefix("night-").unwrap_or(map);
    let ends = ["-21", "-tutorial", "-dark"];
    ends.iter()
        .find_map(|end| map.strip_suffix(end))
        .unwrap_or(map)
}

/// Carte qui représente une famille : celle qui en porte le nom, sinon une variante.
fn family_map<'d>(data: &'d Dataset, key: &str) -> Option<&'d GameMap> {
    let maps = &data.game.maps;
    let exact = maps.iter().find(|m| m.normalized_name == key);
    exact.or_else(|| maps.iter().find(|m| family(&m.normalized_name) == key))
}

pub fn map_name<'d>(data: &'d Dataset, key: &'d str) -> &'d str {
    family_map(data, key).map_or(key, |m| m.name.as_str())
}

/// Place d'un marchand dans les données ; les inconnus à la fin.
fn data_rank(data: &Dataset, id: &str) -> usize {
    let mut traders = data.game.traders.iter();
    traders.position(|t| t.id == id).unwrap_or(usize::MAX)
}

/// Nombre de quêtes prises et disponibles.
type Counts = (usize, usize);

impl Dashboard {
    pub(crate) fn strip(&mut self, ui: &mut egui::Ui, view: &View, all: &[(&Quest, Status)]) {
        let mut traders: Vec<&str> = all.iter().map(|(q, _)| q.trader.as_str()).collect();
        traders.sort_unstable();
        traders.dedup();
        // Même ordre que dans le jeu quand les données le donnent.
        traders.sort_by_key(|id| data_rank(view.data, id));
        let traders = traders.into_iter().map(|id| Pick::Trader(id.to_owned()));
        let traders: Vec<_> = traders.collect();

        let maps = view.data.game.maps.iter();
        let mut maps: Vec<_> = maps.map(|m| family(&m.normalized_name)).collect();
        maps.sort_by_cached_key(|key| {
            let name = map_name(view.data, key).to_lowercase();
            name.replace(['é', 'è', 'ê'], "e")
        });
        maps.dedup();
        let maps = maps.into_iter().map(|key| Pick::Map(key.to_owned()));
        // Une carte sans quête n'a rien à montrer.
        let maps: Vec<_> = maps
            .filter(|pick| all.iter().any(|(q, _)| pick.holds(view.data, q)))
            .collect();

        // Même taille dans les deux cas : rien ne bouge quand on échange.
        let count = traders.len().max(maps.len()) as f32 + 2.0;
        let room = ui.available_width() - SWITCH - GAP;
        let side = ((room + GAP) / count - GAP).floor().clamp(68.0, 100.0);
        // Aligné en haut : centré, le défilement tomberait plus bas que les cases fixes.
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            self.cell(ui, view, all, &Pick::All, side);
            self.story_tab(ui, view, side, NAME);
            self.switch(ui, view.settings.lang, side + NAME);
            let picks = if self.by_map { maps } else { traders };
            let area = egui::ScrollArea::horizontal().id_salt(("strip", self.by_map));
            area.auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for pick in &picks {
                        self.cell(ui, view, all, pick, side);
                    }
                });
            });
        });
    }

    /// Bouton étroit : marchands ou cartes.
    fn switch(&mut self, ui: &mut egui::Ui, lang: Lang, height: f32) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(SWITCH, height), Sense::click());
        let painter = ui.painter();
        let (fill, edge, ink) = if response.hovered() {
            (theme::RAISED, GREY, BRIGHT)
        } else {
            (theme::PANEL, theme::EDGE, BONE)
        };
        painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        // Deux flèches opposées.
        for way in [1.0, -1.0] {
            let at = |x: f32, y: f32| rect.center() + Vec2::new(x, y - 5.0) * way;
            let stroke = Stroke::new(1.8, ink);
            painter.line_segment([at(-6.0, 0.0), at(6.0, 0.0)], stroke);
            let head = vec![at(2.0, -4.0), at(6.0, 0.0), at(2.0, 4.0)];
            painter.add(Shape::line(head, stroke));
        }
        let hint = if self.by_map {
            tr(lang, "Voir les marchands", "Show traders")
        } else {
            tr(lang, "Voir les cartes", "Show maps")
        };
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        if response.on_hover_text(hint).clicked() {
            self.by_map = !self.by_map;
            // Un choix qui n'est plus à l'écran ne doit pas filtrer la liste.
            self.pick = Pick::All;
        }
    }

    /// Case d'un marchand, d'une carte, ou de toutes les quêtes.
    fn cell(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        all: &[(&Quest, Status)],
        pick: &Pick,
        side: f32,
    ) {
        let lang = view.settings.lang;
        let size = Vec2::new(side, side + NAME);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let chosen = !self.story && self.pick == *pick;
        // Le raccourci posé dessus ne doit pas assombrir la case.
        let bright = chosen || response.contains_pointer();
        let mine = all.iter().filter(|(q, _)| pick.holds(view.data, q));
        let (taken, open) = mine.fold((0, 0), |(taken, open): Counts, (_, status)| {
            (
                taken + usize::from(List::Taken.holds(*status)),
                open + usize::from(List::Available.holds(*status)),
            )
        });
        let (picture, label) = rect.split_top_bottom_at_y(rect.top() + side);
        let painter = ui.painter();
        let fill = if chosen { theme::CHOSEN } else { theme::PANEL };
        painter.rect_filled(rect, 0.0, fill);
        let inside = picture.shrink(1.0);
        let veil = || {
            if !bright {
                let veil = Color32::from_black_alpha(if taken > 0 { 30 } else { 95 });
                painter.rect_filled(inside, 0.0, veil);
            }
        };
        let name = match pick {
            Pick::Trader(id) => {
                paint_trader(painter, inside, &mut self.tiles, id);
                veil();
                paint_standing(painter, picture, view, id);
                trader_name(lang, id)
            }
            Pick::Map(key) => {
                if let Some(url) = photo_url(key)
                    && let Image::Ready(texture, real) = self.tiles.image(&url)
                {
                    let uv = theme::cover(real, inside.size());
                    painter.image(texture, inside, uv, Color32::WHITE);
                }
                veil();
                map_name(view.data, key)
            }
            Pick::All => {
                let at = picture.center();
                let total = taken.to_string();
                let up = at - Vec2::new(0.0, 8.0);
                painter.text(up, Align2::CENTER_CENTER, total, theme::heavy(30.0), BRIGHT);
                let text = tr(lang, "en cours", "in progress");
                let down = at + Vec2::new(0.0, 18.0);
                let font = FontId::proportional(12.5);
                painter.text(down, Align2::CENTER_CENTER, text, font, GREY);
                tr(lang, "Toutes", "All")
            }
        };
        let ink = if bright { BRIGHT } else { BONE };
        let galley = painter.layout_no_wrap(name.to_owned(), FontId::proportional(13.0), ink);
        let offset = ((label.width() - galley.size().x) / 2.0).max(4.0);
        let at = Pos2::new(label.left() + offset, label.top() + 1.0);
        line(painter, at, name, 13.0, ink, label.width() - 8.0);
        paint_frame(painter, rect, chosen, &response);
        if taken > 0 && *pick != Pick::All {
            let text = taken.to_string();
            let galley = painter.layout_no_wrap(text, theme::heavy(13.5), theme::BLACK);
            let size = Vec2::new((galley.size().x + 9.0).max(20.0), 18.0);
            let badge = Rect::from_min_size(rect.min, size);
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
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{name}\n{quests}"));
        if response.clicked() {
            self.pick = pick.clone();
            self.story = false;
            // Une carte à débloquer s'ouvre sur la marche à suivre.
            if let Pick::Map(key) = pick
                && let Some(guide) = crate::access::guide(view.data, key)
            {
                self.selected = Some(guide);
            }
        }
        if let Pick::Map(key) = pick
            && let Some(map) = family_map(view.data, key)
        {
            self.map_shortcut(ui, lang, picture, map);
        }
    }

    /// Ouvre cette carte dans sa fenêtre, sans changer la liste.
    fn map_shortcut(&self, ui: &egui::Ui, lang: Lang, picture: Rect, map: &GameMap) {
        let corner = picture.right_bottom() - Vec2::splat(1.0);
        let rect = Rect::from_min_max(corner - Vec2::splat(OPEN), corner);
        let id = ui.scope_id().with(("open-map", &map.normalized_name));
        // Après la case : c'est lui qui prend le clic.
        let response = ui.interact(rect, id, Sense::click());
        let (fill, ink) = if response.hovered() {
            (theme::RAISED, BRIGHT)
        } else {
            (theme::glass(), BONE)
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        paint_map(ui.painter(), rect.center(), ink);
        let hint = tr(lang, "Ouvrir la carte", "Open the map");
        let response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{hint}\n{}", map.name));
        if response.clicked() {
            let mut state = self.shared.lock();
            state.settings.map.clone_from(&map.normalized_name);
            state.open_map(None);
            drop(state);
            wake(ui.ctx());
        }
    }
}

/// Carte dépliée en trois volets.
fn paint_map(painter: &egui::Painter, middle: Pos2, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    let folds = [(-7.0, -4.0), (-2.5, -6.0), (2.5, -4.0), (7.0, -6.0)];
    let top = folds.map(|(x, y)| middle + Vec2::new(x, y));
    let bottom = folds.map(|(x, y)| middle + Vec2::new(x, y + 10.0));
    let edge = top.into_iter().chain(bottom.into_iter().rev());
    painter.add(Shape::closed_line(edge.collect(), stroke));
    for i in [1, 2] {
        painter.line_segment([top[i], bottom[i]], stroke);
    }
}

fn paint_frame(painter: &egui::Painter, rect: Rect, chosen: bool, response: &Response) {
    let edge = match (chosen, response.hovered()) {
        (true, _) => BRIGHT,
        (_, true) => GREY,
        _ => theme::EDGE,
    };
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    if chosen {
        theme::fold(painter, rect, 11.0);
    }
}

/// Niveau et réputation sur le bas du portrait, comme dans le jeu.
fn paint_standing(painter: &egui::Painter, picture: Rect, view: &View, id: &str) {
    let band = picture.with_min_y(picture.bottom() - 22.0);
    painter.rect_filled(band.shrink2(Vec2::new(1.0, 0.0)), 0.0, theme::glass());
    let record = view.profile.trader(id);
    if view.data.game.trader(id).is_some_and(|t| t.highest() > 1) {
        let at = Rect::from_min_size(band.min, Vec2::new(24.0, 22.0));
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
    let reputation = signed(view.settings.lang, record.reputation);
    painter.text(
        at,
        Align2::RIGHT_CENTER,
        reputation,
        theme::heavy(12.5),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_share_a_cell() {
        assert_eq!(family("night-factory"), family("factory"));
        for map in ["ground-zero", "ground-zero-21", "ground-zero-tutorial"] {
            assert_eq!(family(map), "ground-zero");
        }
        assert_eq!(family("the-lab-dark"), "the-lab");
        assert_eq!(family("the-labyrinth"), "the-labyrinth");
        assert_eq!(family("streets-of-tarkov"), "streets-of-tarkov");
    }
}
