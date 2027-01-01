//! Page des réglages : des onglets, puis une ligne par réglage, la commande à droite.

use eframe::egui::{
    self, Align, Color32, Layout, RichText, Sense, Stroke, Vec2, ViewportCommand, WindowLevel,
};
use tmo_core::{ELITE, GameMode, Lang, PaceError, Release};

use crate::bundle::{self, Bundle};
use crate::engine::Command;
use crate::hotkey::Action;
use crate::notices::SLOW;
use crate::overlay::{map_id, wake};
use crate::platform;
use crate::quest_card::Mark;
use crate::settings::{DEFAULT_POSITION, DEFAULT_SIZE, Names, Settings};
use crate::state::{ExitScan, Measure, Page, Shared, TrackerStatus, Trial, rank};
use crate::text::{mode_name, tr};
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED};
use crate::update::{Ask, Update, VERSION, repo};
use crate::widgets::{choice, key, paint_check, primary, slider, stepper};
use crate::window::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Game,
    Map,
    Follow,
    Travel,
    Prices,
    Keys,
    Tracker,
    Application,
}

/// Ce que la page montre sans le modifier.
struct Facts {
    tracker: TrackerStatus,
    journal: Option<bool>,
    trial: Trial,
    game_mode: Option<GameMode>,
    data_error: Option<String>,
    stale: bool,
}

impl App {
    pub(crate) fn settings(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (mut settings, facts) = {
            let state = self.shared.lock();
            let facts = Facts {
                tracker: state.tracker.clone(),
                journal: state.journal,
                trial: state.trial,
                game_mode: state.game_mode,
                data_error: state.data_error.clone(),
                stale: state.data.as_ref().is_some_and(|d| d.stale),
            };
            (state.settings.clone(), facts)
        };
        if self.draft_mode != settings.mode {
            self.draft_mode = settings.mode;
            self.draft = settings.token().to_owned();
        }
        let before = settings.clone();
        let lang = settings.lang;
        ui.heading(tr(lang, "Réglages", "Settings"));
        ui.add_space(10.0);
        let tabs = [
            (Tab::Game, tr(lang, "Jeu", "Game")),
            (Tab::Map, tr(lang, "Carte", "Map")),
            (
                Tab::Follow,
                tr(lang, "Suivi automatique", "Automatic tracking"),
            ),
            (Tab::Travel, tr(lang, "Trajets", "Travel")),
            (Tab::Prices, tr(lang, "Prix", "Prices")),
            (Tab::Keys, tr(lang, "Commandes", "Controls")),
            (Tab::Tracker, "TarkovTracker"),
            (Tab::Application, "Application"),
        ];
        let old = self.tab;
        choice(ui, &mut self.tab, &tabs);
        if self.tab != old {
            self.listening = None;
        }
        ui.add_space(12.0);
        match self.tab {
            Tab::Game => game(ui, &mut settings, &facts),
            Tab::Map => map(ui, &mut settings),
            Tab::Follow => self.follow(ui, &mut settings, &facts),
            Tab::Travel => self.travel(ui, &mut settings),
            Tab::Prices => self.prices(ui, &mut settings),
            Tab::Keys => self.keys(ui, &settings),
            Tab::Tracker => self.tracker(ui, &mut settings, &facts.tracker),
            Tab::Application => self.application(ui, &mut settings),
        }
        if settings != before {
            self.apply(&ctx, settings, &before);
        }
    }

    /// Reporte seulement ce que cette page modifie : la carte a pu changer le reste.
    fn apply(&self, ctx: &egui::Context, settings: Settings, before: &Settings) {
        let reload = settings.mode != before.mode
            || settings.lang != before.lang
            || settings.token() != before.token();
        {
            let mut state = self.shared.lock();
            if !settings.read_exits {
                state.exits = None;
                state.exit_scan = ExitScan::Off;
                state.clock_scan = None;
                state.raid_end = None;
            }
            // Ce mode n'a pas encore de profil : le setup s'ouvre.
            if settings.mode != before.mode && state.importing[rank(settings.mode)] {
                state.page = Page::Quests;
            }
            let current = &mut state.settings;
            current.mode = settings.mode;
            current.lang = settings.lang;
            current.token_pvp = settings.token_pvp;
            current.token_pve = settings.token_pve;
            current.open_on_raid = settings.open_on_raid;
            current.close_after_raid = settings.close_after_raid;
            current.game_dir = settings.game_dir;
            current.track = settings.track;
            current.raid_report = settings.raid_report;
            current.quest_news = settings.quest_news;
            current.pace_pvp = settings.pace_pvp;
            current.pace_pve = settings.pace_pve;
            current.follow = settings.follow;
            current.clean_shots = settings.clean_shots;
            current.read_exits = settings.read_exits;
            current.read_end = settings.read_end;
            current.read_hideout = settings.read_hideout;
            current.auto_quests = settings.auto_quests;
            current.check_updates = settings.check_updates;
            current.labels = settings.labels;
            current.quest_labels = settings.quest_labels;
            current.exit_names = settings.exit_names;
            current.far_names = settings.far_names;
            current.locked_opacity = settings.locked_opacity;
            current.click_through = settings.click_through;
            current.always_on_top = settings.always_on_top;
            current.prices = settings.prices;
        }
        if settings.always_on_top != before.always_on_top {
            let level = if settings.always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            ctx.send_viewport_cmd_to(
                crate::overlay::map_id(),
                ViewportCommand::WindowLevel(level),
            );
        }
        if reload {
            self.shared.send(Command::Configure);
        }
        wake(ctx);
    }

    fn follow(&mut self, ui: &mut egui::Ui, settings: &mut Settings, facts: &Facts) {
        let lang = settings.lang;
        toggle(
            ui,
            &mut settings.auto_quests,
            tr(
                lang,
                "Suivi automatique des quêtes",
                "Automatic quest tracking",
            ),
            tr(
                lang,
                "Quêtes prises, rendues ou échouées, étapes terminées et lieux visités, d'après les \
                 journaux du jeu, ses notifications à l'écran et la position. En cas de doute, rien \
                 n'est validé : le résumé de fin de partie le signale.",
                "Quests taken, completed or failed, steps done and places visited, from the game's \
                 logs, its on-screen notifications and the position. If in doubt, nothing is \
                 completed: the end of raid summary tells.",
            ),
        );
        if settings.auto_quests {
            self.trial(ui, lang, facts.trial);
        }
        toggle(
            ui,
            &mut settings.quest_news,
            tr(
                lang,
                "Résumé des quêtes hors partie",
                "Quest summary out of raid",
            ),
            tr(
                lang,
                "Afficher quelques secondes par-dessus le jeu chaque quête prise, rendue ou \
                 échouée.",
                "Show each quest taken, completed or failed over the game for a few seconds.",
            ),
        );
        toggle(
            ui,
            &mut settings.raid_report,
            tr(lang, "Résumé de fin de partie", "End of raid summary"),
            tr(
                lang,
                "Afficher dans le tableau de bord ce qui a été fait, avec de quoi le corriger.",
                "Show in the dashboard what was done, with a way to correct it.",
            ),
        );
        toggle(
            ui,
            &mut settings.read_end,
            tr(lang, "Écrans de fin de partie", "End of raid screens"),
            tr(
                lang,
                "Lire à l'écran l'issue, les éliminations et les statistiques affichées par le jeu, \
                 pour valider ce qui attendait l'extraction, et pour l'historique des parties.",
                "Read on screen the outcome, kills and statistics shown by the game, to \
                 complete what was waiting for the extraction, and for the raid history.",
            ),
        );
        toggle(
            ui,
            &mut settings.read_hideout,
            tr(lang, "Niveaux de la planque", "Hideout levels"),
            tr(
                lang,
                "Lire à l'écran le niveau des constructions quand la planque est ouverte dans le \
                 jeu.",
                "Read station levels on screen when the hideout is open in the game.",
            ),
        );
        toggle(
            ui,
            &mut settings.read_exits,
            tr(
                lang,
                "Extractions et temps restant",
                "Extracts and time left",
            ),
            tr(
                lang,
                "Lire à l'écran la liste affichée en haut à droite en début de partie, et ne garder \
                 que celles-là sur la carte. Le temps restant est affiché en haut à droite.",
                "Read on screen the list shown at the top right when the raid starts, and only keep \
                 those on the map. The time left is shown at the top right.",
            ),
        );
        toggle(
            ui,
            &mut settings.track,
            tr(lang, "Position du joueur", "Player position"),
            tr(
                lang,
                "Lue dans le nom de chaque capture d'écran faite par le jeu.",
                "Read from the name of each screenshot taken by the game.",
            ),
        );
        if !settings.track {
            return;
        }
        toggle(
            ui,
            &mut settings.follow,
            tr(
                lang,
                "Centrer la carte sur le joueur",
                "Center the map on the player",
            ),
            tr(lang, "À chaque nouvelle position.", "On each new position."),
        );
        toggle(
            ui,
            &mut settings.clean_shots,
            tr(lang, "Nettoyer les captures", "Clean up screenshots"),
            tr(
                lang,
                "Placer chaque capture dans la corbeille une fois lue.",
                "Move each screenshot to the recycle bin once read.",
            ),
        );
    }

    /// Cette lecture tourne pendant la partie : de quoi savoir si le PC suit.
    fn trial(&self, ui: &mut egui::Ui, lang: Lang, trial: Trial) {
        let title = tr(
            lang,
            "Essai de lecture sur ce PC",
            "Reading test on this PC",
        );
        let time = |time: std::time::Duration| format!("{} ms", time.as_millis().max(1));
        let (text, color) = match trial {
            Trial::Off => {
                let text = tr(
                    lang,
                    "Mesurer le temps d'une lecture. À faire jeu lancé, pour un résultat fidèle.",
                    "Measure how long a reading takes. Best done with the game running.",
                );
                (text.to_owned(), MUTED)
            }
            Trial::Running => (tr(lang, "Essai en cours…", "Testing…").to_owned(), MUTED),
            Trial::Done(t) if t <= SLOW => {
                let text = tr(
                    lang,
                    "par lecture : ce PC convient.",
                    "per reading: this PC is fine.",
                );
                (format!("{} {text}", time(t)), GREEN)
            }
            Trial::Done(t) => {
                let text = tr(
                    lang,
                    "par lecture : des ralentissements sont possibles en jeu.",
                    "per reading: the game may slow down.",
                );
                (format!("{} {text}", time(t)), GOLD)
            }
            Trial::Failed => (
                tr(
                    lang,
                    "Lecture impossible sur ce PC.",
                    "Reading does not work on this PC.",
                )
                .to_owned(),
                GOLD,
            ),
        };
        row(ui, title, &text, color, |ui| {
            let button = egui::Button::new(tr(lang, "Tester", "Test"));
            if ui.add_enabled(trial != Trial::Running, button).clicked() {
                self.shared.lock().trial = Trial::Running;
            }
        });
    }

    /// Vitesse du personnage, pour estimer les temps de trajet.
    fn travel(&self, ui: &mut egui::Ui, settings: &mut Settings) {
        let lang = settings.lang;
        let measure = self.shared.lock().measure.clone();
        let (walk, run) = (settings.pace().walk_speed(), settings.pace().run_speed());
        let (text, color) = if !settings.track {
            let text = tr(
                lang,
                "Activer d'abord « Position du joueur », dans « Suivi automatique ».",
                "First turn on “Player position” in “Automatic tracking”.",
            );
            (text.to_owned(), GOLD)
        } else if let Some(measure) = &measure {
            measure_text(lang, measure)
        } else if walk.is_none() && run.is_none() {
            let text = tr(
                lang,
                "Pas encore mesurée. En partie, sur terrain plat et en ligne droite : une capture \
                 du jeu au départ, une à l'arrivée, d'abord en marchant, puis en courant.",
                "Not measured yet. In a raid, on flat ground and in a straight line: one game \
                 screenshot at the start, one at the end, first walking, then running.",
            );
            (text.to_owned(), MUTED)
        } else {
            let speed = |s: Option<f64>| s.map_or("?".to_owned(), |s| speed_text(lang, s));
            let (first, second) = (tr(lang, "Marche", "Walk"), tr(lang, "course", "run"));
            let again = tr(
                lang,
                "À refaire si le poids porté change beaucoup.",
                "Measure again if the carried weight changes a lot.",
            );
            let text = format!("{first} {}, {second} {}. {again}", speed(walk), speed(run));
            (text, GREEN)
        };
        let title = tr(lang, "Vitesse du personnage", "Character speed");
        row(ui, title, &text, color, |ui| {
            let busy = measure.as_ref().is_some_and(|m| !m.over);
            let button = egui::Button::new(if busy {
                tr(lang, "Annuler", "Cancel")
            } else {
                tr(lang, "Mesurer", "Measure")
            });
            if ui.add_enabled(settings.track, button).clicked() {
                self.shared.lock().measure = (!busy).then(Measure::default);
                wake(ui.ctx());
            }
        });
        let sprint = settings.pace().sprint();
        let pace = settings.pace_mut();
        let title = tr(lang, "Force", "Strength");
        let about = tr(
            lang,
            "Niveau de la compétence au moment de la mesure, puis à tenir à jour : 0,4 % de vitesse \
             par niveau. 51 pour le niveau élite.",
            "Skill level when measuring, then to keep up to date: 0.4% speed per level. 51 for \
             elite.",
        );
        row(ui, title, about, MUTED, |ui| {
            if let Some(level) = stepper(ui, pace.strength, 0..=ELITE) {
                pace.strength = level;
            }
        });
        let title = tr(lang, "Endurance", "Endurance");
        let about = match lang {
            Lang::Fr => format!("Environ {sprint:.0} s de course d'affilée, sans surcharge."),
            Lang::En => format!("About {sprint:.0} s of running in a row, if not overweight."),
        };
        row(ui, title, &about, MUTED, |ui| {
            if let Some(level) = stepper(ui, pace.endurance, 0..=ELITE) {
                pace.endurance = level;
            }
        });
        let title = tr(lang, "Marge pour les détours", "Margin for detours");
        let about = tr(
            lang,
            "Les distances sont à vol d'oiseau : ce qu'il faut leur ajouter.",
            "Distances are as the crow flies: how much to add.",
        );
        row(ui, title, about, MUTED, |ui| {
            let percent = |v: f32| format!("{:.0} %", v * 100.0);
            slider(ui, &mut pace.detour, 0.0..=1.0, 200.0, percent);
        });
    }

    /// Version de l'outil et mise à jour.
    fn application(&mut self, ui: &mut egui::Ui, settings: &mut Settings) {
        let lang = settings.lang;
        let (update, raid) = {
            let state = self.shared.lock();
            (state.update.clone(), state.raid.is_some())
        };
        let title = format!("Version {VERSION}");
        let new = |release: &Release| {
            let text = tr(lang, "Version disponible :", "Version available:");
            format!("{text} {}", release.version)
        };
        let (text, color) = match &update {
            _ if repo().is_none() => (
                tr(
                    lang,
                    "Mises à jour pas encore ouvertes pour cette version.",
                    "Updates are not open yet for this version.",
                )
                .to_owned(),
                MUTED,
            ),
            Update::Unknown => (String::new(), MUTED),
            Update::Checking => (tr(lang, "Recherche…", "Searching…").to_owned(), MUTED),
            Update::Current => (tr(lang, "À jour.", "Up to date.").to_owned(), GREEN),
            Update::Available(release) => (new(release), GOLD),
            Update::Downloading(share) => {
                let text = tr(lang, "Téléchargement :", "Downloading:");
                (format!("{text} {:.0} %", share * 100.0), GOLD)
            }
            Update::Failed(error, _) => (error.clone(), theme::RED),
        };
        let ask = |ask| self.shared.lock().update_ask = Some(ask);
        row(ui, &title, &text, color, |ui| match &update {
            _ if repo().is_none() => {}
            Update::Available(release) | Update::Failed(_, Some(release)) => {
                let label = primary(tr(lang, "Installer et relancer", "Install and restart"));
                let hint = tr(lang, "Indisponible pendant une partie", "Not during a raid");
                let button = ui.add_enabled(!raid, label).on_disabled_hover_text(hint);
                if button.clicked() {
                    ask(Ask::Install);
                }
                if raid {
                    end_raid(ui, &self.shared, lang);
                }
                let page = tr(lang, "Voir la page", "View the page");
                ui.hyperlink_to(page, &release.page);
            }
            Update::Downloading(share) => {
                const PARTS: usize = 20;
                let (bar, _) = ui.allocate_exact_size(Vec2::new(200.0, 12.0), Sense::hover());
                let full = (share * PARTS as f32) as usize;
                let mark = |i| if i < full { Mark::Done } else { Mark::Todo };
                let parts: Vec<_> = (0..PARTS).map(mark).collect();
                theme::segments(ui.painter(), bar, &parts);
            }
            _ => {
                let button = egui::Button::new(tr(lang, "Vérifier", "Check"));
                let idle = !matches!(update, Update::Checking);
                if ui.add_enabled(idle, button).clicked() {
                    ask(Ask::Check);
                }
            }
        });
        if self.network {
            let title = tr(
                lang,
                "Lancé depuis un dossier réseau",
                "Run from a network folder",
            );
            let about = tr(
                lang,
                "Windows ou l'antivirus peuvent y bloquer la relance après une mise à jour. \
                 Copier le programme sur ce PC est plus sûr.",
                "Windows or the antivirus may block the restart after an update there. Copying \
                 the program to this PC is safer.",
            );
            row(ui, title, about, GOLD, |_| {});
        }
        toggle(
            ui,
            &mut settings.check_updates,
            tr(lang, "Chercher les mises à jour", "Look for updates"),
            tr(
                lang,
                "Au lancement, puis toutes les 6 heures. Rien n'est installé sans un clic.",
                "At startup, then every 6 hours. Nothing is installed without a click.",
            ),
        );
        let title = tr(lang, "Nouveautés", "What's new");
        let about = tr(
            lang,
            "Ce que les dernières versions ont changé.",
            "What the latest versions changed.",
        );
        row(ui, title, about, MUTED, |ui| {
            if ui.button(tr(lang, "Voir", "View")).clicked() {
                self.patch_notes.open_all();
                self.shared.lock().page = Page::Quests;
            }
        });
        self.report(ui, lang);
        if let Update::Available(release) | Update::Failed(_, Some(release)) = &update
            && !release.notes.is_empty()
        {
            ui.add_space(18.0);
            let text = format!(
                "{} {}",
                tr(lang, "Nouveautés", "What's new"),
                release.version
            );
            ui.label(theme::title(text, 17.0));
            ui.add_space(6.0);
            let notes = RichText::new(&release.notes).color(BONE);
            ui.add(egui::Label::new(notes).wrap());
        }
    }

    /// Rapport de fonctionnement, à envoyer soi-même.
    fn report(&self, ui: &mut egui::Ui, lang: Lang) {
        let made = self.shared.lock().bundle.clone();
        let color = match &made {
            Bundle::Done(_) => GREEN,
            Bundle::Failed(_) => theme::RED,
            _ => MUTED,
        };
        let title = tr(lang, "Rapport", "Report");
        row(ui, title, &bundle::about(lang, &made), color, |ui| {
            let idle = made != Bundle::Running;
            let button = egui::Button::new(tr(lang, "Créer le rapport", "Create the report"));
            if ui.add_enabled(idle, button).clicked() {
                let size = ui.ctx().input(|i| i.viewport().monitor_size);
                let size = size.map_or("?".to_owned(), |s| format!("{:.0} × {:.0}", s.x, s.y));
                let scale = ui.ctx().pixels_per_point();
                let screen = format!("{size} points, échelle {scale}");
                let ctx = ui.ctx().clone();
                bundle::start(&self.shared, screen, move || wake(&ctx));
            }
            if let Bundle::Done(path) = &made
                && ui
                    .button(tr(lang, "Ouvrir le dossier", "Open the folder"))
                    .clicked()
            {
                platform::reveal(path);
            }
        });
    }

    /// Fenêtre de prix par-dessus le jeu.
    fn prices(&mut self, ui: &mut egui::Ui, settings: &mut Settings) {
        let lang = settings.lang;
        toggle(
            ui,
            &mut settings.prices,
            tr(lang, "Prix des objets", "Item prices"),
            tr(
                lang,
                "Inspecter un objet dans le jeu affiche son prix : meilleur marchand, marché, prix \
                 par case. Son nom est lu à l'écran, seulement quand le jeu est au premier plan.",
                "Inspecting an item in the game shows its price: best trader, flea market, price \
                 per slot. Its name is read on screen, only while the game is in front.",
            ),
        );
        if !settings.prices {
            return;
        }
        self.key_row(
            ui,
            lang,
            Action::Prices,
            tr(
                lang,
                "Cacher ou remontrer les prix",
                "Hide or show the prices",
            ),
            tr(
                lang,
                "Sans désactiver l'option. Cachés, l'écran n'est plus lu.",
                "Without turning the option off. While hidden, the screen is not read.",
            ),
            &settings.hotkey_prices,
        );
        if let Some(error) = &self.hotkey_error {
            ui.colored_label(theme::RED, error);
        }
        let title = tr(lang, "Place de la fenêtre", "Window position");
        let about = tr(
            lang,
            "Se déplace en la faisant glisser. Ne pas la poser sur le nom de l'objet inspecté : il \
             ne serait plus lisible.",
            "Drag it to move it. Do not leave it over the name of the inspected item: it could no \
             longer be read.",
        );
        row(ui, title, about, MUTED, |ui| {
            let moved = settings.price_position.is_some();
            let button = egui::Button::new(tr(lang, "Replacer", "Reset"));
            if ui.add_enabled(moved, button).clicked() {
                let mut state = self.shared.lock();
                state.settings.price_position = None;
                // Rouverte à sa place d'origine.
                state.prices.close();
            }
        });
    }

    fn key_row(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        action: Action,
        title: &str,
        about: &str,
        name: &str,
    ) {
        let press = tr(lang, "Appuyer sur une touche…", "Press a key…");
        row(ui, title, about, MUTED, |ui| {
            let listening = self.listening == Some(action);
            let text = if listening { press } else { name };
            if key(ui, text, listening, Sense::click()).clicked() {
                self.listening = Some(action);
            }
        });
    }

    fn keys(&mut self, ui: &mut egui::Ui, settings: &Settings) {
        let lang = settings.lang;
        for (action, title, about, name) in [
            (
                Action::Toggle,
                tr(lang, "Afficher ou masquer la carte", "Show or hide the map"),
                tr(
                    lang,
                    "Fonctionne aussi en partie.",
                    "Also works during a raid.",
                ),
                &settings.hotkey_toggle,
            ),
            (
                Action::Lock,
                tr(lang, "Verrouiller ou déverrouiller", "Lock or unlock"),
                tr(
                    lang,
                    "Fige la fenêtre de la carte et masque sa barre.",
                    "Freezes the map window and hides its bar.",
                ),
                &settings.hotkey_lock,
            ),
        ] {
            self.key_row(ui, lang, action, title, about, name);
        }
        if let Some(error) = &self.hotkey_error {
            ui.colored_label(theme::RED, error);
        }
        ui.add_space(18.0);
        ui.label(theme::title(tr(lang, "Sur la carte", "On the map"), 17.0));
        ui.add_space(8.0);
        let help: [(&[&str], &str); 6] = [
            (&[tr(lang, "Molette", "Wheel")], tr(lang, "Zoomer", "Zoom")),
            (
                &[tr(lang, "Clic gauche", "Left click")],
                tr(lang, "Glisser pour déplacer", "Drag to move"),
            ),
            (
                &[
                    tr(lang, "Page préc.", "Page Up"),
                    tr(lang, "Page suiv.", "Page Down"),
                ],
                tr(lang, "Changer d'étage", "Change floor"),
            ),
            (&["Q"], tr(lang, "Liste des quêtes", "Quest list")),
            (
                &[tr(lang, "Échap", "Esc")],
                tr(
                    lang,
                    "Fermer l'image ou la fiche",
                    "Close the image or the quest",
                ),
            ),
            (
                &["O", "O"],
                tr(
                    lang,
                    "Dans le jeu : afficher les extractions",
                    "In the game: show the extracts",
                ),
            ),
        ];
        egui::Grid::new("help")
            .num_columns(2)
            .min_col_width(ui.available_width().min(760.0) / 2.0 - 12.0)
            .spacing([24.0, 16.0])
            .show(ui, |ui| {
                for pair in help.chunks(2) {
                    for (keys, text) in pair {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                for (i, name) in keys.iter().enumerate() {
                                    if i > 0 && keys[0] != *name {
                                        let or = tr(lang, "ou", "or");
                                        ui.label(RichText::new(or).color(MUTED));
                                    }
                                    key(ui, name, false, Sense::hover());
                                }
                            });
                            ui.label(RichText::new(*text).color(MUTED));
                        });
                    }
                    ui.end_row();
                }
            });
    }

    fn tracker(&mut self, ui: &mut egui::Ui, settings: &mut Settings, status: &TrackerStatus) {
        let lang = settings.lang;
        let text = tr(
            lang,
            "Facultatif : la progression est tenue dans l'outil. Un token permet de la recopier \
             sur le site, qui aide aussi à vérifier la lecture de l'écran.",
            "Optional: progress is kept in the tool. A token copies it to the site, which \
             also helps to check the screen reading.",
        );
        ui.add(egui::Label::new(RichText::new(text).color(BONE)).wrap());
        ui.add_space(6.0);
        let title = format!("Token {}", mode_name(settings.mode));
        let about = tr(
            lang,
            "À créer dans les réglages de tarkovtracker.org : lecture (GP) pour l'import, écriture \
             (WP) pour recopier les changements.",
            "Create it in the tarkovtracker.org settings: read (GP) for the import, write (WP) to \
             copy the changes.",
        );
        row(ui, &title, about, MUTED, |ui| {
            let changed = self.draft.trim() != settings.token();
            let save = ui.add_enabled(changed, primary(tr(lang, "Enregistrer", "Save")));
            let field = egui::TextEdit::singleline(&mut self.draft)
                .password(true)
                .hint_text(match settings.mode {
                    GameMode::Regular => "PVP_…",
                    GameMode::Pve => "PVE_…",
                })
                .margin(egui::Margin::symmetric(8, 5))
                .desired_width(200.0);
            let field = ui.add(field);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (save.clicked() || enter) && changed {
                let token = self.draft.trim().to_owned();
                match settings.mode {
                    GameMode::Regular => settings.token_pvp = token,
                    GameMode::Pve => settings.token_pve = token,
                }
            }
        });
        let title = tr(lang, "Connexion", "Connection");
        let (text, color) = match status {
            TrackerStatus::Off => (tr(lang, "Aucun token.", "No token.").to_owned(), MUTED),
            TrackerStatus::Connecting => (
                tr(lang, "Connexion en cours…", "Connecting…").to_owned(),
                MUTED,
            ),
            TrackerStatus::Connected { name, can_write } => {
                let rights = if *can_write {
                    tr(lang, "lecture et écriture", "read and write")
                } else {
                    tr(lang, "lecture seule", "read only")
                };
                let name = name.as_deref().unwrap_or("");
                let label = tr(lang, "Connecté :", "Connected:");
                (format!("{label} {name} ({rights})"), GREEN)
            }
            TrackerStatus::Failed(error) => (error.clone(), GOLD),
        };
        let failed = matches!(status, TrackerStatus::Failed(_));
        row(ui, title, &text, color, |ui| {
            if failed && ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                self.shared.send(Command::Connect);
            }
        });
    }
}

/// La partie est finie, mais les journaux ne l'ont pas dit.
pub fn end_raid(ui: &mut egui::Ui, shared: &Shared, lang: Lang) {
    let hint = tr(
        lang,
        "Une partie semble en cours d'après les journaux du jeu. Si elle est finie, le dire ici.",
        "The game logs say a raid is running. If it is over, say so here.",
    );
    let text = tr(lang, "Partie terminée", "Raid is over");
    if ui.button(text).on_hover_text(hint).clicked() {
        shared.lock().leave_raid();
        wake(ui.ctx());
    }
}

fn game(ui: &mut egui::Ui, settings: &mut Settings, facts: &Facts) {
    let lang = settings.lang;
    let title = tr(lang, "Mode de jeu", "Game mode");
    let mut about = tr(
        lang,
        "Chaque mode a sa progression, ses boss et ses quêtes.",
        "Each mode has its own progress, bosses and quests.",
    )
    .to_owned();
    let mut color = MUTED;
    if let Some(mode) = facts.game_mode.filter(|mode| *mode != settings.mode) {
        let text = tr(lang, "Le jeu est en mode", "The game is in mode");
        about = format!("{text} {}.", mode_name(mode));
        color = GOLD;
    }
    row(ui, title, &about, color, |ui| {
        let modes = [GameMode::Regular, GameMode::Pve].map(|m| (m, mode_name(m)));
        choice(ui, &mut settings.mode, &modes);
    });
    let title = tr(lang, "Langue", "Language");
    let about = tr(
        lang,
        "Interface, quêtes et objets.",
        "Interface, quests and items.",
    );
    row(ui, title, about, MUTED, |ui| {
        let languages = [(Lang::Fr, "Français"), (Lang::En, "English")];
        choice(ui, &mut settings.lang, &languages);
    });
    let title = tr(lang, "Journaux du jeu", "Game logs");
    let (about, color) = match facts.journal {
        Some(true) => (
            tr(
                lang,
                "Trouvés. Ils donnent le lieu de la partie et l'état des quêtes.",
                "Found. They give the raid's location and the quests' state.",
            ),
            GREEN,
        ),
        Some(false) => (
            tr(
                lang,
                "Introuvables : indiquer le dossier du jeu.",
                "Not found: set the game folder.",
            ),
            GOLD,
        ),
        None => (tr(lang, "Recherche en cours…", "Searching…"), MUTED),
    };
    row(ui, title, about, color, |ui| {
        if facts.journal == Some(false) || !settings.game_dir.is_empty() {
            let field = egui::TextEdit::singleline(&mut settings.game_dir)
                .hint_text(r"C:\Battlestate Games\EFT")
                .margin(egui::Margin::symmetric(8, 5))
                .desired_width(280.0);
            ui.add(field);
        }
    });
    let title = tr(lang, "Données du jeu", "Game data");
    let (about, color) = match (&facts.data_error, facts.stale) {
        (Some(error), _) => (error.as_str(), GOLD),
        (_, true) => (
            tr(
                lang,
                "Hors ligne : données en cache.",
                "Offline: cached data.",
            ),
            GOLD,
        ),
        _ => (
            tr(
                lang,
                "À jour, d'après tarkov.dev.",
                "Up to date, from tarkov.dev.",
            ),
            GREEN,
        ),
    };
    row(ui, title, about, color, |_| {});
}

pub fn speed_text(lang: Lang, speed: f64) -> String {
    let text = format!("{speed:.1} m/s");
    match lang {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    }
}

/// Où en est la mesure de la vitesse, et quoi faire ensuite.
pub fn measure_text(lang: Lang, measure: &Measure) -> (String, Color32) {
    let next = match (measure.running, measure.started()) {
        (false, false) => tr(
            lang,
            "Marche : faire une capture du jeu au départ d'une ligne droite.",
            "Walking: take a game screenshot at the start of a straight line.",
        ),
        (false, true) => tr(
            lang,
            "Marcher droit, à pleine vitesse, puis faire une capture après 30 m au moins.",
            "Walk straight at full speed, then take a screenshot after at least 30 m.",
        ),
        (true, false) => tr(
            lang,
            "Course : reprendre son souffle, puis faire une capture au moment de s'élancer.",
            "Running: catch your breath, then take a screenshot as you start.",
        ),
        (true, true) => tr(
            lang,
            "Courir droit, puis faire une capture avant d'être à bout de souffle.",
            "Run straight, then take a screenshot before running out of breath.",
        ),
    };
    match measure.last {
        Some(Ok(speed)) if measure.over => {
            let text = tr(lang, "Mesure terminée. Course :", "Measured. Running:");
            (format!("{text} {}", speed_text(lang, speed)), GREEN)
        }
        Some(Ok(speed)) => {
            let text = tr(lang, "Marche :", "Walking:");
            let speed = speed_text(lang, speed);
            (format!("{text} {speed}. {next}"), GREEN)
        }
        Some(Err(error)) => {
            let text = match error {
                PaceError::Short => tr(lang, "Trajet trop court.", "Too short."),
                PaceError::Long => tr(
                    lang,
                    "Course trop longue, le souffle a pu manquer.",
                    "Run too long, stamina may have run out.",
                ),
                PaceError::Odd => tr(
                    lang,
                    "Vitesse invraisemblable : arrêt ou détour en route ?",
                    "Unlikely speed: a stop or a detour on the way?",
                ),
            };
            (format!("{text} {next}"), GOLD)
        }
        None => (next.to_owned(), GOLD),
    }
}

fn map(ui: &mut egui::Ui, settings: &mut Settings) {
    let lang = settings.lang;
    toggle(
        ui,
        &mut settings.open_on_raid,
        tr(
            lang,
            "Ouvrir au chargement d'une partie",
            "Open when a raid loads",
        ),
        tr(
            lang,
            "La carte du lieu s'affiche dès l'écran de chargement.",
            "The map of the location shows from the loading screen.",
        ),
    );
    toggle(
        ui,
        &mut settings.close_after_raid,
        tr(
            lang,
            "Fermer à la fin de la partie",
            "Close when the raid ends",
        ),
        "",
    );
    toggle(
        ui,
        &mut settings.always_on_top,
        tr(lang, "Toujours au-dessus", "Always on top"),
        tr(
            lang,
            "Garder la fenêtre de la carte devant les autres fenêtres.",
            "Keep the map window above other windows.",
        ),
    );
    let title = tr(lang, "Noms des lieux", "Place names");
    toggle(ui, &mut settings.labels, title, "");
    let title = tr(lang, "Noms des objectifs", "Objective names");
    toggle(ui, &mut settings.quest_labels, title, "");
    let title = tr(lang, "Noms des sorties", "Exit names");
    row(ui, title, "", MUTED, |ui| {
        let names = [
            (Names::Icon, tr(lang, "Aucun", "None")),
            (Names::Short, tr(lang, "Courts", "Short")),
            (Names::Full, tr(lang, "Complets", "Full")),
        ];
        choice(ui, &mut settings.exit_names, &names);
    });
    let title = tr(lang, "Sorties hors de la vue", "Exits out of view");
    let about = tr(
        lang,
        "Repères au bord de la carte. La distance vient de la dernière position connue.",
        "Marks on the edge of the map. The distance comes from the last known position.",
    );
    row(ui, title, about, MUTED, |ui| {
        let names = [
            (Names::Icon, tr(lang, "Distance", "Distance")),
            (Names::Short, tr(lang, "+ nom court", "+ short name")),
            (Names::Full, tr(lang, "+ nom", "+ name")),
        ];
        choice(ui, &mut settings.far_names, &names);
    });
    let percent = |value: f32| format!("{:.0} %", value * 100.0);
    let text = tr(
        lang,
        "Verrouillée, la carte ne reçoit plus aucun clic, pas même sur le cadenas. Pour \
         déverrouiller :",
        "When locked, the map receives no click, not even on the padlock. To unlock:",
    );
    toggle(
        ui,
        &mut settings.click_through,
        tr(lang, "Laisser passer la souris", "Let the mouse through"),
        &format!("{text} {}.", settings.hotkey_lock),
    );
    if settings.click_through {
        let title = tr(lang, "Opacité une fois verrouillée", "Opacity once locked");
        row(ui, title, "", MUTED, |ui| {
            slider(ui, &mut settings.locked_opacity, 0.1..=1.0, 200.0, percent);
        });
    }
    let title = tr(lang, "Place de la fenêtre", "Window position");
    let about = tr(
        lang,
        "Ramener la carte à l'écran, à sa taille d'origine.",
        "Bring the map back on screen, at its original size.",
    );
    row(ui, title, about, MUTED, |ui| {
        if ui.button(tr(lang, "Replacer", "Reset")).clicked() {
            let position = ViewportCommand::OuterPosition(DEFAULT_POSITION.into());
            ui.ctx().send_viewport_cmd_to(map_id(), position);
            let size = ViewportCommand::InnerSize(DEFAULT_SIZE.into());
            ui.ctx().send_viewport_cmd_to(map_id(), size);
        }
    });
}

/// Réglage : nom et explication à gauche, commande à droite, filet dessous.
fn row(
    ui: &mut egui::Ui,
    title: &str,
    about: &str,
    color: Color32,
    control: impl FnOnce(&mut egui::Ui),
) {
    let width = ui.available_width();
    let left = (width * 0.58).min(width - 220.0);
    ui.add_space(9.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(title).size(15.5).color(BRIGHT));
            if !about.is_empty() {
                let text = RichText::new(about).size(13.0).color(color);
                ui.add(egui::Label::new(text).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(9.0);
    let bottom = ui.cursor().top();
    let line = Stroke::new(1.0, EDGE.gamma_multiply(0.6));
    let x = ui.cursor().left()..=ui.cursor().left() + width;
    ui.painter().hline(x, bottom, line);
}

/// Réglage à cocher : toute la ligne est cliquable.
fn toggle(ui: &mut egui::Ui, on: &mut bool, title: &str, about: &str) {
    let top = ui.cursor().min;
    let width = ui.available_width();
    let back = ui.painter().add(egui::Shape::Noop);
    let mut place = egui::Rect::NOTHING;
    row(ui, title, about, MUTED, |ui| {
        (place, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    });
    let area = egui::Rect::from_min_max(top, egui::Pos2::new(top.x + width, ui.cursor().top()));
    let id = ui.scope_id().with(("toggle", title));
    let response = ui.interact(area, id, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *on = !*on;
        ui.ctx().request_repaint();
    }
    if response.hovered() {
        let fill = egui::Shape::rect_filled(area.expand2(Vec2::new(10.0, 0.0)), 0.0, theme::PANEL);
        ui.painter().set(back, fill);
    }
    paint_check(ui.painter(), place, *on, response.hovered());
}
