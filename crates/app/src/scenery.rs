//! Fond des pages : une image floutée et assombrie, d'après ce qui est affiché. Les affiches viennent
//! de tarkov.dev, à l'affichage ; sans elles, la couleur unie reste.

use eframe::egui::{self, Color32, Rect};

use crate::dashboard::Dashboard;
use crate::state::Page;
use crate::theme;
use crate::tiles::{Image, Tiles};

/// Durée du passage d'une image à l'autre, en secondes.
const FADE: f64 = 0.35;
/// Lumière gardée : le texte doit rester lisible par-dessus.
const LIGHT: f32 = 0.42;

#[derive(Default)]
pub struct Scenery {
    /// Image propre à ce qu'une page montre : quête choisie, boss ouvert.
    wanted: Option<(Page, String)>,
    shown: Option<String>,
    before: Option<String>,
    since: f64,
}

/// Affiche d'une page qui n'en demande pas d'autre.
fn usual(page: Page) -> String {
    let name = match page {
        Page::Quests => "shturman",
        Page::Needs => "partisan",
        Page::Items => "tagilla",
        Page::Market => "kaban",
        Page::Hideout => "glukhar",
        Page::Cultists => "sanitar",
        Page::Profile => "knight",
        Page::Settings => "birdeye",
    };
    format!("https://assets.tarkov.dev/{name}-poster.jpg")
}

fn paint(painter: &egui::Painter, area: Rect, tiles: &mut Tiles, url: &str, light: f32) {
    if let Image::Ready(texture, real) = tiles.soft(url) {
        let uv = theme::cover(real, area.size());
        painter.image(texture, area, uv, Color32::WHITE.gamma_multiply(light));
    }
}

impl Dashboard {
    /// Ce que la page affiche a sa propre image.
    pub(crate) fn scene(&mut self, page: Page, url: Option<&String>) {
        self.scenery.wanted = url.map(|url| (page, url.clone()));
    }

    /// À appeler avant de dessiner la page, sur toute la place qu'elle prendra.
    pub fn paint_scene(&mut self, ui: &egui::Ui, page: Page) {
        let now = ui.input(|i| i.time);
        let own = self.scenery.wanted.as_ref().filter(|(p, _)| *p == page);
        let mut url = own.map(|(_, url)| url.clone());
        if let Some(own) = &url
            && matches!(self.tiles.soft(own), Image::Missing)
        {
            url = None;
        }
        let url = url.unwrap_or_else(|| usual(page));
        let scene = &mut self.scenery;
        // L'ancienne reste tant que la nouvelle n'est pas arrivée.
        if scene.shown.as_ref() != Some(&url) && matches!(self.tiles.soft(&url), Image::Ready(..)) {
            scene.before = scene.shown.replace(url);
            scene.since = now;
        }
        let part = (((now - scene.since) / FADE) as f32).clamp(0.0, 1.0);
        let area = ui.available_rect_before_wrap();
        let painter = ui.painter();
        if part < 1.0 {
            if let Some(before) = &scene.before {
                let light = LIGHT * (1.0 - part);
                paint(painter, area, &mut self.tiles, before, light);
            }
            ui.ctx().request_repaint();
        }
        if let Some(shown) = &scene.shown {
            paint(painter, area, &mut self.tiles, shown, LIGHT * part);
        }
    }
}
