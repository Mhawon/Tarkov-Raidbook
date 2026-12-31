//! Extractions et transits sur la carte : icône selon ce que la sortie demande, nom court ou
//! complet, et ce que le wiki en dit au survol.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};
use tmo_core::{ExitPage, GameMap, Kind, Lang, Marker, short_exits};

use crate::settings::Names;
use crate::text::tr;
use crate::theme;

/// Côté de la pastille.
pub const BADGE: f32 = 17.0;

pub fn is_extract(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ExtractPmc | Kind::ExtractScav | Kind::ExtractShared
    )
}

pub fn is_exit(kind: Kind) -> bool {
    is_extract(kind) || kind == Kind::Transit
}

/// Noms courts des sorties d'une carte.
pub fn short_names(game: &GameMap) -> HashMap<&str, String> {
    let exits = game.markers.iter().filter(|m| is_exit(m.kind));
    let mut names: Vec<_> = exits.map(|m| m.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let short = short_exits(&names);
    names.into_iter().zip(short).collect()
}

/// Texte d'une sortie ; `None` pour l'icône seule.
pub fn shown_name<'n>(
    names: Names,
    marker: &'n Marker,
    short: &'n HashMap<&str, String>,
) -> Option<&'n str> {
    match names {
        Names::Icon => None,
        Names::Short => Some(
            short
                .get(marker.name.as_str())
                .map_or(marker.name.as_str(), String::as_str),
        ),
        Names::Full => Some(&marker.name),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort {
    Way,
    Transit,
    Car,
    Train,
    Flare,
    /// Un PMC et un Scav ensemble.
    Together,
}

fn sort(marker: &Marker) -> Sort {
    if marker.kind == Kind::Transit {
        return Sort::Transit;
    }
    let named = |word: &str| {
        let mut names = marker.names.iter();
        names.any(|n| n.to_lowercase().contains(word))
    };
    if named("v-ex") {
        Sort::Car
    } else if named("armored train") {
        Sort::Train
    } else if named("(flare)") {
        Sort::Flare
    } else if named("(co-op)") {
        Sort::Together
    } else {
        Sort::Way
    }
}

/// Pastille à la couleur de la sortie, avec son icône.
pub fn badge(painter: &egui::Painter, at: Pos2, marker: &Marker, color: Color32) {
    let ink = theme::BLACK.gamma_multiply(f32::from(color.a()) / 255.0);
    let rect = Rect::from_center_size(at, Vec2::splat(BADGE));
    let edge = Stroke::new(1.5, ink);
    painter.rect(rect, 3.0, color, edge, egui::StrokeKind::Outside);
    let stroke = Stroke::new(1.6, ink);
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|p| at + Vec2::from(*p)).collect();
        painter.add(Shape::line(points, stroke));
    };
    let dot = |x: f32, y: f32, radius: f32| {
        painter.circle_filled(at + Vec2::new(x, y), radius, ink);
    };
    let block = |x: f32, y: f32, width: f32, height: f32| {
        let rect = Rect::from_min_size(at + Vec2::new(x, y), Vec2::new(width, height));
        painter.rect_filled(rect, 1.0, ink);
    };
    match sort(marker) {
        // Une porte, et la flèche qui en sort.
        Sort::Way => {
            line(&[(-1.0, -5.0), (-5.0, -5.0), (-5.0, 5.0), (-1.0, 5.0)]);
            line(&[(-2.0, 0.0), (5.0, 0.0)]);
            line(&[(2.0, -3.0), (5.0, 0.0), (2.0, 3.0)]);
        }
        Sort::Transit => {
            line(&[(-5.0, -2.5), (5.0, -2.5), (2.0, -5.5)]);
            line(&[(5.0, 2.5), (-5.0, 2.5), (-2.0, 5.5)]);
        }
        Sort::Car => {
            line(&[(-3.5, -1.0), (-2.0, -4.0), (2.5, -4.0), (4.0, -1.0)]);
            block(-6.0, -1.0, 12.0, 4.0);
            dot(-3.2, 3.6, 1.9);
            dot(3.2, 3.6, 1.9);
        }
        Sort::Train => {
            block(-4.0, -5.5, 8.0, 8.5);
            let window = Rect::from_center_size(at + Vec2::new(0.0, -2.5), Vec2::new(5.0, 2.6));
            painter.rect_filled(window, 0.0, color);
            line(&[(-2.0, 3.0), (-4.5, 6.0)]);
            line(&[(2.0, 3.0), (4.5, 6.0)]);
        }
        Sort::Flare => {
            dot(0.0, -2.0, 1.9);
            line(&[(0.0, 0.5), (0.0, 6.0)]);
            for (x, y) in [
                (-1.0, 0.0),
                (1.0, 0.0),
                (0.0, -1.0),
                (-0.7, -0.7),
                (0.7, -0.7),
            ] {
                line(&[(x * 3.2, y * 3.2 - 2.0), (x * 5.0, y * 5.0 - 2.0)]);
            }
        }
        Sort::Together => {
            for x in [-3.2, 3.2] {
                dot(x, -2.6, 2.0);
                block(x - 2.3, 0.4, 4.6, 5.0);
            }
        }
    }
}

/// Ce que le wiki dit d'une sortie, prêt à écrire ; vrai pour ce qui peut empêcher de sortir.
pub fn facts(lang: Lang, marker: &Marker, page: &ExitPage) -> Vec<(String, bool)> {
    let mut facts = Vec::new();
    let [pmc, scav] = page.always;
    let open = match marker.kind {
        Kind::ExtractScav => scav,
        _ => pmc,
    };
    match open {
        Some(true) if page.needs.is_empty() => {
            let text = tr(lang, "Toujours ouverte", "Always open");
            facts.push((text.to_owned(), false));
        }
        Some(false) => {
            let text = tr(lang, "Pas toujours ouverte", "Not always open");
            facts.push((text.to_owned(), true));
        }
        _ => {}
    }
    if page.single_use {
        let text = tr(lang, "Une seule fois par partie", "Once per raid");
        facts.push((text.to_owned(), true));
    }
    for need in &page.needs {
        // La fusée est décrite sur plusieurs lignes : une suffit.
        if need.starts_with("Shoot a green flare") {
            let text = tr(
                lang,
                "Tirer une fusée verte vers le ciel, dans la zone de signal",
                "Shoot a green flare into the sky, inside the signal area",
            );
            facts.push((text.to_owned(), true));
            continue;
        }
        let known = [
            "Flares:",
            "Handheld RSP",
            "Signal pistol",
            "Only one person",
        ];
        if known.iter().any(|start| need.starts_with(start)) {
            continue;
        }
        let text = match lang {
            Lang::Fr => french(need),
            Lang::En => need.clone(),
        };
        facts.push((text, true));
    }
    facts
}

/// Condition en français, ou telle quelle si elle n'est pas connue.
fn french(need: &str) -> String {
    if let Some(what) = need.strip_suffix(" per player") {
        return format!("{} par joueur", thing(what));
    }
    let players = need.strip_prefix("Maximum of ");
    if let Some(count) = players.and_then(|n| n.strip_suffix(" players")) {
        return format!("{count} joueurs au plus");
    }
    let minutes = need.strip_prefix("Only available ");
    let minutes = minutes.map(|n| n.trim_end_matches('.'));
    if let Some(count) = minutes.and_then(|n| n.strip_suffix(" min after raid start")) {
        return format!("Ouverte {count} min après le début de la partie");
    }
    let need = need.trim_end_matches('.');
    let known = match need {
        "No backpack equipped" => "Sans sac à dos",
        "No armor vest equipped" => "Sans gilet pare-balles",
        "Scav + PMC" => "Un PMC et un Scav ensemble",
        "Green flare = Open" | "Green flares = Open" => "Ouverte si des fusées vertes brûlent",
        "Green flares = Open for PMCs" => "Ouverte aux PMC si des fusées vertes brûlent",
        "or" => "ou",
        "Only available 1 min after raid start in the time period of 21:00-6:00" => {
            "Ouverte 1 min après le début de la partie, de 21 h à 6 h"
        }
        "Activate the lever in the shack west of the white pawn barracks" => {
            "Actionner le levier de la cabane, à l'ouest de White Pawn"
        }
        "Activate lever in warehouse #4 at the crane yard" => {
            "Actionner le levier de l'entrepôt 4, près de la grue"
        }
        "Used to open the door to the extraction" => "Elle ouvre la porte de l'extraction",
        "1.Turn on power with a lever in the" => "1. Remettre le courant avec le levier du",
        "underground bunker system" => "bunker souterrain",
        "2.Press the button on the wall next to the sliding door" => {
            "2. Appuyer sur le bouton au mur, près de la porte coulissante"
        }
        "1.Turn on power at the power station" => "1. Remettre le courant à la centrale",
        "2.Flush urinal in the \"Burger Spot\" restaurant" => {
            "2. Tirer la chasse de l'urinoir du Burger Spot"
        }
        "3.Swipe Object #11SR keycard at revealed keycard panel" => {
            "3. Passer la carte #11SR dans le lecteur dévoilé"
        }
        "4.Lock the extraction door from inside with the button next to it" => {
            "4. Verrouiller la porte de l'intérieur, avec le bouton à côté"
        }
        "Restore power in the basement, room G1" => "Remettre le courant au sous-sol, salle G1",
        "Restore power in the basement, room G6" => "Remettre le courant au sous-sol, salle G6",
        "Restore power in the basement, opposite of room R4" => {
            "Remettre le courant au sous-sol, en face de la salle R4"
        }
        "Open the gate in cabin B24, on the second floor of the hangar" => {
            "Ouvrir la porte depuis la cabine B24, à l'étage du hangar"
        }
        "Open the gate in room Y21 on the second floor, next to R22" => {
            "Ouvrir la porte depuis la salle Y21, à l'étage, près de R22"
        }
        "Sink the water level" => "Faire baisser le niveau de l'eau",
        "Sink the water level inside the train station control room" => {
            "Vider l'eau depuis la salle de contrôle de la gare, interrupteur de gauche"
        }
        "Povodyr's map" => "La carte de Povodyr, sur le boss",
        _ => return thing(need),
    };
    known.to_owned()
}

/// Objet demandé.
fn thing(name: &str) -> String {
    if let Some(sum) = name.strip_suffix(" Roubles") {
        return format!("{sum} roubles");
    }
    if let Some(sum) = name.strip_suffix(" Euros") {
        return format!("{sum} euros");
    }
    if let Some(word) = name.strip_prefix("Note with code word ") {
        return format!("Note avec le mot de passe {word}");
    }
    if name.starts_with("Minefield map (") {
        return "Plan du champ de mines, sinon attention aux mines".to_owned();
    }
    if let Some(name) = name.strip_suffix(" key") {
        return format!("Clé {name}");
    }
    let known = match name {
        "Red Rebel ice pick" => "Piolet Red Rebel",
        "Paracord" => "Paracorde",
        "Labrys access keycard" => "Carte d'accès Labrys",
        "TerraGroup Labs access keycard" => "Carte d'accès au labo",
        "Sudak-Tudak marine repair kit" => "Kit de réparation marine Sudak-Tudak",
        _ => name,
    };
    known.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_are_french() {
        assert_eq!(french("5000 Roubles per player"), "5000 roubles par joueur");
        assert_eq!(french("Maximum of 4 players"), "4 joueurs au plus");
        assert_eq!(french("No backpack equipped."), "Sans sac à dos");
        assert_eq!(
            french("Only available 15 min after raid start."),
            "Ouverte 15 min après le début de la partie"
        );
        assert_eq!(french("ZB-1013 key"), "Clé ZB-1013");
        assert_eq!(french("Something new"), "Something new");
    }
}
