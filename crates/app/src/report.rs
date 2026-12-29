//! Rapport de fin de partie : ce qui a été fait, à confirmer selon l'issue. Les journaux du jeu ne
//! disent ni si le joueur est mort, ni ce qu'il a fait ; il coche, l'outil reporte.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, RichText};
use tmo_core::{Dataset, GameMode, Lang, Objective, Profile, Quest, QuestState, Raid, Side, now};

use crate::dossier::section;
use crate::overlay::wake;
use crate::quest_card::{Card, Mark, quest_color, state_box, trader_icon};
use crate::raids;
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
    pub fn lines<'a>(
        &self,
        data: &'a Dataset,
        profile: &Profile,
        pending: &Pending,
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
        let mut add = |group, quest: &'a Quest, step: Option<&'a Objective>| {
            let id = step.map_or(&quest.id, |o| &o.id);
            let on = (group != Group::Left) != self.flipped.contains(id);
            lines.push(Line {
                group,
                quest,
                step,
                on,
            });
        };
        let faction = profile.faction.as_deref();
        for quest in data.game.quests.iter().filter(|q| q.suits(faction)) {
            if profile.quests.get(&quest.id).map(|q| q.state) != Some(QuestState::Taken) {
                continue;
            }
            if pending.quests.contains(&quest.id) {
                add(Group::Waiting, quest, None);
                continue;
            }
            let here = |o: &Objective| maps.iter().any(|m| o.on_map(m));
            let visited = quest.objectives.iter().any(here);
            for step in &quest.objectives {
                let done = profile.objectives.get(&step.id).is_some_and(|o| o.complete);
                // « Survivre et s'extraire », sans carte précisée.
                let exit = visited && step.kind == "extract" && step.maps.is_empty();
                if done {
                    if !self.start.objectives.contains(&step.id) {
                        add(Group::Gained, quest, Some(step));
                    }
                } else if pending.objectives.contains(&step.id) {
                    add(Group::Waiting, quest, Some(step));
                } else if here(step) || exit {
                    add(Group::Left, quest, Some(step));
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
        self.lines(data, profile, pending).is_empty()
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
    let lines = report.lines(data, card.profile, pending);
    let changes = report.changes(data, card.profile);
    ui.label(theme::title(
        tr(lang, "Rapport de partie", "Raid report"),
        24.0,
    ));
    let fallback = Arc::new(Raid {
        at: report.start.date,
        maps: report.start.maps.clone(),
        side: report.side,
        ..Raid::default()
    });
    let raid = shared.lock().ended_raid().cloned().unwrap_or(fallback);
    // Hauteur des boutons, pour que le texte soit à mi-hauteur.
    ui.spacing_mut().interact_size.y = 27.0;
    ui.horizontal(|ui| {
        ui.label(RichText::new(raids::maps(data, &raid)).color(theme::MUTED));
        ui.add_space(8.0);
        let mut side = raid.side;
        let sides = [(Some(Side::Pmc), "PMC"), (Some(Side::Scav), "Scav")];
        choice(ui, &mut side, &sides);
        if side != raid.side
            && let Some(side) = side
        {
            shared.lock().correct_side(side);
            wake(ui.ctx());
        }
    });
    ui.add_space(6.0);
    raids::headline(ui, lang, &raid);
    ui.add_space(8.0);
    let ask = !lines.is_empty() || !pending.is_empty() && raid.side != Some(Side::Scav);
    ui.horizontal(|ui| {
        if !ask {
            if ui.add(primary(tr(lang, "Fermer", "Close"))).clicked() {
                shared.lock().report = None;
                wake(ui.ctx());
            }
            return;
        }
        card.raid_answers(ui);
        let hint = tr(
            lang,
            "Fermer sans rien changer ; ce qui est en attente le reste",
            "Close without changes; what is waiting keeps waiting",
        );
        if ui
            .button(tr(lang, "Plus tard", "Later"))
            .on_hover_text(hint)
            .clicked()
        {
            shared.lock().report = None;
            wake(ui.ctx());
        }
    });
    ui.add_space(8.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !changes.is_empty() {
                section(ui, tr(lang, "D'après le jeu", "From the game"));
                for (quest, state) in changes {
                    quest_line(ui, tiles, quest, Some(state_name(lang, state)));
                }
            }
            for (group, title) in [
                (
                    Group::Waiting,
                    tr(
                        lang,
                        "En attente de l'extraction",
                        "Waiting for the extraction",
                    ),
                ),
                (
                    Group::Gained,
                    tr(
                        lang,
                        "Validé pendant la partie",
                        "Completed during the raid",
                    ),
                ),
                (
                    Group::Left,
                    tr(
                        lang,
                        "Restait à faire : cocher ce qui a été fait",
                        "Was left to do: tick what was done",
                    ),
                ),
            ] {
                let mine: Vec<_> = lines.iter().filter(|l| l.group == group).collect();
                if mine.is_empty() {
                    continue;
                }
                section(ui, title);
                let mut last = "";
                for line in mine {
                    if last != line.quest.id {
                        last = &line.quest.id;
                        quest_line(ui, tiles, line.quest, None);
                    }
                    step_line(ui, shared, card, line, lang);
                }
            }
            // Après ce qui demande une réponse.
            raids::details(ui, lang, &raid);
        });
}

fn state_name(lang: Lang, state: QuestState) -> &'static str {
    match state {
        QuestState::Taken => tr(lang, "prise", "taken"),
        QuestState::Done => tr(lang, "terminée", "completed"),
        QuestState::Failed => tr(lang, "échouée", "failed"),
    }
}

fn quest_line(ui: &mut egui::Ui, tiles: &mut Tiles, quest: &Quest, state: Option<&str>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        trader_icon(ui, tiles, &quest.trader);
        ui.label(RichText::new(&quest.name).color(quest_color(&quest.id)));
        if let Some(state) = state {
            ui.label(RichText::new(state).color(theme::MUTED));
        }
    });
}

fn step_line(ui: &mut egui::Ui, shared: &Shared, card: &Card, line: &Line, lang: Lang) {
    ui.horizontal_top(|ui| {
        ui.add_space(26.0);
        let mark = if line.on { Mark::Done } else { Mark::Todo };
        let text = match line.step {
            Some(step) => step.text.as_str(),
            None => tr(lang, "Quête entière", "Whole quest"),
        };
        let mut clicked = state_box(ui, mark).clicked();
        let color = if line.on { theme::BRIGHT } else { theme::BONE };
        let label = egui::Label::new(RichText::new(text).color(color)).wrap();
        let label = ui.add(label.sense(egui::Sense::click()));
        clicked |= label
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        if clicked && let Some(report) = &mut shared.lock().report {
            let id = line.id();
            if !report.flipped.remove(id) {
                report.flipped.insert(id.to_owned());
            }
        }
    });
    if let Some(step) = line
        .step
        .filter(|o| o.count > 1 && line.group == Group::Left)
    {
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            card.counter(ui, step);
        });
    }
}
