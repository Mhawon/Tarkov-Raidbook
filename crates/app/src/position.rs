//! Position du joueur, lue dans le nom des captures d'écran du jeu.
//!
//! Les images ne sont jamais ouvertes, et c'est toujours le joueur qui appuie sur la touche de
//! capture : l'outil n'envoie aucune touche.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use tmo_core::Pos;

use crate::platform;
use crate::state::Shared;

const PERIOD: Duration = Duration::from_millis(400);
/// Le jeu peut encore être en train d'écrire l'image.
const CLEAN_DELAY: Duration = Duration::from_secs(3);
const CLEAN_TRIES: u32 = 5;
/// Au-delà, le point vient d'une autre partie.
const TRAIL_AGE: Duration = Duration::from_secs(3600);
const TRAIL_MAX: usize = 2000;
/// En mètres : en dessous, le joueur n'a pas bougé.
const TRAIL_STEP: f64 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub map: String,
    pub pos: Pos,
    /// Direction du regard, sur les axes x et z du jeu.
    pub facing: [f64; 2],
    pub at: Instant,
}

/// Ce qui suit la date, si c'est bien une capture du jeu.
fn after_date(name: &str) -> Option<&str> {
    let (date, rest) = name.strip_suffix(".png")?.split_once(']')?;
    let digits = date
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c });
    (digits.collect::<String>() == "0000-00-00[00-00").then_some(rest)
}

/// `2025-01-31[20-15]_12.34, 1.50, -56.78_0.00000, 0.70711, 0.00000, 0.70711_… (0).png`
fn parse(name: &str) -> Option<(Pos, [f64; 2])> {
    let rest = after_date(name)?;
    let mut numbers = rest
        .split([',', '_', ' '])
        .filter(|part| !part.is_empty())
        .map_while(|part| part.parse::<f64>().ok());
    let mut next = || numbers.next().filter(|n| n.is_finite());
    let pos = Pos {
        x: next()?,
        y: next()?,
        z: next()?,
    };
    let (x, y, z, w) = (next()?, next()?, next()?, next()?);
    // Une rotation est un quaternion de norme 1 : sinon, ces nombres sont autre chose.
    if ((x * x + y * y + z * z + w * w) - 1.0).abs() > 0.05 {
        return None;
    }
    // Direction « devant » d'Unity, l'axe z, après rotation.
    let facing = [2.0 * (x * z + w * y), 1.0 - 2.0 * (x * x + y * y)];
    Some((pos, facing))
}

/// Captures apparues depuis l'appel précédent ; la première fois, elles sont juste retenues.
#[derive(Default)]
struct Folder {
    path: PathBuf,
    known: Option<HashSet<OsString>>,
}

impl Folder {
    fn new_files(&mut self, path: &Path) -> Vec<PathBuf> {
        if self.path != path {
            *self = Self {
                path: path.to_owned(),
                known: None,
            };
        }
        // Le jeu crée le dossier à la première capture : absent, il compte comme vide.
        let entries = std::fs::read_dir(path).into_iter().flatten().flatten();
        let names: HashSet<_> = entries.map(|e| e.file_name()).collect();
        let mut new: Vec<_> = match &self.known {
            Some(known) => names.difference(known).cloned().collect(),
            None => Vec::new(),
        };
        self.known = Some(names);
        new.sort();
        new.into_iter().map(|name| path.join(name)).collect()
    }
}

struct Trash {
    path: PathBuf,
    due: Instant,
    tries: u32,
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    let mut folder = Folder::default();
    let mut trash: Vec<Trash> = Vec::new();
    let Some(path) = platform::screenshots_dir() else {
        return;
    };
    loop {
        let (enabled, clean) = {
            let settings = &shared.lock().settings;
            (settings.track, settings.clean_shots)
        };
        if enabled {
            for file in folder.new_files(&path) {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                if after_date(&name).is_none() {
                    continue;
                }
                // Prise dans les menus, sans position : elle reste où elle est.
                if let Some((pos, facing)) = parse(&name) {
                    shared.lock().measure_shot(&pos, taken(&file));
                    shared.visit(&pos);
                    add(shared, pos, facing);
                    shared.locate_notices();
                    repaint();
                    if clean {
                        trash.push(Trash {
                            path: file,
                            due: Instant::now() + CLEAN_DELAY,
                            tries: 0,
                        });
                    }
                }
            }
        } else {
            // Ce qui est capturé pendant la pause ne nous regarde pas.
            folder = Folder::default();
        }
        if !clean {
            trash.clear();
        }
        trash.retain_mut(|item| {
            if Instant::now() < item.due {
                return true;
            }
            item.tries += 1;
            item.due = Instant::now() + CLEAN_DELAY;
            !platform::recycle(&item.path) && item.tries < CLEAN_TRIES
        });
        std::thread::sleep(PERIOD);
    }
}

/// Heure de la capture. Celle du fichier, bien plus précise que notre passage dans le dossier.
fn taken(file: &Path) -> SystemTime {
    let facts = std::fs::metadata(file);
    let time = facts.and_then(|f| f.created().or_else(|_| f.modified()));
    time.unwrap_or_else(|_| SystemTime::now())
}

fn add(shared: &Shared, pos: Pos, facing: [f64; 2]) {
    let mut state = shared.lock();
    // Le joueur a pu ouvrir une autre carte que celle de sa partie.
    let map = state.raid_map.clone();
    let map = map.unwrap_or_else(|| state.settings.map.clone());
    if state.settings.follow {
        state.settings.map.clone_from(&map);
    }
    state.trail.retain(|fix| fix.at.elapsed() < TRAIL_AGE);
    if state.trail.len() >= TRAIL_MAX {
        state.trail.remove(0);
    }
    // Immobile : seule la direction change.
    let still =
        |fix: &Fix| fix.map == map && (fix.pos.x - pos.x).hypot(fix.pos.z - pos.z) < TRAIL_STEP;
    if state.trail.last().is_some_and(still) {
        state.trail.pop();
    }
    state.trail.push(Fix {
        map,
        pos,
        facing,
        at: Instant::now(),
    });
    state.fixes += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let name =
            "2025-01-31[20-15]_12.34, 1.50, -56.78_0.00000, 0.70711, 0.00000, 0.70711_9.25 (0).png";
        let (pos, facing) = parse(name).unwrap();
        assert_eq!((pos.x, pos.y, pos.z), (12.34, 1.5, -56.78));
        // Un quart de tour : le joueur regarde vers x.
        assert!((facing[0] - 1.0).abs() < 1e-3 && facing[1].abs() < 1e-3);
        let (_, north) =
            parse("2025-01-31[20-15]_1.00, 1.00, 1.00_0.0, 0.0, 0.0, 1.0 (0).png").unwrap();
        assert_eq!(north, [0.0, 1.0]);
        for other in [
            // Prise dans les menus : pas de position.
            "2025-01-31[20-15] (0).png",
            "2025-01-31[20-15]_1.0, 2.0, 3.0_4.0, 5.0, 6.0, 7.0 (0).png",
            "vacances 1.0, 2.0, 3.0_0.0, 0.0, 0.0, 1.0.png",
            "2025-01-31[20-15]_12.34, 1.50, -56.78_0.0, 0.0, 0.0, 1.0 (0).jpg",
        ] {
            assert!(parse(other).is_none(), "{other}");
        }
    }

    #[test]
    fn only_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let shots = dir.path().join("Screenshots");
        let mut folder = Folder::default();
        assert!(folder.new_files(&shots).is_empty());
        std::fs::create_dir(&shots).unwrap();
        std::fs::write(shots.join("a.png"), "").unwrap();
        assert_eq!(folder.new_files(&shots), [shots.join("a.png")]);
        assert!(folder.new_files(&shots).is_empty());
        // Déjà là au lancement : ni lue, ni jetée.
        assert!(Folder::default().new_files(&shots).is_empty());
    }
}
