//! Parties jouées : résumé d'une partie, et historique de la page « Personnage ».

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use tmo_core::{Dataset, End, GameMode, Lang, Raid, Side, now};

use crate::dashboard::line;
use crate::dossier::section;
use crate::overlay::wake;
use crate::state::Shared;
use crate::text::tr;
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED, RED};
use crate::widgets::{choice, cross};

pub fn maps(data: &Dataset, raid: &Raid) -> String {
    let names = raid.maps.iter().map(|name| {
        let map = data.game.maps.iter().find(|m| m.normalized_name == *name);
        map.map_or(name.as_str(), |m| m.name.as_str())
    });
    names.collect::<Vec<_>>().join(", ")
}

fn end_name(lang: Lang, end: End) -> &'static str {
    let [french, english] = end.names();
    tr(lang, french, english)
}

fn end_color(end: Option<End>) -> Color32 {
    match end.map(End::survived) {
        Some(Some(true)) => GREEN,
        Some(Some(false)) => RED,
        Some(None) => GOLD,
        None => MUTED,
    }
}

fn length(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes:02}"),
    }
}

fn grouped(number: u64) -> String {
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

/// Cases de même largeur : un nombre, et ce qu'il compte.
fn figures(ui: &mut egui::Ui, all: &[(String, &str, Color32)]) {
    const SIDE: f32 = 128.0;
    const HEIGHT: f32 = 54.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
        for (value, name, color) in all {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(SIDE, HEIGHT), Sense::hover());
            let painter = ui.painter();
            let edge = Stroke::new(1.0, theme::EDGE);
            painter.rect(rect, 0.0, theme::PANEL, edge, egui::StrokeKind::Inside);
            let room = SIDE - 16.0;
            // « Disparu au combat » : plus petit plutôt que coupé.
            let measure = |size| {
                let galley = painter.layout_no_wrap(value.clone(), theme::heavy(size), *color);
                (galley.size().x <= room).then_some(galley)
            };
            let sizes = [19.0, 16.0, 13.5, 11.5, 10.0];
            if let Some(galley) = sizes.into_iter().find_map(measure) {
                let at = Pos2::new(rect.left() + 8.0, rect.top() + 19.0 - galley.size().y / 2.0);
                painter.galley(at, galley, *color);
            }
            let at = Pos2::new(rect.left() + 8.0, rect.top() + 33.0);
            line(painter, at, name, 12.0, MUTED, room);
        }
    });
}

/// L'essentiel d'une partie, d'un coup d'œil.
pub fn headline(ui: &mut egui::Ui, lang: Lang, raid: &Raid) {
    let end = raid
        .end
        .map_or(tr(lang, "Inconnue", "Unknown"), |end| end_name(lang, end));
    let mut all = vec![
        (
            end.to_owned(),
            tr(lang, "Issue", "Outcome"),
            end_color(raid.end),
        ),
        (length(raid.seconds), tr(lang, "Durée", "Raid time"), BRIGHT),
    ];
    if let Some(kills) = raid.kill_count() {
        let name = tr(lang, "Éliminations", "Kills");
        all.push((kills.to_string(), name, BRIGHT));
    }
    if let Some(exp) = raid.exp {
        all.push((grouped(exp), tr(lang, "Expérience", "Experience"), BRIGHT));
    }
    if let Some(far) = raid.stat("Km parcourus") {
        let far = match lang {
            Lang::Fr => far.replace('.', ","),
            Lang::En => far.to_owned(),
        };
        all.push((
            format!("{far} km"),
            tr(lang, "Parcourus", "Traveled"),
            BRIGHT,
        ));
    }
    figures(ui, &all);
    if raid.end.is_none() && raid.stats.is_empty() {
        ui.add_space(4.0);
        let text = tr(
            lang,
            "Les écrans de fin affichés par le jeu complètent ce résumé : issue, éliminations et \
             statistiques.",
            "The end screens shown by the game complete this summary: outcome, kills and \
             statistics.",
        );
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(MUTED)).wrap());
    }
}

/// Éliminations et statistiques, telles que le jeu les a affichées.
pub fn details(ui: &mut egui::Ui, lang: Lang, raid: &Raid) {
    if let Some(kills) = raid.kills.as_ref().filter(|k| !k.is_empty()) {
        section(ui, tr(lang, "Éliminations", "Kills"));
        let count = raid.kill_count().unwrap_or(0);
        if count > kills.len() {
            let text = match lang {
                Lang::Fr => format!(
                    "{} lignes lues sur {count} : dérouler la liste dans le jeu pour les avoir toutes.",
                    kills.len()
                ),
                Lang::En => format!(
                    "{} of {count} rows read: scroll the list in the game to get them all.",
                    kills.len()
                ),
            };
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(MUTED)).wrap());
        }
        for kill in kills {
            let size = Vec2::new(ui.available_width(), 40.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            let edge = Stroke::new(1.0, theme::EDGE);
            painter.hline(rect.x_range(), rect.bottom(), edge);
            let left = rect.left() + 74.0;
            let at = |x: f32, y: f32| Pos2::new(x, rect.top() + y);
            line(
                painter,
                at(rect.left(), 11.0),
                &kill.time,
                12.5,
                MUTED,
                70.0,
            );
            let unknown = tr(lang, "Inconnu", "Unknown");
            let name = if kill.name.is_empty() {
                unknown
            } else {
                &kill.name
            };
            let who = [name, &kill.faction, &kill.level];
            let who = who.into_iter().filter(|t| !t.is_empty());
            let who = who.collect::<Vec<_>>().join(", ");
            let room = rect.right() - left;
            line(painter, at(left, 3.0), &who, 14.5, BONE, room);
            let hidden = tr(
                lang,
                "Détails cachés par le jeu",
                "Details hidden by the game",
            );
            let how = if kill.how.is_empty() {
                hidden
            } else {
                &kill.how
            };
            // La carte n'est répétée que si la partie en a traversé plusieurs.
            let place = if raid.maps.len() > 1 { &kill.place } else { "" };
            let how = [how, place];
            let how = how.into_iter().filter(|t| !t.is_empty());
            let how = how.collect::<Vec<_>>().join(", ");
            line(painter, at(left, 21.0), &how, 12.5, MUTED, room);
        }
    }
    if raid.stats.is_empty() {
        return;
    }
    section(ui, tr(lang, "Statistiques", "Statistics"));
    const GAP: f32 = 28.0;
    let width = ui.available_width();
    let columns = if width >= 620.0 { 2 } else { 1 };
    let side = (width - GAP * (columns - 1) as f32) / columns as f32;
    // Chaque groupe va dans la colonne la moins remplie.
    let mut heights = [0_usize; 2];
    let mut sorted = [Vec::new(), Vec::new()];
    for group in &raid.stats {
        let to = usize::from(columns == 2 && heights[1] < heights[0]);
        heights[to] += group.stats.len() + 2;
        sorted[to].push(group);
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for groups in sorted.iter().take(columns) {
            ui.vertical(|ui| {
                ui.set_width(side);
                for group in groups {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&group.name).size(13.0).color(MUTED));
                    for (name, value) in &group.stats {
                        stat(ui, name, value);
                    }
                    ui.add_space(6.0);
                }
            });
        }
    });
}

fn stat(ui: &mut egui::Ui, name: &str, value: &str) {
    let size = Vec2::new(ui.available_width(), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::EDGE));
    let at = rect.right_center();
    let font = theme::heavy(13.5);
    let taken = painter.text(at, Align2::RIGHT_CENTER, value, font, BRIGHT);
    let room = taken.left() - rect.left() - 8.0;
    let at = rect.min + Vec2::new(0.0, 3.0);
    line(painter, at, name, 13.5, BONE, room);
}

/// « 14:05 », « hier », puis le nombre de jours. Le fuseau de l'ordinateur n'est pas connu ici.
fn ago(lang: Lang, at: u64) -> String {
    let minutes = now().saturating_sub(at) / 60_000;
    match (minutes, lang) {
        (0..60, Lang::Fr) => format!("il y a {minutes} min"),
        (0..60, Lang::En) => format!("{minutes} min ago"),
        (60..2880, Lang::Fr) => format!("il y a {} h", minutes / 60),
        (60..2880, Lang::En) => format!("{} h ago", minutes / 60),
        (_, Lang::Fr) => format!("il y a {} j", minutes / 1440),
        (_, Lang::En) => format!("{} d ago", minutes / 1440),
    }
}

/// Historique : chiffres d'ensemble, puis les parties, la dernière d'abord.
pub fn history(ui: &mut egui::Ui, shared: &Shared, data: &Dataset, lang: Lang, mode: GameMode) {
    let profile = shared.lock().profiles.get(mode).clone();
    if profile.raids.is_empty() {
        let text = tr(
            lang,
            "Aucune partie trouvée. Elles viennent des journaux du jeu, puis s'ajoutent à leur fin.",
            "No raid found. They come from the game's logs, then are added as they end.",
        );
        ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
        return;
    }
    let side_id = ui.scope_id().with("raids-side");
    let open_id = ui.scope_id().with("raids-open");
    let mut side: Option<Side> = ui.data(|d| d.get_temp(side_id)).unwrap_or_default();
    let mut open: Option<u64> = ui.data(|d| d.get_temp(open_id)).unwrap_or_default();
    let sides = [
        (None, tr(lang, "Toutes", "All")),
        (Some(Side::Pmc), "PMC"),
        (Some(Side::Scav), "Scav"),
    ];
    choice(ui, &mut side, &sides);
    ui.data_mut(|d| d.insert_temp(side_id, side));
    ui.add_space(8.0);
    let raids = profile.raids.iter().rev();
    let raids: Vec<_> = raids.filter(|r| side.is_none() || r.side == side).collect();
    // Seulement les parties dont l'issue est connue.
    let known = raids.iter().filter(|r| r.end.is_some()).count();
    let survived = raids.iter().filter(|r| r.end == Some(End::Survived));
    let rate = (survived.count() * 100).checked_div(known);
    let seconds: u64 = raids.iter().map(|r| r.seconds).sum();
    let kills: Vec<_> = raids.iter().filter_map(|r| r.kill_count()).collect();
    let survival;
    let mut all = vec![(
        raids.len().to_string(),
        tr(lang, "Parties", "Raids"),
        BRIGHT,
    )];
    if let Some(rate) = rate {
        // Les journaux ne disent pas l'issue des parties d'avant l'outil.
        let name = match lang {
            _ if known == raids.len() => tr(lang, "Survie", "Survival rate").to_owned(),
            Lang::Fr => format!("Survie (sur {known})"),
            Lang::En => format!("Survival (of {known})"),
        };
        survival = name;
        all.push((format!("{rate}\u{a0}%"), &survival, GREEN));
    }
    if let Some(mean) = seconds.checked_div(raids.len() as u64) {
        all.push((
            length(mean),
            tr(lang, "Durée moyenne", "Average time"),
            BRIGHT,
        ));
    }
    if !kills.is_empty() {
        let count: usize = kills.iter().sum();
        let mean = format!("{:.1}", count as f32 / kills.len() as f32);
        let mean = match lang {
            Lang::Fr => mean.replace('.', ","),
            Lang::En => mean,
        };
        let name = tr(lang, "Éliminations/partie", "Kills per raid");
        all.push((mean, name, BRIGHT));
    }
    figures(ui, &all);
    ui.add_space(8.0);
    let mut remove = None;
    let mut edited = None;
    for raid in raids {
        let shown = open == Some(raid.at);
        let size = Vec2::new(ui.available_width(), 44.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            row(ui, lang, data, raid, rect, shown || response.hovered());
        }
        response.context_menu(|ui| {
            ui.set_min_width(190.0);
            let side = match raid.side {
                Some(Side::Pmc) => Side::Scav,
                _ => Side::Pmc,
            };
            let text = match (side, lang) {
                (Side::Pmc, Lang::Fr) => "C'était en PMC",
                (Side::Scav, Lang::Fr) => "C'était en Scav",
                (Side::Pmc, Lang::En) => "It was as a PMC",
                (Side::Scav, Lang::En) => "It was as a Scav",
            };
            if ui.button(text).clicked() {
                edited = Some((raid.at, Some(side), raid.end));
            }
            for end in [End::Survived, End::Killed] {
                if raid.end != Some(end) && ui.button(end_name(lang, end)).clicked() {
                    edited = Some((raid.at, raid.side, Some(end)));
                }
            }
            ui.separator();
            let text = tr(lang, "Retirer de l'historique", "Remove from the history");
            if ui.button(text).clicked() {
                remove = Some(raid.at);
            }
        });
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            open = (!shown).then_some(raid.at);
        }
        if shown {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    headline(ui, lang, raid);
                    ui.add_space(8.0);
                    edited = edited.take().or(edit(ui, lang, raid));
                    details(ui, lang, raid);
                    ui.horizontal(|ui| {
                        let clicked = cross(ui).clicked();
                        let text = tr(lang, "Retirer de l'historique", "Remove from the history");
                        let text = RichText::new(text).size(12.5).color(MUTED);
                        if clicked || ui.link(text).clicked() {
                            remove = Some(raid.at);
                        }
                    });
                });
        }
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    if let Some((at, side, end)) = edited {
        if let Some(raid) = shared.lock().profiles.edit(mode).edit_raid(at) {
            (raid.side, raid.end) = (side, end);
        }
        wake(ui.ctx());
    }
    if let Some(at) = remove {
        let mut state = shared.lock();
        state.profiles.edit(mode).raids.retain(|r| r.at != at);
        wake(ui.ctx());
    }
}

/// Camp et issue, à compléter ou à corriger à la main.
fn edit(ui: &mut egui::Ui, lang: Lang, raid: &Raid) -> Option<(u64, Option<Side>, Option<End>)> {
    let (mut side, mut end) = (raid.side, raid.end);
    ui.horizontal_wrapped(|ui| {
        let sides = [(Some(Side::Pmc), "PMC"), (Some(Side::Scav), "Scav")];
        choice(ui, &mut side, &sides);
        ui.add_space(8.0);
        let ends = [
            (Some(End::Survived), tr(lang, "Survivant", "Survived")),
            (Some(End::RunThrough), tr(lang, "Touriste", "Run through")),
            (Some(End::Killed), tr(lang, "Tué", "Killed")),
            (Some(End::Missing), tr(lang, "Disparu", "Missing")),
            (Some(End::Left), tr(lang, "Abandon", "Left")),
        ];
        choice(ui, &mut end, &ends);
    });
    ((side, end) != (raid.side, raid.end)).then_some((raid.at, side, end))
}

fn row(ui: &egui::Ui, lang: Lang, data: &Dataset, raid: &Raid, rect: Rect, lit: bool) {
    let painter = ui.painter();
    if lit {
        painter.rect_filled(rect, 0.0, theme::RAISED);
    }
    painter.hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, theme::EDGE));
    let bar = Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
    painter.rect_filled(bar, 0.0, end_color(raid.end));
    let end = raid
        .end
        .map_or(tr(lang, "Issue inconnue", "Unknown outcome"), |end| {
            end_name(lang, end)
        });
    let right = rect.right() - 10.0;
    let middle = rect.center().y;
    let font = FontId::proportional(13.5);
    let at = Pos2::new(right, middle - 9.0);
    let shown = painter.text(at, Align2::RIGHT_CENTER, end, font, end_color(raid.end));
    let small = FontId::proportional(12.5);
    let at = Pos2::new(right, middle + 9.0);
    let when = ago(lang, raid.at + raid.seconds * 1000);
    let under = painter.text(at, Align2::RIGHT_CENTER, when, small, MUTED);
    let left = rect.left() + 14.0;
    let room = shown.left().min(under.left()) - left - 12.0;
    let at = Pos2::new(left, rect.top() + 4.0);
    line(painter, at, &maps(data, raid), 14.5, BONE, room);
    let mut about = Vec::new();
    match raid.side {
        Some(Side::Pmc) => about.push("PMC".to_owned()),
        Some(Side::Scav) => about.push("Scav".to_owned()),
        None => {}
    }
    about.push(length(raid.seconds));
    if let Some(kills) = raid.kill_count() {
        about.push(match (kills, lang) {
            (0, Lang::Fr) => "aucune élimination".to_owned(),
            (1, Lang::Fr) => "1 élimination".to_owned(),
            (n, Lang::Fr) => format!("{n} éliminations"),
            (1, Lang::En) => "1 kill".to_owned(),
            (n, Lang::En) => format!("{n} kills"),
        });
    }
    let at = Pos2::new(left, rect.top() + 23.0);
    line(painter, at, &about.join(", "), 12.5, MUTED, room);
}
