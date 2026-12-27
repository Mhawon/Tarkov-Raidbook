//! Page « Personnage » : niveau, faction et marchands.

use eframe::egui::{self, Color32, RichText};
use tmo_core::{Dataset, GameMode, Lang, MAX_LEVEL, Profile, TraderRecord, now};

use crate::dashboard::signed;
use crate::dossier::{portrait, section};
use crate::overlay::wake;
use crate::quest_card::{DONE, GREY, Mark, WAITING, paint_trader};
use crate::state::Shared;
use crate::text::{mode_name, tr, trader_name};
use crate::theme;
use crate::tiles::Tiles;
use crate::widgets::{choice, primary, stepper};

/// Largeur visée pour la fiche d'un marchand, et espace entre deux fiches.
const CARD: f32 = 332.0;
const GAP: f32 = 12.0;

/// Page « Profil et marchands ».
pub fn show(ui: &mut egui::Ui, shared: &Shared, tiles: &mut Tiles) {
    let (lang, mode, data) = {
        let state = shared.lock();
        (state.settings.lang, state.settings.mode, state.data.clone())
    };
    let title = format!(
        "{} {}",
        tr(lang, "Personnage", "Character"),
        mode_name(mode)
    );
    ui.heading(title);
    ui.add_space(6.0);
    match data.as_deref() {
        None => {
            ui.label(tr(lang, "Chargement des quêtes…", "Loading quests…"));
        }
        Some(data) => profile(ui, shared, data, lang, mode, tiles),
    }
}

fn small(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
}

/// Fiche d'un marchand : niveau, réputation et chemin vers le niveau suivant.
#[allow(clippy::too_many_arguments)]
fn trader_card(
    ui: &mut egui::Ui,
    shared: &Shared,
    data: &Dataset,
    (lang, mode): (Lang, GameMode),
    tiles: &mut Tiles,
    profile: &Profile,
    id: &str,
    side: f32,
) {
    const PORTRAIT: f32 = 104.0;
    const PADDING: f32 = 12.0;
    let game = &data.game;
    let old = profile.trader(id);
    let mut new = old;
    let highest = game.trader(id).map_or(4, |t| t.highest());
    let frame = egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(egui::Stroke::new(1.0, theme::EDGE))
        .inner_margin(egui::Margin::same(PADDING as i8));
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.vertical(|ui| {
            ui.set_width(side - PADDING * 2.0 - 2.0);
            ui.horizontal_top(|ui| {
                let size = egui::Vec2::splat(PORTRAIT);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                portrait(ui.painter(), rect, |painter, rect| {
                    paint_trader(painter, rect, tiles, id);
                });
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    let name = theme::title(trader_name(lang, id), 18.0);
                    ui.add(egui::Label::new(name).truncate());
                    if highest > 1 {
                        ui.horizontal(|ui| {
                            field_name(ui, tr(lang, "Niveau", "Level"));
                            if let Some(level) = stepper(ui, old.level, 1..=highest) {
                                new.level = level;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        field_name(ui, tr(lang, "Réputation", "Reputation"));
                        reputation(ui, lang, &mut new.reputation);
                    });
                    standing_notes(ui, lang, old, profile.gained(id, now()));
                });
            });
            ui.add_space(4.0);
            let size = egui::Vec2::new(ui.available_width(), 11.0);
            let (bar, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            if highest > 1 {
                theme::segments(ui.painter(), bar, &steps(data, old, id));
                next_level(ui, lang, data, profile, id);
            } else {
                let text = tr(lang, "Pas de niveaux", "No levels");
                ui.label(RichText::new(text).color(GREY));
            }
        });
    });
    if new.reputation != old.reputation {
        let mut state = shared.lock();
        let profile = state.profiles.edit(mode);
        profile.set_reputation(id, new.reputation, game);
        wake(ui.ctx());
    } else if new != old {
        let mut state = shared.lock();
        let traders = &mut state.profiles.edit(mode).traders;
        traders.insert(id.to_owned(), new);
        wake(ui.ctx());
    }
}

fn field_name(ui: &mut egui::Ui, text: &str) {
    let size = egui::Vec2::new(76.0, 20.0);
    let left = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, left, |ui| {
        ui.set_min_width(size.x);
        ui.label(RichText::new(text).color(GREY));
    });
}

/// Champ de réputation, avec la virgule en français.
fn reputation(ui: &mut egui::Ui, lang: Lang, value: &mut f64) {
    let field = egui::DragValue::new(value)
        .range(-10.0..=10.0)
        .speed(0.01)
        .fixed_decimals(2)
        .custom_formatter(move |value, _| {
            let text = format!("{value:.2}");
            match lang {
                Lang::Fr => text.replace('.', ","),
                Lang::En => text,
            }
        })
        .custom_parser(|text| text.trim().replace(',', ".").parse().ok());
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = theme::BLACK;
    widgets.hovered.weak_bg_fill = theme::BLACK;
    ui.add_sized(egui::Vec2::new(78.0, 26.0), field);
}

/// Réputation estimée ou relevée, et gain de la journée.
fn standing_notes(ui: &mut egui::Ui, lang: Lang, record: TraderRecord, gained: f64) {
    ui.horizontal(|ui| {
        if record.estimated {
            let hint = tr(
                lang,
                "Estimée d'après les quêtes réussies. À corriger avec la valeur du jeu.",
                "Estimated from completed quests. Correct it with the in-game value.",
            );
            let text = RichText::new(tr(lang, "estimée", "estimated")).small();
            ui.label(text.color(WAITING)).on_hover_text(hint);
        }
        if gained != 0.0 {
            let color = if gained > 0.0 { DONE } else { theme::RED };
            let text = tr(lang, "sur 24 h", "in 24 h");
            let text = format!("{} {text}", signed(lang, gained));
            let hint = tr(
                lang,
                "Gagnée avec les quêtes suivies par l'outil",
                "Gained with the quests followed by the tool",
            );
            ui.label(RichText::new(text).small().color(color))
                .on_hover_text(hint);
        }
    });
}

/// Chemin parcouru entre le palier actuel et le suivant, en dixièmes ; plein au dernier.
fn steps(data: &Dataset, record: TraderRecord, id: &str) -> Vec<Mark> {
    const STEPS: usize = 10;
    let trader = data.game.trader(id);
    let share = trader.and_then(|t| {
        let next = t.next(record.level)?.reputation;
        let from = t.levels.iter().find(|l| l.level == record.level)?;
        let from = from.reputation;
        let span = next - from;
        (span > 0.0).then(|| ((record.reputation - from) / span).clamp(0.0, 1.0))
    });
    let last = trader.is_some_and(|t| t.next(record.level).is_none());
    let share = share.unwrap_or(if last { 1.0 } else { 0.0 });
    // Un écart infime dû aux additions ne doit pas coûter un segment.
    let full = (share * STEPS as f64 + 1e-6) as usize;
    let mark = |i| if i < full { Mark::Done } else { Mark::Todo };
    (0..STEPS).map(mark).collect()
}

fn profile(
    ui: &mut egui::Ui,
    shared: &Shared,
    data: &Dataset,
    lang: Lang,
    mode: GameMode,
    tiles: &mut Tiles,
) {
    let profile = shared.lock().profiles.get(mode).clone();
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(tr(lang, "Niveau", "Level"));
        if let Some(level) = stepper(ui, profile.level, 1..=MAX_LEVEL) {
            shared
                .lock()
                .profiles
                .edit(mode)
                .set_level(level, &data.game);
            wake(ui.ctx());
        }
        ui.separator();
        let mut faction = profile.faction.clone();
        let sides = ["BEAR", "USEC"].map(|name| (Some(name.to_owned()), name));
        choice(ui, &mut faction, &sides);
        if faction != profile.faction {
            shared.lock().profiles.edit(mode).faction = faction;
            wake(ui.ctx());
        }
    });
    ui.add_space(6.0);
    let raid = shared.lock().raid.is_some();
    ui.horizontal_wrapped(|ui| {
        let label = tr(
            lang,
            "Relire les quêtes à l'écran",
            "Read the quests on screen again",
        );
        let hint = tr(lang, "Indisponible pendant une partie", "Not during a raid");
        let button = ui.add_enabled(!raid, primary(label));
        if button.on_disabled_hover_text(hint).clicked() {
            shared.start_setup(true);
            wake(ui.ctx());
        }
        let hint = tr(
            lang,
            "Journaux du jeu ou TarkovTracker, avec une vérification avant d'enregistrer",
            "Game logs or TarkovTracker, with a check before saving",
        );
        let button = ui.button(tr(lang, "Autre méthode…", "Another method…"));
        if button.on_hover_text(hint).clicked() {
            shared.start_setup(false);
            wake(ui.ctx());
        }
    });
    section(ui, tr(lang, "Marchands", "Traders"));
    let mut traders: Vec<_> = data.game.quests.iter().map(|q| q.trader.as_str()).collect();
    traders.sort_unstable();
    traders.dedup();
    let game = &data.game;
    traders.sort_by_key(|id| game.traders.iter().position(|t| t.id == *id));
    let width = ui.available_width();
    let columns = ((width + GAP) / (CARD + GAP)).floor().max(1.0);
    let side = ((width - GAP * (columns - 1.0)) / columns).min(CARD * 1.3);
    for line in traders.chunks(columns as usize) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for id in line {
                trader_card(ui, shared, data, (lang, mode), tiles, &profile, id, side);
            }
        });
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
    ui.separator();
    let text = tr(
        lang,
        "Le niveau d'un marchand se calcule d'après sa réputation et le niveau du joueur. Il se corrige \
         à la main s'il diffère dans le jeu.",
        "A trader's level is computed from the reputation and the player level. It can be corrected \
         by hand if the game differs.",
    );
    small(ui, text, theme::MUTED);
}

/// Ce qui manque pour le niveau suivant d'un marchand.
fn next_level(ui: &mut egui::Ui, lang: Lang, data: &Dataset, profile: &Profile, id: &str) {
    let record = profile.trader(id);
    let next = data.game.trader(id).and_then(|t| t.next(record.level));
    let Some(next) = next else {
        let text = tr(lang, "Niveau maximal", "Highest level");
        ui.label(RichText::new(text).color(GREY));
        return;
    };
    let mut missing = Vec::new();
    if profile.level < next.player {
        missing.push(format!(
            "{} {}",
            tr(lang, "niveau de joueur", "player level"),
            next.player
        ));
    }
    if record.reputation < next.reputation {
        let left = signed(lang, next.reputation - record.reputation);
        missing.push(format!(
            "{left} {}",
            tr(lang, "de réputation", "reputation")
        ));
    }
    let text = if missing.is_empty() {
        tr(lang, "conditions remplies", "requirements met").to_owned()
    } else {
        missing.join(", ")
    };
    let level = tr(lang, "Niveau", "Level");
    let text = format!("{level} {} : {text}", next.level);
    ui.add(egui::Label::new(RichText::new(text).color(GREY)).truncate());
}
