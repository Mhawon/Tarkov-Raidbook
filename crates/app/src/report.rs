//! Rapport de fin de partie : ce qui a été fait, à confirmer selon l'issue. Les journaux du jeu ne
//! disent ni si le joueur est mort, ni ce qu'il a fait ; il coche, l'outil reporte.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Frame, Margin, RichText};
use tmo_core::{Dataset, GameMode, Lang, Objective, Profile, Quest, QuestState, Raid, Side, now};

use crate::dashboard::line;
use crate::dossier::portrait;
use crate::icons::Icon;
use crate::overlay::wake;
use crate::quest_card::{Card, Mark, paint_trader, quest_color, state_box};
use crate::raid_sheet::{self, section};
use crate::settings::Pending;
use crate::state::Shared;
use crate::text::tr;
use crate::theme;
use crate::tiles::Tiles;
use crate::widgets::{choice, primary};

/// Progression au début de la partie, pour savoir ce qui a changé.
#[derive(Clone)]
pub struct Start {
    pub mode: GameMode,
    pub at: Instant,
    /// Heure du début, en millisecondes depuis 1970.
    pub date: u64,
    /// Cartes déjà quittées par un transit, puis celle de la fin.
    pub maps: Vec<String>,
    quests: BTreeMap<String, QuestState>,
    objectives: BTreeSet<String>,
}

impl Start {
    pub fn new(mode: GameMode, profile: &Profile) -> Self {
        let quests = profile.quests.iter();
        let objectives = profile.objectives.iter().filter(|(_, o)| o.complete);
        Self {
            mode,
            at: Instant::now(),
            date: now(),
            maps: Vec::new(),
            quests: quests.map(|(id, q)| (id.clone(), q.state)).collect(),
            objectives: objectives.map(|(id, _)| id.clone()).collect(),
        }
    }
}

#[derive(Clone)]
pub struct Report {
    pub start: Start,
    /// En Scav, aucune quête n'avance.
    pub side: Option<Side>,
    /// Lignes dont le choix par défaut a été inversé.
    pub flipped: BTreeSet<String>,
}

/// Partie dont l'issue est connue : ce qui l'attendait est déjà reporté, et peut être corrigé.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settled {
    pub mode: GameMode,
    pub survived: bool,
    /// Ce qui attendait l'issue, acquis ou non.
    pub steps: Vec<String>,
    pub quests: Vec<String>,
    /// Dit par le joueur : une lecture de l'écran n'y change plus rien.
    pub by_hand: bool,
    /// Le résumé a été fermé sur la carte.
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Attendait la sortie.
    Waiting,
    /// Validé pendant la partie.
    Gained,
    /// Encore à faire sur la carte de la partie.
    Left,
}

pub struct Line<'a> {
    pub group: Group,
    pub quest: &'a Quest,
    /// `None` : la quête entière.
    pub step: Option<&'a Objective>,
    pub on: bool,
}

impl Line<'_> {
    pub fn id(&self) -> &str {
        self.step.map_or(&self.quest.id, |o| &o.id)
    }
}

impl Report {
    /// Calculé à chaque image : la progression peut encore changer, depuis la carte ou les journaux.
    /// Une fois l'issue reportée (`settled`), une ligne montre ce qui est dans le profil.
    pub fn lines<'a>(
        &self,
        data: &'a Dataset,
        profile: &Profile,
        pending: &Pending,
        settled: Option<&Settled>,
    ) -> Vec<Line<'a>> {
        if self.side == Some(Side::Scav) {
            return Vec::new();
        }
        let maps = data.game.maps.iter();
        let maps: Vec<_> = maps
            .filter(|m| self.start.maps.contains(&m.normalized_name))
            .map(|m| m.id.as_str())
            .collect();
        let mut lines = Vec::new();
        let mut add = |group, quest: &'a Quest, step: Option<&'a Objective>, done: bool| {
            let id = step.map_or(&quest.id, |o| &o.id);
            let on = match settled {
                Some(_) => done,
                None => (group != Group::Left) != self.flipped.contains(id),
            };
            lines.push(Line {
                group,
                quest,
                step,
                on,
            });
        };
        let faction = profile.faction.as_deref();
        for quest in data.game.quests.iter().filter(|q| q.suits(faction)) {
            let state = profile.quests.get(&quest.id).map(|q| q.state);
            if settled.is_some_and(|s| s.quests.contains(&quest.id)) {
                add(Group::Waiting, quest, None, state == Some(QuestState::Done));
                continue;
            }
            if state != Some(QuestState::Taken) {
                continue;
            }
            if settled.is_none() && pending.quests.contains(&quest.id) {
                add(Group::Waiting, quest, None, false);
                continue;
            }
            let here = |o: &Objective| maps.iter().any(|m| o.on_map(m));
            let visited = quest.objectives.iter().any(here);
            for step in &quest.objectives {
                let done = profile.objectives.get(&step.id).is_some_and(|o| o.complete);
                // « Survivre et s'extraire », sans carte précisée.
                let exit = visited && step.kind == "extract" && step.maps.is_empty();
                // Décochée après coup, elle reste là pour pouvoir être remise.
                let touched = settled.is_some() && self.flipped.contains(&step.id);
                if settled.is_some_and(|s| s.steps.contains(&step.id)) {
                    add(Group::Waiting, quest, Some(step), done);
                } else if done {
                    if !self.start.objectives.contains(&step.id) {
                        add(Group::Gained, quest, Some(step), true);
                    }
                } else if settled.is_none() && pending.objectives.contains(&step.id) {
                    add(Group::Waiting, quest, Some(step), false);
                } else if here(step) || exit || touched {
                    add(Group::Left, quest, Some(step), false);
                }
            }
        }
        lines
    }

    /// Quêtes dont l'état a changé d'après les journaux du jeu.
    fn changes<'a>(&self, data: &'a Dataset, profile: &Profile) -> Vec<(&'a Quest, QuestState)> {
        let state = |q: &Quest| profile.quests.get(&q.id).map(|q| q.state);
        let quests = data.game.quests.iter();
        let changed = quests.filter_map(|q| Some((q, state(q)?)));
        changed
            .filter(|(q, now)| self.start.quests.get(&q.id) != Some(now))
            .collect()
    }

    /// Rien à confirmer : le rapport ne pose aucune question.
    pub fn is_empty(&self, data: &Dataset, profile: &Profile, pending: &Pending) -> bool {
        self.lines(data, profile, pending, None).is_empty()
    }
}

/// Ce qu'il faut écrire dans le profil.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub quests: Vec<String>,
    pub objectives: Vec<(String, bool)>,
}

/// Mort, le joueur garde ce qui était acquis sur place ; le reste est perdu.
pub fn outcome(lines: &[Line], survived: bool) -> Outcome {
    let mut outcome = Outcome::default();
    for line in lines {
        let id = line.id().to_owned();
        let kept = survived || line.step.is_some_and(Objective::immediate);
        match line.group {
            Group::Gained if !line.on => outcome.objectives.push((id, false)),
            Group::Gained => {}
            Group::Waiting | Group::Left if !line.on || !kept => {}
            Group::Waiting | Group::Left if line.step.is_none() => outcome.quests.push(id),
            Group::Waiting | Group::Left => outcome.objectives.push((id, true)),
        }
    }
    outcome
}

pub fn show(
    ui: &mut egui::Ui,
    shared: &Shared,
    card: &Card,
    tiles: &mut Tiles,
    data: &Dataset,
    report: &Report,
) {
    let lang = card.settings.lang;
    let pending = card.settings.pending(report.start.mode);
    let settled = shared.lock().settled.clone();
    let settled = settled.filter(|s| s.mode == report.start.mode);
    let settled = settled.as_ref();
    let lines = report.lines(data, card.profile, pending, settled);
    let mut changes = report.changes(data, card.profile);
    // Déjà dans les lignes, avec leur case.
    changes.retain(|(q, _)| settled.is_none_or(|s| !s.quests.contains(&q.id)));
    let fallback = Arc::new(Raid {
        at: report.start.date,
        maps: report.start.maps.clone(),
        side: report.side,
        ..Raid::default()
    });
    let raid = shared.lock().ended_raid().cloned().unwrap_or(fallback);
    ui.spacing_mut().item_spacing.y = 4.0;
    let scav = raid.side == Some(Side::Scav);
    let ask = settled.is_none() && (!lines.is_empty() || !pending.is_empty() && !scav);
    let height = (ui.available_height() - BAR).max(120.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| {
            let title = tr(lang, "Rapport de partie", "Raid report");
            let margin = f32::from(MARGIN);
            let area = raid_sheet::hero(ui, lang, data, tiles, &raid, Some(title), margin);
            side_choice(ui, shared, &raid, area);
            let frame = Frame::new().inner_margin(Margin::symmetric(MARGIN, 14));
            frame.show(ui, |ui| {
                raid_sheet::timeline(ui, shared, lang, data, tiles, &raid);
                raid_sheet::missing(ui, lang, &raid);
                let quests = !lines.is_empty() || !changes.is_empty();
                let kills = raid.kills.as_ref().is_some_and(|k| !k.is_empty());
                let width = ui.available_width();
                // Une longue liste de quêtes ne doit pas repousser le reste tout en bas.
                if quests && (kills || !raid.stats.is_empty()) && width >= 760.0 {
                    const GAP: f32 = 28.0;
                    let side = (width - GAP) / 2.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.vertical(|ui| {
                            ui.set_width(side);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            progress(ui, shared, card, tiles, &changes, &lines, settled);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(side);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            // À part : le tableau colle ses lignes.
                            ui.vertical(|ui| {
                                raid_sheet::kills(ui, shared, data, tiles, lang, &raid);
                            });
                            raid_sheet::stats(ui, lang, &raid);
                        });
                    });
                } else {
                    progress(ui, shared, card, tiles, &changes, &lines, settled);
                    // À part : le tableau colle ses lignes.
                    ui.vertical(|ui| raid_sheet::kills(ui, shared, data, tiles, lang, &raid));
                    raid_sheet::stats(ui, lang, &raid);
                }
            });
        });
    // Avant l'issue, ce qu'elle validera ; après, tout ce que la partie a donné.
    let mut ticked = lines.iter().filter(|l| l.on).collect::<Vec<_>>();
    ticked.retain(|l| settled.is_some() || l.group != Group::Gained);
    answers(
        ui,
        shared,
        card,
        ask,
        settled.filter(|_| !scav),
        ticked.len(),
    );
}

/// Marge des côtés, et hauteur de la barre de réponse.
const MARGIN: i8 = 28;
const BAR: f32 = 62.0;

/// PMC ou Scav, dans le coin de la photo.
fn side_choice(ui: &mut egui::Ui, shared: &Shared, raid: &Raid, area: egui::Rect) {
    let corner = area.right_top() + egui::Vec2::new(-f32::from(MARGIN), 24.0);
    let place = egui::Rect::from_min_max(
        corner - egui::Vec2::new(200.0, 0.0),
        corner + egui::Vec2::new(0.0, 30.0),
    );
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
    let mut side = raid.side;
    let sides = [(Some(Side::Pmc), "PMC"), (Some(Side::Scav), "Scav")];
    choice(&mut ui, &mut side, &sides);
    if side != raid.side
        && let Some(side) = side
    {
        shared.correct_side(side);
        wake(ui.ctx());
    }
}

/// Barre du bas, toujours visible : la réponse, et ce qu'elle reportera.
fn answers(
    ui: &mut egui::Ui,
    shared: &Shared,
    card: &Card,
    ask: bool,
    settled: Option<&Settled>,
    ticked: usize,
) {
    let lang = card.settings.lang;
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, theme::glass());
    let edge = egui::Stroke::new(1.0, theme::EDGE);
    ui.painter().hline(rect.x_range(), rect.top(), edge);
    let inside = rect.shrink2(egui::Vec2::new(f32::from(MARGIN), 0.0));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(layout));
    ui.spacing_mut().button_padding = egui::Vec2::new(16.0, 7.0);
    ui.spacing_mut().item_spacing.x = 10.0;
    let mut close = false;
    if ask {
        card.raid_answers(&mut ui);
        let hint = tr(
            lang,
            "Fermer sans rien changer ; ce qui est en attente le reste",
            "Close without changes; what is waiting keeps waiting",
        );
        let later = ui.button(tr(lang, "Plus tard", "Later"));
        close = later.on_hover_text(hint).clicked();
        let text = match (ticked, lang) {
            (0, Lang::Fr) => "Aucune étape cochée".to_owned(),
            (1, Lang::Fr) => "1 étape cochée".to_owned(),
            (n, Lang::Fr) => format!("{n} étapes cochées"),
            (0, Lang::En) => "No step ticked".to_owned(),
            (1, Lang::En) => "1 step ticked".to_owned(),
            (n, Lang::En) => format!("{n} steps ticked"),
        };
        count(&mut ui, text, ticked > 0);
    } else {
        close |= ui.add(primary(tr(lang, "Fermer", "Close"))).clicked();
        if let Some(settled) = settled {
            card.correct_outcome(&mut ui, settled);
            count(&mut ui, completed(lang, ticked), ticked > 0);
        }
    }
    if close {
        let mut state = shared.lock();
        state.report = None;
        if let Some(settled) = &mut state.settled {
            settled.hidden = true;
        }
        drop(state);
        wake(ui.ctx());
    }
}

/// À droite de la barre.
fn count(ui: &mut egui::Ui, text: String, any: bool) {
    let color = if any { theme::GREEN } else { theme::MUTED };
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
    });
}

pub fn completed(lang: Lang, count: usize) -> String {
    match (count, lang) {
        (0, Lang::Fr) => "Aucune étape validée".to_owned(),
        (1, Lang::Fr) => "1 étape validée".to_owned(),
        (n, Lang::Fr) => format!("{n} étapes validées"),
        (0, Lang::En) => "No step completed".to_owned(),
        (1, Lang::En) => "1 step completed".to_owned(),
        (n, Lang::En) => format!("{n} steps completed"),
    }
}

/// Quêtes : ce que le jeu a annoncé, puis ce qui se confirme ici.
fn progress(
    ui: &mut egui::Ui,
    shared: &Shared,
    card: &Card,
    tiles: &mut Tiles,
    changes: &[(&Quest, QuestState)],
    lines: &[Line],
    settled: Option<&Settled>,
) {
    let lang = card.settings.lang;
    let notices = shared.lock().open_notices();
    if !changes.is_empty() {
        section(ui, Icon::Raids, tr(lang, "D'après le jeu", "From the game"));
        for (quest, state) in changes {
            quest_card(ui, tiles, quest, Some(*state), lang, |_| {});
        }
    }
    let waiting = match settled.map(|s| s.survived) {
        None => tr(
            lang,
            "En attente de l'extraction",
            "Waiting for the extraction",
        ),
        Some(true) => tr(
            lang,
            "Validé par l'extraction",
            "Completed by the extraction",
        ),
        Some(false) => tr(lang, "Sans extraction", "Without extracting"),
    };
    let gained = tr(
        lang,
        "Validé pendant la partie",
        "Completed during the raid",
    );
    let left = tr(lang, "Restait à faire", "Was left to do");
    for (group, icon, title) in [
        (Group::Waiting, Icon::Exit, waiting),
        (Group::Gained, Icon::Done, gained),
        (Group::Left, Icon::Clock, left),
    ] {
        let mine: Vec<_> = lines.iter().filter(|l| l.group == group).collect();
        if mine.is_empty() {
            continue;
        }
        section(ui, icon, title);
        if group == Group::Left {
            let text = tr(
                lang,
                "Cocher ce qui a été fait pendant cette partie.",
                "Tick what was done during this raid.",
            );
            raid_sheet::note(ui, text);
        }
        // Celles où le jeu a annoncé une étape sans dire laquelle passent devant.
        let mut quests: Vec<_> = mine.chunk_by(|a, b| a.quest.id == b.quest.id).collect();
        let unsure = |steps: &[&Line]| {
            group == Group::Left && notices.iter().any(|n| n.quest == steps[0].quest.id)
        };
        quests.sort_by_key(|steps| !unsure(steps));
        for steps in quests {
            quest_card(ui, tiles, steps[0].quest, None, lang, |ui| {
                if unsure(steps) {
                    let text = tr(
                        lang,
                        "Le jeu a annoncé une étape terminée, sans dire laquelle.",
                        "The game announced a completed step without saying which one.",
                    );
                    let frame = Frame::new().inner_margin(Margin::symmetric(19, 4));
                    frame.show(ui, |ui| {
                        ui.label(RichText::new(text).size(13.0).color(theme::GOLD));
                    });
                }
                for step in steps {
                    step_line(ui, shared, card, step, settled.is_some());
                }
            });
        }
    }
}

fn state_name(lang: Lang, state: QuestState) -> &'static str {
    match state {
        QuestState::Taken => tr(lang, "prise", "taken"),
        QuestState::Done => tr(lang, "terminée", "completed"),
        QuestState::Failed => tr(lang, "échouée", "failed"),
    }
}

/// Une quête et ses étapes, dans un cadre ; le trait de gauche a sa couleur sur la carte.
fn quest_card(
    ui: &mut egui::Ui,
    tiles: &mut Tiles,
    quest: &Quest,
    state: Option<QuestState>,
    lang: Lang,
    steps: impl FnOnce(&mut egui::Ui),
) {
    const HEAD: f32 = 44.0;
    ui.add_space(4.0);
    let frame = Frame::new().fill(theme::veil()).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let size = egui::Vec2::new(ui.available_width(), HEAD);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let corner = rect.min + egui::Vec2::new(12.0, 6.0);
        let icon = egui::Rect::from_min_size(corner, egui::Vec2::splat(HEAD - 12.0));
        portrait(ui.painter(), icon, |painter, rect| {
            paint_trader(painter, rect, tiles, &quest.trader);
        });
        let mut right = rect.right() - 12.0;
        if let Some(state) = state {
            let color = match state {
                QuestState::Taken => theme::BONE,
                QuestState::Done => theme::GREEN,
                QuestState::Failed => theme::RED,
            };
            let at = egui::Pos2::new(right, rect.center().y);
            let font = egui::FontId::proportional(13.5);
            let align = egui::Align2::RIGHT_CENTER;
            let text = state_name(lang, state);
            right = ui.painter().text(at, align, text, font, color).left() - 10.0;
        }
        let at = egui::Pos2::new(icon.right() + 10.0, rect.center().y - 10.0);
        let color = theme::BRIGHT;
        line(ui.painter(), at, &quest.name, 15.5, color, right - at.x);
        steps(ui);
    });
    let rect = frame.response.rect;
    let bar = egui::Rect::from_min_size(rect.min, egui::Vec2::new(3.0, rect.height()));
    ui.painter().rect_filled(bar, 0.0, quest_color(&quest.id));
}

/// `written` : l'issue est déjà reportée, un clic change donc le profil tout de suite.
fn step_line(ui: &mut egui::Ui, shared: &Shared, card: &Card, line: &Line, written: bool) {
    let lang = card.settings.lang;
    // Place du compteur, à droite du texte.
    const COUNTER: f32 = 178.0;
    let back = ui.painter().add(egui::Shape::Noop);
    let counted = line
        .step
        .filter(|o| o.count > 1 && line.group == Group::Left);
    let mut clicked = false;
    let frame = Frame::new().inner_margin(Margin {
        left: 19,
        right: 12,
        top: 6,
        bottom: 6,
    });
    let row = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let mark = if line.on { Mark::Done } else { Mark::Todo };
            let text = match line.step {
                Some(step) => step.text.as_str(),
                None => tr(lang, "Quête entière", "Whole quest"),
            };
            clicked |= state_box(ui, mark).clicked();
            let color = if line.on { theme::BRIGHT } else { theme::BONE };
            let taken = if counted.is_some() { COUNTER } else { 0.0 };
            let size = egui::Vec2::new((ui.available_width() - taken).max(80.0), 0.0);
            let layout = egui::Layout::top_down(egui::Align::LEFT);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                ui.set_width(size.x);
                let label = egui::Label::new(RichText::new(text).color(color)).wrap();
                let label = ui.add(label.sense(egui::Sense::click()));
                let hand = egui::CursorIcon::PointingHand;
                clicked |= label.on_hover_cursor(hand).clicked();
            });
            if let Some(step) = counted {
                card.counter(ui, step);
            }
        });
    });
    let rect = row.response.rect;
    if line.on {
        let fill = raid_sheet::ticked();
        ui.painter()
            .set(back, egui::Shape::rect_filled(rect, 0.0, fill));
    }
    let edge = egui::Stroke::new(1.0, theme::EDGE.gamma_multiply(0.6));
    ui.painter().hline(rect.x_range(), rect.top(), edge);
    if !clicked {
        return;
    }
    let id = line.id().to_owned();
    if let Some(report) = &mut shared.lock().report
        && (written || !report.flipped.remove(&id))
    {
        report.flipped.insert(id.clone());
    }
    if !written {
        return;
    }
    // Choisie à la main, elle ne dépend plus de l'issue, même corrigée ensuite.
    shared.lock().detach(&id);
    if line.step.is_some() {
        shared.set_objective(&id, !line.on);
    } else {
        let state = if line.on {
            QuestState::Taken
        } else {
            QuestState::Done
        };
        shared.set_quests(vec![id], Some(state), Vec::new());
    }
    wake(ui.ctx());
}
