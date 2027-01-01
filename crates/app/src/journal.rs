//! Partie en cours et quêtes prises, rendues ou échouées, lues dans les journaux que le jeu écrit sur le disque.
//!
//! Lecture seule de fichiers texte : ni le jeu, ni sa mémoire, ni son écran ne sont touchés.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tmo_core::{Dataset, GameMode, QuestEvent, QuestState, Raid, Side, log_time, now};

use crate::diary;
use crate::engine::Command;
use crate::platform;
use crate::state::{Origin, Shared, TrackerStatus, rank};

const PERIOD: Duration = Duration::from_secs(2);
/// Au lancement, un journal plus vieux ne concerne plus la partie en cours.
const RECENT: Duration = Duration::from_secs(3600);
/// Le jeu montre la liste des extractions à l'apparition : on la guette dès le décompte.
const STARTING_SCAN: Duration = Duration::from_secs(120);
const STARTED_SCAN: Duration = Duration::from_secs(45);

/// Lectures sans fenêtre du jeu avant de le croire fermé.
const GONE: u32 = 5;

/// Ce que le jeu écrit en chargeant une carte.
#[derive(Debug, Clone, PartialEq)]
enum Loading {
    /// Dès le début du chargement : `maps/customs_preset.bundle`.
    Scene(String),
    /// Une fois la partie trouvée : `bigmap`.
    Location(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Loading(Loading),
    /// `None` pour un mode que l'outil ne gère pas (saisonnier).
    Mode(Option<GameMode>),
    /// Décompte avant l'apparition.
    RaidStarting,
    RaidStarted,
    /// Retour aux menus, ou recherche annulée.
    /// La partie qui vient de finir continue sur une autre carte.
    Transit,
    RaidEnded,
}

fn parse(line: &str) -> Option<Event> {
    let after = |mark: &str| line.split_once(mark).map(|(_, rest)| rest);
    if let Some(rest) = after("|scene preset path:") {
        let end = rest.find(".bundle")? + ".bundle".len();
        return Some(Event::Loading(Loading::Scene(rest[..end].to_owned())));
    }
    if line.contains("|TRACE-NetworkGameCreate profileStatus") {
        let name = after("Location: ")?.split([',', '\'', '"']).next()?.trim();
        return (!name.is_empty()).then(|| Event::Loading(Loading::Location(name.to_owned())));
    }
    if let Some(rest) = after("|Session mode: ") {
        let mode = rest.split([' ', '|']).next()?.trim().to_lowercase();
        return Some(Event::Mode(match mode.as_str() {
            "pve" => Some(GameMode::Pve),
            "regular" | "pvp" => Some(GameMode::Regular),
            _ => None,
        }));
    }
    if line.contains("|application|GameStarting") {
        return Some(Event::RaidStarting);
    }
    if line.contains("|application|GameStarted") {
        return Some(Event::RaidStarted);
    }
    if line.contains("|Transit reconnect ") {
        return Some(Event::Transit);
    }
    let ended = [
        "|SelectProfile ProfileId:",
        "|SelectedProfile ProfileId:",
        "|PrepareSelectedProfileLocally ProfileId:",
        "|Network game matching aborted",
        "|Network game matching cancelled",
    ];
    let ended = ended.iter().any(|mark| line.contains(mark));
    ended.then_some(Event::RaidEnded)
}

/// Notifications du jeu : une ligne de titre, puis du JSON sur plusieurs lignes.
#[derive(Default)]
struct Notifications {
    json: Option<String>,
    /// Date de la ligne de titre ; 0 si elle est illisible.
    at: u64,
}

impl Notifications {
    /// Ce qui arrive à une quête, si cette ligne termine un tel message.
    fn quest(&mut self, line: &str) -> Option<QuestEvent> {
        if line.contains("Got notification | ") {
            let chat = line.contains("| ChatMessageReceived");
            self.json = chat.then(String::new);
            self.at = log_time(line).unwrap_or(0);
            return None;
        }
        let json = self.json.as_mut()?;
        json.push_str(line);
        json.push('\n');
        // L'accolade finale est la seule en début de ligne.
        if !line.starts_with('}') {
            return None;
        }
        let json = self.json.take()?;
        let value: serde_json::Value = serde_json::from_str(&json).ok()?;
        let message = &value["message"];
        let state = match message["type"].as_u64()? {
            10 => QuestState::Taken,
            11 => QuestState::Failed,
            12 => QuestState::Done,
            _ => return None,
        };
        let template = message["templateId"].as_str()?;
        Some(QuestEvent {
            id: template.split(' ').next()?.to_owned(),
            state,
            at: self.at,
        })
    }
}

/// Nom de la carte, si on sait la dessiner.
fn find(data: &Dataset, loading: &Loading) -> Option<String> {
    let map = data.game.maps.iter().find(|m| match loading {
        Loading::Scene(path) => m.scene_path.as_ref() == Some(path),
        Loading::Location(name) => m.name_id.as_ref() == Some(name),
    })?;
    data.config(&map.normalized_name)?;
    Some(map.normalized_name.clone())
}

/// Dossier des journaux, d'après le dossier du jeu.
fn logs_dir(game: &Path) -> Option<PathBuf> {
    let candidates = [
        game.join("Logs"),
        game.join("build").join("Logs"),
        game.to_owned(),
    ];
    // Le dernier cas : l'utilisateur a donné directement le dossier `Logs`.
    let is_logs = |p: &PathBuf| p.is_dir() && p.file_name().is_some_and(|n| n == "Logs");
    candidates.into_iter().find(is_logs)
}

fn find_logs(chosen: &str) -> Option<PathBuf> {
    let chosen = chosen.trim().trim_matches('"');
    if !chosen.is_empty() {
        return logs_dir(Path::new(chosen));
    }
    platform::game_dirs().iter().find_map(|dir| logs_dir(dir))
}

/// Dossier de la dernière session du jeu.
fn latest(logs: &Path) -> Option<PathBuf> {
    let date = |path: &PathBuf| {
        let meta = fs::metadata(path).ok()?;
        meta.created().or_else(|_| meta.modified()).ok()
    };
    let entries = fs::read_dir(logs).ok()?.flatten().map(|e| e.path());
    entries.filter(|p| p.is_dir()).max_by_key(date)
}

/// Un journal trop gros continue dans un autre fichier : `…_000.log`, puis `…_001.log`.
fn log_files(session: &Path, kind: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(session).into_iter().flatten().flatten();
    let entries = entries.map(|e| e.path());
    let wanted = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // `push-notifications` et `notifications` selon les versions, mais pas les doublons.
        name.contains(kind) && name.ends_with(".log")
    };
    let mut files: Vec<_> = entries.filter(wanted).collect();
    files.sort();
    files
}

/// Lit un fichier ligne par ligne : certains font des centaines de mégaoctets.
fn each_line(path: &Path, mut read: impl FnMut(&str)) {
    let Ok(file) = File::open(path) else { return };
    let mut file = BufReader::new(file);
    let mut line = Vec::new();
    while file.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        read(String::from_utf8_lossy(&line).trim_end());
        line.clear();
    }
}

/// Mode de jeu à cette date, d'après la date de chaque changement.
fn mode_at(modes: &[(u64, Option<GameMode>)], at: u64) -> Option<GameMode> {
    modes.iter().rev().find(|(since, _)| *since <= at)?.1
}

/// Quêtes de toutes les sessions encore sur le disque, par mode de jeu. `since` évite de rouvrir
/// les journaux déjà lus.
fn history(logs: &Path, since: u64) -> [Vec<QuestEvent>; 2] {
    let mut found = [Vec::new(), Vec::new()];
    let after = SystemTime::UNIX_EPOCH + Duration::from_millis(since);
    let changed = |path: &PathBuf| {
        let modified = fs::metadata(path).and_then(|m| m.modified());
        modified.map_or(true, |date| date >= after)
    };
    let entries = fs::read_dir(logs).into_iter().flatten().flatten();
    for session in entries.map(|e| e.path()).filter(|p| p.is_dir()) {
        let mut events = Vec::new();
        for path in log_files(&session, "notifications")
            .iter()
            .filter(|p| changed(p))
        {
            let mut messages = Notifications::default();
            each_line(path, |line| events.extend(messages.quest(line)));
        }
        // Sans date, impossible de savoir si l'événement a déjà été pris.
        events.retain(|e| e.at > since);
        if events.is_empty() {
            continue;
        }
        // Le mode est dans l'autre journal, avec la date de chaque changement.
        let mut modes = Vec::new();
        for path in log_files(&session, "application") {
            each_line(&path, |line| {
                if let Some(Event::Mode(mode)) = parse(line) {
                    modes.push((log_time(line).unwrap_or(0), mode));
                }
            });
        }
        for event in events {
            if let Some(mode) = mode_at(&modes, event.at) {
                found[rank(mode)].push(event);
            }
        }
    }
    for events in &mut found {
        events.sort_by_key(|e| e.at);
    }
    found
}

/// Remplace les identifiants de personnage, toujours par le même nom : comparés, ils disent le camp.
fn nameless(line: &str, known: &mut Vec<String>) -> String {
    const LENGTH: usize = 24;
    let mut out = String::new();
    for part in line.split_inclusive(|c: char| !c.is_ascii_alphanumeric()) {
        let id = part.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        if id.len() != LENGTH || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            out += part;
            continue;
        }
        let place = known.iter().position(|k| k == id).unwrap_or_else(|| {
            known.push(id.to_owned());
            known.len() - 1
        });
        out += &format!("<personnage {}>{}", place + 1, &part[LENGTH..]);
    }
    for mark in ["Ip: ", "Sid: ", "AccountId:"] {
        let mut parts = out.split(mark);
        let mut clean = parts.next().unwrap_or_default().to_owned();
        for part in parts {
            let end = part.find([',', '\'']).unwrap_or(part.len());
            clean += &format!("{mark}<retiré>{}", &part[end..]);
        }
        out = clean;
    }
    out
}

/// Lignes utiles à l'outil dans les dernières sessions du jeu, pour le rapport.
pub fn excerpts(chosen: &str) -> Vec<(String, String)> {
    const SESSIONS: usize = 5;
    const LINES: usize = 5000;
    let Some(logs) = find_logs(chosen) else {
        return Vec::new();
    };
    let entries = fs::read_dir(logs).into_iter().flatten().flatten();
    let mut sessions: Vec<_> = entries.map(|e| e.path()).filter(|p| p.is_dir()).collect();
    // La date est au début du nom.
    sessions.sort();
    let recent = sessions.iter().rev().take(SESSIONS);
    recent
        .map(|session| {
            let (mut lines, mut known) = (Vec::new(), Vec::new());
            for path in log_files(session, "application") {
                each_line(&path, |line| {
                    if parse(line).is_some() || line.contains("|CompleteSelectedProfile ") {
                        lines.push((log_time(line), nameless(line, &mut known)));
                    }
                });
            }
            for path in log_files(session, "backend") {
                each_line(&path, |line| {
                    let useful = [
                        "/client/insurance/items/list/cost",
                        "/client/raid/configuration",
                        "/client/match/local/end",
                    ];
                    if line.contains("---> Request") && useful.iter().any(|u| line.contains(u)) {
                        lines.push((log_time(line), nameless(line, &mut known)));
                    }
                });
            }
            for path in log_files(session, "notifications") {
                let mut messages = Notifications::default();
                each_line(&path, |line| {
                    if line.contains("Got notification | UserMatchOver") {
                        lines.push((log_time(line), nameless(line, &mut known)));
                    }
                    if let Some(quest) = messages.quest(line) {
                        let text = format!("Quête {} : {:?}", quest.id, quest.state);
                        lines.push((Some(quest.at), format!("{} {text}", diary::stamp(quest.at))));
                    }
                });
            }
            lines.sort_by_key(|(at, _)| *at);
            let skip = lines.len().saturating_sub(LINES);
            let kept = lines.into_iter().skip(skip);
            let text = kept.map(|(_, line)| line + "\n").collect();
            let name = session.file_name().unwrap_or_default();
            (name.to_string_lossy().into_owned(), text)
        })
        .collect()
}

/// Heure réelle d'une ligne : le jeu écrit celle de l'ordinateur, sans fuseau.
fn moment(line: &str) -> u64 {
    platform::local_to_utc(log_time(line).unwrap_or(0))
}

/// Partie finie, telle que les journaux la racontent.
#[derive(Debug, Clone, PartialEq)]
pub struct Past {
    mode: GameMode,
    /// Plusieurs après un transit.
    maps: Vec<Loading>,
    raid: Raid,
    /// La fin est écrite : sinon, le jeu s'est arrêté en pleine partie.
    closed: bool,
    /// Commencée depuis les menus ; sinon, c'est un retour après un plantage.
    fresh: bool,
}

/// Parties de toutes les sessions encore sur le disque, commencées après `since`.
fn past_raids(logs: &Path, since: u64) -> Vec<Past> {
    let entries = fs::read_dir(logs).into_iter().flatten().flatten();
    let sessions = entries.map(|e| e.path()).filter(|p| p.is_dir());
    let mut all: Vec<_> = sessions
        .flat_map(|dir| session_raids(&dir, since))
        .collect();
    all.sort_by_key(|p| p.raid.at);
    // Un plantage, puis le retour dans la même partie.
    const BACK: u64 = 60 * 60_000;
    let mut found: Vec<Past> = Vec::new();
    for past in all {
        if let Some(last) = found.last_mut()
            && !last.closed
            && !past.fresh
            && (last.mode, last.maps.last()) == (past.mode, past.maps.first())
            && past.raid.at < last.raid.at + BACK
        {
            last.raid.seconds = (past.raid.at - last.raid.at) / 1000 + past.raid.seconds;
            last.raid.side = last.raid.side.or(past.raid.side);
            last.closed = past.closed;
        } else {
            found.push(past);
        }
    }
    // Encore en cours : elle sera notée à sa fin.
    let running = |p: &Past| !p.closed && p.raid.at + p.raid.seconds * 1000 + 5 * 60_000 > now();
    found.retain(|p| !running(p));
    found
}

fn session_raids(session: &Path, since: u64) -> Vec<Past> {
    let applications = log_files(session, "application");
    let after = SystemTime::UNIX_EPOCH + Duration::from_millis(since);
    let changed = |path: &PathBuf| {
        let modified = fs::metadata(path).and_then(|m| m.modified());
        modified.map_or(true, |date| date >= after)
    };
    if !applications.iter().any(changed) {
        return Vec::new();
    }
    let mut camp = Camp::default();
    // Fins écrites dans les autres journaux, quelques secondes avant celui-ci.
    let mut ends = Vec::new();
    let mut last = 0;
    for path in log_files(session, "backend") {
        each_line(&path, |line| {
            camp.request(line);
            if line.contains("---> Request") {
                let at = log_time(line).unwrap_or(0);
                last = last.max(at);
                if line.contains("/client/match/local/end") {
                    ends.push(at);
                }
            }
        });
    }
    for path in log_files(session, "notifications") {
        each_line(&path, |line| {
            if line.contains("Got notification | UserMatchOver") {
                ends.extend(log_time(line));
            }
        });
    }
    ends.sort_unstable();
    let mut mode = None;
    let mut loading = None;
    let mut found: Vec<Past> = Vec::new();
    let mut open = false;
    let close = |past: &mut Past, at: u64, closed: bool| {
        let start = past.raid.at;
        let written = ends.iter().rfind(|end| (start..=at).contains(end));
        past.raid.seconds = written.unwrap_or(&at).saturating_sub(start) / 1000;
        past.closed = closed || written.is_some();
    };
    for path in &applications {
        each_line(path, |line| {
            let side = camp.side();
            let fresh = camp.prepared_now();
            camp.line(line);
            let Some(event) = parse(line) else { return };
            let at = log_time(line).unwrap_or(0);
            last = last.max(at);
            match event {
                Event::Mode(new) => mode = new,
                Event::Loading(new) => loading = Some(new),
                Event::RaidStarting => {}
                Event::Transit => open = !found.is_empty(),
                Event::RaidStarted => {
                    let (Some(mode), Some(map)) = (mode, loading.clone()) else {
                        return;
                    };
                    if let Some(past) = found.last_mut().filter(|_| open) {
                        if past.maps.last() != Some(&map) {
                            past.maps.push(map);
                        }
                        return;
                    }
                    open = true;
                    found.push(Past {
                        mode,
                        maps: vec![map],
                        raid: Raid {
                            at,
                            side: side.map(|(_, side)| side),
                            ..Raid::default()
                        },
                        closed: false,
                        fresh,
                    });
                }
                Event::RaidEnded => {
                    if let Some(past) = found.last_mut().filter(|_| open) {
                        close(past, at, true);
                    }
                    open = false;
                }
            }
        });
    }
    if let Some(past) = found.last_mut().filter(|_| open) {
        close(past, last, false);
    }
    for past in &mut found {
        past.raid.at = platform::local_to_utc(past.raid.at);
    }
    found.retain(|p| p.raid.at > since);
    found
}

/// Reporte dans les profils les parties retrouvées, dès que les cartes sont connues.
fn take_raids(shared: &Shared) -> bool {
    let mut state = shared.lock();
    if state.past.is_empty() {
        return false;
    }
    let Some(data) = state.data.clone() else {
        return false;
    };
    let past = std::mem::take(&mut state.past);
    // Le setup réécrit le profil : attendre sa fin.
    let importing = state.importing;
    let (wait, ready): (Vec<_>, Vec<_>) = past.into_iter().partition(|p| importing[rank(p.mode)]);
    state.past = wait;
    let mut added = 0;
    for mode in [GameMode::Regular, GameMode::Pve] {
        let mine = ready.iter().filter(|p| p.mode == mode);
        let raids = mine.map(|p| Raid {
            maps: p.maps.iter().filter_map(|m| find(&data, m)).collect(),
            ..p.raid.clone()
        });
        let raids: Vec<_> = raids.collect();
        if raids
            .iter()
            .any(|r| r.at > state.profiles.get(mode).raids_since)
        {
            added += state.profiles.edit(mode).add_past_raids(raids);
        }
    }
    added > 0
}

/// De quoi savoir si la partie se joue en PMC ou en Scav. Le jeu ne l'écrit pas ; mais avant une
/// partie en PMC, et jamais en Scav, il demande le prix de l'assurance (vérifié sur 50 parties).
#[derive(Default)]
struct Camp {
    /// Prix de l'assurance demandés, puis écrans de préparation d'une partie.
    insured: Vec<u64>,
    prepared: Vec<u64>,
    /// Personnage choisi dans les menus : toujours le PMC.
    own: Option<String>,
    /// Début du dernier chargement, et lancement de la partie d'avant.
    scene: u64,
    before: u64,
    /// Personnage de la partie, donné par les serveurs du jeu seulement.
    exact: Option<Side>,
}

impl Camp {
    /// Ligne du journal des échanges avec les serveurs.
    fn request(&mut self, line: &str) {
        if !line.contains("---> Request") {
            return;
        }
        let list = if line.contains("/client/insurance/items/list/cost") {
            &mut self.insured
        } else if line.contains("/client/raid/configuration") {
            &mut self.prepared
        } else {
            return;
        };
        list.extend(log_time(line));
    }

    fn line(&mut self, line: &str) {
        let id = |mark: &str| {
            let (_, rest) = line.split_once(mark)?;
            let id = rest.split([' ', ',', '|']).next()?;
            (!id.is_empty()).then(|| id.to_owned())
        };
        if line.contains("|scene preset path:") {
            self.scene = log_time(line).unwrap_or(0);
            self.exact = None;
        } else if let Some(own) = id("|CompleteSelectedProfile ProfileId:") {
            self.own = Some(own);
        } else if let Some(played) = id("profileStatus: 'Profileid: ") {
            let same = self.own.as_ref().map(|own| *own == played);
            self.exact = same.map(|same| if same { Side::Pmc } else { Side::Scav });
        } else if line.contains("|application|GameStarted") {
            self.before = log_time(line).unwrap_or(0);
        }
    }

    /// La partie a été préparée dans les menus.
    fn prepared_now(&self) -> bool {
        let menus = self.before..self.scene;
        let mut times = self.insured.iter().chain(&self.prepared);
        times.any(|t| menus.contains(t))
    }

    fn side(&self) -> Option<(Origin, Side)> {
        if let Some(side) = self.exact {
            return Some((Origin::Server, side));
        }
        let menus = |times: &[u64]| times.iter().any(|t| (self.before..self.scene).contains(t));
        if menus(&self.insured) {
            Some((Origin::Menus, Side::Pmc))
        } else {
            // Sans écran de préparation : retour dans une partie après un plantage.
            menus(&self.prepared).then_some((Origin::Menus, Side::Scav))
        }
    }
}

#[derive(Default)]
struct Tail {
    path: PathBuf,
    position: u64,
    /// Fin de fichier sans retour à la ligne : le jeu est en train d'écrire.
    partial: Vec<u8>,
    /// Suite du journal, apparue depuis.
    next: Vec<PathBuf>,
}

impl Tail {
    /// Suit le dernier de ces fichiers ; `skip` ignore ce qu'il contient déjà. Celui qui était suivi
    /// est d'abord lu jusqu'au bout.
    fn follow(&mut self, mut files: Vec<PathBuf>, skip: bool) {
        if let Some(at) = files.iter().position(|f| *f == self.path) {
            self.next = files.split_off(at + 1);
        } else if let Some(path) = files.pop() {
            let position = if skip {
                fs::metadata(&path).map_or(0, |m| m.len())
            } else {
                0
            };
            *self = Self {
                path,
                position,
                ..Self::default()
            };
        }
    }

    /// Lignes complètes ajoutées depuis la lecture précédente, dans tous les fichiers.
    fn lines(&mut self) -> std::io::Result<Vec<String>> {
        let mut all = self.added()?;
        for path in std::mem::take(&mut self.next) {
            // Le jeu n'écrit plus dans l'ancien : sa dernière ligne est complète.
            if !self.partial.is_empty() {
                all.push(String::from_utf8_lossy(&self.partial).trim_end().to_owned());
            }
            *self = Self {
                path,
                ..Self::default()
            };
            // Illisible pour l'instant : il sera repris ici, et la suite après lui.
            let Ok(lines) = self.added() else { break };
            all.extend(lines);
        }
        Ok(all)
    }

    fn added(&mut self) -> std::io::Result<Vec<String>> {
        let mut file = File::open(&self.path)?;
        if file.metadata()?.len() < self.position {
            self.position = 0;
            self.partial.clear();
        }
        file.seek(SeekFrom::Start(self.position))?;
        self.position += file.read_to_end(&mut self.partial)? as u64;
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            return Ok(Vec::new());
        };
        let rest = self.partial.split_off(end + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        let text = String::from_utf8_lossy(&complete);
        Ok(text.lines().map(str::to_owned).collect())
    }
}

/// Une session du jeu, du lancement à la fermeture.
#[derive(Default)]
struct Session {
    dir: PathBuf,
    application: Tail,
    backend: Tail,
    camp: Camp,
    notifications: Tail,
    messages: Notifications,
    /// Changements de mode de jeu, avec leur date.
    modes: Vec<(u64, Option<GameMode>)>,
    announced: Option<Loading>,
    last_map: Option<String>,
    events: Vec<(GameMode, QuestEvent)>,
    /// La partie annoncée est déjà finie : la carte n'a plus à s'ouvrir.
    over: bool,
}

/// Fenêtre du jeu pendant une partie. Jamais vue, elle ne dit rien : le jeu tourne peut-être sur
/// un autre PC, dont les journaux sont partagés.
#[derive(Default)]
struct Presence {
    seen: bool,
    missing: u32,
}

impl Presence {
    /// Vrai quand le jeu s'est fermé en pleine partie.
    fn gone(&mut self, raid: bool, open: bool) -> bool {
        if !raid {
            *self = Self::default();
            return false;
        }
        self.seen |= open;
        self.missing = if open { 0 } else { self.missing + 1 };
        let gone = self.seen && self.missing >= GONE;
        if gone {
            *self = Self::default();
        }
        gone
    }
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    let mut session = Session::default();
    // Dossier dont les anciennes sessions ont été relues, ou le sont en ce moment.
    let mut scanned = None;
    // À recopier sur TarkovTracker dès que son mode sera choisi.
    let mut unsent = Vec::new();
    let mut first = true;
    let mut presence = Presence::default();
    let mut follower = diary::Follower::default();
    loop {
        let game_dir = shared.lock().settings.game_dir.clone();
        let logs = find_logs(&game_dir);
        let found = Some(logs.is_some());
        let mut changed = {
            let mut state = shared.lock();
            std::mem::replace(&mut state.journal, found) != found
        };
        if let Some(logs) = &logs
            && (scanned.as_ref() != Some(logs) || std::mem::take(&mut shared.lock().reread))
        {
            scanned = Some(logs.clone());
            read_history(shared, logs.clone());
        }
        if let Some(dir) = logs.as_deref().and_then(latest) {
            changed |= session.read(shared, dir, first);
        }
        first = false;
        if presence.gone(shared.lock().raid.is_some(), platform::game_open()) {
            // Fermé en pleine partie, le jeu n'en écrit pas la fin.
            session.over = true;
            shared.lock().leave_raid();
            changed = true;
        }
        changed |= session.resync(shared);
        changed |= session.show_map(shared);
        for (mode, event) in std::mem::take(&mut session.events) {
            let history = &mut shared.lock().history[rank(mode)];
            // L'historique a pu lire cette session avant.
            if !history.contains(&event) {
                history.push(event);
            }
        }
        changed |= take_history(shared, &mut unsent);
        changed |= place_news(shared);
        changed |= take_raids(shared);
        send_quests(shared, &mut unsent);
        follower.look(&shared.lock());
        if changed {
            repaint();
        }
        std::thread::sleep(PERIOD);
    }
}

/// Le résumé des quêtes n'apparaît que par-dessus le jeu.
fn place_news(shared: &Shared) -> bool {
    if shared.lock().news.is_none() {
        return false;
    }
    let area = platform::game_in_front().then(platform::front_area);
    let mut state = shared.lock();
    let over = state.news.take_if(|n| n.over()).is_some();
    over || state.news.as_mut().is_some_and(|n| n.place(area.flatten()))
}

/// Relit les anciennes sessions, sur un fil à part. Ce qui arrive entre-temps attend sa fin : les
/// dates doivent être prises dans l'ordre.
fn read_history(shared: &Shared, logs: PathBuf) {
    let (since, raids, run) = {
        let mut state = shared.lock();
        state.history_read = false;
        state.history_run += 1;
        let seen = [GameMode::Regular, GameMode::Pve].map(|mode| {
            if state.importing[rank(mode)] {
                0
            } else {
                state.profiles.get(mode).seen
            }
        });
        let raids = [GameMode::Regular, GameMode::Pve].map(|m| state.profiles.get(m).raids_since);
        (
            seen[0].min(seen[1]),
            raids[0].min(raids[1]),
            state.history_run,
        )
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let found = history(&logs, since);
        let mut state = shared.lock();
        if state.history_run != run {
            return;
        }
        for (all, found) in state.history.iter_mut().zip(found) {
            all.extend(found);
            all.sort_by_key(|e| e.at);
            // La session en cours est lue des deux côtés.
            all.dedup();
        }
        state.history_read = true;
        drop(state);
        let past = past_raids(&logs, raids);
        let mut state = shared.lock();
        if state.history_run == run {
            state.past = past;
        }
    });
}

type Unsent = Vec<(GameMode, (String, Option<QuestState>))>;

/// Reporte dans les profils ce que les journaux ont donné.
fn take_history(shared: &Shared, unsent: &mut Unsent) -> bool {
    let mut state = shared.lock();
    let Some(data) = state.data.clone().filter(|_| state.history_read) else {
        return false;
    };
    // Les missions quotidiennes ne sont pas au catalogue.
    let known = |e: &QuestEvent| data.game.quests.iter().any(|q| q.id == e.id);
    let mut any = false;
    for mode in [GameMode::Regular, GameMode::Pve] {
        if state.importing[rank(mode)] || state.history[rank(mode)].is_empty() {
            continue;
        }
        let mut events = std::mem::take(&mut state.history[rank(mode)]);
        events.sort_by_key(|e| e.at);
        events.retain(known);
        if !state.settings.auto_quests {
            // Pas voulus : ils ne doivent pas non plus revenir plus tard.
            let last = events.last().map_or(0, |e| e.at);
            if last > state.profiles.get(mode).seen {
                state.profiles.edit(mode).seen = last;
            }
            continue;
        }
        let changed = state.apply_events(mode, &events);
        any |= !changed.is_empty();
        for event in &changed {
            let name = data.game.quest(&event.id).map_or("?", |q| &q.name);
            let (mode, state, id) = (mode.as_str(), event.state, &event.id);
            diary::note(&format!(
                "Journaux du jeu ({mode}) : {name} {state:?}, {id}"
            ));
        }
        state.announce(mode, &changed);
        let closed = changed.into_iter().filter(|e| e.state != QuestState::Taken);
        unsent.extend(closed.map(|e| (mode, (e.id, Some(e.state)))));
    }
    any
}

/// Ceux de l'autre mode attendent que l'utilisateur y passe.
fn send_quests(shared: &Shared, unsent: &mut Unsent) {
    let mode = {
        let state = shared.lock();
        let ready =
            matches!(state.tracker, TrackerStatus::Connected { can_write, .. } if can_write);
        if unsent.is_empty() || !ready {
            return;
        }
        state.settings.mode
    };
    let (ready, wait) = std::mem::take(unsent)
        .into_iter()
        .partition::<Vec<_>, _>(|(m, _)| *m == mode);
    *unsent = wait;
    if !ready.is_empty() {
        shared.send(Command::Send {
            mode,
            objectives: Vec::new(),
            quests: ready.into_iter().map(|(_, quest)| quest).collect(),
        });
    }
}

impl Session {
    fn read(&mut self, shared: &Shared, dir: PathBuf, first: bool) -> bool {
        let new = dir != self.dir;
        if new {
            *self = Self {
                dir,
                ..Self::default()
            };
            let mut state = shared.lock();
            state.end_raid();
            state.start = None;
        }
        let mut changed = new;
        // Au lancement, une session finie depuis longtemps ne nous apprend rien.
        let application = log_files(&self.dir, "application");
        let skip = first && !application.last().is_some_and(|path| is_recent(path));
        // Avant l'autre journal, qui s'appuie sur ce qu'il dit.
        let backend = log_files(&self.dir, "backend");
        if !backend.is_empty() {
            self.backend.follow(backend, skip);
            for line in self.backend.lines().unwrap_or_default() {
                self.camp.request(&line);
            }
        }
        if !application.is_empty() {
            self.application.follow(application, skip);
            for line in self.application.lines().unwrap_or_default() {
                // Le début de la partie efface ce qui l'a précédée : le camp se lit avant.
                let side = self.camp.side();
                self.camp.line(&line);
                let Some(event) = parse(&line) else { continue };
                changed = true;
                if let Event::Mode(mode) = &event {
                    self.modes.push((log_time(&line).unwrap_or(0), *mode));
                }
                let at = moment(&line);
                self.apply(shared, event, side, at);
            }
        }
        let notifications = log_files(&self.dir, "notifications");
        if !notifications.is_empty() {
            self.notifications.follow(notifications, skip);
            for line in self.notifications.lines().unwrap_or_default() {
                if line.contains("Got notification | UserMatchOver") {
                    self.over = true;
                    let at = moment(&line);
                    shared.lock().leave_raid_at(at);
                }
                let Some(event) = self.messages.quest(&line) else {
                    continue;
                };
                // Un changement de mode a pu être lu avant une quête qui le précède.
                if let Some(mode) = mode_at(&self.modes, event.at) {
                    self.events.push((mode, event));
                }
            }
        }
        changed
    }

    fn apply(&mut self, shared: &Shared, event: Event, side: Option<(Origin, Side)>, at: u64) {
        diary::note(&format!("Journaux du jeu : {event:?}, camp {side:?}"));
        let mut state = shared.lock();
        match event {
            Event::Loading(loading) => {
                // Un nouveau chargement, même de la même carte, doit la réafficher.
                if matches!(loading, Loading::Scene(_)) {
                    self.last_map = None;
                    state.new_raid();
                }
                self.announced = Some(loading);
                self.over = false;
            }
            Event::Mode(mode) => {
                state.game_mode = mode;
            }
            Event::RaidStarting => {
                state.new_raid();
                state.countdown = true;
                state.set_side(side);
                state.scan_exits(STARTING_SCAN);
            }
            Event::RaidStarted => {
                state.set_side(side);
                state.start_raid_at(at);
                if state.exits.is_none() {
                    state.scan_exits(STARTED_SCAN);
                } else if state.raid_end.is_none() {
                    // La liste a été lue pendant le compte à rebours, le minuteur à l'arrêt.
                    state.scan_clock(STARTED_SCAN);
                }
            }
            Event::Transit => state.resume_raid(),
            Event::RaidEnded => {
                self.over = true;
                state.leave_raid_at(at);
            }
        }
    }

    /// Revient à la carte de la partie si l'utilisateur en a ouvert une autre.
    fn resync(&mut self, shared: &Shared) -> bool {
        let mut state = shared.lock();
        if !std::mem::take(&mut state.resync) {
            return false;
        }
        if let Some(map) = state.raid_map.clone() {
            state.settings.map = map;
        }
        true
    }

    fn show_map(&mut self, shared: &Shared) -> bool {
        let mut state = shared.lock();
        // Gardé tant que les données ne sont pas chargées.
        let (Some(data), Some(loading)) = (&state.data, &self.announced) else {
            return false;
        };
        let map = find(data, loading);
        self.announced = None;
        state.raid_map.clone_from(&map);
        // Le jeu annonce la carte deux fois : ne pas défaire un choix fait entre-temps.
        if map.is_none() || map == self.last_map {
            return false;
        }
        if state.settings.open_on_raid && !self.over {
            state.open_map(None);
        }
        state.settings.map = map.clone().unwrap_or_default();
        // Une nouvelle partie sur la même carte est aussi une arrivée.
        state.settings.labyrinth_off.clear();
        self.last_map = map;
        true
    }
}

fn is_recent(path: &Path) -> bool {
    let modified = fs::metadata(path).and_then(|m| m.modified());
    let age = modified.map(|date| SystemTime::now().duration_since(date).unwrap_or_default());
    age.is_ok_and(|age| age < RECENT)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn excerpts_name_nobody() {
        let logs = tempfile::tempdir().unwrap();
        let logs = logs.path().join("Logs");
        let session = logs.join("log_2027.01.01_10-00-00_1.0.0.0.1");
        fs::create_dir_all(&session).unwrap();
        let (own, scav) = ("0123456789abcdef01234567", "0123456789abcdef01234568");
        let text = format!(
            "2027-01-01 10:00:00.000|1|Info|application|CompleteSelectedProfile ProfileId:{own} \
             AccountId:1\n\
             2027-01-01 10:00:01.000|1|Info|application|Autre chose {own}\n\
             2027-01-01 10:00:02.000|1|Info|application|TRACE-NetworkGameCreate profileStatus: \
             'Profileid: {scav}, Status: Busy, Ip: 1.2.3.4, Ip: 5.6.7.8, Location: bigmap, Sid: FR_9, \
             shortId: AB'\n"
        );
        fs::write(session.join("a application_000.log"), text).unwrap();
        let found = excerpts(&logs.to_string_lossy());
        assert_eq!(found.len(), 1);
        let text = &found[0].1;
        assert_eq!(text.lines().count(), 2);
        assert!(
            text.contains("ProfileId:<personnage 1> AccountId:<retiré>\n"),
            "{text}"
        );
        assert!(text.contains("'Profileid: <personnage 2>, Status") && text.contains("bigmap"));
        for hidden in [own, scav, "1.2.3.4", "5.6.7.8", "FR_9"] {
            assert!(!text.contains(hidden), "{hidden}");
        }
    }

    #[test]
    fn a_closed_game_ends_the_raid() {
        let mut presence = Presence::default();
        // Jamais vue : un jeu lancé sur un autre PC.
        assert!((0..20).all(|_| !presence.gone(true, false)));
        assert!(!presence.gone(true, true));
        assert!((1..GONE).all(|_| !presence.gone(true, false)));
        assert!(presence.gone(true, false));
        assert!(!presence.gone(true, true));
        assert!(!presence.gone(false, false));
        assert!((0..20).all(|_| !presence.gone(true, false)));
    }

    #[test]
    fn a_scav_has_nothing_to_insure() {
        let mut camp = Camp::default();
        let at = |time: &str, text: &str| format!("2025-01-01 12:{time}|1.3|Info|{text}");
        let scene = "application|scene preset path:maps/x.bundle rcid:x";
        let ask = |url: &str| {
            format!("backend|---> Request HTTPS, id [1]: URL: https://x/client/{url}. ")
        };
        let play = |camp: &mut Camp, start: u32, urls: &[&str], id: Option<&str>| {
            for url in urls {
                camp.request(&at(&format!("{start}:00.1"), &ask(url)));
            }
            camp.line(&at(&format!("{start}:10.1"), scene));
            // Demandé aussi pendant le chargement, quel que soit le camp.
            camp.request(&at(&format!("{start}:20.1"), &ask("raid/configuration")));
            if let Some(id) = id {
                let line = format!(
                    "application|TRACE-NetworkGameCreate profileStatus: 'Profileid: {id}, Status"
                );
                camp.line(&at(&format!("{start}:21.1"), &line));
            }
            let side = camp.side();
            camp.line(&at(&format!("{start}:30.1"), "application|GameStarted:1"));
            side
        };
        let (cost, ready) = ("insurance/items/list/cost", "raid/configuration");
        let pmc = Some((Origin::Menus, Side::Pmc));
        assert_eq!(play(&mut camp, 10, &[cost, ready], None), pmc);
        assert_eq!(
            play(&mut camp, 11, &[ready], None),
            Some((Origin::Menus, Side::Scav))
        );
        assert_eq!(play(&mut camp, 12, &[], None), None);
        camp.line(&at(
            "13:00.1",
            "application|CompleteSelectedProfile ProfileId:me AccountId:1",
        ));
        let server = |side| Some((Origin::Server, side));
        assert_eq!(play(&mut camp, 14, &[], Some("me")), server(Side::Pmc));
        assert_eq!(
            play(&mut camp, 15, &[cost], Some("other")),
            server(Side::Scav)
        );
        assert_eq!(play(&mut camp, 16, &[cost], None), pmc);
    }

    /// Camp de chaque partie de vrais journaux :
    /// `TMO_LOGS=<dossier> cargo test --release -p tmo-app camps -- --ignored --nocapture`
    #[test]
    #[ignore = "journaux du jeu nécessaires"]
    fn camps_of_real_logs() {
        let logs = std::env::var("TMO_LOGS").expect("TMO_LOGS");
        let mut sessions: Vec<_> = fs::read_dir(logs).unwrap().flatten().collect();
        sessions.sort_by_key(|e| e.path());
        for session in sessions.iter().map(|e| e.path()).filter(|p| p.is_dir()) {
            let mut camp = Camp::default();
            for path in log_files(&session, "backend") {
                each_line(&path, |line| camp.request(line));
            }
            for path in log_files(&session, "application") {
                each_line(&path, |line| {
                    let side = camp.side();
                    if line.contains("|application|GameStarted") {
                        println!("{} {side:?}", &line[..16]);
                    }
                    camp.line(line);
                });
            }
        }
    }

    #[test]
    fn past_raids_of_a_session() {
        let logs = tempfile::tempdir().unwrap();
        let write = |dir: &str, kind: &str, lines: &[(&str, &str)]| {
            let dir = logs.path().join(dir);
            fs::create_dir_all(&dir).unwrap();
            let lines = lines
                .iter()
                .map(|(time, text)| format!("2025-01-01 {time}.000 +00:00|1.4|Info|{text}\n"));
            let text: String = lines.collect();
            fs::write(dir.join(format!("x {kind}_000.log")), text).unwrap();
        };
        let scene = "application|scene preset path:maps/a.bundle rcid:a";
        let other = "application|scene preset path:maps/b.bundle rcid:b";
        let menu = "application|PrepareSelectedProfileLocally ProfileId:x";
        let started = "application|GameStarted:1";
        write(
            "log_1",
            "application",
            &[
                ("10:00:00", "application|Session mode: Pve"),
                ("10:05:00", scene),
                ("10:06:00", started),
                ("10:26:10", menu),
                // Un transit, puis le jeu plante.
                ("11:00:00", scene),
                ("11:01:00", started),
                ("11:09:58", menu),
                (
                    "11:10:00",
                    "application|Transit reconnect status:Busy location:b",
                ),
                ("11:10:00", other),
                ("11:11:00", started),
            ],
        );
        let ask = |url: &str| {
            format!("backend|---> Request HTTPS, id [1]: URL: https://x/client/{url}. ")
        };
        let (cost, ready, end) = (
            ask("insurance/items/list/cost"),
            ask("raid/configuration"),
            ask("match/local/end"),
        );
        write(
            "log_1",
            "backend",
            &[
                ("10:04:00", &cost),
                ("10:04:30", &ready),
                ("10:26:00", &end),
                ("10:59:00", &ready),
                ("11:20:00", &ask("x")),
            ],
        );
        // Retour dans la partie, puis sa fin.
        write(
            "log_2",
            "application",
            &[
                ("11:22:00", "application|Session mode: Pve"),
                ("11:25:00", other),
                ("11:26:00", started),
                ("11:41:00", menu),
            ],
        );
        let found = past_raids(logs.path(), 0);
        let short: Vec<_> = found
            .iter()
            .map(|p| (p.maps.len(), p.raid.side, p.raid.seconds / 60, p.closed))
            .collect();
        let expected = [
            (1, Some(Side::Pmc), 20, true),
            (2, Some(Side::Scav), 40, true),
        ];
        assert_eq!(short, expected);
        assert_eq!(past_raids(logs.path(), found[0].raid.at).len(), 1);
    }

    /// Parties retrouvées dans de vrais journaux :
    /// `TMO_LOGS=<dossier> cargo test --release -p tmo-app raids_of_real -- --ignored --nocapture`
    #[test]
    #[ignore = "journaux du jeu nécessaires"]
    fn raids_of_real_logs() {
        let logs = std::env::var("TMO_LOGS").expect("TMO_LOGS");
        let clock = std::time::Instant::now();
        let found = past_raids(Path::new(&logs), 0);
        println!("{} parties en {:?}", found.len(), clock.elapsed());
        for p in found {
            let at = tmo_core::date(p.raid.at);
            let minutes = p.raid.seconds / 60;
            println!(
                "{at:?} {:?} {:?} {minutes} min {:?} {} {}",
                p.mode, p.raid.side, p.maps, p.closed, p.fresh
            );
        }
    }

    const SCENE: &str = "2025-01-01 12:00:00.123 +01:00|0.16.0.0.1|Info|application|scene preset path:maps/customs_preset.bundle rcid:customs.scenespreset.asset\n";
    const LOCATION: &str = "2025-01-01 12:01:00.123 +01:00|0.16.0.0.1|Debug|application|TRACE-NetworkGameCreate profileStatus: 'Profileid: x, Status: Busy, RaidMode: Online, Ip: 1.2.3.4, Port: 17000, Location: bigmap, Sid: s, GameMode: deathmatch, shortId: ABC123'\n";

    #[test]
    fn events() {
        let scene = Loading::Scene("maps/customs_preset.bundle".into());
        assert_eq!(parse(SCENE), Some(Event::Loading(scene)));
        let location = Loading::Location("bigmap".into());
        assert_eq!(parse(LOCATION), Some(Event::Loading(location)));
        let line = |text: &str| parse(&format!("2025-01-01 12:00:00.1 +01:00|0.16|Info|{text}"));
        let pve = Some(Event::Mode(Some(GameMode::Pve)));
        assert_eq!(line("application|Session mode: Pve"), pve);
        assert_eq!(
            line("application|Session mode: PvpSeason"),
            Some(Event::Mode(None))
        );
        assert_eq!(line("application|GameStarted:"), Some(Event::RaidStarted));
        assert_eq!(line("application|GameStarting"), Some(Event::RaidStarting));
        let select = "application|SelectProfile ProfileId:a AccountId:1";
        assert_eq!(line(select), Some(Event::RaidEnded));
    }

    #[test]
    fn quest_messages() {
        let message = |kind: u32| {
            format!(
                "2025-01-01 12:00:00.500|Info|push-notifications|Got notification | ChatMessageReceived\n{{\n  \"type\": \"new_message\",\n  \"message\": {{\n    \"type\": {kind},\n    \"templateId\": \"5936d90786f7742b1420ba5b successMessageText 0\"\n  }}\n}}\n"
            )
        };
        let mut reader = Notifications::default();
        let text = format!(
            "{}2025|Got notification | UserMatchOver\n{{\n}}\n{}",
            message(10),
            message(12)
        );
        let found: Vec<_> = text.lines().filter_map(|l| reader.quest(l)).collect();
        let states: Vec<_> = found.iter().map(|e| e.state).collect();
        assert_eq!(states, [QuestState::Taken, QuestState::Done]);
        assert_eq!(found[0].id, "5936d90786f7742b1420ba5b");
        assert_eq!(Some(found[0].at), log_time("2025-01-01 12:00:00.500|"));
    }

    #[test]
    fn old_sessions_with_their_mode() {
        let dir = tempfile::tempdir().unwrap();
        let session = |name: &str, application: &str, notifications: &str| {
            let dir = dir.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("a application_000.log"), application).unwrap();
            fs::write(dir.join("a push-notifications_000.log"), notifications).unwrap();
        };
        let mode = |time: &str, mode: &str| {
            format!("2025-01-01 {time}.000|0.16|Info|application|Session mode: {mode}\n")
        };
        let quest = |time: &str, kind: u32, id: &str| {
            format!(
                "2025-01-01 {time}.000|0.16|Info|push-notifications|Got notification | \
                 ChatMessageReceived\n{{\n  \"message\": {{\n    \"type\": {kind},\n    \
                 \"templateId\": \"{id} description\"\n  }}\n}}\n"
            )
        };
        let changing = format!(
            "{}{}{}",
            mode("10:00:00", "Pve"),
            mode("11:00:00", "Regular"),
            mode("12:00:00", "PvpSeason")
        );
        let quests = format!(
            "{}{}{}",
            quest("10:30:00", 10, "a"),
            quest("11:30:00", 12, "b"),
            quest("12:30:00", 12, "saison")
        );
        session("log_2", &changing, &quests);
        session(
            "log_1",
            &mode("08:00:00", "Pve"),
            &quest("09:00:00", 11, "c"),
        );
        let ids = |events: &[QuestEvent]| -> Vec<String> {
            events.iter().map(|e| e.id.clone()).collect()
        };
        let [pvp, pve] = history(dir.path(), 0);
        assert_eq!(
            (ids(&pvp), ids(&pve)),
            (vec!["b".into()], vec!["c".into(), "a".into()])
        );
        assert_eq!(pve[0].state, QuestState::Failed);
        let [pvp, pve] = history(dir.path(), log_time("2025-01-01 10:30:00.000|").unwrap());
        assert_eq!((pvp.len(), pve.len()), (1, 0));
    }

    #[test]
    fn follows_the_latest_session() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("Logs").join("log_2025.01.01_9-00-00_0.16");
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("x errors.log"), SCENE).unwrap();
        let path = session.join("x application_000.log");
        let mut file = File::create(&path).unwrap();
        let logs = find_logs(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(latest(&logs), Some(session.clone()));
        assert_eq!(
            log_files(&session, "application"),
            std::slice::from_ref(&path)
        );
        assert_eq!(find_logs(logs.to_str().unwrap()), Some(logs));

        let mut tail = Tail::default();
        tail.follow(vec![path], false);
        // Une ligne coupée en deux n'est lue qu'une fois complète.
        let (start, end) = LOCATION.split_at(LOCATION.len() - 60);
        write!(file, "{SCENE}{start}").unwrap();
        assert_eq!(tail.lines().unwrap(), [SCENE.trim_end()]);
        write!(file, "{end}").unwrap();
        assert_eq!(tail.lines().unwrap(), [LOCATION.trim_end()]);
        assert!(tail.lines().unwrap().is_empty());

        // Deux nouveaux fichiers d'un coup : la fin du premier n'est pas perdue.
        write!(file, "fin\ncoupée").unwrap();
        fs::write(session.join("x application_001.log"), "un\n").unwrap();
        fs::write(session.join("x application_002.log"), "deux\ntr").unwrap();
        tail.follow(log_files(&session, "application"), false);
        assert_eq!(tail.lines().unwrap(), ["fin", "coupée", "un", "deux"]);
        fs::write(session.join("x application_002.log"), "deux\ntrois\n").unwrap();
        tail.follow(log_files(&session, "application"), false);
        assert_eq!(tail.lines().unwrap(), ["trois"]);

        // Un fichier illisible un moment n'est pas sauté.
        let late = session.join("x application_003.log");
        fs::write(session.join("x application_004.log"), "cinq\n").unwrap();
        let mut files = log_files(&session, "application");
        files.insert(files.len() - 1, late.clone());
        tail.follow(files, false);
        assert!(tail.lines().unwrap().is_empty());
        fs::write(late, "quatre\n").unwrap();
        tail.follow(log_files(&session, "application"), false);
        assert_eq!(tail.lines().unwrap(), ["quatre", "cinq"]);
    }
}
