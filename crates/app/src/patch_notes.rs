//! Nouveautés : pleine page au premier lancement d'une nouvelle version, et depuis les réglages.
//!
//! Les textes sont dans l'outil (`assets/patch_notes.json`) : lisibles sans réseau, dans les deux
//! langues. Chaque version qui change quelque chose pour le joueur y a son entrée.

use std::sync::LazyLock;

use eframe::egui::{self, Align2, Color32, Frame, Margin, RichText, Sense, Vec2};
use serde::Deserialize;
use tmo_core::{Lang, Version};

use crate::state::Shared;
use crate::text::tr;
use crate::theme::{self, BLACK, BONE, CYAN, EDGE, GOLD, GREEN, MUTED};
use crate::update::VERSION;
use crate::widgets::primary;

const WIDTH: f32 = 820.0;
/// Colonne des étiquettes.
const TAGS: f32 = 92.0;

static NOTES: LazyLock<Vec<Notes>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/patch_notes.json")).unwrap_or_default()
});

#[derive(Deserialize)]
struct Notes {
    version: String,
    fr: String,
    en: String,
    points: Vec<Point>,
}

#[derive(Deserialize)]
struct Point {
    kind: Change,
    /// Titre, puis une phrase ou deux.
    fr: [String; 2],
    en: [String; 2],
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Change {
    New,
    Better,
    Fixed,
}

impl Change {
    fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::New => tr(lang, "NOUVEAU", "NEW"),
            Self::Better => tr(lang, "AMÉLIORÉ", "IMPROVED"),
            Self::Fixed => tr(lang, "CORRIGÉ", "FIXED"),
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::New => GOLD,
            Self::Better => CYAN,
            Self::Fixed => GREEN,
        }
    }
}

/// Versions après `last`, la plus récente d'abord. Vide ou illisible : toutes.
fn since(last: &str) -> Vec<&'static Notes> {
    let last = Version::parse(last);
    let newer = |notes: &&Notes| {
        let version = Version::parse(&notes.version);
        last.is_none_or(|last| version.is_some_and(|version| version > last))
    };
    NOTES.iter().filter(newer).collect()
}

#[derive(Default)]
pub struct PatchNotes {
    shown: Vec<&'static Notes>,
}

impl PatchNotes {
    /// Ce qui a changé depuis la dernière version vue.
    pub fn new(shared: &Shared) -> Self {
        let mut state = shared.lock();
        let shown = since(&state.settings.last_version);
        if shown.is_empty() {
            VERSION.clone_into(&mut state.settings.last_version);
        }
        Self { shown }
    }

    pub fn is_open(&self) -> bool {
        !self.shown.is_empty()
    }

    pub fn open_all(&mut self) {
        self.shown = since("");
    }

    pub fn show(&mut self, ui: &mut egui::Ui, shared: &Shared) {
        let lang = shared.lock().settings.lang;
        let frame = Frame::new()
            .fill(BLACK)
            .inner_margin(Margin::symmetric(20, 0));
        let mut close = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let bar = egui::Panel::bottom("patch_notes").frame(frame);
        bar.exact_size(58.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let text = tr(lang, "Continuer", "Continue");
                let button = primary(text).min_size(Vec2::new(130.0, 34.0));
                close |= ui.add(button).clicked();
            });
        });
        let frame = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::symmetric(28, 0));
        frame.show(ui, |ui| {
            let area = egui::ScrollArea::vertical().id_salt("patch_notes");
            area.auto_shrink(false).show(ui, |ui| {
                let width = ui.available_width().min(WIDTH);
                let side = (ui.available_width() - width) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        self.page(ui, lang);
                    });
                });
            });
        });
        if close {
            self.shown.clear();
            VERSION.clone_into(&mut shared.lock().settings.last_version);
            ui.ctx().request_repaint();
        }
    }

    fn page(&self, ui: &mut egui::Ui, lang: Lang) {
        ui.add_space(26.0);
        ui.label(theme::title(tr(lang, "Nouveautés", "What's new"), 30.0));
        for (i, notes) in self.shown.iter().enumerate() {
            ui.add_space(if i == 0 { 14.0 } else { 26.0 });
            if i > 0 {
                let (line, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(line, 0.0, EDGE);
                ui.add_space(18.0);
            }
            ui.label(
                RichText::new(format!("Version {}", notes.version))
                    .size(13.5)
                    .color(MUTED),
            );
            let size = if i == 0 { 21.0 } else { 17.5 };
            ui.label(theme::title(tr(lang, &notes.fr, &notes.en), size));
            ui.add_space(12.0);
            for point in &notes.points {
                point.show(ui, lang);
            }
        }
        ui.add_space(28.0);
    }
}

impl Point {
    fn show(&self, ui: &mut egui::Ui, lang: Lang) {
        let [name, about] = match lang {
            Lang::Fr => &self.fr,
            Lang::En => &self.en,
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (place, _) = ui.allocate_exact_size(Vec2::new(TAGS, 20.0), Sense::hover());
            let text = self.kind.name(lang);
            let font = theme::heavy(11.5);
            let word = ui.painter().layout_no_wrap(text.to_owned(), font, BLACK);
            // Plus haute que celles de `widgets::tag` : l'accent d'une capitale en sortirait.
            let size = Vec2::new(word.size().x + 10.0, 19.0);
            let label = Align2::LEFT_CENTER.anchor_size(place.left_center(), size);
            ui.painter().rect_filled(label, 0.0, self.kind.color());
            let at = Align2::CENTER_CENTER.anchor_size(label.center(), word.size());
            ui.painter()
                .galley(at.min + Vec2::new(0.0, 1.0), word, BLACK);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(theme::title(name, 15.5));
                let about = RichText::new(about).size(14.5).color(BONE);
                ui.add(egui::Label::new(about).wrap());
            });
        });
        ui.add_space(12.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_its_notes() {
        assert_eq!(NOTES.first().map(|n| n.version.as_str()), Some(VERSION));
        let versions: Vec<_> = NOTES.iter().map(|n| Version::parse(&n.version)).collect();
        assert!(versions.iter().all(Option::is_some));
        assert!(versions.is_sorted_by(|a, b| a > b));
        for notes in NOTES.iter() {
            assert!(!notes.fr.is_empty() && !notes.en.is_empty() && !notes.points.is_empty());
            for point in &notes.points {
                let texts = point.fr.iter().chain(&point.en);
                assert!(texts.into_iter().all(|text| !text.is_empty()));
                // Un point se lit d'un coup d'œil.
                assert!(point.fr[1].chars().count() <= 160, "{}", point.fr[0]);
            }
        }
    }

    #[test]
    fn only_the_versions_skipped() {
        let versions = |last| -> Vec<&str> {
            let all = since(last).into_iter();
            all.map(|n| n.version.as_str()).collect()
        };
        assert!(versions(VERSION).is_empty() && versions("99.0.0").is_empty());
        // La 0.70.1 n'a pas d'entrée.
        assert!(versions("0.70.1").ends_with(&["0.70.2"]));
        assert!(versions("0.69.1").ends_with(&["0.70.2", "0.70.0"]));
        assert_eq!(versions("").len(), NOTES.len());
    }
}
