//! Dernière étape du setup : ce qui sera enregistré, à corriger au besoin.

use std::sync::Arc;

use eframe::egui::{self, Align2, RichText, Sense, Vec2};
use tmo_core::{
    Dataset, Doubt, Lang, MAX_LEVEL, Profile, QuestState, Question, Reset, ScreenImport,
    TraderRecord, date, hints, last_reset, now,
};

use crate::dashboard::signed;
use crate::dossier::portrait;
use crate::quest_card::paint_trader;
use crate::setup::{Setup, figures, game_folder, panel, title, wait};
use crate::state::{Page, Shared, rank};
use crate::text::{chapter_name, tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED};
use crate::tiles::Tiles;
use crate::widgets::{choice, roman, stepper};

/// Au-delà, une liste serait illisible.
const MAX_NAMES: usize = 60;

/// Au-delà, une série de questions est repliée.
const OPEN: usize = 6;

struct Outcome {
    data: Arc<Dataset>,
    import: ScreenImport,
    questions: Vec<Question>,
    /// À enregistrer, réponses et corrections comprises.
    profile: Profile,
    /// Événements des journaux qui ont servi.
    logs: usize,
    /// L'ancien profil date d'avant la remise à zéro.
    stale: bool,
}

fn doubt_text(lang: Lang, doubt: Doubt) -> &'static str {
    match doubt {
        Doubt::Unsure => tr(
            lang,
            "Vues à l'écran, état illisible",
            "Seen on screen, state unreadable",
        ),
        Doubt::Missing => tr(
            lang,
            "En cours dans l'outil, plus dans l'onglet « Quêtes » du jeu",
            "In progress in the tool, no longer in the game's “Tasks” tab",
        ),
        Doubt::Locked => tr(
            lang,
            "Commencées dans l'outil, verrouillées dans le jeu",
            "Started in the tool, locked in the game",
        ),
        Doubt::Unseen => tr(
            lang,
            "Pas vues à l'écran, connues des journaux",
            "Not seen on screen, known from the logs",
        ),
    }
}

impl Setup {
    /// Profil de départ : le camp choisi compte dès la lecture, certaines quêtes lui sont propres.
    fn base(&self, old: &Profile) -> Profile {
        let mut base = old.clone();
        if self.faction.is_some() {
            base.faction.clone_from(&self.faction);
        }
        base
    }

    /// Remise à zéro à prendre en compte : d'après le niveau lu à l'écran, plus bas que celui du
    /// profil, si aucune quête reprise ne permet de la dater.
    pub fn reset(&mut self, shared: &Shared) -> Option<Reset> {
        let logged = self.logged_reset(shared);
        let state = shared.lock();
        let profile = state.profile();
        let level = state.session.as_ref().and_then(|s| s.reading.level);
        if !level.is_some_and(|level| level < profile.level) || !profile.retaken.is_empty() {
            return logged;
        }
        let history = &state.history[rank(state.settings.mode)];
        let last = history.iter().map(|e| e.at).chain([profile.seen]).max();
        Some(Reset {
            at: last.unwrap_or(0) + 1,
            prestige: false,
            level: true,
        })
    }

    /// Dernière remise à zéro (wipe ou prestige) visible dans les journaux de ce mode.
    fn logged_reset(&mut self, shared: &Shared) -> Option<Reset> {
        let (data, mode, events) = {
            let state = shared.lock();
            let mode = state.settings.mode;
            let data = state.data.clone().filter(|_| state.history_read)?;
            let events = &state.history[rank(mode)];
            // La recherche relit tout : seulement quand il y a du nouveau.
            if let Some((m, count, found)) = self.reset
                && (m, count) == (mode, events.len())
            {
                return found;
            }
            (data, mode, events.clone())
        };
        let count = events.len();
        let events = shared.lock().profile().with_retaken(&events);
        let found = last_reset(&events, &data.game.quests);
        self.reset = Some((mode, count, found));
        found
    }

    /// Date à partir de laquelle les journaux comptent.
    pub fn from(&self, reset: Option<Reset>) -> u64 {
        reset.filter(|_| !self.whole).map_or(0, |r| r.at)
    }

    /// Dit ce qui a été trouvé, et laisse tout garder si c'est une erreur.
    pub fn reset_choice(&mut self, ui: &mut egui::Ui, lang: Lang, reset: Option<Reset>) {
        let Some(reset) = reset else { return };
        let when = day(lang, reset.at);
        let text = match (lang, reset.prestige) {
            (Lang::Fr, _) if reset.level => {
                "Niveau plus bas que dans l'outil : la progression a été remise à zéro.".into()
            }
            (Lang::En, _) if reset.level => {
                "Level lower than in the tool: the progress was reset.".into()
            }
            (Lang::Fr, true) => format!("Prestige : progression repartie de zéro le {when}."),
            (Lang::En, true) => format!("Prestige: progress restarted on {when}."),
            (Lang::Fr, false) => format!("Progression remise à zéro détectée le {when}."),
            (Lang::En, false) => format!("Progress reset detected on {when}."),
        };
        ui.add_space(8.0);
        ui.label(RichText::new(text).color(GOLD));
        let first = if reset.level {
            tr(lang, "Écarter l'ancienne", "Drop the old one")
        } else {
            tr(lang, "Compter depuis cette date", "Count from this date")
        };
        let options = [
            (false, first),
            (true, tr(lang, "Tout garder", "Keep everything")),
        ];
        choice(ui, &mut self.whole, &options);
    }

    /// Ce que l'écran a donné, et les questions qui restent.
    fn outcome(&mut self, shared: &Shared) -> Option<Outcome> {
        let reset = self.reset(shared);
        let from = self.from(reset);
        let (profile, data, site, session, events) = {
            let state = shared.lock();
            let mode = state.settings.mode;
            (
                state.profile().clone(),
                state.data.clone()?,
                state.site.clone(),
                state.session.clone()?,
                state.history[rank(mode)].clone(),
            )
        };
        let mut base = self.base(&profile);
        // L'écran ne montre pas tout : ce qui date d'avant ne doit pas rester.
        if let Some(reset) = reset.filter(|r| !self.whole && base.older_than(*r)) {
            base = base.restart(reset);
        }
        let import = session.reading.apply(&base, &data.game, now());
        let hints = hints(&events, from, site.as_deref());
        let mut questions = import.questions(&hints, &data.game);
        for question in &mut questions {
            if let Some(state) = self.answers.get(&question.id) {
                question.state = *state;
            }
        }
        let mut result = import.resolve(&questions, &data.game, now());
        // Les marchands qui n'ont pas été lus.
        result.estimate(&data.game);
        if let Some(level) = self.level.filter(|l| *l != result.level) {
            result.set_level(level, &data.game);
        }
        // Le jeu ne montre pas l'avancement des objectifs dans ces listes.
        for (id, objective) in site.iter().flat_map(|site| &site.objectives) {
            if objective.complete || objective.count > 0 {
                let record = result.objectives.entry(id.clone()).or_default();
                record.complete |= objective.complete;
                record.count = record.count.max(objective.count);
            }
        }
        Some(Outcome {
            stale: reset.is_some_and(|r| profile.older_than(r)),
            logs: events.iter().filter(|e| e.at >= from).count(),
            data,
            import,
            questions,
            profile: result,
        })
    }

    /// Quêtes que l'écran laisse en suspens, avec la réponse proposée déjà choisie.
    fn questions(&mut self, ui: &mut egui::Ui, lang: Lang, outcome: &Outcome) {
        let all = &outcome.questions;
        if all.is_empty() {
            return;
        }
        panel(ui, |ui| {
            let name = tr(lang, "À confirmer", "To confirm");
            ui.label(theme::title(format!("{name} ({})", all.len()), 17.0));
            let text = tr(
                lang,
                "L'écran n'a pas suffi pour ces quêtes. L'état le plus probable est déjà choisi : \
                 le corriger s'il est différent dans le jeu.",
                "The screen was not enough for these quests. The most likely state is already \
                 chosen: correct it if the game says otherwise.",
            );
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
            for part in all.chunk_by(|a, b| a.doubt == b.doubt) {
                let title = format!("{} ({})", doubt_text(lang, part[0].doubt), part.len());
                ui.add_space(6.0);
                let header = egui::CollapsingHeader::new(RichText::new(title).color(GOLD));
                let header = header.id_salt(part[0].doubt as u8);
                header.default_open(part.len() <= OPEN).show(ui, |ui| {
                    if part[0].doubt == Doubt::Missing && part.len() > OPEN {
                        let text = tr(
                            lang,
                            "La liste du jeu n'a sans doute pas défilé jusqu'en bas : « Retour » \
                             reprend la lecture.",
                            "The game's list was probably not scrolled to the end: “Back” resumes \
                             reading.",
                        );
                        ui.add(egui::Label::new(RichText::new(text).color(BONE)).wrap());
                    }
                    for question in part {
                        self.question(ui, lang, &outcome.data, question);
                    }
                });
            }
        });
    }

    fn question(&mut self, ui: &mut egui::Ui, lang: Lang, data: &Dataset, question: &Question) {
        let Some(quest) = data.game.quest(&question.id) else {
            return;
        };
        let states = [
            (Some(QuestState::Taken), tr(lang, "En cours", "In progress")),
            (Some(QuestState::Done), tr(lang, "Terminée", "Completed")),
            (Some(QuestState::Failed), tr(lang, "Échouée", "Failed")),
            (None, tr(lang, "Pas prise", "Not taken")),
        ];
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut state = question.state;
            ui.push_id(&question.id, |ui| {
                if choice(ui, &mut state, &states) {
                    self.answers.insert(question.id.clone(), state);
                }
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(&quest.name).color(BONE));
                let mut why = trader_name(lang, &quest.trader).to_owned();
                if let Some(hint) = question.hint {
                    let state = match hint.state {
                        QuestState::Taken => tr(lang, "prise", "taken"),
                        QuestState::Done => tr(lang, "terminée", "completed"),
                        QuestState::Failed => tr(lang, "échouée", "failed"),
                    };
                    why += &match (hint.at, lang) {
                        (Some(at), Lang::Fr) => {
                            format!(" · {state} le {} d'après les journaux", day(lang, at))
                        }
                        (Some(at), Lang::En) => {
                            format!(" · {state} on {} according to the logs", day(lang, at))
                        }
                        (None, Lang::Fr) => format!(" · {state} d'après TarkovTracker"),
                        (None, Lang::En) => format!(" · {state} according to TarkovTracker"),
                    };
                }
                ui.label(RichText::new(why).size(12.5).color(MUTED));
            });
        });
    }

    pub fn save(&mut self, shared: &Shared) {
        let Some(outcome) = self.outcome(shared) else {
            return;
        };
        let mut profile = outcome.profile;
        let mode = {
            let state = shared.lock();
            let mode = state.settings.mode;
            // Ce qui a été écarté ne doit pas revenir au prochain lancement.
            let last = state.history[rank(mode)].iter().map(|e| e.at).max();
            profile.seen = profile.seen.max(last.unwrap_or(0));
            mode
        };
        shared.accept_import(mode, profile);
        let mut state = shared.lock();
        // Sans copie de secours possible, l'import est refusé : tout reste en place.
        if !state.importing[rank(mode)] {
            state.session = None;
            state.page = Page::Quests;
        }
    }

    pub fn check(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang, tiles: &mut Tiles) {
        title(
            ui,
            tr(lang, "Vérification", "Check"),
            tr(
                lang,
                "Voici ce qui sera enregistré. Tout se corrige aussi plus tard, dans « Personnage ».",
                "This is what will be saved. Everything can also be corrected later, in \
                 “Character”.",
            ),
        );
        let Some(outcome) = self.outcome(shared) else {
            let error = shared.lock().data_error.clone();
            match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(tr(lang, "Chargement des quêtes…", "Loading quests…")),
            };
            return;
        };
        let (data, profile) = (&outcome.data, &outcome.profile);
        self.identity(ui, lang, profile);
        panel(ui, |ui| {
            ui.label(theme::title(tr(lang, "Quêtes", "Quests"), 17.0));
            let count = |state| {
                let all = profile.quests.values();
                all.filter(|q| q.state == state).count()
            };
            figures(
                ui,
                lang,
                count(QuestState::Taken),
                count(QuestState::Done),
                count(QuestState::Failed),
            );
            screen_lists(ui, lang, data, &outcome.import);
        });
        let reset = self.reset(shared);
        if reset.is_some() && (outcome.stale || outcome.logs > 0) {
            panel(ui, |ui| {
                let name = tr(lang, "Remise à zéro", "Reset");
                ui.label(theme::title(name, 17.0));
                self.reset_choice(ui, lang, reset);
            });
        }
        self.questions(ui, lang, &outcome);
        self.logs(ui, shared, lang, &outcome);
        traders(ui, lang, data, profile, tiles);
    }

    /// Les journaux complètent l'écran, puis tiennent le profil à jour.
    fn logs(&self, ui: &mut egui::Ui, shared: &Shared, lang: Lang, outcome: &Outcome) {
        let (journal, read) = {
            let state = shared.lock();
            (state.journal, state.history_read)
        };
        panel(ui, |ui| {
            let name = tr(lang, "Journaux du jeu", "Game logs");
            ui.label(theme::title(name, 17.0));
            if journal == Some(false) {
                game_folder(ui, shared, lang);
                return;
            }
            if !read {
                wait(ui, tr(lang, "Lecture en cours…", "Reading…"));
                return;
            }
            let text = match lang {
                Lang::Fr => format!(
                    "{} changements de quête relus pour vérifier l'écran. La suite est suivie \
                     toute seule.",
                    outcome.logs
                ),
                Lang::En => format!(
                    "{} quest changes read to check the screen. What comes next is followed \
                     automatically.",
                    outcome.logs
                ),
            };
            ui.label(RichText::new(text).color(GREEN));
        });
    }

    fn identity(&mut self, ui: &mut egui::Ui, lang: Lang, profile: &Profile) {
        panel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_min_height(30.0);
                ui.label(RichText::new(tr(lang, "Niveau", "Level")).color(MUTED));
                if let Some(level) = stepper(ui, profile.level, 1..=MAX_LEVEL) {
                    self.level = Some(level);
                }
                ui.add_space(24.0);
                ui.label(RichText::new(tr(lang, "Faction", "Faction")).color(MUTED));
                let mut faction = profile.faction.clone();
                let sides = ["BEAR", "USEC"].map(|name| (Some(name.to_owned()), name));
                if choice(ui, &mut faction, &sides) {
                    self.faction = faction;
                } else if faction.is_none() {
                    let text = tr(
                        lang,
                        "À choisir : quelques quêtes en dépendent.",
                        "To choose: a few quests depend on it.",
                    );
                    ui.label(RichText::new(text).color(GOLD));
                }
            });
        });
    }
}

fn screen_lists(ui: &mut egui::Ui, lang: Lang, data: &Dataset, import: &ScreenImport) {
    let quests = |ids: &[String]| -> Vec<String> {
        let found = ids.iter().filter_map(|id| data.game.quest(id));
        let line = |q: &tmo_core::Quest| format!("{} · {}", trader_name(lang, &q.trader), q.name);
        found.map(line).collect()
    };
    let new = tr(lang, "Nouvelles", "New");
    for (text, ids) in [
        (tr(lang, "terminées", "completed"), &import.done),
        (tr(lang, "en cours", "in progress"), &import.taken),
        (
            tr(
                lang,
                "terminées d'après les prérequis",
                "completed, from prerequisites",
            ),
            &import.deduced,
        ),
    ] {
        list(ui, &format!("{new} : {text}"), MUTED, &quests(ids));
    }
    let chapters = import.profile.story.iter();
    let chapters: Vec<_> = chapters
        .map(|(id, r)| chapter_name(lang, id, Some(r)))
        .collect();
    let text = tr(lang, "Chapitres de l'histoire", "Story chapters");
    list(ui, text, MUTED, &chapters);
    if !import.unknown.is_empty() {
        let text = tr(
            lang,
            "Acceptées dans le jeu, pas encore dans la base de quêtes",
            "Accepted in the game, not in the quest database yet",
        );
        list(ui, text, MUTED, &import.unknown);
        let text = tr(
            lang,
            "Rien à faire pour celles-ci : la base tarkov.dev ne les connaît pas encore.",
            "Nothing to do for these: the tarkov.dev database does not know them yet.",
        );
        ui.label(RichText::new(text).size(13.0).color(MUTED));
    }
    if !import.tab_read && import.unknown.is_empty() {
        let text = tr(
            lang,
            "L'onglet « Quêtes » du personnage n'a pas été lu : des quêtes en cours, comme celles \
             du conducteur du BTR, peuvent manquer. « Retour » reprend la lecture.",
            "The character's “Tasks” tab was not read: quests in progress, such as the BTR \
             driver's, may be missing. “Back” resumes reading.",
        );
        ui.add(egui::Label::new(RichText::new(text).color(GOLD)).wrap());
    }
}

/// Liste repliée ; rien si elle est vide.
fn list(ui: &mut egui::Ui, text: &str, color: egui::Color32, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let name = RichText::new(format!("{text} ({})", lines.len())).color(color);
    let header = egui::CollapsingHeader::new(name).id_salt(text);
    header.show(ui, |ui| {
        for line in lines.iter().take(MAX_NAMES) {
            let line = RichText::new(line).size(13.0).color(MUTED);
            ui.add(egui::Label::new(line).wrap());
        }
        if lines.len() > MAX_NAMES {
            ui.label("…");
        }
    });
}

/// Niveau et réputation des marchands connus.
fn traders(ui: &mut egui::Ui, lang: Lang, data: &Dataset, profile: &Profile, tiles: &mut Tiles) {
    let known = |t: &&tmo_core::Trader| {
        let record = profile.traders.get(&t.id);
        record.is_some_and(|r| *r != TraderRecord::default())
    };
    let known: Vec<_> = data.game.traders.iter().filter(known).collect();
    if known.is_empty() {
        return;
    }
    panel(ui, |ui| {
        ui.label(theme::title(tr(lang, "Marchands", "Traders"), 17.0));
        if known.iter().any(|t| profile.trader(&t.id).estimated) {
            let text = tr(
                lang,
                "Réputations estimées d'après les quêtes terminées, à corriger dans « Personnage ».",
                "Reputations estimated from completed quests, to be corrected in “Character”.",
            );
            ui.label(RichText::new(text).color(MUTED));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
            for trader in known {
                let record = profile.trader(&trader.id);
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(66.0, 88.0), Sense::hover());
                let (picture, label) = rect.split_top_bottom_at_y(rect.top() + 66.0);
                portrait(ui.painter(), picture, |painter, rect| {
                    paint_trader(painter, rect, tiles, &trader.id);
                });
                let mut text = signed(lang, record.reputation);
                if trader.highest() > 1 {
                    text = format!("{}  {text}", roman(record.level));
                }
                let color = if record.estimated { BONE } else { BRIGHT };
                let at = label.center() + Vec2::new(0.0, 2.0);
                let font = theme::heavy(13.0);
                let painter = ui.painter();
                painter.text(at, Align2::CENTER_CENTER, text, font, color);
                response.on_hover_text(trader_name(lang, &trader.id));
            }
        });
    });
}

pub fn day(lang: Lang, time: u64) -> String {
    let (year, month, day) = date(time);
    match lang {
        Lang::Fr => format!("{day:02}/{month:02}/{year}"),
        Lang::En => format!("{year}-{month:02}-{day:02}"),
    }
}
