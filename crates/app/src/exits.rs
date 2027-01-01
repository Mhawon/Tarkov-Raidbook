//! Extractions du joueur et temps restant, lus à l'écran dans la liste affichée par le jeu en
//! début de partie.
//!
//! Seulement pendant une recherche (voir `ExitScan`), et si le jeu est la fenêtre active. L'image
//! reste en mémoire le temps de la lecture.

use std::time::{Duration, Instant};

use tmo_core::{listed_extracts, raid_time};

use crate::diary;
use crate::platform;
use crate::state::{ExitScan, Exits, Origin, Shared};

const IDLE: Duration = Duration::from_millis(500);
const PERIOD: Duration = Duration::from_millis(1200);
/// Lectures de suite sans rien de neuf avant de juger la liste complète.
const STABLE: u32 = 2;
/// La liste lue, le minuteur ne reste plus longtemps à l'écran.
const CLOCK: Duration = Duration::from_secs(10);
/// Écart entre deux lectures d'un minuteur qui avance : il n'affiche que des secondes entières.
/// Moins que `PERIOD`, pour écarter un minuteur arrêté.
const DRIFT: Duration = Duration::from_millis(1100);

/// Fin de la partie d'après deux lectures de suite : une erreur de lecture, ou un minuteur encore
/// arrêté, ne donne pas deux fois la même.
fn confirmed(last: &mut Option<Instant>, end: Instant) -> bool {
    let gap = |old: Instant| old.max(end) - old.min(end);
    last.replace(end).is_some_and(|old| gap(old) < DRIFT)
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    // Chargé seulement le temps d'une recherche.
    let mut reader = None;
    let mut found: Option<Exits> = None;
    let mut last = None;
    let mut stable = 0;
    loop {
        std::thread::sleep(if reader.is_some() { PERIOD } else { IDLE });
        let (data, map, list, clock, side) = {
            let mut state = shared.lock();
            let now = Instant::now();
            state.clock_scan.take_if(|end| now > *end);
            if matches!(state.exit_scan, ExitScan::Until(end) if now > end) {
                state.exit_scan = if state.exits.is_some() {
                    ExitScan::Off
                } else {
                    ExitScan::Missed
                };
                drop(state);
                repaint();
                continue;
            }
            let list = matches!(state.exit_scan, ExitScan::Until(_));
            let clock = state.clock_scan.is_some();
            if !list {
                found = None;
            }
            if !clock {
                last = None;
            }
            if !list && !clock {
                reader = None;
                continue;
            }
            // Rien de publié : ce qui a été trouvé vient d'une recherche abandonnée.
            if state.exits.is_none() {
                found = None;
            }
            // Partie rejointe avant le lancement de l'outil : la carte affichée fait foi.
            let map = state.raid_map.clone();
            let map = map.unwrap_or_else(|| state.settings.map.clone());
            (state.data.clone(), map, list, clock, state.side())
        };
        let Some(data) = data else { continue };
        let Some(game) = data.game.maps.iter().find(|m| m.normalized_name == map) else {
            continue;
        };
        if !platform::game_in_front() {
            continue;
        }
        if reader.is_none() {
            reader = diary::reader("extractions");
        }
        let at = Instant::now();
        let (Some(reader), Some(image)) = (&reader, platform::capture_corner()) else {
            continue;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            continue;
        }
        let lines = reader.read(&image).unwrap_or_default();
        if clock
            && let Some(end) = raid_time(&lines).map(|left| at + left)
            && confirmed(&mut last, end)
        {
            let mut state = shared.lock();
            // La partie a pu finir pendant la lecture.
            if state.clock_scan.take().is_some() {
                state.raid_end = Some(end);
            }
            drop(state);
            repaint();
        }
        if !list {
            continue;
        }
        let keys = listed_extracts(game, &lines, side);
        if keys.is_empty() {
            continue;
        }
        // La liste s'ouvre ligne par ligne : on complète jusqu'à ne plus rien trouver de neuf.
        let mut exits = found.take().filter(|f| f.map == map).unwrap_or(Exits {
            map,
            keys: Vec::new(),
        });
        let before = exits.keys.clone();
        exits.add(keys, game);
        let same = exits.keys == before;
        stable = if same { stable + 1 } else { 0 };
        let mut state = shared.lock();
        // La partie a pu finir pendant la lecture.
        if let ExitScan::Until(_) = state.exit_scan {
            state.exits = Some(exits.clone());
            // Sans attendre la fin : la liste peut disparaître avant.
            state.set_side(exits.side(game).map(|side| (Origin::Exits, side)));
            if stable >= STABLE {
                state.exit_scan = ExitScan::Off;
                let soon = Instant::now() + CLOCK;
                state.clock_scan = state.clock_scan.map(|end| end.min(soon));
            }
            found = Some(exits);
        }
        drop(state);
        repaint();
    }
}

#[cfg(test)]
mod tests {
    use tmo_core::{GameMap, Kind, Marker, Pos, Side};

    use super::*;

    #[test]
    fn the_exits_tell_the_side() {
        let marker = |kind, key: &str, name: &str| Marker {
            kind,
            key: key.to_owned(),
            name: name.to_owned(),
            names: vec![name.to_owned()],
            pos: Pos::default(),
            bottom: 0.0,
            top: 0.0,
            spawn: None,
            outline: Vec::new(),
        };
        let (pmc, scav) = (Kind::ExtractPmc, Kind::ExtractScav);
        let game = GameMap {
            id: String::new(),
            name: String::new(),
            normalized_name: String::new(),
            name_id: None,
            scene_path: None,
            bosses: Vec::new(),
            containers: Vec::new(),
            markers: vec![
                marker(pmc, "gas", "Old Gas Station"),
                marker(scav, "gas_s", "Old Gas Station"),
                marker(pmc, "cross", "Crossroads"),
                marker(scav, "port_s", "Railroad to Port"),
                marker(Kind::ExtractShared, "boiler", "Boiler Room"),
            ],
        };
        let key = |kind, key: &str| (kind, key.to_owned());
        let mut exits = Exits {
            map: String::new(),
            keys: Vec::new(),
        };
        // Un nom des deux camps, une sortie commune : rien de sûr.
        let shared = key(Kind::ExtractShared, "boiler");
        exits.add(vec![key(pmc, "gas"), shared.clone()], &game);
        assert_eq!(exits.side(&game), None);
        // La suite de la liste tranche, et la sortie du PMC s'en va.
        exits.add(vec![key(scav, "gas_s"), key(scav, "port_s")], &game);
        assert_eq!(exits.side(&game), Some(Side::Scav));
        assert_eq!(
            exits.keys,
            [shared, key(scav, "gas_s"), key(scav, "port_s")]
        );
        // Des sorties propres à chaque camp : lecture douteuse.
        exits.add(vec![key(pmc, "cross")], &game);
        assert_eq!(exits.side(&game), None);
    }

    #[test]
    fn a_running_clock_is_read_twice() {
        let end = Instant::now() + Duration::from_secs(2000);
        let mut last = None;
        assert!(!confirmed(&mut last, end));
        // Un chiffre mal lu, puis deux lectures qui s'accordent.
        assert!(!confirmed(&mut last, end + Duration::from_secs(300)));
        assert!(!confirmed(&mut last, end));
        assert!(confirmed(&mut last, end + Duration::from_millis(900)));
        // Arrêté, il recule la fin à chaque lecture.
        assert!(!confirmed(
            &mut last,
            end + Duration::from_millis(900) + PERIOD
        ));
    }
}
