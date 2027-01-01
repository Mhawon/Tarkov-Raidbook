//! Mise à jour de l'outil : cherche une release plus récente, puis, seulement sur un clic,
//! la télécharge, la met à la place de l'exécutable et relance l'outil.
//!
//! Le dépôt est celui de `repository`, dans le `Cargo.toml` de l'espace de travail. Vide, rien
//! n'est cherché.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tmo_core::{Client, GITHUB, Lang, Release, Version, github_repo, latest_release, notes_since};

use crate::state::Shared;
use crate::text::tr;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Passé à la nouvelle version : l'ancienne n'a pas encore fini de se fermer.
pub const UPDATED: &str = "--updated";
const IDLE: Duration = Duration::from_millis(400);
/// Temps laissé à la nouvelle version pour échouer avant de lui céder la place.
const SETTLE: Duration = Duration::from_secs(3);
/// Entre deux recherches. GitHub en accepte 60 par heure et par adresse.
const PERIOD: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Default)]
pub enum Update {
    /// Pas encore cherché.
    #[default]
    Unknown,
    Checking,
    /// Aucune version plus récente.
    Current,
    Available(Arc<Release>),
    /// Part reçue, de 0 à 1.
    Downloading(f32),
    /// Message, et la release s'il s'agit de son installation.
    Failed(String, Option<Arc<Release>>),
}

/// Ce que l'interface demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Check,
    Install,
}

/// Dépôt des releases ; `None` tant qu'il n'est pas choisi.
pub fn repo() -> Option<&'static str> {
    // Faux serveur pour les essais, jamais dans l'exécutable publié.
    if cfg!(debug_assertions) && std::env::var_os("TMO_UPDATE_URL").is_some() {
        return Some("essai/essai");
    }
    github_repo(env!("CARGO_PKG_REPOSITORY"))
}

fn api() -> String {
    let fake = std::env::var("TMO_UPDATE_URL").ok();
    fake.filter(|_| cfg!(debug_assertions))
        .unwrap_or_else(|| GITHUB.to_owned())
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    let Some(repo) = repo() else { return };
    let mut next = Instant::now();
    loop {
        let (ask, found) = {
            let mut state = shared.lock();
            let due = state.settings.check_updates && Instant::now() >= next;
            let found = match &state.update {
                Update::Available(release) | Update::Failed(_, Some(release)) => {
                    Some(release.clone())
                }
                _ => None,
            };
            let due = due.then_some(Ask::Check);
            (state.update_ask.take().or(due), found)
        };
        match (ask, found) {
            (Some(Ask::Install), Some(release)) => install(shared, release, &repaint),
            (Some(_), found) => {
                next = Instant::now() + PERIOD;
                check(shared, repo, found, &repaint);
            }
            (None, _) => {}
        }
        std::thread::sleep(IDLE);
    }
}

fn check(shared: &Shared, repo: &str, found: Option<Arc<Release>>, repaint: &impl Fn()) {
    // Une version déjà trouvée reste proposée pendant la recherche.
    if found.is_none() {
        shared.lock().update = Update::Checking;
        repaint();
    }
    let own = Version::parse(VERSION);
    let client = Client::default();
    let mut result = latest_release(&client, &api(), repo);
    let newer = |r: &Release| own.is_some_and(|own| r.version > own);
    if let (Some(own), Ok(Some(release))) = (own, &mut result)
        && release.version > own
        && let Some(notes) = notes_since(&client, &api(), repo, own, release.version)
    {
        release.notes = notes;
    }
    shared.lock().update = match result {
        Ok(Some(release)) if newer(&release) => Update::Available(Arc::new(release)),
        Ok(_) => Update::Current,
        Err(error) => match found {
            Some(release) => Update::Available(release),
            None => Update::Failed(error.to_string(), None),
        },
    };
    repaint();
}

fn install(shared: &Shared, release: Arc<Release>, repaint: &impl Fn()) {
    let show = |share| {
        shared.lock().update = Update::Downloading(share);
        repaint();
    };
    show(0.0);
    let result = std::env::current_exe()
        .map_err(|e| e.to_string())
        .and_then(|exe| {
            let new = beside(&exe, "new");
            let mut shown = 0;
            let progress = |share: f32| {
                let percent = (share * 100.0) as u32;
                if percent > shown {
                    shown = percent;
                    show(share);
                }
            };
            release
                .download(&new, progress)
                .map_err(|e| e.to_string())?;
            // Une partie a pu commencer pendant le téléchargement.
            if shared.lock().raid.is_some() {
                let _ = std::fs::remove_file(&new);
                let text = tr(
                    shared.lock().settings.lang,
                    "Une partie est en cours : à refaire ensuite.",
                    "A raid is running: try again afterwards.",
                );
                return Err(text.to_owned());
            }
            replace(&exe, &new).map_err(|e| failure(shared.lock().settings.lang, &e))?;
            restart(&exe).map_err(|e| {
                let lang = shared.lock().settings.lang;
                let text = match restore(&exe) {
                    Ok(()) => tr(
                        lang,
                        "La nouvelle version n'a pas démarré : l'ancienne a été remise en place.",
                        "The new version did not start: the old one has been put back.",
                    ),
                    Err(_) => tr(
                        lang,
                        "La nouvelle version est en place, mais n'a pas démarré. Quitter l'outil, \
                         puis l'ouvrir à la main.",
                        "The new version is in place but did not start. Quit the tool, then open \
                         it by hand.",
                    ),
                };
                format!("{text} ({e})")
            })
        });
    let mut state = shared.lock();
    match result {
        // La nouvelle version attend la fermeture de celle-ci, qui enregistre d'abord tout.
        Ok(()) => state.quit = true,
        Err(error) => state.update = Update::Failed(error, Some(release)),
    }
    drop(state);
    repaint();
}

/// Lance la nouvelle version et vérifie qu'elle tient : elle attend le verrou de celle-ci, donc
/// une fin rapide est un échec (antivirus, dossier réseau). Celle-ci reste alors ouverte.
fn restart(exe: &Path) -> io::Result<()> {
    let mut command = std::process::Command::new(exe);
    command.arg(UPDATED);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    let mut child = command.spawn()?;
    let start = Instant::now();
    while start.elapsed() < SETTLE {
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(status.to_string()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn failure(lang: Lang, error: &io::Error) -> String {
    let text = tr(
        lang,
        "Impossible de remplacer le programme dans son dossier :",
        "Cannot replace the program in its folder:",
    );
    format!("{text} {error}")
}

/// `outil.exe` devient `outil.exe.new`.
fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut name = OsString::from(exe);
    name.push(".");
    name.push(end);
    name.into()
}

/// Windows interdit d'écraser un programme lancé, mais pas de le renommer.
fn replace(exe: &Path, new: &Path) -> io::Result<()> {
    let old = beside(exe, "old");
    let _ = std::fs::remove_file(&old);
    let moved = std::fs::rename(exe, &old).and_then(|()| {
        std::fs::rename(new, exe).inspect_err(|_| {
            // L'outil doit rester là où il était.
            let _ = std::fs::rename(&old, exe);
        })
    });
    if moved.is_err() {
        let _ = std::fs::remove_file(new);
    }
    moved
}

/// Remet l'ancienne version, encore lancée sous son nom en `.old`.
fn restore(exe: &Path) -> io::Result<()> {
    let (old, bad) = (beside(exe, "old"), beside(exe, "new"));
    if !old.exists() {
        return Err(io::ErrorKind::NotFound.into());
    }
    // Un antivirus a pu retirer la nouvelle.
    if exe.exists() {
        std::fs::rename(exe, &bad)?;
    }
    std::fs::rename(&old, exe).inspect_err(|_| {
        let _ = std::fs::rename(&bad, exe);
    })?;
    let _ = std::fs::remove_file(bad);
    Ok(())
}

/// Retire l'ancienne version, une fois qu'elle a fini de se fermer.
pub fn clean() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    std::thread::spawn(move || {
        let old = beside(&exe, "old");
        for _ in 0..20 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_version_takes_the_place_of_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("outil v40.exe");
        let new = beside(&exe, "new");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        std::fs::write(beside(&exe, "old"), "older").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(beside(&exe, "old")).unwrap(), b"old");
        assert!(!new.exists());
    }

    #[test]
    fn the_old_version_comes_back_if_the_new_one_does_not_start() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("outil.exe");
        let new = beside(&exe, "new");
        for removed in [false, true] {
            std::fs::write(&exe, "old").unwrap();
            std::fs::write(&new, "new").unwrap();
            replace(&exe, &new).unwrap();
            if removed {
                std::fs::remove_file(&exe).unwrap();
            }
            restore(&exe).unwrap();
            assert_eq!(std::fs::read(&exe).unwrap(), b"old");
            assert!(!new.exists() && !beside(&exe, "old").exists());
        }
        // Sans l'ancienne, la nouvelle reste.
        assert!(restore(&exe).is_err() && exe.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_version_that_stops_at_once_is_a_failure() {
        assert!(restart(Path::new("/bin/false")).is_err());
        assert!(restart(Path::new("/nowhere/tool")).is_err());
    }

    #[test]
    fn a_failed_update_leaves_the_program_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("outil.exe");
        std::fs::write(&exe, "old").unwrap();
        assert!(replace(&exe, &beside(&exe, "new")).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    }
}
