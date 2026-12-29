//! Lecture des quêtes dans le jeu, côté interface : l'étape « Lecture » du setup, et le petit
//! panneau par-dessus le jeu.

use eframe::egui::{
    self, Align, Align2, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
    ViewportBuilder, ViewportId,
};
use tmo_core::{Chapter, ChapterRecord, Dataset, Lang};

use crate::dashboard::signed;
use crate::quest_card::paint_trader;
use crate::setup::panel;
use crate::state::Shared;
use crate::text::{chapter_name, tr, trader_name};
use crate::theme;
use crate::tiles::Tiles;
use crate::traders::{Page, Session};
use crate::widgets::roman;

const HUD_SIZE: Vec2 = Vec2::new(400.0, 64.0);

fn hud_id() -> ViewportId {
    ViewportId::from_hash_of("reading")
}

/// Marchands sans page de quêtes dans le jeu : Lightkeeper et le conducteur du BTR.
const NO_PAGE: [&str; 2] = ["638f541a29ffd1183d187f57", "656f0f98d80a697f855d34b1"];

/// Marchands à lire, dans l'ordre du jeu, puis ceux qui ont été vus sans être attendus.
fn expected(data: &Dataset, session: &Session) -> Vec<String> {
    let mut all: Vec<_> = data.game.traders.iter().map(|t| t.id.clone()).collect();
    let gives = |id: &String| data.game.quests.iter().any(|q| q.trader == *id);
    all.retain(|id| gives(id) && !NO_PAGE.contains(&id.as_str()));
    for id in session.reading.traders.keys() {
        if !all.contains(id) {
            all.push(id.clone());
        }
    }
    all
}

/// Étape « Lecture » du setup : quoi ouvrir dans le jeu, et ce qui a déjà été reconnu.
pub fn progress(ui: &mut egui::Ui, shared: &Shared, lang: Lang, tiles: &mut Tiles) {
    let (session, data, error, raid) = {
        let state = shared.lock();
        (
            state.session.clone(),
            state.data.clone(),
            state.data_error.clone(),
            state.raid.is_some(),
        )
    };
    let (Some(session), Some(data)) = (session, data) else {
        match error {
            Some(error) => ui.colored_label(theme::GOLD, error),
            None => ui.label(tr(lang, "Chargement des quêtes…", "Loading quests…")),
        };
        return;
    };
    if raid {
        let text = tr(
            lang,
            "En pause : une partie est en cours.",
            "Paused: a raid is running.",
        );
        ui.label(RichText::new(text).color(theme::GOLD));
        ui.add_space(8.0);
    }
    let traders = expected(&data, &session);
    let all: Vec<_> = traders
        .iter()
        .map(|id| (id, session.reading.count(&data.game, id)))
        .collect();
    let started = all.iter().filter(|(_, seen)| *seen > 0).count();
    let state = match lang {
        Lang::Fr => format!("{started} marchands lus sur {}", all.len()),
        Lang::En => format!("{started} of {} traders read", all.len()),
    };
    let current = matches!(session.current, Some(Page::Trader(_)));
    page(
        ui,
        (1, tr(lang, "Page « Marchands »", "“Traders” page")),
        (current, started > 0, &state),
        &[
            tr(
                lang,
                "Ouvrir l'onglet « Quêtes » d'un marchand, cocher « Voir complétées » et décocher « Voir verrouillées ».",
                "Open a trader's “Tasks” tab, tick “Show completed” and untick “Show locked”.",
            ),
            tr(
                lang,
                "Faire défiler lentement toute sa liste, puis passer au suivant.",
                "Scroll slowly through the whole list, then go to the next one.",
            ),
        ],
        |ui| {
            const LEAST: f32 = 224.0;
            const GAP: f32 = 10.0;
            let width = ui.available_width();
            let columns = ((width + GAP) / (LEAST + GAP)).floor().max(1.0);
            let side = (width - GAP * (columns - 1.0)) / columns;
            for line in all.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (id, count) in line {
                        trader(ui, lang, &session, id, *count, side, tiles);
                    }
                });
            }
        },
    );
    let read = session.reading.accepted();
    let state = match (read, lang) {
        (0, _) => tr(lang, "Pas encore lu", "Not read yet").to_owned(),
        (n, Lang::Fr) => format!("{n} quêtes acceptées lues"),
        (n, Lang::En) => format!("{n} accepted quests read"),
    };
    let title = tr(
        lang,
        "« Personnage », onglet « Quêtes »",
        "“Character”, “Tasks” tab",
    );
    let current = session.current == Some(Page::Quests);
    page(
        ui,
        (2, title),
        (current, read > 0, &state),
        &[
            tr(
                lang,
                "Choisir « Annexes » et faire défiler lentement toute la liste.",
                "Pick the traders' tasks and scroll slowly through the whole list.",
            ),
            tr(
                lang,
                "Elle contient toutes les quêtes acceptées, y compris celles du conducteur du BTR et \
                 de Lightkeeper.",
                "It holds every accepted quest, including those of the BTR driver and Lightkeeper.",
            ),
        ],
        |_| (),
    );
    let read = session.reading.story.len();
    let state = match (read, lang) {
        (0, _) => tr(lang, "Pas encore lu", "Not read yet").to_owned(),
        (1, Lang::Fr) => "1 chapitre lu".to_owned(),
        (1, Lang::En) => "1 chapter read".to_owned(),
        (n, Lang::Fr) => format!("{n} chapitres lus"),
        (n, Lang::En) => format!("{n} chapters read"),
    };
    let title = tr(
        lang,
        "Même onglet, « Histoire » (facultatif)",
        "Same tab, story (optional)",
    );
    let current = matches!(session.current, Some(Page::Story(_)));
    let names = chapters_read(lang, &session);
    page(
        ui,
        (3, title),
        (current, read > 0, &state),
        &STORY_STEPS.map(|(fr, en)| tr(lang, fr, en)),
        |ui| {
            if !names.is_empty() {
                let names = RichText::new(names).color(theme::GREEN);
                ui.add(egui::Label::new(names).wrap());
            }
        },
    );
    let text = tr(
        lang,
        "L'écran n'est lu que pendant cette étape et si le jeu est au premier plan. Aucune image \
         n'est enregistrée ni envoyée.",
        "The screen is only read during this step and while the game is in front. No image is \
         saved or sent.",
    );
    ui.add(egui::Label::new(RichText::new(text).size(13.0).color(theme::MUTED)).wrap());
}

/// Quoi faire dans le jeu pour lire les chapitres.
pub const STORY_STEPS: [(&str, &str); 2] = [
    (
        "Cliquer sur un chapitre, puis sur l'icône de liste à droite de ses objectifs pour déplier \
         toutes les étapes.",
        "Click a chapter, then the list icon to the right of its objectives to unfold every step.",
    ),
    (
        "Faire défiler lentement jusqu'en bas, puis passer au chapitre suivant.",
        "Scroll slowly to the bottom, then go to the next chapter.",
    ),
];

/// Chapitres déjà lus, avec leur nombre d'étapes.
pub fn chapters_read(lang: Lang, session: &Session) -> String {
    let all = session.reading.story.iter().map(|(id, record)| {
        let name = chapter_name(lang, id, Some(record));
        let steps = tr(lang, "étapes", "steps");
        format!("{name} ({} {steps})", record.steps.len())
    });
    all.collect::<Vec<_>>().join(", ")
}

/// Page du jeu à ouvrir, avec son numéro et où en est sa lecture.
fn page(
    ui: &mut egui::Ui,
    (number, title): (u32, &str),
    (current, read, state): (bool, bool, &str),
    steps: &[&str],
    content: impl FnOnce(&mut egui::Ui),
) {
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            let (fill, ink) = if current {
                (theme::CYAN, theme::BLACK)
            } else {
                (theme::CHOSEN, theme::BRIGHT)
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, fill);
            let (middle, font) = (Align2::CENTER_CENTER, theme::heavy(15.0));
            painter.text(rect.center(), middle, number, font, ink);
            ui.label(theme::title(title, 18.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = match (current, read) {
                    (true, _) => theme::CYAN,
                    (_, true) => theme::GREEN,
                    _ => theme::GOLD,
                };
                ui.label(RichText::new(state).color(color));
            });
        });
        for step in steps {
            let step = RichText::new(*step).color(theme::BONE);
            ui.add(egui::Label::new(step).wrap());
        }
        content(ui);
    });
}

/// Un marchand : portrait, niveau et réputation lus, nombre de ses quêtes vues.
fn trader(
    ui: &mut egui::Ui,
    lang: Lang,
    session: &Session,
    id: &str,
    seen: usize,
    width: f32,
    tiles: &mut Tiles,
) {
    const HEIGHT: f32 = 64.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
    let current = matches!(&session.current, Some(Page::Trader(t)) if t == id);
    let standing = session.reading.traders.get(id);
    let painter = ui.painter();
    let edge = if current { theme::CYAN } else { theme::EDGE };
    painter.rect(
        rect,
        0.0,
        theme::BLACK,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let picture = Rect::from_min_size(rect.min, Vec2::splat(HEIGHT)).shrink(1.0);
    paint_trader(painter, picture, tiles, id);
    if seen == 0 && !current {
        painter.rect_filled(picture, 0.0, egui::Color32::from_black_alpha(120));
    }
    let left = picture.right() + 10.0;
    let ink = if seen > 0 || current {
        theme::BRIGHT
    } else {
        theme::MUTED
    };
    let at = Pos2::new(left, rect.top() + 8.0);
    let name = trader_name(lang, id);
    painter.text(at, Align2::LEFT_TOP, name, theme::heavy(14.0), ink);
    let level = standing.and_then(|s| s.level).map(roman);
    let reputation = standing.and_then(|s| s.reputation).map(|r| signed(lang, r));
    let known: Vec<_> = level
        .map(str::to_owned)
        .into_iter()
        .chain(reputation)
        .collect();
    let line = Pos2::new(left, rect.top() + 28.0);
    let font = egui::FontId::proportional(12.5);
    let text = known.join("  ");
    painter.text(line, Align2::LEFT_TOP, text, font.clone(), theme::BONE);
    // Pas de total : les quêtes verrouillées sont cachées dans le jeu.
    let text = match (seen, lang) {
        (0, _) => tr(lang, "pas encore lu", "not read yet").to_owned(),
        (1, Lang::Fr) => "1 quête lue".to_owned(),
        (1, Lang::En) => "1 quest read".to_owned(),
        (n, Lang::Fr) => format!("{n} quêtes lues"),
        (n, Lang::En) => format!("{n} quests read"),
    };
    let ink = if seen > 0 { theme::GREEN } else { theme::MUTED };
    let line = Pos2::new(left, rect.top() + 44.0);
    painter.text(line, Align2::LEFT_TOP, text, font, ink);
}

/// Place du petit panneau, en bas à droite de la page, là où rien n'est lu.
pub fn hud(area: [i32; 4], pixels_per_point: f32) -> ViewportBuilder {
    let [left, top, width, height] = area.map(|v| v as f32);
    let scale = (height / 1440.0).min(width / 2560.0);
    let right = left + width / 2.0 + 1250.0 * scale;
    let bottom = top + 1335.0 * scale;
    let at = egui::pos2(right, bottom) / pixels_per_point - HUD_SIZE;
    ViewportBuilder::default()
        .with_title("Tarkov Raidbook - lecture")
        .with_position(at)
        .with_inner_size(HUD_SIZE)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
}

pub fn show_hud(ctx: &egui::Context, window: ViewportBuilder, shared: &Shared) {
    let shared = shared.clone();
    ctx.show_viewport_deferred(hud_id(), window, move |ui, _| {
        let (lang, session, data) = {
            let state = shared.lock();
            (
                state.settings.lang,
                state.session.clone(),
                state.data.clone(),
            )
        };
        let (Some(session), Some(data)) = (session, data) else {
            return;
        };
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        let edge = egui::Stroke::new(1.0, theme::EDGE);
        ui.painter()
            .rect_stroke(rect, 0.0, edge, egui::StrokeKind::Inside);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                let (title, text) = match &session.current {
                    Some(Page::Quests) => {
                        let read = session.reading.accepted();
                        (
                            match lang {
                                Lang::Fr => format!("Quêtes acceptées lues : {read}"),
                                Lang::En => format!("Accepted quests read: {read}"),
                            },
                            tr(
                                lang,
                                "Défiler lentement jusqu'en bas, puis terminer dans l'outil.",
                                "Scroll slowly to the bottom, then finish in the tool.",
                            ),
                        )
                    }
                    Some(Page::Trader(id)) => {
                        let seen = session.reading.count(&data.game, id);
                        let name = trader_name(lang, id);
                        (
                            match lang {
                                Lang::Fr => format!("{name} : {seen} quêtes lues"),
                                Lang::En => format!("{name}: {seen} quests read"),
                            },
                            tr(
                                lang,
                                "Défiler lentement, puis passer au marchand suivant.",
                                "Scroll slowly, then go to the next trader.",
                            ),
                        )
                    }
                    Some(Page::Story(name)) => {
                        let same = |r: &&ChapterRecord| r.name == *name;
                        let id = Chapter::named(name).map(|c| c.id);
                        let record = id.and_then(|id| session.reading.story.get(id));
                        let record = record.or(session.reading.story.values().find(same));
                        let read = record.map_or(0, |r| r.steps.len());
                        (
                            match lang {
                                Lang::Fr => format!("{name} : {read} étapes lues"),
                                Lang::En => format!("{name}: {read} steps read"),
                            },
                            tr(
                                lang,
                                "Déplier la liste, défiler, puis ouvrir le chapitre suivant.",
                                "Unfold the list, scroll, then open the next chapter.",
                            ),
                        )
                    }
                    None => (
                        tr(lang, "Lecture en attente", "Waiting to read").to_owned(),
                        if session.story {
                            tr(
                                lang,
                                "Ouvrir « Personnage », onglet « Quêtes », « Histoire ».",
                                "Open “Character”, “Tasks” tab, then the story.",
                            )
                        } else if session.reading.traders.is_empty() {
                            tr(
                                lang,
                                "Ouvrir la page des marchands, onglet « Quêtes ».",
                                "Open the traders page, “Tasks” tab.",
                            )
                        } else if session.reading.accepted() == 0 {
                            tr(
                                lang,
                                "Ouvrir « Personnage », onglet « Quêtes », « Annexes ».",
                                "Open “Character”, “Tasks” tab.",
                            )
                        } else {
                            tr(
                                lang,
                                "Revenir dans l'outil pour terminer.",
                                "Go back to the tool to finish.",
                            )
                        },
                    ),
                };
                ui.label(theme::title(&title, 18.0));
                ui.label(RichText::new(text).size(13.0).color(theme::BONE));
            });
    });
}

/// À redessiner à chaque ligne lue.
pub fn wake_hud(ctx: &egui::Context) {
    ctx.request_repaint_of(hud_id());
}
