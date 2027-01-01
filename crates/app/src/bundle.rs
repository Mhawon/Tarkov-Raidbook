//! Rapport de fonctionnement : un `.zip` créé à la main depuis les réglages, à envoyer soi-même. Il
//! réunit le journal de l'outil, les profils et ce que le jeu a écrit d'utile.
//!
//! Rien n'est envoyé par l'outil. Tokens, nom du compte Windows, adresses et identifiants de
//! personnage sont retirés.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flate2::{Compression, Crc, write::DeflateEncoder};
use tmo_core::{GameMode, Lang, Rules, Status, now};

use crate::diary::{self, BAD};
use crate::state::{Shared, State};
use crate::text::{tr, trader_name};
use crate::update::VERSION;
use crate::{journal, platform};

/// Copies de secours jointes, par mode de jeu : elles montrent quand une donnée a disparu.
const COPIES: usize = 3;
/// Échecs repris dans le résumé.
const ERRORS: usize = 40;

const ABOUT: &str = "\
Rapport de Tarkov Raidbook, créé à la main depuis les réglages. L'outil ne l'a envoyé à personne.

resume.txt            à lire en premier : état de l'outil, réglages utiles, derniers échecs
journal/evenements    ce qui s'est passé dans l'outil ; « ! » devant ce qui a échoué
journal/lectures      texte lu à l'écran (OCR), par sujet ; aucune image
quetes.txt            état de chaque quête du mode affiché, avec ce qui la bloque
reglages.json         réglages, sans les tokens
profils/              progression des deux modes, et copies de secours récentes
jeu/                  lignes utiles des journaux du jeu, dernières sessions
fichiers.txt          noms, tailles et dates des fichiers de l'outil

Heures des journaux de l'outil en temps universel (UTC).
Retirés : tokens TarkovTracker, nom du compte Windows, adresse IP, identifiants de personnage.
Présents : progression, parties jouées, et pseudonymes lus sur les écrans de fin de partie.
";

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Bundle {
    #[default]
    Off,
    Running,
    Done(PathBuf),
    Failed(String),
}

type File = (String, Vec<u8>);

/// Prépare le rapport sur un fil à part. `screen` décrit l'affichage, connu de l'interface seule.
pub fn start(shared: &Shared, screen: String, repaint: impl Fn() + Send + 'static) {
    shared.lock().bundle = Bundle::Running;
    let shared = shared.clone();
    std::thread::spawn(move || {
        let files = files(&shared, &screen);
        let (at, dir) = (now(), shared.dir());
        let name = diary::stamp(at).replace(':', "").replace(' ', "-");
        let name = format!("tarkov-raidbook-rapport-{name}.zip");
        let folder = platform::desktop_dir().filter(|d| d.is_dir());
        let path = folder.unwrap_or_else(|| dir.to_owned()).join(name);
        let result = archive(&files, at).and_then(|bytes| fs::write(&path, bytes));
        shared.lock().bundle = match result {
            Ok(()) => {
                diary::note("Rapport créé");
                Bundle::Done(path)
            }
            Err(error) => {
                diary::fail(&format!("rapport : {error}"));
                Bundle::Failed(error.to_string())
            }
        };
        repaint();
    });
}

pub fn about(lang: Lang, bundle: &Bundle) -> String {
    match bundle {
        Bundle::Off => tr(
            lang,
            "Un .zip sur le Bureau, à envoyer pour signaler un problème : journal de l'outil, \
             textes lus à l'écran, erreurs, réglages, quêtes et parties. Sans token, ni image, ni \
             nom de compte Windows. L'outil n'envoie rien.",
            "A .zip on the Desktop, to send when reporting a problem: tool log, texts read on \
             screen, errors, settings, quests and raids. No token, image or Windows account name. \
             The tool sends nothing.",
        )
        .to_owned(),
        Bundle::Running => tr(lang, "Création en cours…", "Being created…").to_owned(),
        Bundle::Done(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("{} {name}", tr(lang, "Créé :", "Created:"))
        }
        Bundle::Failed(error) => {
            format!("{} {error}", tr(lang, "Échec :", "Failed:"))
        }
    }
}

fn files(shared: &Shared, screen: &str) -> Vec<File> {
    let dir = shared.dir();
    let (settings, profiles, head, quests) = {
        let state = shared.lock();
        (
            state.settings.clone(),
            state.profiles.clone(),
            head(&state, screen),
            state.data.clone(),
        )
    };
    let mut all: Vec<(String, String)> = Vec::new();
    let logs = texts(&diary::folder(dir), "log");
    let read = |start: &str| {
        let wanted = logs.iter().filter(|(name, _)| name.starts_with(start));
        // « evenements-avant » précède « evenements » dans le temps comme dans l'alphabet.
        wanted.map(|(_, text)| text.as_str()).collect::<String>()
    };
    let error = fs::read_to_string(dir.join("error.txt")).ok();
    let game = journal::excerpts(&settings.game_dir);
    let mut summary = head;
    let _ = writeln!(summary, "\n== Journaux du jeu ==");
    for (name, text) in &game {
        let _ = writeln!(summary, "{name} : {} lignes utiles", text.lines().count());
    }
    if let Some(error) = &error {
        let _ = writeln!(summary, "\n== Dernier échec au lancement ==\n{error}");
    }
    summary += &failures(&read("evenements"));
    summary += &readings(&read("lectures"));
    all.push(("LISEZMOI.txt".into(), ABOUT.to_owned()));
    all.push(("resume.txt".into(), summary));
    for (name, text) in logs {
        all.push((format!("journal/{name}"), text));
    }
    all.extend(error.map(|e| ("error.txt".to_owned(), e)));
    if let Some(data) = quests {
        let profile = profiles.get(data.mode);
        let rules = Rules::new(&data.game.quests, profile, now());
        let mut text = format!(
            "Mode {}. Nom | marchand | état | étapes faites | ce qui bloque | identifiant\n",
            data.mode.as_str()
        );
        for quest in &data.game.quests {
            let status = rules.status(quest);
            let trader = trader_name(Lang::Fr, &quest.trader);
            let done = quest.objectives.iter().filter(|o| {
                let record = profile.objectives.get(&o.id);
                record.is_some_and(|r| r.complete)
            });
            let reasons = match status {
                Status::Locked | Status::Unsure => format!("{:?}", rules.reasons(quest)),
                _ => String::new(),
            };
            let _ = writeln!(
                text,
                "{} | {} | {status:?} | {}/{} | {reasons} | {}",
                quest.name,
                trader,
                done.count(),
                quest.objectives.len(),
                quest.id,
            );
        }
        all.push(("quetes.txt".into(), text));
    }
    let secrets: Vec<_> = [&settings.token_pvp, &settings.token_pve]
        .map(|t| t.trim().to_owned())
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect();
    let mut shown = settings;
    for token in [&mut shown.token_pvp, &mut shown.token_pve] {
        *token = if token.trim().is_empty() {
            ""
        } else {
            "<retiré>"
        }
        .to_owned();
    }
    let json = serde_json::to_string_pretty(&shown).unwrap_or_default();
    all.push(("reglages.json".into(), json));
    for mode in [GameMode::Regular, GameMode::Pve] {
        let json = serde_json::to_string_pretty(&**profiles.get(mode)).unwrap_or_default();
        all.push((format!("profils/{}.json", mode.as_str()), json));
        let mut copies = texts(&dir.join("profiles").join("backups"), "json");
        copies.retain(|(name, _)| name.starts_with(mode.as_str()));
        for (name, text) in copies.into_iter().rev().take(COPIES) {
            all.push((format!("profils/copies/{name}"), text));
        }
    }
    for (name, text) in texts(&dir.join("profiles"), "damaged") {
        all.push((format!("profils/abimes/{name}"), text));
    }
    for (name, text) in game {
        all.push((format!("jeu/{name}.txt"), text));
    }
    let mut list = String::new();
    for folder in ["", "journal", "profiles", "profiles/backups", "cache"] {
        listing(&dir.join(folder), folder, &mut list);
    }
    all.push(("fichiers.txt".into(), list));
    let clean = |(name, text): (String, String)| (name, hide(&text, &secrets).into_bytes());
    all.into_iter().map(clean).collect()
}

/// Début du résumé : la machine, puis l'état de l'outil.
fn head(state: &State, screen: &str) -> String {
    let at = now();
    let shift = (at as i64 - platform::local_to_utc(at) as i64) / 60_000;
    let settings = &state.settings;
    let cores = std::thread::available_parallelism().map_or(0, usize::from);
    let mut text = format!(
        "Tarkov Raidbook {VERSION}\nCréé le {} UTC ; heure du PC : {shift:+} min\n\
         Système : {}\nProcesseur : {cores} fils\nAffichage : {screen}\n\n== État ==\n",
        diary::stamp(at),
        platform::system(),
    );
    for (label, value) in diary::facts(state) {
        let value = if value.is_empty() { "-" } else { &value };
        let _ = writeln!(text, "{label} : {value}");
    }
    let _ = writeln!(
        text,
        "Setup en cours : PvP {}, PvE {}\nAnciens journaux relus : {}\nEssai de vitesse : {:?}",
        state.importing[0], state.importing[1], state.history_read, state.trial,
    );
    for mode in [GameMode::Regular, GameMode::Pve] {
        let pending = settings.pending(mode);
        let _ = writeln!(
            text,
            "En attente de la fin de partie ({}) : {} quêtes, {} étapes",
            mode.as_str(),
            pending.quests.len(),
            pending.objectives.len(),
        );
    }
    let _ = writeln!(
        text,
        "\n== Réglages utiles ==\nMode {}, langue {}, carte affichée {}\n\
         Suivi des quêtes {}, extractions {}, fin de partie {}, planque {}, position {}, prix {}\n\
         Dossier du jeu : {}\nRaccourcis : {} {} {}",
        settings.mode.as_str(),
        settings.lang.as_str(),
        settings.map,
        settings.auto_quests,
        settings.read_exits,
        settings.read_end,
        settings.read_hideout,
        settings.track,
        settings.prices,
        match (settings.game_dir.is_empty(), state.journal) {
            (false, _) => settings.game_dir.as_str(),
            (true, Some(true)) => "trouvé par l'outil",
            (true, Some(false)) => "introuvable, à indiquer dans les réglages",
            (true, None) => "pas encore cherché",
        },
        settings.hotkey_toggle,
        settings.hotkey_lock,
        settings.hotkey_prices,
    );
    text
}

/// Derniers échecs notés dans le journal.
fn failures(events: &str) -> String {
    let bad: Vec<_> = events
        .lines()
        .filter(|l| l.get(20..).is_some_and(|t| t.starts_with(BAD)))
        .collect();
    let mut text = format!("\n== Échecs : {} au total, les derniers ==\n", bad.len());
    for line in bad.iter().skip(bad.len().saturating_sub(ERRORS)) {
        let _ = writeln!(text, "{line}");
    }
    text
}

/// Nombre de textes lus à l'écran, et le dernier, par sujet.
fn readings(lines: &str) -> String {
    let mut topics: Vec<(&str, usize, &str)> = Vec::new();
    for line in lines.lines() {
        let Some((_, rest)) = line.split_once('[') else {
            continue;
        };
        let Some((topic, _)) = rest.split_once("] ") else {
            continue;
        };
        match topics.iter_mut().find(|(t, ..)| *t == topic) {
            Some((_, count, last)) => (*count, *last) = (*count + 1, line),
            None => topics.push((topic, 1, line)),
        }
    }
    let mut text = "\n== Lectures de l'écran ==\n".to_owned();
    for (topic, count, last) in topics {
        let _ = writeln!(text, "{topic} : {count} ; dernière : {last}");
    }
    text
}

/// Fichiers texte d'un dossier, dans l'ordre de leurs noms.
fn texts(dir: &Path, extension: &str) -> Vec<(String, String)> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let paths = entries.map(|e| e.path());
    let wanted = paths.filter(|p| p.extension().is_some_and(|e| e == extension));
    let read = |path: PathBuf| {
        let text = String::from_utf8_lossy(&fs::read(&path).ok()?).into_owned();
        Some((path.file_name()?.to_string_lossy().into_owned(), text))
    };
    let mut all: Vec<_> = wanted.filter_map(read).collect();
    // « nom-avant.log » avant « nom.log » : sans l'extension, le plus court passerait devant.
    all.sort();
    all
}

fn listing(dir: &Path, name: &str, text: &mut String) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut lines: Vec<_> = entries
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let since = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH);
            let at = diary::stamp(since.ok()?.as_millis() as u64);
            let size = if meta.is_dir() {
                "dossier".to_owned()
            } else {
                format!("{} o", meta.len())
            };
            let file = entry.file_name().to_string_lossy().into_owned();
            Some(format!("{file} | {size} | {at}\n"))
        })
        .collect();
    lines.sort();
    let _ = writeln!(text, "== {} ==", if name.is_empty() { "." } else { name });
    text.extend(lines);
}

/// Retire les tokens et le nom du compte de l'ordinateur, présent dans les chemins.
fn hide(text: &str, secrets: &[String]) -> String {
    let mut text = text.to_owned();
    for secret in secrets {
        text = text.replace(secret, "<token>");
    }
    for mark in ["users\\", "users/", "/home/"] {
        // Même longueur en octets : les positions valent pour les deux.
        let lower = text.to_ascii_lowercase();
        let (mut out, mut from) = (String::new(), 0);
        while let Some(found) = lower[from..].find(mark) {
            let start = from + found + mark.len();
            // « \\ » dans du JSON.
            let name = lower[start..].trim_start_matches(['\\', '/']);
            let start = text.len() - name.len();
            let end = name.find(['\\', '/', '"', '\n', '|']).unwrap_or(name.len());
            out += &text[from..start];
            if end > 0 {
                out += "<compte>";
            }
            from = start + end;
        }
        out += &text[from..];
        text = out;
    }
    text
}

/// Archive `.zip` : chaque fichier compressé, puis la table des fichiers.
fn archive(files: &[File], at: u64) -> io::Result<Vec<u8>> {
    /// Version 2.0 du format, et noms en UTF-8.
    const VERSION: u16 = 20;
    const UTF8: u16 = 1 << 11;
    const DEFLATE: u16 = 8;
    let (year, month, day) = tmo_core::date(at);
    let seconds = at / 1000 % 86_400;
    let time = (seconds / 3600) << 11 | (seconds / 60 % 60) << 5 | (seconds % 60 / 2);
    let date = (year - 1980).clamp(0, 127) as u16;
    let date = date << 9 | (month as u16) << 5 | day as u16;
    let size = |n: usize| u32::try_from(n).map_err(io::Error::other);
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let start = size(out.len())?;
        let mut crc = Crc::new();
        crc.update(bytes);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes)?;
        let packed = encoder.finish()?;
        let mut common = Vec::new();
        for part in [VERSION, UTF8, DEFLATE, time as u16, date] {
            common.extend(part.to_le_bytes());
        }
        for part in [crc.sum(), size(packed.len())?, size(bytes.len())?] {
            common.extend(part.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        // Aucun champ en plus.
        common.extend([0; 2]);
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(packed);
        table.extend(b"PK\x01\x02");
        table.extend(VERSION.to_le_bytes());
        table.extend(&common);
        // Commentaire, disque, attributs : rien.
        table.extend([0; 10]);
        table.extend(start.to_le_bytes());
        table.extend(name.as_bytes());
    }
    let (start, length) = (size(out.len())?, size(table.len())?);
    let count = u16::try_from(files.len()).map_err(io::Error::other)?;
    out.extend(table);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(length.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use tmo_core::Profile;

    use super::*;
    use crate::settings::Settings;
    use crate::state::Profiles;

    #[test]
    fn nothing_personal_is_left() {
        let secrets = ["PVE_abc".to_owned()];
        let clean = |text: &str| hide(text, &secrets);
        assert_eq!(clean("token=PVE_abc."), "token=<token>.");
        assert_eq!(
            clean("C:\\Users\\Jean Éric\\AppData | c:/users/jean/x"),
            "C:\\Users\\<compte>\\AppData | c:/users/<compte>/x"
        );
        assert_eq!(
            clean(r#"{"game_dir": "C:\\Users\\jean\\EFT"}"#),
            r#"{"game_dir": "C:\\Users\\<compte>\\EFT"}"#
        );
        assert_eq!(clean("/home/jean\nfin"), "/home/<compte>\nfin");
        assert_eq!(clean("rien à cacher, 12 users"), "rien à cacher, 12 users");
    }

    #[test]
    fn the_report_holds_everything_but_the_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let logs = diary::folder(dir.path());
        fs::create_dir_all(&logs).unwrap();
        let events = "2027-01-01 10:00:00 Lancement\n2027-01-01 10:00:01 ! HTTP 500\n";
        fs::write(logs.join("evenements.log"), events).unwrap();
        fs::write(logs.join("lectures.log"), "2027-01-01 10:00:00 [fin] é\n").unwrap();
        let backups = dir.path().join("profiles/backups");
        fs::create_dir_all(&backups).unwrap();
        for day in 1..=5 {
            fs::write(backups.join(format!("pve-2026-12-0{day}.json")), "{}").unwrap();
        }
        let settings = Settings {
            token_pvp: " PVP_secret ".into(),
            game_dir: "/rien/PVP_secret".into(),
            ..Settings::default()
        };
        let profiles = Profiles::new(Profile::default(), Profile::default());
        let (sender, _receiver) = mpsc::channel();
        let shared = Shared::new(settings, profiles, dir.path().to_owned(), sender);
        let files = files(&shared, "1920 × 1080");
        let text = |name: &str| {
            let (_, bytes) = files.iter().find(|(n, _)| n == name).unwrap();
            String::from_utf8(bytes.clone()).unwrap()
        };
        let summary = text("resume.txt");
        assert!(summary.contains("1920 × 1080") && summary.contains("! HTTP 500"));
        assert!(summary.contains("fin : 1 ; dernière"));
        assert!(text("reglages.json").contains("<retiré>"));
        for (name, bytes) in &files {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains("PVP_secret"), "{name}");
        }
        let copies = files.iter().filter(|(n, _)| n.contains("copies/"));
        assert_eq!(copies.count(), COPIES);
        let bytes = archive(&files, 1_735_729_200_123).unwrap();
        // Pour un contrôle avec un autre programme.
        if let Some(path) = std::env::var_os("TMO_ZIP") {
            fs::write(path, &bytes).unwrap();
        }
        assert!(bytes.starts_with(b"PK\x03\x04"));
        let end = &bytes[bytes.len() - 22..];
        assert!(end.starts_with(b"PK\x05\x06"));
        assert_eq!(usize::from(end[10]), files.len());
    }
}
