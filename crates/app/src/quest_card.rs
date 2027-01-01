//! Fiche d'une quête et ce qui l'accompagne, communs à la carte et au tableau de bord.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Pos2, RichText, Sense, Shape, Stroke, Vec2,
};
use tmo_core::{
    Dataset, End, GameMap, Kind, Lang, Need, NeedKind, Objective, Profile, Quest, QuestState,
    QuestView, Reason, Rules, Side, Status, WikiImage, numbers,
};

use crate::dashboard::signed;
use crate::overlay::wake;
use crate::report::{Report, Settled, completed};
use crate::settings::{Pending, Settings};
use crate::state::{Focus, Shared, Wiki};
use crate::text::{tr, trader_name};
use crate::theme;
use crate::tiles::{Image, Tiles};
use crate::widgets::{cross, primary, stepper, stepper_size};

pub const GREY: Color32 = theme::MUTED;
/// Fait, mais à confirmer en fin de partie.
pub const WAITING: Color32 = theme::GOLD;
pub const DONE: Color32 = theme::GREEN;
/// Texte cliquable vers le wiki.
const LINK: Color32 = theme::CYAN;
/// Côté du portrait d'un marchand.
const TRADER_ICON: f32 = 20.0;
const EYE: Vec2 = Vec2::new(18.0, 18.0);

/// Ce que la fiche peut montrer sur une carte.
#[derive(Clone, Copy)]
pub enum Scope<'a> {
    /// Les objectifs de cette carte.
    Map(&'a GameMap),
    /// Tous, avec le nom de leur carte, et leur numéro sur celle qui est montrée à côté.
    All(&'a Dataset, Option<&'a GameMap>),
}

impl Scope<'_> {
    fn locates(self, objective: &Objective) -> bool {
        match self {
            Self::Map(game) => objective.places.iter().any(|p| p.map == game.id),
            Self::All(data, _) => objective
                .places
                .iter()
                .any(|p| drawable(data, &p.map).is_some()),
        }
    }
}

/// Carte du jeu, si elle a un fond.
pub fn drawable<'d>(data: &'d Dataset, id: &str) -> Option<&'d GameMap> {
    let map = data.game.maps.iter().find(|m| m.id == id)?;
    data.config(&map.normalized_name).map(|_| map)
}

pub struct Card<'a> {
    pub shared: &'a Shared,
    pub ctx: &'a egui::Context,
    pub settings: &'a Settings,
    pub profile: &'a Profile,
    /// Absent tant que les données ne sont pas chargées.
    pub rules: Option<&'a Rules<'a>>,
    /// Dossier du cache, pour les images du wiki.
    pub cache: &'a Path,
}

impl Card<'_> {
    fn lang(&self) -> Lang {
        self.settings.lang
    }

    pub fn count(&self, objective: &Objective) -> u32 {
        let state = self.profile.objectives.get(&objective.id);
        state.map_or(0, |o| o.count)
    }

    /// Ce qui attend la fin de la partie, et l'annulation des dernières validations.
    ///
    /// Dans le tableau de bord seulement : la carte ne demande rien et n'annonce rien.
    pub fn raid_bar(&self, ui: &mut egui::Ui, data: &Dataset) {
        let lang = self.lang();
        let mode = self.settings.mode;
        self.raid_end(ui, data);
        self.notices(ui, data);
        self.visits(ui, data);
        let undo = self.shared.lock().undo.clone();
        if let Some(undo) = undo.filter(|u| u.mode == mode) {
            ui.horizontal_wrapped(|ui| {
                let names: Vec<_> = undo.quests.iter().map(|id| quest_name(data, id)).collect();
                let label = match undo.state {
                    Some(QuestState::Done) => tr(lang, "Validé :", "Completed:"),
                    Some(QuestState::Taken) => tr(lang, "Prise :", "Taken:"),
                    Some(QuestState::Failed) => tr(lang, "Échouée :", "Failed:"),
                    None => tr(lang, "Pas prise :", "Not taken:"),
                };
                let mut text = format!("{label} {}", names.join(", "));
                let implied = undo.implied();
                if implied > 0 {
                    let more = tr(lang, "prérequis marqués", "prerequisites marked");
                    text.push_str(&format!(" (+ {implied} {more})"));
                }
                ui.label(RichText::new(text).small().color(DONE));
                if ui.button(tr(lang, "Annuler", "Undo")).clicked() {
                    self.shared.undo();
                    self.changed();
                } else if cross(ui).clicked() {
                    self.shared.lock().undo = None;
                }
            });
        }
    }

    /// Étapes qui attendent l'extraction ; la partie finie, une seule question les valide ou non.
    fn raid_end(&self, ui: &mut egui::Ui, data: &Dataset) {
        let lang = self.lang();
        let pending = self.settings.pending(self.settings.mode);
        let (raid, report, settled) = {
            let state = self.shared.lock();
            let report = state.report.as_ref().filter(|_| state.settled.is_none());
            let asks = |r: &Report| !r.is_empty(data, self.profile, pending);
            let raid = state.raid.is_some();
            (raid, report.is_some_and(asks), state.settled.clone())
        };
        let settled = settled.filter(|s| !s.hidden && s.mode == self.settings.mode);
        if let Some(settled) = settled {
            self.raid_settled(ui, &settled);
        }
        // Le rapport pose déjà la même question.
        if report || pending.is_empty() {
            return;
        }
        let frame = Frame::new()
            .fill(Color32::from_rgb(44, 37, 20))
            .corner_radius(2.0)
            .inner_margin(Margin::same(6));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let count = pending.quests.len() + pending.objectives.len();
            if count > 0 {
                let title = tr(
                    lang,
                    "En attente de l'extraction",
                    "Waiting for the extraction",
                );
                let title = RichText::new(format!("{title} ({count})")).color(WAITING);
                egui::CollapsingHeader::new(title)
                    .id_salt("raid")
                    .show(ui, |ui| self.waiting_list(ui, data));
            }
            if raid {
                let hint = tr(
                    lang,
                    "L'outil le voit seul dans les journaux du jeu. À n'utiliser que s'il l'a \
                     manqué.",
                    "The tool sees it by itself in the game logs. Only needed if it missed it.",
                );
                let text = RichText::new(tr(lang, "Partie terminée", "Raid is over")).small();
                if ui.button(text).on_hover_text(hint).clicked() {
                    self.shared.lock().leave_raid();
                    self.changed();
                }
                return;
            }
            ui.horizontal_wrapped(|ui| self.raid_answers(ui));
        });
    }

    /// L'issue a été lue et reportée : une ligne pour le dire, et de quoi corriger.
    fn raid_settled(&self, ui: &mut egui::Ui, settled: &Settled) {
        let lang = self.lang();
        let quests = settled.quests.iter().filter(|id| {
            let state = self.profile.state(id);
            state == Some(QuestState::Done)
        });
        let steps = settled.steps.iter().filter(|id| {
            let step = self.profile.objectives.get(*id);
            step.is_some_and(|o| o.complete)
        });
        let count = quests.count() + steps.count();
        theme::glass_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (text, color) = if settled.survived {
                    (tr(lang, "Sortie réussie", "Extracted"), DONE)
                } else {
                    (tr(lang, "Pas de sortie", "Not extracted"), WAITING)
                };
                let text = format!("{text}\u{a0}: {}", completed(lang, count).to_lowercase());
                ui.label(RichText::new(text).small().color(color));
                self.correct_outcome(ui, settled);
                if cross(ui).clicked() {
                    if let Some(settled) = &mut self.shared.lock().settled {
                        settled.hidden = true;
                    }
                    self.changed();
                }
            });
        });
    }

    /// Bouton pour inverser l'issue déjà reportée.
    pub fn correct_outcome(&self, ui: &mut egui::Ui, settled: &Settled) {
        let lang = self.lang();
        let (label, hint) = if settled.survived {
            (
                tr(lang, "Non, mort", "No, died"),
                tr(
                    lang,
                    "Issue mal lue : ce qui demandait l'extraction sera à refaire",
                    "Outcome misread: what needed the extraction will be to do again",
                ),
            )
        } else {
            (
                tr(lang, "Non, extrait", "No, extracted"),
                tr(
                    lang,
                    "Issue mal lue : valider ce qui demandait l'extraction",
                    "Outcome misread: complete what needed the extraction",
                ),
            )
        };
        if ui.button(label).on_hover_text(hint).clicked() {
            self.shared.correct_outcome(!settled.survived);
            self.changed();
        }
    }

    /// Les deux réponses à « Sortie réussie ? ».
    pub fn raid_answers(&self, ui: &mut egui::Ui) {
        let lang = self.lang();
        // Le jeu a affiché l'issue : il ne reste qu'à valider.
        let end = {
            let state = self.shared.lock();
            let here = state.ended.filter(|e| e.mode == state.settings.mode);
            let raid = here.and_then(|_| state.ended_raid());
            let mine = raid.filter(|r| r.side != Some(Side::Scav));
            mine.and_then(|r| r.end)
        };
        if let Some(survived) = end.and_then(End::survived) {
            let label = tr(lang, "Valider", "Confirm");
            let hint = if survived {
                tr(
                    lang,
                    "Sortie réussie, d'après le jeu : valider ce qui a été fait",
                    "Extracted, from the game: complete what was done",
                )
            } else {
                tr(
                    lang,
                    "Pas de sortie, d'après le jeu : ce qui l'attendait reste à refaire",
                    "Not extracted, from the game: what was waiting for it is to be done again",
                )
            };
            if ui.add(primary(label)).on_hover_text(hint).clicked() {
                self.shared.raid_over(survived);
                self.changed();
            }
            let hint = tr(
                lang,
                "Répondre à la main si l'issue est fausse",
                "Answer by hand if the outcome is wrong",
            );
            let button = ui.button(tr(lang, "Corriger", "Correct"));
            if button.on_hover_text(hint).clicked() {
                let mut state = self.shared.lock();
                if let Some(raid) = state.edit_ended() {
                    raid.end = None;
                }
                if let Some(ended) = &mut state.ended {
                    ended.until = None;
                }
                drop(state);
                self.changed();
            }
            return;
        }
        ui.label(theme::title(
            tr(lang, "Sortie réussie\u{a0}?", "Extracted?"),
            15.0,
        ));
        let hint = tr(
            lang,
            "Valider ce qui a été fait pendant la partie",
            "Complete what was done during the raid",
        );
        let yes = primary(tr(lang, "Oui, extrait", "Yes, extracted"));
        if ui.add(yes).on_hover_text(hint).clicked() {
            self.shared.raid_over(true);
            self.changed();
        }
        let hint = tr(
            lang,
            "Mort ou porté disparu : ce qui attendait l'extraction reste à refaire",
            "Dead or missing: what was waiting for the extraction is to be done again",
        );
        let no = ui.button(tr(lang, "Non, mort", "No, died"));
        if no.on_hover_text(hint).clicked() {
            self.shared.raid_over(false);
            self.changed();
        }
    }

    /// Le jeu a annoncé une étape terminée : laquelle ?
    fn notices(&self, ui: &mut egui::Ui, data: &Dataset) {
        let lang = self.lang();
        let notices = self.shared.lock().open_notices();
        for (i, notice) in notices.iter().enumerate() {
            let Some(quest) = data.game.quests.iter().find(|q| q.id == notice.quest) else {
                continue;
            };
            theme::glass_frame().show(ui, |ui| {
                ui.push_id(("notice", i), |ui| {
                    ui.horizontal_top(|ui| {
                        if cross(ui).clicked() {
                            self.shared.answer(notice, None);
                            self.changed();
                        }
                        let text = tr(lang, "quelle étape est faite\u{a0}?", "which step is done?");
                        let text = RichText::new(format!("{}\u{a0}: {text}", quest.name));
                        ui.add(egui::Label::new(text.color(quest_color(&quest.id))).wrap());
                    });
                    let steps = quest.objectives.iter();
                    for step in steps.filter(|o| notice.steps.contains(&o.id)) {
                        ui.horizontal_top(|ui| {
                            let mut clicked = state_box(ui, Mark::Todo).clicked();
                            let text = RichText::new(&step.text).size(12.5);
                            let label = egui::Label::new(text).wrap().sense(Sense::click());
                            let label = ui.add(label);
                            let label = label.on_hover_cursor(egui::CursorIcon::PointingHand);
                            clicked |= label.clicked();
                            if clicked {
                                self.shared.answer(notice, Some(step));
                                self.changed();
                            }
                        });
                    }
                })
            });
        }
    }

    /// Dernières étapes validées toutes seules, à annuler s'il le faut.
    fn visits(&self, ui: &mut egui::Ui, data: &Dataset) {
        const SHOWN: usize = 3;
        let lang = self.lang();
        let visits = self.shared.lock().visits.clone();
        let mine = visits.iter().filter(|(m, _)| *m == self.settings.mode);
        for (_, id) in mine.rev().take(SHOWN) {
            let mut steps = data.game.quests.iter().flat_map(|q| {
                let steps = q.objectives.iter();
                steps.map(move |o| (q, o))
            });
            let Some((quest, step)) = steps.find(|(_, o)| o.id == *id) else {
                continue;
            };
            theme::glass_frame().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let text = format!(
                        "{} {} ({})",
                        if step.kind == "visit" {
                            tr(lang, "Lieu visité :", "Place visited:")
                        } else {
                            tr(lang, "Étape faite :", "Step done:")
                        },
                        step.text,
                        quest.name
                    );
                    ui.label(RichText::new(text).small().color(DONE));
                    let undone = ui.button(tr(lang, "Annuler", "Undo")).clicked();
                    if undone {
                        self.shared.set_objective(id, false);
                    }
                    if undone || cross(ui).clicked() {
                        self.shared.lock().visits.retain(|(_, v)| v != id);
                        self.changed();
                    }
                })
            });
        }
    }

    /// Étapes en attente, rangées sous leur quête ; un clic montre la quête ou l'étape sur la carte.
    fn waiting_list(&self, ui: &mut egui::Ui, data: &Dataset) {
        let pending = self.settings.pending(self.settings.mode);
        let mut known = 0;
        for quest in &data.game.quests {
            let whole = pending.quests.contains(&quest.id);
            let steps = quest.objectives.iter();
            let steps: Vec<_> = steps
                .filter(|o| pending.objectives.contains(&o.id))
                .collect();
            if !whole && steps.is_empty() {
                continue;
            }
            known += usize::from(whole) + steps.len();
            let name = RichText::new(&quest.name).color(quest_color(&quest.id));
            if self.waiting_line(ui, data, quest, None, name, whole) {
                self.edit_pending(|pending| pending.quests.remove(&quest.id));
            }
            for step in steps {
                let text = RichText::new(&step.text).small();
                if self.waiting_line(ui, data, quest, Some(step), text, true) {
                    self.edit_pending(|pending| pending.objectives.remove(&step.id));
                }
            }
        }
        if known > 0 {
            return;
        }
        // Rien de reconnu : quêtes retirées du jeu depuis.
        let text = tr(self.lang(), "Quêtes inconnues", "Unknown quests");
        ui.label(RichText::new(text).small().color(GREY));
    }

    /// Une ligne de la liste d'attente ; vrai si sa croix est cliquée.
    fn waiting_line(
        &self,
        ui: &mut egui::Ui,
        data: &Dataset,
        quest: &Quest,
        step: Option<&Objective>,
        text: RichText,
        removable: bool,
    ) -> bool {
        let lang = self.lang();
        ui.horizontal_top(|ui| {
            if step.is_some() {
                ui.add_space(8.0);
            }
            let remove = removable && {
                let hint = tr(lang, "Retirer de la liste", "Remove from the list");
                cross(ui).on_hover_text(hint).clicked()
            };
            let map = self.map_of(data, quest, step);
            let sense = if map.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            };
            let label = ui.add(egui::Label::new(text).wrap().sense(sense));
            let Some(map) = map else {
                let hint = tr(
                    lang,
                    "Aucune carte pour cette quête",
                    "No map for this quest",
                );
                label.on_hover_text(hint);
                return remove;
            };
            let hint = format!(
                "{} {}",
                tr(lang, "Voir sur la carte :", "Show on map:"),
                map.name
            );
            let label = label
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(hint);
            if label.clicked() {
                let focus = Focus {
                    map: map.normalized_name.clone(),
                    quest: quest.id.clone(),
                    objective: step.map(|o| o.id.clone()),
                };
                self.shared.lock().open_map(Some(focus));
                self.changed();
            }
            remove
        })
        .inner
    }

    /// Carte où montrer une étape, sinon sa quête : de préférence celle qui est déjà affichée.
    fn map_of<'d>(
        &self,
        data: &'d Dataset,
        quest: &Quest,
        step: Option<&Objective>,
    ) -> Option<&'d GameMap> {
        let maps = data.game.maps.iter();
        let mut maps: Vec<_> = maps.filter(|m| drawable(data, &m.id).is_some()).collect();
        maps.sort_by_key(|m| m.normalized_name != self.settings.map);
        let of_step = maps.iter().find(|m| step.is_some_and(|o| o.on_map(&m.id)));
        let of_quest = || {
            let on = |m: &&&GameMap| quest.objectives.iter().any(|o| o.on_map(&m.id));
            maps.iter().find(on)
        };
        of_step.or_else(of_quest).copied()
    }

    /// Les deux fenêtres montrent la même progression.
    pub fn changed(&self) {
        wake(self.ctx);
    }

    /// Modifie la liste d'attente partagée, que `App` enregistre.
    pub fn edit_pending<T>(&self, edit: impl FnOnce(&mut Pending) -> T) {
        let mode = self.settings.mode;
        edit(self.shared.lock().settings.pending_mut(mode));
        self.changed();
    }

    /// Objectifs et validation d'une quête ; renvoie l'objectif à montrer.
    pub fn quest_body<'d>(
        &self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        view: &QuestView<'d>,
        scope: Scope,
    ) -> Option<&'d Objective> {
        let target = self.objectives(ui, tiles, view, scope);
        self.conditions(ui, view);
        ui.horizontal_wrapped(|ui| {
            self.quest_buttons(ui, view);
            self.more(ui, view);
        });
        self.wiki_images(ui, tiles, view.quest);
        target
    }

    /// Objectifs seuls ; renvoie celui à montrer sur la carte.
    pub fn objectives<'d>(
        &self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        view: &QuestView<'d>,
        scope: Scope,
    ) -> Option<&'d Objective> {
        let lang = self.lang();
        let mut target = None;
        for (objective, done) in &view.objectives {
            if self.objective(ui, tiles, objective, *done, view, scope) {
                target = Some(*objective);
            }
        }
        if view.elsewhere.is_empty() {
            return target;
        }
        // Autre carte, remise à un marchand… : rangé, pour ne garder que ce qui se fait ici.
        let left = view.elsewhere.iter().filter(|(_, done)| !done).count();
        let title = tr(lang, "Étapes hors de cette carte", "Steps outside this map");
        let title = if left > 0 {
            format!("{title} ({left})")
        } else {
            title.to_owned()
        };
        let title = RichText::new(title).size(12.5).color(GREY);
        let drawer = egui::CollapsingHeader::new(title).id_salt(("elsewhere", &view.quest.id));
        drawer.show(ui, |ui| {
            for (objective, done) in &view.elsewhere {
                self.objective(ui, tiles, objective, *done, view, scope);
            }
        });
        target
    }

    /// Tiroir des images du wiki, fermé au départ ; elles sont cherchées à l'ouverture.
    pub fn wiki_images(&self, ui: &mut egui::Ui, tiles: &mut Tiles, quest: &Quest) {
        let lang = self.lang();
        let Some(link) = &quest.wiki else { return };
        let wiki = self.shared.lock().wiki.get(&quest.id).cloned();
        let mut title = tr(lang, "Images du wiki", "Wiki images").to_owned();
        if let Some(Wiki::Ready(images)) = &wiki {
            title.push_str(&format!(" ({})", images.len()));
        }
        let cache = self.cache.to_owned();
        let load = || {
            let ctx = self.ctx.clone();
            self.shared
                .load_wiki(quest.id.clone(), link.clone(), cache, move || {
                    wake(&ctx);
                });
        };
        let title = RichText::new(title).size(12.5).color(LINK);
        let drawer = egui::CollapsingHeader::new(title).id_salt(("wiki", &quest.id));
        drawer.show(ui, |ui| match wiki {
            None => load(),
            Some(Wiki::Loading) => {
                let text = tr(lang, "Recherche des images…", "Looking for images…");
                ui.label(RichText::new(text).small().color(GREY));
            }
            Some(Wiki::Failed) => {
                let text = tr(
                    lang,
                    "Wiki injoignable, réessayer",
                    "Wiki unreachable, retry",
                );
                if ui.button(text).clicked() {
                    load();
                }
            }
            Some(Wiki::Ready(images)) if images.is_empty() => {
                let text = tr(lang, "Aucune image.", "No image.");
                ui.label(RichText::new(text).small().color(GREY));
            }
            Some(Wiki::Ready(images)) => {
                for (i, image) in images.iter().enumerate() {
                    let text = format!("{}. {}", i + 1, image.caption);
                    let text = RichText::new(text).size(12.0).color(LINK);
                    let label = egui::Label::new(text).wrap().sense(Sense::click());
                    let response = ui.add(label);
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.hovered() {
                        wiki_preview(ui.ctx(), response.rect, tiles, image, lang);
                    }
                    if response.clicked() {
                        self.shared.lock().picture = Some(image.clone());
                    }
                }
                let text = tr(
                    lang,
                    "Source : wiki, CC BY-NC-SA",
                    "Source: wiki, CC BY-NC-SA",
                );
                ui.label(RichText::new(text).small().color(GREY));
            }
        });
    }

    /// Pourquoi la quête ne peut pas être prise, ou peut-être pas.
    pub fn conditions(&self, ui: &mut egui::Ui, view: &QuestView) {
        let lang = self.lang();
        let Some(rules) = self.rules else { return };
        let mut line = |text: String| {
            let text = RichText::new(text).small().color(WAITING);
            ui.add(egui::Label::new(text).wrap());
        };
        match view.status {
            Status::Locked => {
                for reason in rules.reasons(view.quest) {
                    line(reason_text(lang, rules, &reason));
                }
            }
            Status::Unsure if view.quest.note.is_some() => {
                let [fr, en] = view.quest.note.as_ref().expect("vérifiée");
                line(tr(lang, fr, en).to_owned());
            }
            Status::Unsure => line(
                tr(
                    lang,
                    "Dépend d'une condition interne au jeu : disponibilité à vérifier chez le \
                     marchand.",
                    "Depends on a condition internal to the game: check with the trader.",
                )
                .to_owned(),
            ),
            Status::Failed => {
                if let Some(other) = rules.excluded_by(view.quest) {
                    let text = tr(lang, "Exclue par la quête :", "Excluded by the quest:");
                    line(format!("{text} {}", rules.name(other)));
                }
            }
            Status::Taken | Status::Available | Status::Done => {}
        }
    }

    /// L'action principale d'une quête, selon son état ; les autres sont dans `more`.
    pub fn quest_buttons(&self, ui: &mut egui::Ui, view: &QuestView) {
        let lang = self.lang();
        let Some(rules) = self.rules else { return };
        let id = &view.quest.id;
        match view.status {
            Status::Available | Status::Unsure | Status::Locked => {
                let implied = rules.implied(id);
                let mut hint = tr(
                    lang,
                    "Marquer comme acceptée dans le jeu",
                    "Mark as accepted in the game",
                )
                .to_owned();
                if !implied.is_empty() {
                    let text = tr(
                        lang,
                        "Prérequis marqués en même temps :",
                        "Prerequisites marked at the same time:",
                    );
                    hint.push_str(&format!("\n{text} {}", implied.len()));
                }
                let button = ui.button(tr(lang, "Marquer comme prise", "Mark as taken"));
                if button.on_hover_text(hint).clicked() {
                    self.set_quest(id, Some(QuestState::Taken), implied);
                }
            }
            Status::Taken => self.quest_button(ui, view),
            // Exclue par une autre : c'est l'autre qu'il faut rouvrir.
            Status::Failed if rules.excluded_by(view.quest).is_some() => {}
            Status::Done | Status::Failed => {
                let hint = tr(lang, "Remettre en quête prise", "Back to a taken quest");
                let button = ui.button(tr(lang, "Rouvrir", "Reopen"));
                if button.on_hover_text(hint).clicked() {
                    self.set_quest(id, Some(QuestState::Taken), Vec::new());
                }
            }
        }
    }

    fn set_quest(&self, id: &str, state: Option<QuestState>, implied: Vec<(String, QuestState)>) {
        self.shared.set_quests(vec![id.to_owned()], state, implied);
        self.changed();
    }

    /// Bouton « … » : le même menu qu'au clic droit sur la quête, pour qui ne le connaît pas.
    pub fn more(&self, ui: &mut egui::Ui, view: &QuestView) {
        let menu = ui.menu_button("…", |ui| self.menu(ui, view));
        menu.response.on_hover_text(tr(
            self.lang(),
            "Autres actions, aussi au clic droit sur une quête",
            "More actions, also with a right click on a quest",
        ));
    }

    /// Clic droit sur une quête, où qu'elle soit montrée.
    pub fn context(&self, response: &egui::Response, view: &QuestView) {
        response.context_menu(|ui| self.menu(ui, view));
    }

    pub fn menu(&self, ui: &mut egui::Ui, view: &QuestView) {
        let lang = self.lang();
        let quest = view.quest;
        ui.set_min_width(190.0);
        ui.label(RichText::new(&quest.name).size(12.5).color(GREY));
        self.quest_buttons(ui, view);
        ui.separator();
        // Lu ici : la plupart des appelants n'ont pas les données sous la main.
        let data = self.shared.lock().data.clone();
        if let Some(data) = data.as_deref() {
            self.show_button(ui, data, quest);
        }
        let hidden = self.settings.quest_hidden(&quest.id);
        if !hidden && matches!(view.status, Status::Taken | Status::Available) {
            let text = if self.settings.focus.as_deref() == Some(quest.id.as_str()) {
                tr(lang, "Montrer toutes les quêtes", "Show all quests")
            } else {
                tr(lang, "Ne montrer qu'elle", "Show only this one")
            };
            if ui.button(text).clicked() {
                self.shared.lock().settings.toggle_focus(&quest.id);
                self.changed();
            }
        }
        let text = if hidden {
            tr(lang, "Remettre sur la carte", "Put back on the map")
        } else {
            tr(lang, "Masquer de la carte", "Hide from the map")
        };
        if ui.button(text).clicked() {
            self.shared.lock().settings.toggle_quest(&quest.id);
            self.changed();
        }
        ui.separator();
        if self.rules.is_some_and(|rules| rules.linked(quest))
            && ui
                .button(tr(lang, "Arbre des quêtes", "Quest tree"))
                .clicked()
        {
            self.shared.lock().open_tree(&quest.id);
            self.changed();
        }
        if let Some(url) = &quest.wiki
            && ui.button(tr(lang, "Page du wiki", "Wiki page")).clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        match view.status {
            Status::Available => {
                ui.separator();
                let text = tr(lang, "Marquer comme terminée", "Mark as completed");
                if ui.button(text).clicked() {
                    self.set_quest(&quest.id, Some(QuestState::Done), Vec::new());
                }
            }
            Status::Taken => {
                ui.separator();
                let text = tr(lang, "Marquer comme échouée", "Mark as failed");
                if ui.button(text).clicked() {
                    self.set_quest(&quest.id, Some(QuestState::Failed), Vec::new());
                }
                let text = tr(lang, "Retirer des quêtes prises", "Remove from taken");
                if ui.button(text).clicked() {
                    self.set_quest(&quest.id, None, Vec::new());
                }
            }
            _ => {}
        }
    }

    /// Montre la quête sur la carte, si elle s'y passe.
    pub fn show_button(&self, ui: &mut egui::Ui, data: &Dataset, quest: &Quest) {
        let Some(map) = self.map_of(data, quest, None) else {
            return;
        };
        let text = tr(self.lang(), "Voir sur la carte", "Show on the map");
        if ui.button(text).on_hover_text(&map.name).clicked() {
            self.shared.lock().open_map(Some(Focus {
                map: map.normalized_name.clone(),
                quest: quest.id.clone(),
                objective: None,
            }));
            self.changed();
        }
    }

    /// Validation immédiate si rien ne dépend de la sortie, sinon mise en attente.
    fn quest_button(&self, ui: &mut egui::Ui, view: &QuestView) {
        let lang = self.lang();
        let id = &view.quest.id;
        let pending = self.settings.pending(self.settings.mode);
        if pending.quests.contains(id) {
            let text = RichText::new(tr(lang, "Attend l'extraction ×", "Awaiting extraction ×"))
                .color(WAITING);
            let button = ui.add(mark_button(text));
            paint_mark(
                ui.painter(),
                mark_place(ui, &button),
                Mark::Waiting,
                WAITING,
            );
            let hint = tr(
                lang,
                "Retirer de la liste d'attente",
                "Remove from the waiting list",
            );
            if button.on_hover_text(hint).clicked() {
                self.edit_pending(|pending| pending.quests.remove(id));
            }
            return;
        }
        let immediate = view.immediate();
        let label = tr(lang, "C'est fait", "Done");
        let hint = if immediate {
            tr(
                lang,
                "Quête validée tout de suite.",
                "The quest is completed right away.",
            )
        } else {
            tr(
                lang,
                "Il faut encore s'extraire : la quête sera validée en fin de partie, si la sortie \
                 est réussie.",
                "Extraction still needed: the quest is completed at the end of the raid, if you \
                 extract.",
            )
        };
        let mut hint = hint.to_owned();
        let left = view.remaining().count();
        if left > 0 {
            let text = tr(lang, "Objectifs restants :", "Objectives left:");
            hint.push_str(&format!("\n{text} {left}"));
        }
        let button = ui.add(mark_button(label.into()));
        let (mark, color) = if immediate {
            (Mark::Done, DONE)
        } else {
            (Mark::Waiting, WAITING)
        };
        paint_mark(ui.painter(), mark_place(ui, &button), mark, color);
        if button.on_hover_text(hint).clicked() {
            if immediate {
                let done = Some(QuestState::Done);
                self.shared.set_quests(vec![id.clone()], done, Vec::new());
                self.changed();
            } else {
                self.edit_pending(|pending| pending.quests.insert(id.clone()));
            }
        }
    }

    /// Une étape sur une seule ligne : case, texte, puis compteur et objets à droite. Vrai si elle a
    /// été cliquée et peut être montrée sur la carte.
    fn objective(
        &self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        objective: &Objective,
        done: bool,
        view: &QuestView,
        scope: Scope,
    ) -> bool {
        const BOX: f32 = 18.0;
        const GAP: f32 = 8.0;
        let lang = self.lang();
        let pending = self.settings.pending(self.settings.mode);
        let quest_waits = pending.quests.contains(&view.quest.id);
        let waits = pending.objectives.contains(&objective.id);
        let open = matches!(view.status, Status::Taken | Status::Available);
        let counted = objective.count > 1 && !done && !waits && !quest_waits && open;
        // Plus de place dans le tableau de bord que sur la carte.
        let (side, least) = match scope {
            Scope::Map(_) => (22.0, 130.0),
            Scope::All(..) => (28.0, 200.0),
        };
        let needs = if done {
            Vec::new()
        } else {
            self.needs_of(objective)
        };
        let tools = self.tools_size(ui, objective, counted, needs.len(), side);
        let room = ui.available_width() - BOX - GAP;
        // Trop étroit pour les deux : compteur et objets passent dessous, ensemble.
        let beside = tools.x > 0.0 && room - tools.x - GAP >= least;
        let width = if beside { room - tools.x - GAP } else { room };
        let located = scope.locates(objective);
        let text = self.objective_text(ui, objective, done, counted, view, scope);
        let text = egui::WidgetText::from(text).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            width,
            egui::TextStyle::Body,
        );
        let height = if beside { tools.y } else { 0.0 };
        let height = height.max(text.size().y).max(BOX);
        // Case en face de la première ligne, texte et outils centrés l'un sur l'autre.
        let top = (height - text.size().y) / 2.0;
        let first = text.rows.first().map_or(BOX, |row| row.height());
        let mut show = false;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
            ui.vertical(|ui| {
                ui.set_width(BOX);
                ui.add_space((top + (first - BOX) / 2.0).max(0.0));
                self.objective_box(ui, objective, done, view);
            });
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.add_space(top);
                let mut hint = String::new();
                if let Scope::All(data, _) = scope {
                    let maps = map_names(data, objective);
                    if maps.len() > MAPS {
                        hint = maps.join(", ");
                    }
                }
                let label = egui::Label::new(text);
                if !located {
                    let label = ui.add(label);
                    if !hint.is_empty() {
                        label.on_hover_text(hint);
                    }
                    return;
                }
                if !hint.is_empty() {
                    hint.push('\n');
                }
                hint.push_str(tr(lang, "Afficher sur la carte", "Show on the map"));
                let response = ui.add(label.sense(Sense::click()));
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                show = response.on_hover_text(hint).clicked();
            });
            if beside {
                ui.vertical(|ui| {
                    ui.add_space((height - tools.y) / 2.0);
                    self.tools(ui, tiles, objective, counted, &needs, side);
                });
            }
        });
        if tools.x > 0.0 && !beside {
            ui.horizontal(|ui| {
                ui.add_space(BOX + GAP - ui.spacing().item_spacing.x);
                self.tools(ui, tiles, objective, counted, &needs, side);
            });
        }
        show
    }

    /// Case d'une étape : validée tout de suite, ou mise en attente de la fin de la partie.
    fn objective_box(
        &self,
        ui: &mut egui::Ui,
        objective: &Objective,
        done: bool,
        view: &QuestView,
    ) {
        let lang = self.lang();
        let id = &objective.id;
        let pending = self.settings.pending(self.settings.mode);
        let quest_waits = pending.quests.contains(&view.quest.id);
        let waits = pending.objectives.contains(id);
        let open = matches!(view.status, Status::Taken | Status::Available);
        let mark = match (done, waits || quest_waits) {
            (true, _) => Mark::Done,
            (_, true) => Mark::Waiting,
            _ => Mark::Todo,
        };
        let enabled = open && !quest_waits;
        let checkbox = ui.add_enabled_ui(enabled, |ui| state_box(ui, mark)).inner;
        let hint = if done || objective.immediate() {
            tr(lang, "Acquis immédiatement", "Counts immediately")
        } else {
            tr(
                lang,
                "Validé en fin de partie, si la sortie est réussie",
                "Completed at the end of the raid, after extracting",
            )
        };
        let checkbox = checkbox.on_hover_text(hint);
        let closed = tr(
            lang,
            "La quête n'est pas en cours, ou attend la fin de la partie.",
            "The quest is not active, or is waiting for the end of the raid.",
        );
        let checkbox = checkbox.on_disabled_hover_text(closed);
        if checkbox.clicked() {
            if waits {
                self.edit_pending(|pending| pending.objectives.remove(id));
            } else if done || objective.immediate() {
                self.shared.set_objective(id, !done);
                self.changed();
            } else {
                self.edit_pending(|pending| pending.objectives.insert(id.clone()));
            }
        }
    }

    /// Texte d'une étape, suivi de sa carte en gris quand elle n'est pas évidente.
    fn objective_text(
        &self,
        ui: &egui::Ui,
        objective: &Objective,
        done: bool,
        counted: bool,
        view: &QuestView,
        scope: Scope,
    ) -> egui::text::LayoutJob {
        let lang = self.lang();
        let number = match scope {
            Scope::Map(game) | Scope::All(_, Some(game)) => {
                let numbers = numbers_of(view, game);
                numbers.get(objective.id.as_str()).copied()
            }
            Scope::All(_, None) => None,
        };
        let mut text = match number {
            Some(number) => format!("{number}. {}", objective.text),
            None => objective.text.clone(),
        };
        // Sinon le compteur le dit déjà.
        if objective.count > 1 && !counted {
            let count = if done {
                objective.count
            } else {
                self.count(objective)
            };
            match count {
                0 => text.push_str(&format!(" (×{})", objective.count)),
                n => text.push_str(&format!(" ({n}/{})", objective.count)),
            }
        }
        if objective.optional {
            text.push_str(tr(lang, " (facultatif)", " (optional)"));
        }
        let size = match scope {
            Scope::Map(_) => 12.5,
            Scope::All(..) => 15.0,
        };
        let mut rich = RichText::new(text).size(size);
        rich = if done {
            rich.strikethrough().color(GREY)
        } else if scope.locates(objective) {
            rich.color(theme::BRIGHT)
        } else {
            rich.color(theme::BONE)
        };
        let mut job = egui::text::LayoutJob::default();
        let (style, font) = (ui.style(), egui::FontSelection::Default);
        rich.append_to(&mut job, style, font.clone(), egui::Align::BOTTOM);
        if let Scope::All(data, beside) = scope {
            let maps = map_names(data, objective);
            // Une seule carte pour toute la quête, montrée à côté : inutile de la répéter.
            let steps = view.objectives.iter();
            let known = beside.is_some()
                && steps
                    .map(|(o, _)| map_names(data, o))
                    .all(|other| other.is_empty() || other == maps);
            if !maps.is_empty() && !known {
                let maps = if maps.len() > MAPS {
                    format!("{} {}", maps.len(), tr(lang, "cartes", "maps"))
                } else {
                    maps.join(", ")
                };
                // Un nom de carte ne se coupe pas en deux.
                let maps = maps.replace(' ', "\u{a0}").replace(",\u{a0}", ", ");
                let maps = RichText::new(format!("   {maps}")).size(12.5).color(GREY);
                maps.append_to(&mut job, style, font, egui::Align::BOTTOM);
            }
        }
        job
    }

    /// Place du compteur et des objets d'une étape, côte à côte.
    fn tools_size(
        &self,
        ui: &egui::Ui,
        objective: &Objective,
        counted: bool,
        needs: usize,
        side: f32,
    ) -> Vec2 {
        let mut size = Vec2::ZERO;
        if counted {
            let stepper = stepper_size(ui, objective.count);
            let total = total(ui, objective.count).size().x;
            size = Vec2::new(stepper.x + TOOL_GAP + total, stepper.y);
        }
        // Au-delà, « +n » prend la dernière place.
        let icons = needs.min(ICONS) as f32;
        if icons > 0.0 {
            let before = if counted { TOOL_GAP * 2.0 } else { 0.0 };
            size.x += before + icons * side + (icons - 1.0) * TOOL_GAP;
            size.y = size.y.max(side);
        }
        size
    }

    /// Compteur et objets d'une étape. Le nom d'un objet vient au survol, sa fiche au clic.
    fn tools(
        &self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        objective: &Objective,
        counted: bool,
        needs: &[(&Need, u32)],
        side: f32,
    ) {
        let lang = self.lang();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TOOL_GAP;
            if counted {
                let count = self.count(objective);
                if let Some(count) = stepper(ui, count, 0..=objective.count) {
                    self.set_count(objective, count);
                }
                ui.label(total(ui, objective.count));
                if !needs.is_empty() {
                    ui.add_space(TOOL_GAP);
                }
            }
            let shown = if needs.len() > ICONS {
                ICONS - 1
            } else {
                needs.len()
            };
            for (need, count) in &needs[..shown] {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                need_icon(ui.painter(), rect, tiles, need, *count);
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let response = response.on_hover_ui(|ui| need_row(ui, tiles, need, *count, lang));
                if let Some(id) = need.ids.first().filter(|_| response.clicked()) {
                    self.shared.lock().open_item(id);
                    self.changed();
                }
            }
            if shown < needs.len() {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                let text = format!("+{}", needs.len() - shown);
                let font = FontId::proportional(13.0);
                let middle = Align2::CENTER_CENTER;
                ui.painter().text(rect.center(), middle, text, font, GREY);
                response.on_hover_ui(|ui| {
                    for (need, count) in &needs[shown..] {
                        need_row(ui, tiles, need, *count, lang);
                    }
                });
            }
        });
    }

    /// Objets d'un objectif, avec le nombre qu'il reste à emmener.
    pub fn needs_of<'d>(&self, objective: &'d Objective) -> Vec<(&'d Need, u32)> {
        let already = self.count(objective);
        let needs = objective.needs.iter();
        needs.map(|n| (n, n.remaining(already))).collect()
    }

    pub fn counter(&self, ui: &mut egui::Ui, objective: &Objective) {
        let count = self.count(objective);
        ui.horizontal(|ui| {
            ui.add_space(26.0);
            if let Some(count) = stepper(ui, count, 0..=objective.count) {
                self.set_count(objective, count);
            }
            ui.label(RichText::new(format!("/ {}", objective.count)).color(GREY));
        });
    }

    fn set_count(&self, objective: &Objective, count: u32) {
        self.shared.set_count(objective, count);
        self.changed();
    }

    /// Viseur de la seule quête montrée, qui les remet toutes. Il n'apparaît que sur elle : pour en
    /// choisir une, c'est le menu.
    pub fn focus_button(&self, ui: &mut egui::Ui, quest: &Quest) {
        let lang = self.lang();
        if self.settings.focus.as_deref() != Some(quest.id.as_str()) {
            return;
        }
        let (rect, _) = ui.allocate_exact_size(EYE, Sense::hover());
        let id = ui.scope_id().with(("focus", &quest.id));
        if focus_mark(ui, rect, id, lang).clicked() {
            self.shared.lock().settings.toggle_focus(&quest.id);
            self.changed();
        }
    }

    /// Œil barré d'une quête masquée, qui la remet sur la carte.
    pub fn hide_button(&self, ui: &mut egui::Ui, quest: &Quest) {
        let hint = tr(self.lang(), "Remettre sur la carte", "Put back on the map");
        if eye_button(ui).on_hover_text(hint).clicked() {
            self.shared.lock().settings.toggle_quest(&quest.id);
            self.changed();
        }
    }
}

/// Objets montrés à côté d'une étape, et cartes nommées à sa suite.
const ICONS: usize = 4;
const MAPS: usize = 2;
const TOOL_GAP: f32 = 4.0;

/// « / 5 », après le compteur.
fn total(ui: &egui::Ui, count: u32) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let painter = ui.painter();
    painter.layout_no_wrap(format!("/ {count}"), font, GREY)
}

/// Cartes où se fait une étape.
fn map_names<'d>(data: &'d Dataset, objective: &Objective) -> Vec<&'d str> {
    let maps = data.game.maps.iter().filter(|m| objective.on_map(&m.id));
    let mut names: Vec<_> = maps.map(|m| m.name.as_str()).collect();
    names.dedup();
    names
}

/// État d'un objectif ou effet d'un bouton, dessiné : même symbole partout.
#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    Todo,
    /// Acquis après l'extraction seulement.
    Waiting,
    Done,
}

/// Numéros des objectifs, faits ou non, pour qu'ils ne changent pas en cours de quête.
pub fn numbers_of<'a>(view: &QuestView<'a>, game: &GameMap) -> HashMap<&'a str, usize> {
    let all: Vec<_> = view.objectives.iter().map(|(o, _)| *o).collect();
    let found = numbers(&all, &game.id).into_iter().zip(&all);
    found
        .filter_map(|(number, o)| Some((o.id.as_str(), number?)))
        .collect()
}

/// Infobulle d'une image du wiki, à droite de sa légende et toujours entière dans la fenêtre.
pub fn wiki_preview(
    ctx: &egui::Context,
    label: egui::Rect,
    tiles: &mut Tiles,
    image: &WikiImage,
    lang: Lang,
) {
    /// Bords de l'infobulle et ligne de texte sous l'image.
    const MARGIN: Vec2 = Vec2::new(24.0, 48.0);
    let bounds = ctx.content_rect();
    let room = bounds.size() * Vec2::new(0.6, 0.75);
    let (picture, text) = match tiles.image(&image.preview) {
        Image::Ready(texture, size) => {
            let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
            let text = tr(lang, "Clic : garder ouverte", "Click: keep open");
            (Some((texture, size * scale)), text)
        }
        Image::Loading => (None, tr(lang, "Chargement…", "Loading…")),
        Image::Missing => {
            let text = tr(lang, "Aperçu indisponible", "No preview");
            (None, text)
        }
    };
    let size = picture.map_or(Vec2::ZERO, |(_, size)| size) + MARGIN;
    let at = (label.right_top() + Vec2::new(12.0, 0.0)).min(bounds.max - size);
    egui::Area::new(egui::Id::unique("wiki-preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .constrain(false)
        .fixed_pos(at.max(bounds.min))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                if let Some(picture) = picture {
                    ui.image(picture);
                }
                let text = RichText::new(text).small().color(GREY);
                ui.add(egui::Label::new(text).extend());
            });
        });
}

/// Viseur doré de la seule quête montrée.
pub fn focus_mark(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, lang: Lang) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let color = if response.hovered() {
        Color32::WHITE
    } else {
        theme::GOLD
    };
    let stroke = Stroke::new(1.3, color);
    let (painter, middle) = (ui.painter(), rect.center());
    painter.circle_stroke(middle, 4.5, stroke);
    for side in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
        painter.line_segment([middle + side * 3.0, middle + side * 7.5], stroke);
    }
    painter.circle_filled(middle, 1.6, color);
    let hint = tr(
        lang,
        "Seule quête montrée sur la carte : les remontrer toutes",
        "The only quest shown on the map: show them all again",
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
}

/// Œil barré d'une quête masquée.
pub fn eye_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(EYE, Sense::click());
    let color = if response.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(110)
    };
    let stroke = Stroke::new(1.3, color);
    let middle = rect.center();
    // Deux arcs qui se rejoignent aux coins de l'œil.
    let arc = |side: f32| -> Vec<Pos2> {
        let point = |i: i32| {
            let x = i as f32 / 5.0;
            middle + Vec2::new(x * 6.5, side * 4.0 * (1.0 - x * x))
        };
        (-5..=5).map(point).collect()
    };
    let painter = ui.painter();
    painter.add(Shape::line(arc(-1.0), stroke));
    painter.add(Shape::line(arc(1.0), stroke));
    painter.circle_filled(middle, 1.8, color);
    let slash = Vec2::new(5.5, -5.5);
    painter.line_segment([middle - slash, middle + slash], stroke);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Portrait du marchand qui donne la quête.
pub fn trader_icon(ui: &mut egui::Ui, tiles: &mut Tiles, trader: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(TRADER_ICON), Sense::hover());
    paint_trader(ui.painter(), rect, tiles, trader);
}

pub fn paint_trader(painter: &egui::Painter, rect: egui::Rect, tiles: &mut Tiles, trader: &str) {
    if trader.is_empty() {
        return;
    }
    let url = format!("https://assets.tarkov.dev/{trader}.webp");
    paint_image(painter, rect, tiles, &url);
}

pub fn paint_image(painter: &egui::Painter, rect: egui::Rect, tiles: &mut Tiles, url: &str) {
    if let Image::Ready(texture, _) = tiles.image(url) {
        let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(texture, rect, uv, Color32::WHITE);
    }
}

/// Objets équivalents, les premiers seulement.
fn need_names(need: &Need, lang: Lang) -> String {
    const MAX: usize = 3;
    let mut names = need.names.clone();
    names.dedup();
    let more = names.len() > MAX;
    names.truncate(MAX);
    let mut text = names.join(tr(lang, " ou ", " or "));
    if more {
        text.push('…');
    }
    text
}

/// Icône et nom d'un objet, sur une ligne.
pub fn need_row(ui: &mut egui::Ui, tiles: &mut Tiles, need: &Need, count: u32, lang: Lang) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        need_icon(ui.painter(), rect, tiles, need, count);
        let text = need_names(need, lang);
        let text = RichText::new(text).small().color(need_color(need.kind));
        ui.add(egui::Label::new(text).wrap());
    });
}

pub fn need_color(kind: NeedKind) -> Color32 {
    match kind {
        NeedKind::Key => kind_color(Kind::Lock),
        NeedKind::Item => theme::CYAN,
        NeedKind::Weapon => theme::RED,
        NeedKind::Find => theme::GREEN,
    }
}

pub fn need_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    tiles: &mut Tiles,
    need: &Need,
    count: u32,
) {
    let color = need_color(need.kind);
    let edge = Stroke::new(1.0, color);
    let inside = egui::StrokeKind::Inside;
    painter.rect(rect, 0.0, theme::BLACK, edge, inside);
    match need.ids.first().map(|id| tiles.icon_state(id)) {
        Some(Image::Ready(texture, _)) => {
            let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(texture, rect.shrink(2.0), uv, Color32::WHITE);
        }
        Some(Image::Missing) => {
            let font = FontId::proportional(rect.height() * 0.5);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "?",
                font,
                theme::MUTED,
            );
        }
        Some(Image::Loading) | None => {}
    }
    if count > 1 {
        let at = rect.right_bottom() - Vec2::new(3.0, 1.0);
        let text = format!("×{count}");
        let font = FontId::proportional(12.0);
        let shadow = at + Vec2::splat(1.0);
        painter.text(
            shadow,
            Align2::RIGHT_BOTTOM,
            &text,
            font.clone(),
            Color32::BLACK,
        );
        painter.text(at, Align2::RIGHT_BOTTOM, text, font, Color32::WHITE);
    }
    if need.ids.len() > 1 {
        // D'autres objets conviennent aussi.
        let at = rect.right_top() + Vec2::new(-3.0, 0.0);
        painter.text(
            at,
            Align2::RIGHT_TOP,
            "+",
            FontId::proportional(13.0),
            color,
        );
    }
}

/// État d'une quête, à la suite de son nom.
pub fn quest_suffix(settings: &Settings, view: &QuestView) -> &'static str {
    let lang = settings.lang;
    let pending = settings.pending(settings.mode);
    match view.status {
        _ if pending.quests.contains(&view.quest.id) => tr(lang, " (en attente)", " (waiting)"),
        Status::Taken if view.remaining().next().is_none() => tr(lang, " (à valider)", " (ready)"),
        Status::Taken => "",
        Status::Available => tr(lang, " (disponible)", " (available)"),
        Status::Unsure => tr(lang, " (à confirmer)", " (to confirm)"),
        Status::Done => tr(lang, " (terminée)", " (done)"),
        Status::Failed => tr(lang, " (échouée)", " (failed)"),
        Status::Locked => tr(lang, " (pas encore disponible)", " (not available yet)"),
    }
}

/// État d'une quête en toutes lettres, avec sa couleur.
pub fn quest_state(settings: &Settings, view: &QuestView) -> (&'static str, Color32) {
    let lang = settings.lang;
    let pending = settings.pending(settings.mode);
    match view.status {
        _ if pending.quests.contains(&view.quest.id) => (
            tr(lang, "Validée en fin de partie", "Completed at raid end"),
            WAITING,
        ),
        Status::Taken if view.remaining().next().is_none() => {
            (tr(lang, "Prête à valider", "Ready to complete"), DONE)
        }
        Status::Taken => (tr(lang, "En cours", "In progress"), theme::BRIGHT),
        Status::Available => (tr(lang, "Disponible", "Available"), theme::CYAN),
        Status::Unsure => (tr(lang, "À confirmer", "To confirm"), theme::CYAN),
        Status::Done => (tr(lang, "Terminée", "Completed"), DONE),
        Status::Failed => (tr(lang, "Échouée", "Failed"), theme::RED),
        Status::Locked => (tr(lang, "Verrouillée", "Locked"), GREY),
    }
}

pub fn quest_name<'a>(data: &'a Dataset, id: &'a str) -> &'a str {
    let quest = data.game.quests.iter().find(|q| q.id == id);
    quest.map_or(id, |q| &q.name)
}

/// Couleur stable et vive propre à chaque quête.
pub fn quest_color(id: &str) -> Color32 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    let hue = (hasher.finish() % 360) as f32 / 360.0;
    egui::ecolor::Hsva::new(hue, 0.6, 1.0, 1.0).into()
}

/// Cercle vide, horloge ou coche sur fond plein.
pub fn paint_mark(painter: &egui::Painter, rect: egui::Rect, mark: Mark, color: Color32) {
    let middle = rect.center();
    let radius = rect.width() / 2.0 - 1.0;
    let at = |x: f32, y: f32| middle + Vec2::new(x, y) * radius;
    match mark {
        Mark::Todo => {
            painter.circle_stroke(middle, radius, Stroke::new(1.5, color));
        }
        Mark::Waiting => {
            painter.circle_stroke(middle, radius, Stroke::new(1.5, color));
            let hands = vec![at(0.0, -0.6), at(0.0, 0.05), at(0.45, 0.3)];
            painter.add(Shape::line(hands, Stroke::new(1.5, color)));
        }
        Mark::Done => {
            painter.circle_filled(middle, radius, color);
            let tick = vec![at(-0.45, 0.05), at(-0.1, 0.4), at(0.5, -0.35)];
            painter.add(Shape::line(tick, Stroke::new(2.0, Color32::BLACK)));
        }
    }
}

/// Case d'un objectif.
pub fn state_box(ui: &mut egui::Ui, mark: Mark) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let hovered = response.hovered() && ui.is_enabled();
    let color = match mark {
        Mark::Done => DONE,
        Mark::Waiting => WAITING,
        Mark::Todo if hovered => DONE,
        Mark::Todo => GREY,
    };
    paint_mark(ui.painter(), rect.shrink(1.0), mark, color);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// Bouton avec la place d'un symbole à gauche, peint par `paint_mark` dans `mark_place`.
pub fn mark_button(text: RichText) -> egui::Button<'static> {
    let space = egui::Atom::custom(egui::IdSalt::new("mark"), Vec2::splat(14.0));
    egui::Button::new((space, text))
}

/// Place du dessin : la marge d'un bouton est plus petite dans un menu.
pub fn mark_place(ui: &egui::Ui, button: &egui::Response) -> egui::Rect {
    let margin = ui.spacing().button_padding.x;
    let at = button.rect.left_center() + Vec2::new(margin + 7.0, 0.0);
    egui::Rect::from_center_size(at, Vec2::splat(15.0))
}

/// Champ de recherche : loupe à gauche, croix pour l'effacer.
pub fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    let margin = Margin {
        left: 22,
        right: 20,
        top: 2,
        bottom: 2,
    };
    let field = egui::TextEdit::singleline(text)
        .hint_text(hint)
        .margin(margin)
        .desired_width(width);
    let rect = ui.add(field).rect;
    let stroke = Stroke::new(1.5, GREY);
    let lens = rect.left_center() + Vec2::new(10.0, -1.5);
    ui.painter().circle_stroke(lens, 4.0, stroke);
    let handle = [lens + Vec2::splat(3.0), lens + Vec2::splat(7.0)];
    ui.painter().line_segment(handle, stroke);
    if text.is_empty() {
        return;
    }
    let middle = rect.right_center() - Vec2::new(10.0, 0.0);
    let cross = egui::Rect::from_center_size(middle, Vec2::splat(16.0));
    let clear = ui.interact(cross, ui.scope_id().with("clear"), Sense::click());
    let color = if clear.hovered() {
        Color32::WHITE
    } else {
        GREY
    };
    for side in [-1.0, 1.0] {
        let end = Vec2::new(3.5, 3.5 * side);
        ui.painter()
            .line_segment([middle - end, middle + end], Stroke::new(1.5, color));
    }
    if clear
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        text.clear();
    }
}

/// Condition manquante, en clair.
pub fn reason_text(lang: Lang, rules: &Rules, reason: &Reason) -> String {
    let status = |status: &str| match status {
        "complete" => tr(lang, "réussie", "completed"),
        "failed" => tr(lang, "échouée", "failed"),
        _ => tr(lang, "prise", "taken"),
    };
    match reason {
        Reason::Level(level) => format!("{} {level}", tr(lang, "Niveau", "Level")),
        Reason::Quest(id, wanted) => {
            let wanted: Vec<_> = wanted.iter().map(|s| status(s)).collect();
            let or = tr(lang, " ou ", " or ");
            let label = tr(lang, "Quête", "Quest");
            format!("{label} : {} ({})", rules.name(id), wanted.join(or))
        }
        Reason::Trader(need) => {
            let what = if need.reputation {
                tr(lang, "réputation", "reputation")
            } else {
                tr(lang, "niveau", "level")
            };
            let name = trader_name(lang, &need.trader);
            let value = if need.reputation {
                signed(lang, need.value)
            } else {
                need.value.to_string()
            };
            match need.compare.as_str() {
                ">=" => format!("{name} : {what} {value}"),
                compare => format!("{name} : {what} {compare} {value}"),
            }
        }
        Reason::Quota {
            trader,
            tier,
            count,
            done,
        } => {
            let name = trader_name(lang, trader);
            match lang {
                Lang::Fr if *tier < 4 => format!(
                    "{name} : {done} / {count} quêtes de niveau {tier} finies, ou niveau {}",
                    tier + 1
                ),
                Lang::Fr => format!("{name} : {done} / {count} quêtes de niveau {tier} finies"),
                Lang::En if *tier < 4 => format!(
                    "{name}: {done} / {count} level {tier} quests done, or level {}",
                    tier + 1
                ),
                Lang::En => format!("{name}: {done} / {count} level {tier} quests done"),
            }
        }
        Reason::TraderClosed(id) => {
            let text = tr(lang, "Marchand débloqué par :", "Trader unlocked by:");
            format!("{text} {}", rules.name(id))
        }
        Reason::Wait(left) => {
            let minutes = left.div_ceil(60_000);
            let text = tr(lang, "Disponible dans", "Available in");
            format!("{text} {} h {:02}", minutes / 60, minutes % 60)
        }
    }
}

pub fn kind_color(kind: Kind) -> Color32 {
    match kind {
        Kind::ExtractPmc => Color32::from_rgb(80, 220, 100),
        Kind::ExtractScav => Color32::from_rgb(110, 170, 255),
        Kind::ExtractShared => Color32::from_rgb(90, 225, 215),
        Kind::Transit => Color32::from_rgb(255, 150, 60),
        Kind::SpawnPmc => Color32::from_rgb(170, 240, 180),
        Kind::SpawnScav => Color32::from_rgb(170, 200, 250),
        Kind::Boss => Color32::from_rgb(240, 70, 70),
        Kind::Lock => Color32::from_rgb(245, 215, 90),
        Kind::Hazard => Color32::from_rgb(255, 80, 50),
        Kind::Switch => Color32::from_rgb(200, 140, 255),
    }
}
