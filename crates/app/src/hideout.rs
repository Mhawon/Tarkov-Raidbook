//! Page « Planque » : niveau de chaque construction, et ce que demande le suivant.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, Frame, Label, Layout, Margin, Rect, RichText, Sense, UiBuilder, Vec2,
};
use tmo_core::{
    Dataset, Lack, Lang, Need, Profile, Rules, Station, StationLevel, Supply, now, supplies,
};

use crate::dashboard::{Dashboard, View, line, row};
use crate::dossier::{grouped, section, slot};
use crate::overlay::wake;
use crate::quest_card::{Mark, need_icon, paint_mark};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED};
use crate::tiles::Image;
use crate::widgets::{check, primary, stepper};

const ROW: f32 = 54.0;
const CELL: f32 = 72.0;
const COLUMN: f32 = 310.0;
const SLOT: f32 = 48.0;

/// État de la page.
pub struct Page {
    /// Construction ouverte ; sans elle, les objets de tous les prochains niveaux.
    chosen: Option<String>,
    /// Seulement les constructions dont les autres conditions sont remplies.
    ready: bool,
    missing: bool,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            chosen: None,
            ready: true,
            missing: false,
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
                for station in &view.data.game.stations {
                    self.station_row(ui, view, station);
                }
            });
    }

    fn station_row(&mut self, ui: &mut egui::Ui, view: &View, station: &Station) {
        let selected = self.hideout.chosen.as_ref() == Some(&station.id);
        let (rect, response) = row(ui, ROW, selected);
        if ui.is_rect_visible(rect) {
            let icon = Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::splat(ROW - 12.0));
            self.station_icon(ui, icon, station);
            let level = station.level(view.profile);
            let marks = steps(level, station.highest());
            let bar = Vec2::new(12.0 * marks.len() as f32 + 6.0, 10.0);
            let bar = Rect::from_min_size(rect.right_top() + Vec2::new(-bar.x - 12.0, 13.0), bar);
            theme::segments(ui.painter(), bar, &marks);
            let at = icon.right_top() + Vec2::new(10.0, 0.0);
            let color = if selected { BRIGHT } else { BONE };
            let room = bar.left() - 8.0 - at.x;
            line(ui.painter(), at, &station.name, 15.0, color, room);
            let lang = view.settings.lang;
            let (text, color) = standing(lang, view.data, station, view.profile);
            let at = icon.left_bottom() + Vec2::new(icon.width() + 10.0, -17.0);
            line(
                ui.painter(),
                at,
                &text,
                12.5,
                color,
                rect.right() - 12.0 - at.x,
            );
        }
        if response.clicked() {
            self.hideout.chosen = Some(station.id.clone());
        }
    }

    fn station_icon(&mut self, ui: &egui::Ui, rect: Rect, station: &Station) {
        slot(ui.painter(), rect);
        if let Image::Ready(texture, _) = self.tiles.image(&station.image) {
            let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
            ui.painter()
                .image(texture, rect.shrink(3.0), uv, Color32::WHITE);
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
            self.station_icon(ui, rect, station);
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
        self.supply_grid(ui, view, &cells, changes);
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
        ui.horizontal_wrapped(|ui| {
            let text = tr(
                lang,
                "Seulement ce qui peut être construit",
                "Only what can be built",
            );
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
        ui.add_space(8.0);
        let all = supplies(&view.data.game.stations, view.profile, self.hideout.ready);
        let lacking = |s: &&Supply| view.profile.owned(&s.need.key()) < s.count;
        let missing = self.hideout.missing;
        let shown = all.iter().filter(|s| !missing || lacking(s));
        let cells: Vec<_> = shown
            .map(|s| {
                let names: Vec<_> = s.stations.iter().map(|s| s.name.as_str()).collect();
                (s.need, s.count, Some(names.join(", ")))
            })
            .collect();
        if cells.is_empty() {
            let text = tr(lang, "Rien à réunir.", "Nothing to gather.");
            ui.label(RichText::new(text).color(MUTED));
        }
        self.supply_grid(ui, view, &cells, changes);
    }

    fn supply_grid(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        cells: &[(&Need, u32, Option<String>)],
        changes: &mut Vec<Change>,
    ) {
        const GAP: f32 = 18.0;
        let width = ui.available_width() - 12.0;
        let columns = ((width + GAP) / (COLUMN + GAP)).floor().clamp(1.0, 4.0);
        let side = (width - GAP * (columns - 1.0)) / columns;
        for cells in cells.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (need, count, about) in cells {
                    let size = Vec2::new(side, CELL);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    // Hors de l'écran : ni dessin, ni icône à télécharger.
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let key = need.key();
                    let place = UiBuilder::new().max_rect(rect).id_salt(&key);
                    // Sinon la case hérite du centrage de la rangée.
                    let place = place.layout(Layout::top_down(Align::Min));
                    let mut cell = ui.new_child(place);
                    cell.spacing_mut().item_spacing.x = 8.0;
                    let new = self.supply(&mut cell, view, need, *count, about.as_deref());
                    changes.extend(new.map(|count| Change::Owned(key, count)));
                }
            });
        }
    }

    /// Un objet, le nombre réuni et celui demandé. Rend le nouveau nombre, s'il change.
    fn supply(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        need: &Need,
        count: u32,
        about: Option<&str>,
    ) -> Option<u32> {
        let lang = view.settings.lang;
        let owned = view.profile.owned(&need.key());
        let ready = owned >= count;
        let name = need.names.first().map_or("", String::as_str);
        let mut new = None;
        ui.horizontal(|ui| {
            let (rect, icon) = ui.allocate_exact_size(Vec2::splat(SLOT), Sense::click());
            need_icon(ui.painter(), rect, &mut self.tiles, need, 1);
            if ready {
                let at = Rect::from_min_size(rect.min - Vec2::splat(3.0), Vec2::splat(16.0));
                paint_mark(ui.painter(), at, Mark::Done, GREEN);
            }
            let icon = icon.on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(id) = need.ids.first()
                && icon.on_hover_text(name).clicked()
            {
                self.shared.lock().open_item(id);
                ui.ctx().request_repaint();
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let color = if ready { MUTED } else { BONE };
                let label = Label::new(RichText::new(name).color(color)).truncate();
                ui.add(label);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if count == 1 {
                        let mut have = ready;
                        if check(ui, &mut have, "").changed() {
                            new = Some(u32::from(have));
                        }
                    } else {
                        new = stepper(ui, owned, 0..=99_999_999);
                        let color = if ready { GREEN } else { BRIGHT };
                        let text = format!("/ {}", grouped(count.into()));
                        ui.label(RichText::new(text).color(color));
                    }
                    if need.raid {
                        let text = tr(lang, "trouvé en partie", "found in raid");
                        ui.label(RichText::new(text).size(12.5).color(MUTED));
                    }
                });
                if let Some(about) = about {
                    let about = RichText::new(about).size(12.5).color(MUTED);
                    ui.add(Label::new(about).truncate());
                }
            });
        });
        new
    }
}

fn steps(level: u32, highest: u32) -> Vec<Mark> {
    let mark = |i| if i < level { Mark::Done } else { Mark::Todo };
    (0..highest).map(mark).collect()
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
