//! Page « Planque » : niveau de chaque construction, et ce que demande le suivant.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, Frame, Label, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, Vec2,
};
use tmo_core::{Dataset, Lack, Lang, Need, Profile, Rules, Station, StationLevel, now, supplies};

use crate::dashboard::{Dashboard, View, line, row};
use crate::dossier::{grouped, section, slot};
use crate::overlay::wake;
use crate::quest_card::{Mark, paint_mark};
use crate::text::{tr, trader_name};
use crate::theme::{self, BLACK, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, RED};
use crate::tiles::Image;
use crate::widgets::{check, choice, paint_padlock, primary, stepper, tag};

const ROW: f32 = 54.0;
/// Objet : largeur, côté de sa case, hauteur avec son nom.
const TILE: f32 = 104.0;
const SLOT: f32 = 78.0;
const TALL: f32 = SLOT + 38.0;

/// État de la page.
pub struct Page {
    /// Construction ouverte ; sans elle, les objets de tous les prochains niveaux.
    chosen: Option<String>,
    /// Seulement les constructions dont les autres conditions sont remplies.
    ready: bool,
    missing: bool,
    /// Objets additionnés, au lieu d'une liste par construction.
    summed: bool,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            chosen: None,
            ready: true,
            missing: false,
            summed: false,
        }
    }
}

/// Changement demandé pendant le dessin.
enum Change {
    Level(String, u32),
    Build(String),
    Owned(String, u32),
}

/// Où en est une construction, en quelques mots.
fn standing(lang: Lang, data: &Dataset, station: &Station, profile: &Profile) -> (String, Color32) {
    let Some(next) = station.next(profile) else {
        return (tr(lang, "Niveau maximal", "Highest level").into(), GREEN);
    };
    let lacks = next.lacks(&data.game.stations, profile);
    if let Some(first) = lacks.first() {
        let text = tr(lang, "Demande", "Needs");
        return (format!("{text} {}", lack_name(lang, data, first)), MUTED);
    }
    if next.gathered(profile) {
        let text = tr(lang, "Prêt à construire", "Ready to build");
        return (text.into(), GOLD);
    }
    let items: Vec<_> = next.items.iter().filter(|n| !n.is_money()).collect();
    let ready = items.iter().filter(|n| profile.owned(&n.key()) >= n.count);
    let (ready, all) = (ready.count(), items.len());
    let text = match lang {
        Lang::Fr => format!("Objets réunis : {ready} sur {all}"),
        Lang::En => format!("{ready} of {all} items gathered"),
    };
    (text, BONE)
}

fn station_name<'d>(data: &'d Dataset, id: &str) -> &'d str {
    let station = data.game.stations.iter().find(|s| s.id == id);
    station.map_or("?", |s| &s.name)
}

fn lack_name(lang: Lang, data: &Dataset, lack: &Lack) -> String {
    match lack {
        Lack::Station(id, level) => format!("{} {level}", station_name(data, id)),
        Lack::Trader(id, level) => format!("{} {level}", trader_name(lang, id)),
    }
}

fn skill_name(lang: Lang, skill: &str) -> &str {
    match skill {
        "Endurance" => "Endurance",
        "Strength" => tr(lang, "Force", "Strength"),
        "Attention" => "Attention",
        "Health" => tr(lang, "Santé", "Health"),
        "Vitality" => tr(lang, "Vitalité", "Vitality"),
        "Metabolism" => tr(lang, "Métabolisme", "Metabolism"),
        "HideoutManagement" => tr(lang, "Gestion de la planque", "Hideout Management"),
        other => other,
    }
}

fn time(lang: Lang, seconds: u64) -> String {
    let hours = seconds.div_ceil(3600);
    let (days, rest) = (hours / 24, hours % 24);
    let day = tr(lang, "j", "d");
    match (days, rest) {
        (0, _) if seconds < 3600 => format!("{} min", seconds.div_ceil(60)),
        (0, hours) => format!("{hours} h"),
        (days, 0) => format!("{days} {day}"),
        (days, hours) => format!("{days} {day} {hours} h"),
    }
}

impl Dashboard {
    pub fn hideout(&mut self, ui: &mut egui::Ui) {
        let (settings, data, profile, error, read) = {
            let state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.data_error.clone(),
                state.hideout_read == Some(state.settings.mode),
            )
        };
        let lang = settings.lang;
        let Some(data) = data.filter(|d| !d.game.stations.is_empty() || error.is_some()) else {
            let text = tr(lang, "Chargement de la planque…", "Loading the hideout…");
            ui.centered_and_justified(|ui| ui.label(text));
            return;
        };
        if data.game.stations.is_empty() {
            ui.centered_and_justified(|ui| ui.colored_label(GOLD, error.unwrap_or_default()));
            return;
        }
        let rules = Rules::new(&data.game.quests, &profile, now());
        let view = View {
            settings: &settings,
            data: &data,
            profile: &profile,
            rules: &rules,
        };
        let mut changes = Vec::new();
        let frame = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::same(14));
        egui::Panel::left("hideout")
            .frame(frame)
            .default_size(340.0)
            .size_range(240.0..=480.0)
            .show(ui, |ui| self.station_list(ui, &view, read));
        let frame = Frame::new().inner_margin(Margin::symmetric(24, 16));
        frame.show(ui, |ui| {
            let chosen = self.hideout.chosen.as_ref();
            let chosen = data.game.stations.iter().find(|s| Some(&s.id) == chosen);
            egui::ScrollArea::vertical()
                .id_salt(chosen.map(|s| &s.id))
                .auto_shrink(false)
                .show(ui, |ui| match chosen {
                    Some(station) => self.station(ui, &view, station, &mut changes),
                    None => self.all_supplies(ui, &view, &mut changes),
                });
        });
        if !changes.is_empty() {
            self.change_hideout(&data, settings.mode, changes);
            wake(ui.ctx());
        }
    }

    fn change_hideout(&self, data: &Arc<Dataset>, mode: tmo_core::GameMode, changes: Vec<Change>) {
        let mut state = self.shared.lock();
        let profile = state.profiles.edit(mode);
        let stations = &data.game.stations;
        for change in changes {
            match change {
                Change::Level(id, level) => {
                    profile.set_station(&id, level, stations);
                }
                Change::Build(id) => profile.build(&id, stations),
                Change::Owned(key, count) => profile.set_owned(&key, count),
            }
        }
    }

    fn station_list(&mut self, ui: &mut egui::Ui, view: &View, read: bool) {
        let lang = view.settings.lang;
        ui.label(theme::title(tr(lang, "Planque", "Hideout"), 22.0));
        let (text, color) = if read {
            let text = tr(lang, "Niveaux lus dans le jeu.", "Levels read in the game.");
            (text, GREEN)
        } else if view.settings.read_hideout {
            let text = tr(
                lang,
                "Ouvrir la planque dans le jeu et la parcourir : les niveaux visibles sont lus \
                 tout seuls. Ils se règlent aussi à la main.",
                "Open the hideout in the game and move around it: visible levels are read on their \
                 own. They can also be set by hand.",
            );
            (text, MUTED)
        } else {
            let text = tr(
                lang,
                "Lecture dans le jeu désactivée dans les réglages.",
                "Reading in the game is off in the settings.",
            );
            (text, MUTED)
        };
        ui.add(Label::new(RichText::new(text).size(12.5).color(color)).wrap());
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let (rect, response) = row(ui, 36.0, self.hideout.chosen.is_none());
                let text = tr(lang, "Tous les prochains niveaux", "All next levels");
                let at = rect.left_center() + Vec2::new(12.0, -9.0);
                line(ui.painter(), at, text, 15.0, BRIGHT, rect.width() - 24.0);
                if response.clicked() {
                    self.hideout.chosen = None;
                }
                let groups = [
                    tr(lang, "À améliorer", "To upgrade"),
                    tr(lang, "Pas encore construites", "Not built yet"),
                    tr(lang, "Niveau maximal", "Highest level"),
                ];
                for (i, title) in groups.into_iter().enumerate() {
                    let all = view.data.game.stations.iter();
                    let all: Vec<_> = all.filter(|s| group(s, view.profile) == i).collect();
                    if all.is_empty() {
                        continue;
                    }
                    ui.add_space(10.0);
                    let title = format!("{title} ({})", all.len());
                    ui.label(RichText::new(title).size(13.0).color(MUTED));
                    for station in all {
                        self.station_row(ui, view, station);
                    }
                }
            });
    }

    fn station_row(&mut self, ui: &mut egui::Ui, view: &View, station: &Station) {
        let selected = self.hideout.chosen.as_ref() == Some(&station.id);
        let (rect, response) = row(ui, ROW, selected);
        if ui.is_rect_visible(rect) {
            let lang = view.settings.lang;
            let icon = Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::splat(ROW - 12.0));
            self.station_icon(ui, icon, station, view.profile);
            let (level, highest) = (station.level(view.profile), station.highest());
            let state = group(station, view.profile);
            let mut right = rect.right() - 12.0;
            if state == 0 {
                let text = format!("{level} / {highest}");
                let font = theme::heavy(15.0);
                let galley = ui.painter().layout_no_wrap(text, font, BRIGHT);
                right -= galley.size().x;
                let at = egui::pos2(right, icon.top());
                ui.painter().galley(at, galley, BRIGHT);
                right -= 8.0;
            }
            let color = match (selected, state) {
                (true, _) => BRIGHT,
                (_, 1) => RED,
                (_, 2) => MUTED,
                _ => BONE,
            };
            let left = icon.right() + 10.0;
            // Rien à ajouter à « Niveau maximal », déjà dans le titre du groupe.
            let middle = if state == 2 { 10.0 } else { 0.0 };
            let at = egui::pos2(left, icon.top() + middle);
            line(ui.painter(), at, &station.name, 15.0, color, right - left);
            if state != 2 {
                let (text, color) = standing(lang, view.data, station, view.profile);
                let at = egui::pos2(left, icon.bottom() - 17.0);
                let room = rect.right() - 12.0 - left;
                line(ui.painter(), at, &text, 12.5, color, room);
            }
        }
        if response.clicked() {
            self.hideout.chosen = Some(station.id.clone());
        }
    }

    /// Éteinte et sous cadenas tant qu'elle n'est pas construite.
    fn station_icon(&mut self, ui: &egui::Ui, rect: Rect, station: &Station, profile: &Profile) {
        let built = group(station, profile) != 1;
        slot(ui.painter(), rect);
        if let Image::Ready(texture, _) = self.tiles.image(&station.image) {
            let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
            let tint = Color32::from_white_alpha(if built { 255 } else { 90 });
            ui.painter().image(texture, rect.shrink(3.0), uv, tint);
        }
        if !built {
            let edge = Stroke::new(1.0, RED.gamma_multiply(0.7));
            ui.painter()
                .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
            let at = rect.right_bottom() - Vec2::splat(9.0);
            paint_padlock(ui.painter(), at, BRIGHT);
        }
    }

    fn station(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        station: &Station,
        changes: &mut Vec<Change>,
    ) {
        let lang = view.settings.lang;
        let level = station.level(view.profile);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
            self.station_icon(ui, rect, station, view.profile);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.label(theme::title(&station.name, 24.0));
                ui.horizontal(|ui| {
                    ui.label(tr(lang, "Niveau", "Level"));
                    let least = u32::from(station.key == "stash");
                    if let Some(new) = stepper(ui, level, least..=station.highest()) {
                        changes.push(Change::Level(station.id.clone(), new));
                    }
                    let of = tr(lang, "sur", "of");
                    let text = format!("{of} {}", station.highest());
                    ui.label(RichText::new(text).color(MUTED));
                });
            });
        });
        let Some(next) = station.next(view.profile) else {
            ui.add_space(14.0);
            let text = tr(
                lang,
                "Niveau maximal atteint : plus rien à construire ici.",
                "Highest level reached: nothing left to build here.",
            );
            ui.label(RichText::new(text).color(GREEN));
            return;
        };
        let text = tr(lang, "Pour le niveau", "For level");
        section(ui, &format!("{text} {}", level + 1));
        let (money, items): (Vec<_>, Vec<_>) = next.items.iter().partition(|n| n.is_money());
        if next.items.is_empty() {
            let text = tr(lang, "Aucun objet demandé.", "No item needed.");
            ui.label(RichText::new(text).color(MUTED));
        }
        let cells: Vec<_> = items.into_iter().map(|n| (n, n.count, None)).collect();
        self.supply_grid(ui, view, &cells, &station.id, changes);
        self.terms(ui, view, next, &money);
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            let ready = next.gathered(view.profile)
                && next
                    .lacks(&view.data.game.stations, view.profile)
                    .is_empty();
            let text = tr(lang, "C'est construit", "It is built");
            let hint = tr(
                lang,
                "Passe au niveau suivant et retire les objets utilisés de ceux réunis.",
                "Goes to the next level and takes the used items off those gathered.",
            );
            let button = if ready {
                ui.add(primary(text))
            } else {
                ui.button(text)
            };
            if button.on_hover_text(hint).clicked() {
                changes.push(Change::Build(station.id.clone()));
            }
        });
    }

    /// Argent, constructions, marchands, compétences et durée.
    fn terms(&mut self, ui: &mut egui::Ui, view: &View, next: &StationLevel, money: &[&Need]) {
        let lang = view.settings.lang;
        let stations = &view.data.game.stations;
        let lacks = next.lacks(stations, view.profile);
        section(ui, tr(lang, "Conditions", "Requirements"));
        for need in money {
            let name = need.names.first().map_or("", String::as_str);
            term(ui, None, &format!("{} {name}", grouped(need.count.into())));
        }
        for (id, level) in &next.stations {
            let met = !lacks.contains(&Lack::Station(id.clone(), *level));
            let word = tr(lang, "niveau", "level");
            let text = format!("{}, {word} {level}", station_name(view.data, id));
            let response = term(ui, Some(met), &text);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                self.hideout.chosen = Some(id.clone());
            }
        }
        for (id, level) in &next.traders {
            let met = !lacks.contains(&Lack::Trader(id.clone(), *level));
            let word = tr(lang, "niveau", "level");
            term(
                ui,
                Some(met),
                &format!("{}, {word} {level}", trader_name(lang, id)),
            );
        }
        for (skill, level) in &next.skills {
            let word = tr(lang, "Compétence", "Skill");
            let text = format!("{word} {} {level}", skill_name(lang, skill));
            term(ui, None, &text);
        }
        if next.seconds > 0 {
            let word = tr(lang, "Construction :", "Construction:");
            term(ui, None, &format!("{word} {}", time(lang, next.seconds)));
        }
    }

    fn all_supplies(&mut self, ui: &mut egui::Ui, view: &View, changes: &mut Vec<Change>) {
        let lang = view.settings.lang;
        let title = tr(
            lang,
            "Objets des prochains niveaux",
            "Items for the next levels",
        );
        ui.label(theme::title(title, 22.0));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let options = [
                (false, tr(lang, "Par construction", "By station")),
                (true, tr(lang, "Tout additionné", "All added up")),
            ];
            choice(ui, &mut self.hideout.summed, &options);
            ui.add_space(12.0);
            let text = tr(lang, "Constructible maintenant", "Buildable now");
            let hint = tr(
                lang,
                "Sans les constructions bloquées par une autre, ou par le niveau d'un marchand",
                "Without stations blocked by another one, or by a trader level",
            );
            check(ui, &mut self.hideout.ready, text).on_hover_text(hint);
            ui.add_space(12.0);
            let text = tr(lang, "Seulement ce qui manque", "Missing only");
            check(ui, &mut self.hideout.missing, text);
        });
        ui.add_space(10.0);
        let missing = self.hideout.missing;
        let lacking = |need: &Need, count: u32| view.profile.owned(&need.key()) < count;
        let stations = &view.data.game.stations;
        if self.hideout.summed {
            let all = supplies(stations, view.profile, self.hideout.ready);
            let shown = all.iter().filter(|s| !missing || lacking(s.need, s.count));
            let cells: Vec<_> = shown
                .map(|s| {
                    let names: Vec<_> = s.stations.iter().map(|s| s.name.as_str()).collect();
                    (s.need, s.count, Some(names.join(", ")))
                })
                .collect();
            if cells.is_empty() {
                nothing(ui, lang);
            }
            self.supply_grid(ui, view, &cells, "all", changes);
            return;
        }
        let mut any = false;
        for station in stations {
            let Some(next) = station.next(view.profile) else {
                continue;
            };
            if self.hideout.ready && !next.lacks(stations, view.profile).is_empty() {
                continue;
            }
            let items = next.items.iter().filter(|n| !n.is_money());
            let items = items.filter(|n| !missing || lacking(n, n.count));
            let cells: Vec<_> = items.map(|n| (n, n.count, None)).collect();
            if cells.is_empty() && (missing || next.items.is_empty()) {
                continue;
            }
            any = true;
            self.station_card(ui, view, station, &cells, changes);
            ui.add_space(12.0);
        }
        if !any {
            nothing(ui, lang);
        }
    }

    /// Une construction et les objets de son prochain niveau ; son titre ouvre sa fiche.
    fn station_card(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        station: &Station,
        cells: &[(&Need, u32, Option<String>)],
        changes: &mut Vec<Change>,
    ) {
        let lang = view.settings.lang;
        let frame = Frame::new()
            .fill(theme::veil())
            .stroke(Stroke::new(1.0, EDGE))
            .inner_margin(Margin::same(12));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let size = Vec2::new(ui.available_width(), 34.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let icon = Rect::from_min_size(rect.min, Vec2::splat(34.0));
            self.station_icon(ui, icon, station, view.profile);
            let word = tr(lang, "niveau", "level");
            let level = station.level(view.profile) + 1;
            let name = format!("{}, {word} {level}", station.name);
            let (text, tint) = standing(lang, view.data, station, view.profile);
            let font = egui::FontId::proportional(13.0);
            let galley = ui.painter().layout_no_wrap(text, font, tint);
            let right = rect.right() - galley.size().x;
            let at = egui::pos2(right, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, tint);
            let at = egui::pos2(icon.right() + 10.0, rect.center().y - 11.0);
            let color = if response.hovered() { BRIGHT } else { BONE };
            line(ui.painter(), at, &name, 17.0, color, right - 12.0 - at.x);
            let hand = egui::CursorIcon::PointingHand;
            if response.on_hover_cursor(hand).clicked() {
                self.hideout.chosen = Some(station.id.clone());
            }
            if !cells.is_empty() {
                ui.add_space(8.0);
                self.supply_grid(ui, view, cells, &station.id, changes);
            }
        });
    }

    /// Cases d'inventaire, à la suite. `place` distingue le même objet montré à deux endroits.
    fn supply_grid(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        cells: &[(&Need, u32, Option<String>)],
        place: &str,
        changes: &mut Vec<Change>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            for (need, count, about) in cells {
                let key = need.key();
                let id = ui.scope_id().with((place, &key));
                let new = self.supply(ui, view, need, *count, about.as_deref(), id);
                changes.extend(new.map(|count| Change::Owned(key, count)));
            }
        });
    }

    /// Un objet, le nombre réuni et celui demandé. Rend le nouveau nombre, s'il change. Les boutons
    /// ne prennent la place du nom qu'au survol.
    fn supply(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        need: &Need,
        count: u32,
        about: Option<&str>,
        id: egui::Id,
    ) -> Option<u32> {
        let lang = view.settings.lang;
        let (whole, _) = ui.allocate_exact_size(Vec2::new(TILE, TALL), Sense::hover());
        // Hors de l'écran : ni dessin, ni icône à télécharger.
        if !ui.is_rect_visible(whole) {
            return None;
        }
        let owned = view.profile.owned(&need.key());
        let ready = owned >= count;
        let name = need.names.first().map_or("", String::as_str);
        let item = need.ids.first()?;
        let corner = whole.min + Vec2::new((TILE - SLOT) / 2.0, 0.0);
        let square = Rect::from_min_size(corner, Vec2::splat(SLOT));
        let response = ui.interact(square, id, Sense::click());
        self.item_icon(ui.painter(), square, item);
        let painter = ui.painter();
        if ready {
            painter.rect_filled(square, 0.0, Color32::from_black_alpha(110));
        }
        let edge = match (ready, response.hovered()) {
            (true, _) => GREEN,
            (_, true) => BONE,
            _ => EDGE,
        };
        painter.rect_stroke(square, 0.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        // Le compte dans le coin, comme une pile d'objets dans le jeu.
        let (text, ink) = if ready {
            (grouped(count.into()), GREEN)
        } else {
            (format!("{owned}/{count}"), BRIGHT)
        };
        let galley = painter.layout_no_wrap(text, theme::heavy(15.0), ink);
        let back = galley.size() + Vec2::new(8.0, 2.0);
        let back = Rect::from_min_size(square.max - back - Vec2::splat(1.0), back);
        painter.rect_filled(back, 0.0, Color32::from_black_alpha(200));
        painter.galley(back.min + Vec2::new(4.0, 1.0), galley, ink);
        if need.raid {
            // Pas de coche, comme dans le jeu : ici, elle veut dire « réuni ».
            tag(
                painter,
                square.min + Vec2::new(17.0, 10.0),
                "FIR",
                11.0,
                GOLD,
                BLACK,
            );
        }

        let mut new = None;
        let foot = whole.with_min_y(square.bottom() + 3.0);
        if ui.rect_contains_pointer(whole) {
            let side = Vec2::new(28.0, 24.0);
            let middle = foot.center_top() + Vec2::new(0.0, 14.0);
            for (i, sign) in ["-", "+"].into_iter().enumerate() {
                let x = if i == 0 { -33.0 } else { 33.0 };
                let at = Rect::from_center_size(middle + Vec2::new(x, 0.0), side);
                let able = i == 1 || owned > 0;
                let button = egui::Button::new(sign).min_size(side);
                // Posé à part : il ne doit pas décaler la case suivante.
                let place = UiBuilder::new().max_rect(at).id_salt(id.with(sign));
                let mut place = ui.new_child(place);
                place.spacing_mut().button_padding = Vec2::ZERO;
                if place.add_enabled(able, button).clicked() {
                    new = Some(if i == 1 { owned + 1 } else { owned - 1 });
                }
            }
            let at = Rect::from_center_size(middle, side);
            let all = ui.interact(at, id.with("all"), Sense::click());
            let color = if all.hovered() { BRIGHT } else { GREEN };
            paint_mark(
                ui.painter(),
                at.shrink2(Vec2::new(5.0, 3.0)),
                Mark::Done,
                color,
            );
            let hint = if ready {
                tr(lang, "Rien de réuni", "None gathered")
            } else {
                tr(lang, "Tout est réuni", "All gathered")
            };
            let hand = egui::CursorIcon::PointingHand;
            if all.on_hover_cursor(hand).on_hover_text(hint).clicked() {
                new = Some(if ready { 0 } else { count });
            }
        } else {
            let color = if ready { MUTED } else { BONE };
            let font = egui::FontId::proportional(12.5);
            let mut job = egui::text::LayoutJob::simple(name.to_owned(), font, color, TILE);
            job.wrap.max_rows = 2;
            job.halign = Align::Center;
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(foot.center_top(), galley, color);
        }

        let hand = egui::CursorIcon::PointingHand;
        // Sous les boutons, pour ne pas les couvrir.
        let mut response = response.on_hover_cursor(hand);
        response.interact_rect = whole;
        let response = response.on_hover_ui(|ui| {
            ui.set_max_width(300.0);
            ui.label(theme::title(name, 15.0));
            if need.raid {
                ui.label(tr(
                    lang,
                    "À trouver en partie (FIR)",
                    "Found in raid only (FIR)",
                ));
            }
            if let Some(about) = about {
                ui.label(RichText::new(about).color(MUTED));
            }
            let text = tr(lang, "Clic : fiche de l'objet", "Click: item page");
            ui.label(RichText::new(text).size(12.5).color(MUTED));
        });
        if response.clicked() {
            self.shared.lock().open_item(item);
            ui.ctx().request_repaint();
        }
        new
    }
}

/// Groupe de la liste : à améliorer, pas encore construite, au maximum.
fn group(station: &Station, profile: &Profile) -> usize {
    match station.level(profile) {
        level if level == station.highest() => 2,
        0 => 1,
        _ => 0,
    }
}

fn nothing(ui: &mut egui::Ui, lang: Lang) {
    let text = tr(lang, "Rien à réunir.", "Nothing to gather.");
    ui.label(RichText::new(text).color(MUTED));
}

/// Une condition, avec sa coche si l'outil sait dire où elle en est.
fn term(ui: &mut egui::Ui, met: Option<bool>, text: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        let color = match met {
            Some(true) => {
                paint_mark(ui.painter(), rect, Mark::Done, GREEN);
                MUTED
            }
            Some(false) => {
                paint_mark(ui.painter(), rect, Mark::Todo, GOLD);
                BRIGHT
            }
            None => {
                ui.painter().circle_filled(rect.center(), 2.0, MUTED);
                BONE
            }
        };
        let label = Label::new(RichText::new(text).color(color)).selectable(false);
        ui.add(label.sense(Sense::click()))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        let of = |seconds| time(Lang::Fr, seconds);
        assert_eq!(
            [of(90), of(3600), of(86_400), of(129_600)],
            ["2 min", "1 h", "1 j", "1 j 12 h"]
        );
    }
}
