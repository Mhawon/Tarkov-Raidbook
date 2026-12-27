//! Setup : mode de jeu, méthode, lecture, vérification. Il prend toute la fenêtre tant que le mode
//! affiché n'a pas de profil, et sert aussi à relire la progression plus tard.
//!
//! La lecture de l'écran est dans `reading.rs`, la dernière étape dans `setup_check.rs`.

use std::collections::HashMap;

use eframe::egui::{
    self, Align, Align2, Color32, Frame, Layout, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, UiBuilder, Vec2,
};
use tmo_core::{GameMode, Lang, Profile, QuestEvent, QuestState, TaskState};

use crate::engine::Command;
use crate::overlay::wake;
use crate::reading;
use crate::setup_check::{Preview, day};
use crate::state::{Page, Shared, TrackerStatus, rank};
use crate::text::{mode_name, tr};
use crate::theme::{self, BLACK, BONE, BRIGHT, CYAN, EDGE, GOLD, GREEN, MUTED, PANEL, RAISED, RED};
use crate::tiles::Tiles;
use crate::traders::Session;
use crate::widgets::{check, choice, primary, tag};

/// Largeur du contenu.
const WIDTH: f32 = 1040.0;
const GAP: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Default)]
enum Step {
    #[default]
    Mode,
    Method,
    Read,
    Check,
}

/// D'où vient la progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Method {
    #[default]
    Screen,
    Logs,
    /// TarkovTracker.
    Site,
    Blank,
}

/// Choix en cours. Rien n'est écrit dans le profil avant la fin.
#[derive(Default)]
pub struct Setup {
    open: bool,
    step: Step,
    pub method: Method,
    /// Sources retenues par « Journaux » et « TarkovTracker ».
    pub logs: bool,
    pub site: bool,
    /// Prendre aussi les quêtes sur lesquelles elles se contredisent.
    pub trust: bool,
    token: String,
    /// Corrigés à la main à la dernière étape.
    pub level: Option<u32>,
    pub faction: Option<String>,
    pub preview: Option<Preview>,
}

impl Setup {
    /// À appeler quand il n'est pas affiché : le suivant repart du début.
    pub fn close(&mut self) {
        if self.open {
            *self = Self::default();
        }
    }

    fn begin(&mut self, shared: &Shared) {
        let state = shared.lock();
        let ready = [GameMode::Regular, GameMode::Pve].map(|m| state.profiles.get(m).ready);
        let step = if state.session.is_some() {
            Step::Read
        } else if ready.contains(&true) {
            Step::Method
        } else {
            Step::Mode
        };
        *self = Self {
            open: true,
            step,
            token: state.settings.token().to_owned(),
            ..Self::default()
        };
    }

    pub fn show(&mut self, ui: &mut egui::Ui, shared: &Shared, tiles: &mut Tiles) {
        if !self.open {
            self.begin(shared);
        }
        let lang = shared.lock().settings.lang;
        self.footer(ui, shared, lang);
        theme::haze(ui.painter(), ui.available_rect_before_wrap());
        let area = egui::ScrollArea::vertical().id_salt(("setup", self.step as u8));
        area.auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 56.0).min(WIDTH);
            let side = (ui.available_width() - width) / 2.0;
            let margin = Margin {
                left: side as i8,
                right: 0,
                top: 24,
                bottom: 20,
            };
            // Les marges d'egui tiennent sur 8 bits : le reste est ajouté à part.
            let more = side - f32::from(margin.left);
            Frame::new().inner_margin(margin).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(more.max(0.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(width);
                        self.steps(ui, shared, lang);
                        ui.add_space(26.0);
                        match self.step {
                            Step::Mode => self.modes(ui, shared, lang),
                            Step::Method => self.methods(ui, shared, lang),
                            Step::Read if self.method == Method::Screen => {
                                title(
                                    ui,
                                    tr(lang, "Lecture de l'écran", "Screen reading"),
                                    tr(
                                        lang,
                                        "Laisser cette fenêtre de côté et ouvrir ces deux pages dans le \
                                         jeu. Ce qui est reconnu s'affiche ici.",
                                        "Leave this window aside and open these two pages in the game. \
                                         What is recognised shows up here.",
                                    ),
                                );
                                reading::progress(ui, shared, lang, tiles);
                            }
                            Step::Read => self.sources(ui, shared, lang),
                            Step::Check => self.check(ui, shared, lang, tiles),
                        }
                    });
                });
            });
        });
    }

    /// Étapes, en barre de chargement du jeu ; un clic revient à une étape passée.
    fn steps(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let mode = shared.lock().settings.mode;
        let method = match self.method {
            Method::Screen => tr(lang, "Écran du jeu", "Game screen"),
            Method::Logs => tr(lang, "Journaux", "Logs"),
            Method::Site => "TarkovTracker",
            Method::Blank => tr(lang, "Départ de zéro", "From scratch"),
        };
        let steps = [
            (
                Step::Mode,
                tr(lang, "Mode de jeu", "Game mode"),
                mode_name(mode),
            ),
            (Step::Method, tr(lang, "Méthode", "Method"), method),
            (Step::Read, tr(lang, "Lecture", "Reading"), ""),
            (Step::Check, tr(lang, "Vérification", "Check"), ""),
        ];
        let width = (ui.available_width() - 18.0) / 4.0;
        let mut to = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (step, name, value) in steps {
                let past = step < self.step;
                let sense = if past { Sense::click() } else { Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), sense);
                let (bar, ink) = match (step == self.step, past) {
                    (true, _) => (GOLD, BRIGHT),
                    (_, true) if response.hovered() => (BRIGHT, BRIGHT),
                    (_, true) => (BONE, BONE),
                    _ => (RAISED, MUTED),
                };
                let painter = ui.painter();
                painter.rect_filled(rect.with_max_y(rect.top() + 5.0), 0.0, bar);
                let at = rect.left_top() + Vec2::new(0.0, 13.0);
                let name = painter.text(at, Align2::LEFT_TOP, name, theme::heavy(14.0), ink);
                if past && !value.is_empty() {
                    let at = name.right_top() + Vec2::new(8.0, 1.0);
                    let font = egui::FontId::proportional(13.0);
                    let painter = painter.with_clip_rect(rect);
                    painter.text(at, Align2::LEFT_TOP, value, font, MUTED);
                }
                if past {
                    let hand = egui::CursorIcon::PointingHand;
                    if response.on_hover_cursor(hand).clicked() {
                        to = Some(step);
                    }
                }
            }
        });
        if let Some(step) = to {
            self.go(shared, step);
            ui.ctx().request_repaint();
        }
    }

    /// Change d'étape. L'écran n'est lu que pendant la sienne.
    fn go(&mut self, shared: &Shared, step: Step) {
        // Rien à lire en partant de zéro.
        self.step = if self.method == Method::Blank && step == Step::Read {
            Step::Method
        } else {
            step
        };
        if let Some(session) = &mut shared.lock().session {
            session.running = self.step == Step::Read && self.method == Method::Screen;
        }
    }

    /// Barre du bas, à la place des pages : retour à gauche, suite à droite.
    fn footer(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (mode, ready, other_ready, can_check) = {
            let state = shared.lock();
            let mode = state.settings.mode;
            let read = state
                .session
                .as_ref()
                .is_some_and(|s| !s.reading.is_empty());
            let can = match self.method {
                Method::Screen => read && state.data.is_some(),
                _ => self.sources_ready(&state),
            };
            (
                mode,
                state.profile().ready,
                state.profiles.get(other(mode)).ready,
                can,
            )
        };
        if self.step == Step::Mode && !ready && !other_ready {
            return;
        }
        let frame = Frame::new()
            .fill(BLACK)
            .inner_margin(Margin::symmetric(20, 0));
        let bar = egui::Panel::bottom("setup").frame(frame);
        bar.exact_size(58.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let size = Vec2::new(110.0, 34.0);
                if self.step > Step::Mode {
                    let back = egui::Button::new(tr(lang, "Retour", "Back")).min_size(size);
                    if ui.add(back).clicked() {
                        let step = match self.step {
                            Step::Check => Step::Read,
                            Step::Read => Step::Method,
                            _ => Step::Mode,
                        };
                        self.go(shared, step);
                    }
                }
                if ready {
                    let text = tr(lang, "Annuler", "Cancel");
                    let hint = tr(
                        lang,
                        "Garder le profil tel qu'il est",
                        "Keep the profile as it is",
                    );
                    let button = egui::Button::new(text).min_size(size);
                    if ui.add(button).on_hover_text(hint).clicked() {
                        shared.end_setup();
                    }
                } else if other_ready {
                    let name = mode_name(other(mode));
                    let text = format!("{} {name}", tr(lang, "Revenir au", "Back to"));
                    let button = egui::Button::new(text).min_size(size);
                    if ui.add(button).clicked() {
                        self.choose_mode(shared, other(mode));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match self.step {
                        Step::Read => {
                            let next = primary(tr(lang, "Vérifier", "Check"));
                            let next = next.min_size(Vec2::new(170.0, 34.0));
                            if ui.add_enabled(can_check, next).clicked() {
                                self.go(shared, Step::Check);
                            }
                        }
                        Step::Check => {
                            let text = if ready {
                                tr(lang, "Enregistrer", "Save")
                            } else {
                                tr(lang, "Enregistrer et commencer", "Save and start")
                            };
                            let save = primary(text).min_size(Vec2::new(210.0, 34.0));
                            let loaded = shared.lock().data.is_some();
                            if ui.add_enabled(loaded, save).clicked() {
                                self.save(shared);
                            }
                        }
                        _ => {}
                    }
                    if self.step != Step::Mode {
                        let text = tr(
                            lang,
                            "Rien n'est enregistré avant la dernière étape.",
                            "Nothing is saved before the last step.",
                        );
                        ui.add_space(8.0);
                        ui.label(RichText::new(text).size(13.0).color(MUTED));
                    }
                });
            });
        });
    }

    fn choose_mode(&mut self, shared: &Shared, mode: GameMode) {
        let changed = {
            let mut state = shared.lock();
            let old = state.settings.mode;
            if old != mode {
                // Une relecture abandonnée ne doit pas bloquer le suivi de l'autre mode.
                state.importing[rank(old)] = !state.profiles.get(old).ready;
                state.session = None;
                state.settings.mode = mode;
                self.token = state.settings.token().to_owned();
                self.preview = None;
                (self.level, self.faction) = (None, None);
            }
            old != mode
        };
        if changed {
            shared.send(Command::Configure);
        }
        self.step = Step::Method;
    }

    fn modes(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (seen, profiles) = {
            let state = shared.lock();
            (state.game_mode, state.profiles.clone())
        };
        ui.horizontal_top(|ui| {
            let room = ui.available_width() - 200.0;
            ui.vertical(|ui| {
                ui.set_width(room);
                title(
                    ui,
                    tr(lang, "Mode de jeu", "Game mode"),
                    tr(
                        lang,
                        "Chaque mode a sa progression, ses quêtes et ses boss. Il se change ensuite \
                         dans les réglages.",
                        "Each mode has its own progress, quests and bosses. It can be changed later \
                         in the settings.",
                    ),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let mut value = lang;
                let languages = [(Lang::Fr, "Français"), (Lang::En, "English")];
                if choice(ui, &mut value, &languages) {
                    shared.lock().settings.lang = value;
                    shared.send(Command::Configure);
                    wake(ui.ctx());
                }
            });
        });
        let mut chosen = None;
        pair(ui, 262.0, |ui, i, size| {
            let mode = [GameMode::Regular, GameMode::Pve][i];
            let profile = profiles.get(mode);
            let card = Card {
                picture: if i == 0 { players } else { computers },
                name: mode_name(mode),
                badge: (seen == Some(mode)).then(|| tr(lang, "Vu dans le jeu", "Seen in the game")),
                about: if i == 0 {
                    tr(
                        lang,
                        "En ligne : les autres PMC sont des joueurs.",
                        "Online: the other PMCs are players.",
                    )
                } else {
                    tr(
                        lang,
                        "Seul ou entre amis : les autres PMC sont joués par l'ordinateur.",
                        "Alone or with friends: the other PMCs are played by the computer.",
                    )
                },
                points: vec![(profile.ready, known(lang, profile))],
            };
            if card.show(ui, size, true).clicked() {
                chosen = Some(mode);
            }
        });
        if let Some(mode) = chosen {
            self.choose_mode(shared, mode);
            ui.ctx().request_repaint();
        }
    }

    fn methods(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (raid, journal, ready) = {
            let state = shared.lock();
            (state.raid.is_some(), state.journal, state.profile().ready)
        };
        title(
            ui,
            tr(lang, "Reprendre la progression", "Bring in the progress"),
            tr(
                lang,
                "Deux façons de la relever. Elle suit ensuite le jeu toute seule, d'après ses journaux.",
                "Two ways to collect it. It then follows the game by itself, from its logs.",
            ),
        );
        let mut chosen = None;
        pair(ui, 348.0, |ui, i, size| {
            let card = if i == 0 {
                Card {
                    picture: screen,
                    name: tr(lang, "Lire l'écran du jeu", "Read the game screen"),
                    badge: Some(tr(lang, "Recommandé", "Recommended")),
                    about: tr(
                        lang,
                        "Ouvrir les marchands puis les quêtes dans le jeu, et faire défiler les listes.",
                        "Open the traders, then the tasks in the game, and scroll through the lists.",
                    ),
                    points: vec![
                        (
                            true,
                            tr(
                                lang,
                                "Toutes les quêtes, même les plus anciennes",
                                "Every quest, even the oldest ones",
                            )
                            .into(),
                        ),
                        (
                            true,
                            tr(
                                lang,
                                "Niveau et réputation exacts",
                                "Exact level and reputation",
                            )
                            .into(),
                        ),
                        (
                            false,
                            if raid {
                                tr(
                                    lang,
                                    "Indisponible : une partie est en cours",
                                    "Unavailable: a raid is running",
                                )
                            } else {
                                tr(
                                    lang,
                                    "Le jeu doit être ouvert, hors partie",
                                    "The game must be open, out of a raid",
                                )
                            }
                            .into(),
                        ),
                    ],
                }
            } else {
                Card {
                    picture: logs,
                    name: tr(lang, "Lire les journaux du jeu", "Read the game logs"),
                    badge: None,
                    about: tr(
                        lang,
                        "Reprendre les quêtes que le jeu a notées dans ses fichiers.",
                        "Take the quests that the game wrote down in its files.",
                    ),
                    points: vec![
                        (
                            true,
                            tr(
                                lang,
                                "Immédiat, sans ouvrir le jeu",
                                "Immediate, without opening the game",
                            )
                            .into(),
                        ),
                        (
                            false,
                            tr(
                                lang,
                                "Incomplet si d'anciens journaux ont été effacés",
                                "Incomplete if old logs were deleted",
                            )
                            .into(),
                        ),
                        (
                            false,
                            if journal == Some(false) {
                                tr(
                                    lang,
                                    "Introuvables : dossier du jeu à indiquer",
                                    "Not found: the game folder is needed",
                                )
                            } else {
                                tr(
                                    lang,
                                    "Niveau à saisir, réputation estimée",
                                    "Level to enter, reputation estimated",
                                )
                            }
                            .into(),
                        ),
                    ],
                }
            };
            if card.show(ui, size, i == 1 || !raid).clicked() {
                chosen = Some([Method::Screen, Method::Logs][i]);
            }
        });
        ui.add_space(18.0);
        ui.horizontal_wrapped(|ui| {
            let text = tr(lang, "Autres points de départ", "Other starting points");
            ui.label(RichText::new(text).color(MUTED));
            ui.add_space(4.0);
            if ui.button("TarkovTracker").clicked() {
                chosen = Some(Method::Site);
            }
            if !ready {
                let hint = tr(
                    lang,
                    "Pour un personnage neuf : seul ce qui arrivera dans le jeu sera suivi.",
                    "For a new character: only what happens in the game from now on is followed.",
                );
                let button = ui.button(tr(lang, "Partir de zéro", "Start from scratch"));
                if button.on_hover_text(hint).clicked() {
                    chosen = Some(Method::Blank);
                }
            }
        });
        if let Some(method) = chosen {
            self.choose_method(shared, method);
            wake(ui.ctx());
        }
    }

    fn choose_method(&mut self, shared: &Shared, method: Method) {
        self.method = method;
        self.preview = None;
        self.level = None;
        self.logs = matches!(method, Method::Logs | Method::Site);
        self.site = method == Method::Site;
        let mut read_site = false;
        {
            let mut state = shared.lock();
            if method == Method::Screen {
                let mode = state.settings.mode;
                // Une lecture laissée en route reprend où elle en était.
                state.session.get_or_insert_with(|| Session::new(mode));
                // La carte cacherait la page.
                state.visible = false;
            } else if method == Method::Site {
                read_site = !state.settings.token().is_empty();
            }
        }
        if read_site {
            shared.send(Command::ReadSite);
        }
        let step = if method == Method::Blank {
            Step::Check
        } else {
            Step::Read
        };
        self.go(shared, step);
    }

    /// Les sources cochées ont répondu, et l'une d'elles au moins a quelque chose.
    fn sources_ready(&self, state: &crate::state::State) -> bool {
        let mode = state.settings.mode;
        let logs = self.logs && !state.history[rank(mode)].is_empty();
        let site = self.site && state.site.is_some();
        let waiting = self.logs && state.journal != Some(false) && !state.history_read
            || self.site && state.site.is_none();
        state.data.is_some() && (logs || site) && !waiting
    }

    fn sources(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (name, about) = if self.method == Method::Site {
            (
                "TarkovTracker",
                tr(
                    lang,
                    "Reprendre la progression du site, complétée par les journaux du jeu.",
                    "Take the progress from the site, completed by the game logs.",
                ),
            )
        } else {
            (
                tr(lang, "Journaux du jeu", "Game logs"),
                tr(
                    lang,
                    "Les quêtes que le jeu a notées depuis la plus ancienne session encore sur le \
                     disque.",
                    "The quests that the game wrote down since the oldest session still on the disk.",
                ),
            )
        };
        title(ui, name, about);
        if self.method == Method::Site {
            self.site_card(ui, shared, lang);
            self.logs_card(ui, shared, lang);
        } else {
            self.logs_card(ui, shared, lang);
            self.site_card(ui, shared, lang);
        }
    }

    fn logs_card(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (journal, read, events) = {
            let state = shared.lock();
            let known = |e: &&QuestEvent| {
                let data = state.data.as_ref();
                data.is_some_and(|d| d.game.quest(&e.id).is_some())
            };
            let history = &state.history[rank(state.settings.mode)];
            let mut events: Vec<_> = history.iter().filter(known).cloned().collect();
            events.sort_by_key(|e| e.at);
            (state.journal, state.history_read, events)
        };
        panel(ui, |ui| {
            let name = tr(lang, "Journaux du jeu", "Game logs");
            check(ui, &mut self.logs, name);
            if journal == Some(false) {
                game_folder(ui, shared, lang);
            } else if !read {
                wait(ui, tr(lang, "Lecture en cours…", "Reading…"));
            } else if events.is_empty() {
                let text = tr(
                    lang,
                    "Aucune quête trouvée pour ce mode de jeu.",
                    "No quest found for this game mode.",
                );
                ui.label(RichText::new(text).color(GOLD));
            } else {
                // Dans l'ordre des dates : seul le dernier état d'une quête compte.
                let last: HashMap<_, _> = events.iter().map(|e| (&e.id, e.state)).collect();
                let count = |state| last.values().filter(|s| **s == state).count();
                figures(
                    ui,
                    lang,
                    count(QuestState::Taken),
                    count(QuestState::Done),
                    count(QuestState::Failed),
                );
                let since = day(lang, events.first().map_or(0, |e| e.at));
                let text = tr(lang, "Depuis le", "Since");
                ui.label(RichText::new(format!("{text} {since}")).color(MUTED));
            }
        });
    }

    fn site_card(&mut self, ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
        let (tracker, site, own, mode) = {
            let state = shared.lock();
            let own = state.settings.token().to_owned();
            (
                state.tracker.clone(),
                state.site.clone(),
                own,
                state.settings.mode,
            )
        };
        panel(ui, |ui| {
            let was = self.site;
            check(ui, &mut self.site, "TarkovTracker");
            if self.site && !was && !own.is_empty() && site.is_none() {
                shared.send(Command::ReadSite);
            }
            if !self.site {
                let text = tr(
                    lang,
                    "Facultatif : ajoute la progression d'un compte tarkovtracker.org.",
                    "Optional: adds the progress of a tarkovtracker.org account.",
                );
                ui.label(RichText::new(text).color(MUTED));
                return;
            }
            let text = tr(
                lang,
                "Token à créer dans les réglages du site, avec le droit de lecture (GP).",
                "Create a token in the site's settings, with the read right (GP).",
            );
            ui.label(RichText::new(text).color(MUTED));
            ui.horizontal(|ui| {
                let hint = match mode {
                    GameMode::Regular => "PVP_…",
                    GameMode::Pve => "PVE_…",
                };
                let field = egui::TextEdit::singleline(&mut self.token)
                    .password(true)
                    .hint_text(hint)
                    .margin(Margin::symmetric(8, 6))
                    .desired_width(260.0);
                let field = ui.add(field);
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let token = self.token.trim().to_owned();
                let new = token != own;
                let failed = matches!(tracker, TrackerStatus::Failed(_));
                let text = if failed && !new {
                    tr(lang, "Réessayer", "Retry")
                } else {
                    tr(lang, "Connecter", "Connect")
                };
                let can = !token.is_empty() && (new || failed);
                let clicked = ui.add_enabled(can, primary(text)).clicked();
                if can && (clicked || enter) {
                    if new {
                        let settings = &mut shared.lock().settings;
                        match mode {
                            GameMode::Regular => settings.token_pvp = token,
                            GameMode::Pve => settings.token_pve = token,
                        }
                    }
                    shared.send(if new {
                        Command::Configure
                    } else {
                        Command::ReadSite
                    });
                }
            });
            match (&tracker, &site) {
                (TrackerStatus::Failed(error), _) => {
                    ui.label(RichText::new(error).color(GOLD));
                }
                (_, Some(site)) => {
                    let count = |test: fn(&TaskState) -> bool| {
                        site.tasks.values().filter(|t| test(t)).count()
                    };
                    let done = count(|t| t.complete && !t.failed);
                    let failed = count(|t| t.failed);
                    figures(ui, lang, 0, done, failed);
                }
                _ if !own.is_empty() => wait(ui, tr(lang, "Connexion…", "Connecting…")),
                _ => {}
            }
        });
    }
}

pub fn other(mode: GameMode) -> GameMode {
    match mode {
        GameMode::Regular => GameMode::Pve,
        GameMode::Pve => GameMode::Regular,
    }
}

fn known(lang: Lang, profile: &Profile) -> String {
    if !profile.ready {
        return tr(lang, "Pas encore de profil", "No profile yet").to_owned();
    }
    let done = profile.quests.values();
    let done = done.filter(|q| q.state == QuestState::Done).count();
    let level = profile.level;
    match lang {
        Lang::Fr => format!("Profil enregistré : niveau {level}, {done} quêtes terminées"),
        Lang::En => format!("Saved profile: level {level}, {done} completed quests"),
    }
}

/// Titre d'une étape, et ce qu'il faut savoir.
pub fn title(ui: &mut egui::Ui, text: &str, about: &str) {
    ui.label(theme::title(text, 27.0));
    ui.add_space(2.0);
    let about = RichText::new(about).size(15.0).color(BONE);
    ui.add(egui::Label::new(about).wrap());
    ui.add_space(18.0);
}

pub fn panel(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let frame = Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, EDGE))
        .inner_margin(Margin::same(18));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 9.0;
        content(ui);
    });
    ui.add_space(12.0);
}

fn wait(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new(text).color(MUTED));
    });
}

/// Dossier du jeu, quand Windows ne le donne pas.
pub fn game_folder(ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
    let text = tr(
        lang,
        "Journaux introuvables. Indiquer le dossier du jeu :",
        "Logs not found. Set the game folder:",
    );
    ui.label(RichText::new(text).color(GOLD));
    let mut dir = shared.lock().settings.game_dir.clone();
    let field = egui::TextEdit::singleline(&mut dir)
        .hint_text(r"C:\Battlestate Games\EFT")
        .margin(Margin::symmetric(8, 6))
        .desired_width(360.0);
    if ui.add(field).changed() {
        shared.lock().settings.game_dir = dir;
    }
}

/// Nombres de quêtes, en grand.
pub fn figures(ui: &mut egui::Ui, lang: Lang, taken: usize, done: usize, failed: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 34.0;
        for (count, name, color) in [
            (taken, tr(lang, "prises", "taken"), GOLD),
            (done, tr(lang, "terminées", "completed"), GREEN),
            (failed, tr(lang, "échouées", "failed"), RED),
        ] {
            let color = if count == 0 { MUTED } else { color };
            // D'un seul tenant : le nom se pose sur la même ligne que le nombre.
            let mut job = egui::text::LayoutJob::default();
            let number = egui::TextFormat::simple(theme::heavy(26.0), color);
            job.append(&count.to_string(), 0.0, number);
            let font = egui::FontId::proportional(14.5);
            job.append(name, 7.0, egui::TextFormat::simple(font, BONE));
            ui.label(job);
        }
    });
}

/// Deux cartes côte à côte.
fn pair(ui: &mut egui::Ui, height: f32, mut card: impl FnMut(&mut egui::Ui, usize, Vec2)) {
    let size = Vec2::new((ui.available_width() - GAP) / 2.0, height);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for i in 0..2 {
            card(ui, i, size);
        }
    });
}

/// Choix illustré ; toute la carte est cliquable.
struct Card<'a> {
    picture: fn(&egui::Painter, Rect, Color32),
    name: &'a str,
    badge: Option<&'a str>,
    about: &'a str,
    /// Avantage, ou point à savoir.
    points: Vec<(bool, String)>,
}

impl Card<'_> {
    fn show(self, ui: &mut egui::Ui, size: Vec2, enabled: bool) -> Response {
        const PICTURE: f32 = 128.0;
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let live = enabled && response.hovered();
        let painter = ui.painter();
        let (fill, edge) = if live { (RAISED, BONE) } else { (PANEL, EDGE) };
        painter.rect_filled(rect, 0.0, fill);
        let picture = rect.with_max_y(rect.top() + PICTURE);
        let glow = if live {
            theme::CHOSEN
        } else {
            Color32::from_rgb(20, 31, 34)
        };
        theme::fade(painter, picture, BLACK, glow);
        let ink = match (enabled, live) {
            (false, _) => EDGE,
            (_, true) => BRIGHT,
            _ => BONE,
        };
        (self.picture)(&painter.with_clip_rect(picture), picture, ink);
        painter.hline(rect.x_range(), picture.bottom(), Stroke::new(1.0, edge));
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        if live {
            theme::fold(painter, rect, 14.0);
        }
        let inside = rect
            .with_min_y(picture.bottom())
            .shrink2(Vec2::new(20.0, 14.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inside)
                .layout(Layout::top_down(Align::Min)),
        );
        // Un texte sélectionnable prendrait les clics.
        child.style_mut().interaction.selectable_labels = false;
        child.spacing_mut().item_spacing = Vec2::new(10.0, 7.0);
        let bright = if enabled { BRIGHT } else { MUTED };
        child.horizontal(|ui| {
            ui.label(theme::title(self.name, 21.0).color(bright));
            if let Some(text) = self.badge.filter(|_| enabled) {
                let font = theme::heavy(12.5);
                let wide = ui.painter().layout_no_wrap(text.to_owned(), font, BLACK);
                let size = wide.size() + Vec2::new(7.0, 0.0);
                let (place, _) = ui.allocate_exact_size(size, Sense::hover());
                tag(ui.painter(), place.center(), text, 12.5, GOLD, BLACK);
            }
        });
        let about = RichText::new(self.about).size(14.5).color(BONE);
        child.add(egui::Label::new(about).wrap());
        child.add_space(3.0);
        for (good, text) in self.points {
            child.horizontal_top(|ui| {
                let (place, _) = ui.allocate_exact_size(Vec2::new(12.0, 18.0), Sense::hover());
                let at = |x: f32, y: f32| place.center() + Vec2::new(x, y);
                let (mark, color) = if good {
                    (vec![at(-5.0, 0.0), at(-1.5, 3.5), at(5.0, -4.0)], GREEN)
                } else {
                    (vec![at(-4.0, 0.0), at(4.0, 0.0)], MUTED)
                };
                ui.painter().add(Shape::line(mark, Stroke::new(1.8, color)));
                let text = RichText::new(text).size(13.5).color(MUTED);
                ui.add(egui::Label::new(text).wrap());
            });
        }
        if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// Buste casqué ; `side` : vers où il regarde.
fn soldier(painter: &egui::Painter, at: Pos2, size: f32, side: f32, color: Color32) {
    let point = |x: f32, y: f32| at + Vec2::new(x * side, y) * size;
    let body = vec![
        point(-0.62, 1.0),
        point(-0.56, 0.42),
        point(-0.26, 0.2),
        point(0.26, 0.2),
        point(0.56, 0.42),
        point(0.62, 1.0),
    ];
    painter.add(Shape::convex_polygon(body, color, Stroke::NONE));
    let head = vec![
        point(-0.22, 0.12),
        point(-0.3, -0.3),
        point(-0.14, -0.56),
        point(0.14, -0.56),
        point(0.3, -0.32),
        point(0.3, -0.02),
        point(0.14, 0.12),
    ];
    painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
    let visor = Rect::from_two_pos(point(0.04, -0.28), point(0.34, -0.14));
    painter.rect_filled(visor, 0.0, BLACK);
}

/// PvP : deux joueurs face à face.
fn players(painter: &egui::Painter, rect: Rect, ink: Color32) {
    let middle = rect.center();
    let size = 62.0;
    let foot = Vec2::new(0.0, 12.0);
    soldier(
        painter,
        middle + foot - Vec2::new(82.0, 0.0),
        size,
        1.0,
        ink,
    );
    soldier(
        painter,
        middle + foot + Vec2::new(82.0, 0.0),
        size,
        -1.0,
        RED,
    );
    let stroke = Stroke::new(1.5, MUTED);
    painter.circle_stroke(middle, 15.0, stroke);
    for side in [-1.0, 1.0] {
        for way in [Vec2::X, Vec2::Y] {
            let line = [middle + way * side * 9.0, middle + way * side * 22.0];
            painter.line_segment(line, stroke);
        }
    }
}

/// PvE : deux alliés, et des adversaires joués par l'ordinateur.
fn computers(painter: &egui::Painter, rect: Rect, ink: Color32) {
    let middle = rect.center() + Vec2::new(0.0, 12.0);
    soldier(painter, middle - Vec2::new(112.0, -10.0), 50.0, 1.0, CYAN);
    soldier(painter, middle - Vec2::new(66.0, 0.0), 62.0, 1.0, ink);
    for (x, y, size) in [(130.0, 14.0, 42.0), (94.0, 6.0, 50.0)] {
        let at = middle + Vec2::new(x, y);
        soldier(painter, at, size, -1.0, EDGE);
        // Antenne : personne derrière celui-là.
        let top = at - Vec2::new(0.0, size * 0.56);
        let stroke = Stroke::new(1.5, MUTED);
        painter.line_segment([top, top - Vec2::new(0.0, 9.0)], stroke);
        painter.circle_filled(top - Vec2::new(0.0, 10.0), 2.4, RED);
    }
}

/// La page des marchands du jeu, en train d'être lue.
fn screen(painter: &egui::Painter, rect: Rect, ink: Color32) {
    let frame = Rect::from_center_size(rect.center(), Vec2::new(172.0, 97.0));
    let edge = Stroke::new(2.0, ink);
    painter.rect(frame, 0.0, BLACK, edge, StrokeKind::Outside);
    let at = |x: f32, y: f32| frame.min + Vec2::new(x, y);
    for i in 0..7 {
        let tab = Rect::from_min_size(at(8.0 + i as f32 * 14.0, 8.0), Vec2::splat(10.0));
        painter.rect_filled(tab, 0.0, if i == 2 { ink } else { EDGE });
    }
    // Couleurs du jeu : bleu, terminée ; orange, en cours.
    let blue = Color32::from_rgb(58, 108, 132);
    let orange = Color32::from_rgb(168, 112, 48);
    for (i, color) in [blue, blue, orange, EDGE, orange].into_iter().enumerate() {
        let row = Rect::from_min_size(at(8.0, 25.0 + i as f32 * 13.0), Vec2::new(66.0, 10.0));
        painter.rect_filled(row, 0.0, color);
    }
    let side = Rect::from_min_max(at(82.0, 25.0), at(164.0, 87.0));
    painter.rect_filled(side, 0.0, PANEL);
    let y = at(0.0, 55.0).y;
    let beam = Rect::from_min_max(
        Pos2::new(frame.left(), y - 13.0),
        Pos2::new(frame.right(), y),
    );
    theme::fade(
        painter,
        beam,
        Color32::TRANSPARENT,
        CYAN.gamma_multiply(0.35),
    );
    let line = frame.left() - 9.0..=frame.right() + 9.0;
    painter.hline(line, y, Stroke::new(2.0, CYAN));
}

/// Des fichiers de texte.
fn logs(painter: &egui::Painter, rect: Rect, ink: Color32) {
    for i in (0..3).rev() {
        let shift = Vec2::new(i as f32 * 15.0 - 15.0, i as f32 * -7.0 + 7.0);
        let page = Rect::from_center_size(rect.center() + shift, Vec2::new(88.0, 84.0));
        let front = i == 0;
        let edge = Stroke::new(
            if front { 2.0 } else { 1.0 },
            if front { ink } else { MUTED },
        );
        painter.rect(page, 0.0, BLACK, edge, StrokeKind::Outside);
        if !front {
            continue;
        }
        for (row, width) in [60.0, 42.0, 66.0, 30.0, 54.0, 62.0].into_iter().enumerate() {
            let at = page.min + Vec2::new(10.0, 11.0 + row as f32 * 11.5);
            let color = if row == 2 { GREEN } else { EDGE };
            painter.rect_filled(Rect::from_min_size(at, Vec2::new(width, 4.0)), 0.0, color);
        }
    }
}

impl Shared {
    /// Reprend la progression du mode affiché, par l'écran directement ou selon la méthode choisie.
    pub fn start_setup(&self, screen: bool) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        state.importing[rank(mode)] = true;
        state.reread = true;
        state.history_read = false;
        state.history_run += 1;
        state.session = screen.then(|| Session::new(mode));
        if screen {
            // La carte cacherait la page.
            state.visible = false;
        }
    }

    /// Abandonne une relecture. Sans profil, le setup reste à faire.
    pub fn end_setup(&self) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        state.session = None;
        state.importing[rank(mode)] = !state.profile().ready;
        state.page = Page::Quests;
    }
}
