//! Dernière étape du setup : ce qui sera enregistré, à corriger au besoin.

use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{self, Align2, RichText, Sense, Vec2};
use tmo_core::{
    Dataset, Import, Lang, MAX_LEVEL, Profile, Progress, QuestEvent, QuestState, Rules,
    ScreenImport, TraderRecord, date, import, now,
};

use crate::dashboard::signed;
use crate::dossier::portrait;
use crate::quest_card::{paint_trader, reason_text};
use crate::setup::{Method, Setup, figures, game_folder, panel, title};
use crate::state::{Page, Shared, rank};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, GOLD, GREEN, MUTED};
use crate::tiles::Tiles;
use crate::widgets::{check, choice, roman, stepper};

/// Au-delà, une liste serait illisible.
const MAX_NAMES: usize = 60;

/// Import des journaux et du site, recalculé seulement quand ses sources changent.
#[derive(Clone)]
pub struct Preview {
    profile: Arc<Profile>,
    site: Option<Arc<Progress>>,
    events: usize,
    choices: (bool, Option<String>),
    data: Arc<Dataset>,
    result: Arc<Import>,
}

/// Ce que donne la méthode choisie, avant les corrections à la main.
enum Outcome {
    Screen(Box<ScreenImport>),
    Files(Arc<Import>),
    Blank(Box<Profile>),
}

impl Outcome {
    fn profile(&self) -> &Profile {
        match self {
            Self::Screen(import) => &import.profile,
            Self::Files(import) => &import.profile,
            Self::Blank(profile) => profile,
        }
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

    fn outcome(&mut self, shared: &Shared) -> Option<(Arc<Dataset>, Outcome)> {
        let (data, profile, site, mut events, session) = {
            let state = shared.lock();
            (
                state.data.clone()?,
                state.profile().clone(),
                state.site.clone().filter(|_| self.site),
                match self.logs {
                    true => state.history[rank(state.settings.mode)].clone(),
                    false => Vec::new(),
                },
                state.session.clone(),
            )
        };
        let outcome = match self.method {
            Method::Blank => {
                let mut fresh = self.base(&profile);
                fresh.ready = true;
                fresh.seen = now();
                Outcome::Blank(Box::new(fresh))
            }
            Method::Screen => {
                let base = self.base(&profile);
                let import = session?.reading.apply(&base, &data.game, now());
                Outcome::Screen(Box::new(import))
            }
            Method::Logs | Method::Site => {
                // Les missions quotidiennes ne sont pas au catalogue.
                let known: HashSet<_> = data.game.quests.iter().map(|q| q.id.as_str()).collect();
                events.retain(|e| known.contains(e.id.as_str()));
                let same = |a: &Option<Arc<Progress>>| match (a, &site) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
                let choices = (self.trust, self.faction.clone());
                let fresh = |p: &Preview| {
                    Arc::ptr_eq(&p.profile, &profile)
                        && Arc::ptr_eq(&p.data, &data)
                        && same(&p.site)
                        && p.events == events.len()
                        && p.choices == choices
                };
                if !self.preview.as_ref().is_some_and(fresh) {
                    let base = self.base(&profile);
                    let quests = &data.game.quests;
                    let site_ref = site.as_deref();
                    let mut result = import(&base, site_ref, &events, self.trust, quests, now());
                    result.profile.estimate(&data.game);
                    self.preview = Some(Preview {
                        profile,
                        site,
                        events: events.len(),
                        choices,
                        data: data.clone(),
                        result: Arc::new(result),
                    });
                }
                Outcome::Files(self.preview.as_ref()?.result.clone())
            }
        };
        Some((data, outcome))
    }

    /// Profil à enregistrer, corrections comprises.
    fn corrected(&self, profile: &Profile, data: &Dataset) -> Profile {
        let mut profile = profile.clone();
        if let Some(level) = self.level.filter(|l| *l != profile.level) {
            profile.set_level(level, &data.game);
        }
        if self.faction.is_some() {
            profile.faction.clone_from(&self.faction);
        }
        profile
    }

    pub fn save(&mut self, shared: &Shared) {
        let Some((data, outcome)) = self.outcome(shared) else {
            return;
        };
        let mut profile = self.corrected(outcome.profile(), &data);
        let mode = shared.lock().settings.mode;
        if matches!(outcome, Outcome::Files(_)) {
            // Ce qui a été écarté ne doit pas revenir au prochain lancement.
            let state = shared.lock();
            let last = state.history[rank(mode)].iter().map(|e| e.at).max();
            profile.seen = profile.seen.max(last.unwrap_or(0));
        }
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
        let Some((data, outcome)) = self.outcome(shared) else {
            let error = shared.lock().data_error.clone();
            match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(tr(lang, "Chargement des quêtes…", "Loading quests…")),
            };
            return;
        };
        let profile = self.corrected(outcome.profile(), &data);
        self.identity(ui, lang, &profile);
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
            match &outcome {
                Outcome::Screen(import) => screen_lists(ui, shared, lang, &data, import),
                Outcome::Files(import) => self.file_lists(ui, lang, &data, import),
                Outcome::Blank(_) => {
                    let text = tr(
                        lang,
                        "Seul ce qui arrivera dans le jeu à partir de maintenant sera suivi.",
                        "Only what happens in the game from now on will be followed.",
                    );
                    ui.label(RichText::new(text).color(MUTED));
                }
            }
        });
        traders(ui, lang, &data, &profile, tiles);
        let journal = shared.lock().journal;
        panel(ui, |ui| {
            let name = tr(lang, "Suivi automatique", "Automatic tracking");
            ui.label(theme::title(name, 17.0));
            if journal == Some(false) {
                game_folder(ui, shared, lang);
                return;
            }
            let text = tr(
                lang,
                "Journaux du jeu trouvés : les quêtes prises, rendues ou échouées seront reportées.",
                "Game logs found: quests taken, completed or failed will be followed.",
            );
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

    fn file_lists(&mut self, ui: &mut egui::Ui, lang: Lang, data: &Dataset, import: &Import) {
        if import.deduced > 0 {
            let text = match lang {
                Lang::Fr => format!("dont {} déduites des prérequis", import.deduced),
                Lang::En => format!("including {} deduced from prerequisites", import.deduced),
            };
            ui.label(RichText::new(text).color(MUTED));
        }
        let rules = Rules::new(&data.game.quests, &import.profile, now());
        let reasons = |id: &String| {
            let quest = data.game.quest(id)?;
            let reasons = rules.reasons(quest);
            let reasons = reasons.iter().map(|r| reason_text(lang, &rules, r));
            let reasons: Vec<_> = reasons.collect();
            (!reasons.is_empty()).then(|| reasons.join(", "))
        };
        let quests = |ids: &[String]| -> Vec<String> {
            let line = |id| match reasons(id) {
                Some(why) => format!("{} · {why}", rules.name(id)),
                None => rules.name(id).to_owned(),
            };
            ids.iter().map(line).collect()
        };
        let text = tr(
            lang,
            "Disponibles pour le site, pas ici",
            "Available for the site, not here",
        );
        list(ui, text, MUTED, &quests(&import.only_site));
        let text = tr(
            lang,
            "Disponibles ici, pas pour le site",
            "Available here, not for the site",
        );
        list(ui, text, MUTED, &quests(&import.only_here));
        if import.doubtful.is_empty() {
            return;
        }
        let id = |e: &QuestEvent| e.id.clone();
        let doubtful: Vec<_> = import.doubtful.iter().map(id).collect();
        let text = tr(
            lang,
            "Journaux et site en désaccord",
            "Logs and site disagree",
        );
        list(ui, text, GOLD, &quests(&doubtful));
        let text = tr(
            lang,
            "Croire les journaux pour ces quêtes",
            "Trust the logs for these quests",
        );
        let hint = tr(
            lang,
            "Elles peuvent dater d'avant une remise à zéro de la progression.",
            "They may be older than a progress reset.",
        );
        check(ui, &mut self.trust, text).on_hover_text(hint);
    }
}

fn screen_lists(
    ui: &mut egui::Ui,
    shared: &Shared,
    lang: Lang,
    data: &Dataset,
    import: &ScreenImport,
) {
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
    let text = tr(
        lang,
        "À vérifier à la main, laissées telles quelles",
        "To check by hand, left as they are",
    );
    list(ui, text, GOLD, &quests(&import.doubtful));
    let text = tr(
        lang,
        "En cours dans le profil, pas vues dans l'onglet « Quêtes »",
        "In progress in the profile, not seen in the “Tasks” tab",
    );
    list(ui, text, GOLD, &quests(&import.missing));
    let text = tr(
        lang,
        "Acceptées, mais absentes du catalogue",
        "Accepted, but not in the catalogue",
    );
    list(ui, text, GOLD, &import.unknown);
    let accepted = shared.lock().session.as_ref().map(|s| s.reading.accepted());
    if accepted == Some(0) {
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
