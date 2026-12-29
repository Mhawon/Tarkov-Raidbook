//! Extractions du joueur, lues à l'écran dans la liste affichée par le jeu en début de partie.
//!
//! Seulement pendant une recherche (voir `ExitScan`), et si le jeu est la fenêtre active. L'image
//! reste en mémoire le temps de la lecture.

use std::time::{Duration, Instant};

use tmo_core::listed_extracts;
use tmo_vision::Reader;

use crate::platform;
use crate::state::{ExitScan, Exits, Origin, Shared};

const IDLE: Duration = Duration::from_millis(500);
const PERIOD: Duration = Duration::from_millis(1200);
/// Lectures de suite sans rien de neuf avant de juger la liste complète.
const STABLE: u32 = 2;

pub fn run(shared: &Shared, repaint: impl Fn()) {
    // Chargé seulement le temps d'une recherche.
    let mut reader = None;
    let mut found: Option<Exits> = None;
    let mut stable = 0;
    loop {
        std::thread::sleep(if reader.is_some() { PERIOD } else { IDLE });
        let (data, map) = {
            let mut state = shared.lock();
            let ExitScan::Until(end) = state.exit_scan else {
                (reader, found) = (None, None);
                continue;
            };
            if Instant::now() > end {
                state.exit_scan = if state.exits.is_some() {
                    ExitScan::Off
                } else {
                    ExitScan::Missed
                };
                drop(state);
                repaint();
                continue;
            }
            // Rien de publié : ce qui a été trouvé vient d'une recherche abandonnée.
            if state.exits.is_none() {
                found = None;
            }
            // Partie rejointe avant le lancement de l'outil : la carte affichée fait foi.
            let map = state.raid_map.clone();
            let map = map.unwrap_or_else(|| state.settings.map.clone());
            (state.data.clone(), map)
        };
        let Some(data) = data else { continue };
        let Some(game) = data.game.maps.iter().find(|m| m.normalized_name == map) else {
            continue;
        };
        if !platform::game_in_front() {
            continue;
        }
        if reader.is_none() {
            reader = Reader::new().ok();
        }
        let (Some(reader), Some(image)) = (&reader, platform::capture_corner()) else {
            continue;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            continue;
        }
        let keys = listed_extracts(game, &reader.read(&image).unwrap_or_default());
        if keys.is_empty() {
            continue;
        }
        // La liste s'ouvre ligne par ligne : on complète jusqu'à ne plus rien trouver de neuf.
        let mut exits = found.take().filter(|f| f.map == map).unwrap_or(Exits {
            map,
            keys: Vec::new(),
        });
        let before = exits.keys.len();
        for key in keys {
            if !exits.keys.contains(&key) {
                exits.keys.push(key);
            }
        }
        let same = exits.keys.len() == before;
        stable = if same { stable + 1 } else { 0 };
        let mut state = shared.lock();
        // La partie a pu finir pendant la lecture.
        if let ExitScan::Until(_) = state.exit_scan {
            state.exits = Some(exits.clone());
            if stable >= STABLE {
                let side = exits.side(game).map(|side| (Origin::Exits, side));
                state.set_side(side);
                state.exit_scan = ExitScan::Off;
            }
            found = Some(exits);
        }
        drop(state);
        repaint();
    }
}
