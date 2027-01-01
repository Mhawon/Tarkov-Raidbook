//! Journal de l'outil : ce qui s'est passé, ce qui a échoué, et le texte lu à l'écran. Il reste sur
//! le disque et ne sert qu'au rapport, créé à la main (`bundle.rs`).
//!
//! Deux fichiers, pour que les lectures, bien plus nombreuses, n'effacent pas le reste. Chacun est
//! renommé une fois plein, et l'avant-dernier s'en va.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use tmo_core::{GameMode, QuestState, date, now};
use tmo_vision::Reader;

use crate::state::{ExitScan, Load, State, TrackerStatus};
use crate::update::{Update, VERSION};

const EVENTS: &str = "evenements";
const READINGS: &str = "lectures";
/// Devant ce qui a échoué.
pub const BAD: &str = "! ";
/// Taille d'un fichier, puis d'une ligne en caractères.
const FULL: u64 = 2 * 1024 * 1024;
const LONG: usize = 700;

struct Diary {
    dir: PathBuf,
    /// Dernier texte par sujet, et combien de fois de suite il est revenu.
    last: HashMap<String, (String, u32)>,
}

static OPEN: OnceLock<Mutex<Diary>> = OnceLock::new();

pub fn folder(dir: &Path) -> PathBuf {
    dir.join("journal")
}

/// « 2027-01-01 18:03:27 », en temps universel.
pub fn stamp(time: u64) -> String {
    let (year, month, day) = date(time);
    let seconds = time / 1000 % 86_400;
    let (hour, minute) = (seconds / 3600, seconds / 60 % 60);
    format!(
        "{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{:02}",
        seconds % 60
    )
}

impl Diary {
    fn add(&mut self, file: &str, topic: &str, text: &str) {
        let text: String = text.chars().take(LONG).collect();
        let text = text.replace(['\r', '\n'], " ⏎ ");
        let key = format!("{file}/{topic}");
        let mut lines = String::new();
        let topic = if topic.is_empty() {
            String::new()
        } else {
            format!("[{topic}] ")
        };
        let at = stamp(now());
        if let Some((old, count)) = self.last.get_mut(&key) {
            if *old == text {
                *count += 1;
                return;
            }
            if *count > 1 {
                lines = format!("{at} {topic}(le précédent, {count} fois de suite)\n");
            }
        }
        lines += &format!("{at} {topic}{text}\n");
        self.last.insert(key, (text, 1));
        self.write(file, &lines);
    }

    /// Un échec est sans suite : le journal ne doit jamais gêner l'outil.
    fn write(&self, file: &str, lines: &str) {
        let path = self.dir.join(format!("{file}.log"));
        if fs::metadata(&path).is_ok_and(|m| m.len() > FULL) {
            let _ = fs::rename(&path, self.dir.join(format!("{file}-avant.log")));
        }
        let open = OpenOptions::new().create(true).append(true).open(path);
        if let Ok(mut file) = open {
            let _ = file.write_all(lines.as_bytes());
        }
    }
}

/// Ouvre le journal, et y fait arriver les plantages et les échecs du réseau.
pub fn open(dir: &Path) {
    let dir = folder(dir);
    let _ = fs::create_dir_all(&dir);
    let last = HashMap::new();
    if OPEN.set(Mutex::new(Diary { dir, last })).is_err() {
        return;
    }
    note(&format!("--- Lancement, version {VERSION} ---"));
    tmo_core::on_failure(fail);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Sans attendre : le plantage a pu se produire pendant une écriture.
        if let Some(Ok(mut diary)) = OPEN.get().map(Mutex::try_lock) {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("sans nom").to_owned();
            diary.add(EVENTS, "", &format!("{BAD}PLANTAGE (fil {name}) : {info}"));
        }
        before(info);
    }));
}

fn add(file: &str, topic: &str, text: &str) {
    if let Some(diary) = OPEN.get() {
        let mut diary = diary.lock().unwrap_or_else(PoisonError::into_inner);
        diary.add(file, topic, text);
    }
}

pub fn note(text: &str) {
    add(EVENTS, "", text);
}

pub fn fail(text: &str) {
    add(EVENTS, "", &format!("{BAD}{text}"));
}

fn read(topic: &'static str, text: &str) {
    add(READINGS, topic, text);
}

/// Lecteur dont chaque texte lu est noté sous ce sujet.
pub fn reader(topic: &'static str) -> Option<Reader> {
    match Reader::new() {
        Ok(reader) => Some(reader.watched(topic, read)),
        Err(error) => {
            fail(&format!("lecteur d'écran ({topic}) : {error}"));
            None
        }
    }
}

/// Note ce qui change dans l'état de l'outil, sans avoir à y penser partout où il change.
#[derive(Default)]
pub struct Follower {
    last: HashMap<&'static str, String>,
}

impl Follower {
    pub fn look(&mut self, state: &State) {
        for (label, value) in facts(state) {
            let old = self.last.get(label);
            if old == Some(&value) || (old.is_none() && value.is_empty()) {
                continue;
            }
            let (bad, text) = match value.strip_prefix(BAD) {
                Some(text) => (BAD, text),
                None => ("", value.as_str()),
            };
            let text = if text.is_empty() { "rien" } else { text };
            note(&format!("{bad}{label} : {text}"));
            self.last.insert(label, value);
        }
    }
}

fn bad(error: Option<&String>) -> String {
    error.map_or(String::new(), |e| format!("{BAD}{e}"))
}

/// État de l'outil, une ligne par sujet ; vide s'il n'y a rien à en dire.
pub fn facts(state: &State) -> Vec<(&'static str, String)> {
    let data = match (&state.data, &state.data_error) {
        (_, Some(error)) => format!("{BAD}{error}"),
        (None, None) => String::new(),
        (Some(data), None) => format!(
            "mode {}, {} cartes, {} quêtes, {} éléments ignorés, {}",
            data.mode.as_str(),
            data.game.maps.len(),
            data.game.quests.len(),
            data.game.skipped,
            if data.stale { "du cache" } else { "à jour" },
        ),
    };
    let tracker = match &state.tracker {
        TrackerStatus::Off => "sans token".to_owned(),
        TrackerStatus::Connecting => "connexion".to_owned(),
        TrackerStatus::Connected { can_write, .. } => {
            format!("connecté, écriture : {can_write}")
        }
        TrackerStatus::Failed(error) => format!("{BAD}{error}"),
    };
    let update = match &state.update {
        Update::Unknown => String::new(),
        Update::Checking => "recherche".to_owned(),
        Update::Current => "aucune".to_owned(),
        Update::Available(release) => format!("{} disponible", release.version),
        Update::Downloading(_) => "téléchargement".to_owned(),
        Update::Failed(error, _) => format!("{BAD}{error}"),
    };
    let scan = match state.exit_scan {
        ExitScan::Off => "arrêtée",
        ExitScan::Until(_) => "en cours",
        ExitScan::Missed => "! rien trouvé dans le temps imparti",
    };
    let exits = state.exits.as_ref().map_or(String::new(), |exits| {
        let keys = exits
            .keys
            .iter()
            .map(|(kind, key)| format!("{kind:?} {key}"));
        format!("{} : {}", exits.map, keys.collect::<Vec<_>>().join(", "))
    });
    let catalog = match &state.catalog {
        Some(Load::Failed(error)) => format!("{BAD}{error}"),
        Some(Load::Ready(_)) => "chargé".to_owned(),
        _ => String::new(),
    };
    let ended = state.ended_raid().map_or(String::new(), |raid| {
        let kills = raid.kills.as_ref().map(Vec::len);
        format!(
            "{:?}, issue {:?}, camp {:?}, {} s, éliminations lues {kills:?}, {} groupes de \
             statistiques",
            raid.maps,
            raid.end,
            raid.side,
            raid.seconds,
            raid.stats.len(),
        )
    });
    let session = state.session.as_ref().map_or(String::new(), |s| {
        let what = if s.story { "histoire" } else { "quêtes" };
        format!("{what}, en cours : {}", s.running)
    });
    let journal = match state.journal {
        None => String::new(),
        Some(true) => "trouvés".to_owned(),
        Some(false) => format!("{BAD}introuvables"),
    };
    let side = state.origin().map_or(String::new(), |(origin, side)| {
        format!("{side:?}, d'après {origin:?}")
    });
    vec![
        ("Données du jeu", data),
        ("Journaux du jeu", journal),
        ("TarkovTracker", tracker),
        ("Message", bad(state.notice.as_ref())),
        ("Profil", bad(state.profile_notice.as_ref())),
        ("Profil PvP", progress(state, GameMode::Regular)),
        ("Profil PvE", progress(state, GameMode::Pve)),
        (
            "Mode du jeu",
            state.game_mode.map_or("", GameMode::as_str).to_owned(),
        ),
        (
            "Carte de la partie",
            state.raid_map.clone().unwrap_or_default(),
        ),
        ("Partie en cours", state.raid.is_some().to_string()),
        ("Camp", side),
        ("Lecture des extractions", scan.to_owned()),
        ("Extractions lues", exits),
        ("Temps restant lu", state.raid_end.is_some().to_string()),
        ("Dernière partie", ended),
        ("Lecture du jeu", session),
        ("Encyclopédie", catalog),
        ("Mise à jour", update),
    ]
}

fn progress(state: &State, mode: GameMode) -> String {
    let profile = state.profiles.get(mode);
    if !profile.ready {
        return "pas encore créé".to_owned();
    }
    let count = |wanted| {
        let all = profile.quests.values();
        all.filter(|q| q.state == wanted).count()
    };
    let objectives = profile.objectives.values().filter(|o| o.complete).count();
    let steps: usize = profile.story.values().map(|c| c.steps.len()).sum();
    format!(
        "niveau {}, quêtes : {} prises, {} terminées, {} échouées, {objectives} objectifs faits, \
         histoire : {} chapitres et {steps} étapes, {} constructions, {} parties",
        profile.level,
        count(QuestState::Taken),
        count(QuestState::Done),
        count(QuestState::Failed),
        profile.story.len(),
        profile.hideout.len(),
        profile.raids.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_texts_are_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut diary = Diary {
            dir: dir.path().to_owned(),
            last: HashMap::new(),
        };
        for text in ["a\nb", "a\nb", "a\nb", "c"] {
            diary.add(READINGS, "sorties", text);
        }
        // Un autre sujet ne coupe pas la série.
        diary.add(READINGS, "planque", "x");
        diary.add(READINGS, "sorties", "c");
        let text = fs::read_to_string(dir.path().join("lectures.log")).unwrap();
        let lines: Vec<_> = text.lines().map(|l| &l[20..]).collect();
        assert_eq!(
            lines,
            [
                "[sorties] a ⏎ b",
                "[sorties] (le précédent, 3 fois de suite)",
                "[sorties] c",
                "[planque] x",
            ]
        );
        assert_eq!(stamp(1_735_729_200_123), "2025-01-01 11:00:00");
        // Plein, le fichier est mis de côté.
        let path = dir.path().join("lectures.log");
        fs::write(&path, vec![b'x'; FULL as usize + 1]).unwrap();
        diary.add(READINGS, "sorties", "d");
        assert!(fs::metadata(&path).unwrap().len() < 100);
        assert!(dir.path().join("lectures-avant.log").exists());
    }
}
