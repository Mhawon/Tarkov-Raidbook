//! Parties jouées : résumé d'une partie, et historique de la page « Personnage ».

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use tmo_core::{Dataset, End, GameMode, Lang, Raid, Side, now};

use crate::dashboard::line;
use crate::icons::Icon;
use crate::overlay::wake;
use crate::raid_sheet;
use crate::state::Shared;
use crate::text::tr;
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED, RED};
use crate::tiles::Tiles;
use crate::widgets::{choice, cross};

/// Ligne de l'historique : hauteur, et largeur de sa photo.
const ROW: f32 = 52.0;
const PHOTO: f32 = 150.0;

pub fn maps(data: &Dataset, raid: &Raid) -> String {
    let names = raid.maps.iter().map(|name| {
        let map = data.game.maps.iter().find(|m| m.normalized_name == *name);
        map.map_or(name.as_str(), |m| m.name.as_str())
    });
    names.collect::<Vec<_>>().join(", ")
}

pub fn end_name(lang: Lang, end: End) -> &'static str {
    let [french, english] = end.names();
    tr(lang, french, english)
}

pub fn end_color(end: Option<End>) -> Color32 {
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
pub fn history(
    ui: &mut egui::Ui,
    shared: &Shared,
    data: &Dataset,
    lang: Lang,
    mode: GameMode,
    tiles: &mut Tiles,
) {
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
        Icon::Raids,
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
        all.push((Icon::Exit, format!("{rate}\u{a0}%"), &survival, GREEN));
    }
    if let Some(mean) = seconds.checked_div(raids.len() as u64) {
        all.push((
            Icon::Clock,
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
        all.push((Icon::Kills, mean, name, BRIGHT));
    }
    ui.add_space(6.0);
    raid_sheet::numbers(ui, &all);
    ui.add_space(8.0);
    let mut remove = None;
    let mut edited = None;
    for raid in raids {
        let shown = open == Some(raid.at);
        let size = Vec2::new(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            row(
                ui,
                lang,
                data,
                tiles,
                raid,
                rect,
                shown || response.hovered(),
            );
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
            raid_sheet::hero(ui, lang, data, tiles, raid, None, 14.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    raid_sheet::timeline(ui, shared, lang, data, tiles, raid);
                    raid_sheet::missing(ui, lang, raid);
                    ui.add_space(4.0);
                    edited = edited.take().or(edit(ui, lang, raid));
                    raid_sheet::kills(ui, shared, data, tiles, lang, raid);
                    raid_sheet::stats(ui, lang, raid);
                    ui.add_space(8.0);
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

fn row(
    ui: &egui::Ui,
    lang: Lang,
    data: &Dataset,
    tiles: &mut Tiles,
    raid: &Raid,
    rect: Rect,
    lit: bool,
) {
    let painter = ui.painter();
    let fill = if lit { theme::RAISED } else { theme::veil() };
    painter.rect_filled(rect, 0.0, fill);
    // Un bandeau de la carte, qui se fond dans la ligne.
    let photo = Rect::from_min_size(rect.min, Vec2::new(PHOTO, rect.height()));
    raid_sheet::photo(painter, photo, tiles, raid, |at| {
        let light = if lit { 1.0 } else { 0.8 };
        (light, ((1.0 - at.x) * 2.0).clamp(0.0, 1.0))
    });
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
    let icon = Pos2::new(shown.left() - 13.0, middle - 9.0);
    Icon::of_end(raid.end).paint(painter, icon, 13.0, end_color(raid.end), fill);
    let small = FontId::proportional(12.5);
    let at = Pos2::new(right, middle + 9.0);
    let when = ago(lang, raid.at + raid.seconds * 1000);
    let under = painter.text(at, Align2::RIGHT_CENTER, when, small, MUTED);
    let left = rect.left() + PHOTO - 14.0;
    let room = (shown.left() - 20.0).min(under.left()) - left - 12.0;
    let at = Pos2::new(left, rect.top() + 7.0);
    line(painter, at, &maps(data, raid), 15.5, BONE, room);
    let mut about = Vec::new();
    match raid.side {
        Some(Side::Pmc) => about.push((Icon::Pmc, "PMC".to_owned())),
        Some(Side::Scav) => about.push((Icon::Scav, "Scav".to_owned())),
        None => {}
    }
    about.push((Icon::Clock, length(raid.seconds)));
    if let Some(kills) = raid.kill_count() {
        let text = match (kills, lang) {
            (0, Lang::Fr) => "aucune élimination".to_owned(),
            (1, Lang::Fr) => "1 élimination".to_owned(),
            (n, Lang::Fr) => format!("{n} éliminations"),
            (1, Lang::En) => "1 kill".to_owned(),
            (n, Lang::En) => format!("{n} kills"),
        };
        about.push((Icon::Kills, text));
    }
    let (mut x, y) = (left, rect.top() + 29.0);
    for (icon, text) in about {
        icon.paint(painter, Pos2::new(x + 6.0, y + 8.0), 12.0, MUTED, fill);
        let font = FontId::proportional(12.5);
        let galley = painter.layout_no_wrap(text, font, MUTED);
        let width = galley.size().x;
        // Coupé, un nombre tromperait.
        if x + 17.0 + width > left + room {
            break;
        }
        painter.galley(Pos2::new(x + 17.0, y), galley, MUTED);
        x += 17.0 + width + 14.0;
    }
}
