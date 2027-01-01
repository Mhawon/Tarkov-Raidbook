//! Profils du joueur sur le disque : un fichier par mode de jeu, et des copies de secours datées.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tmo_core::{GameMode, Profile, date, now};

/// Copies gardées par mode de jeu, en plus de celles faites avant un import.
const KEPT: usize = 14;

fn file(dir: &Path, mode: GameMode) -> PathBuf {
    dir.join("profiles").join(format!("{}.json", mode.as_str()))
}

fn backups(dir: &Path) -> PathBuf {
    dir.join("profiles").join("backups")
}

fn read(path: &Path) -> io::Result<Profile> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Écrit à côté puis remplace : une coupure ne laisse jamais un fichier à moitié écrit.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("json.tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path)
}

/// Copies d'un mode, de la plus ancienne à la plus récente.
fn copies(dir: &Path, mode: GameMode) -> Vec<PathBuf> {
    let prefix = format!("{}-", mode.as_str());
    let entries = fs::read_dir(backups(dir)).into_iter().flatten().flatten();
    let mut all: Vec<_> = entries
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with(&prefix) && name.ends_with(".json")
        })
        .collect();
    // La date est dans le nom.
    all.sort();
    all
}

/// Un profil abîmé est mis de côté, jamais effacé, et la dernière copie lisible le remplace. De même
/// s'il a disparu.
/// Le message dit alors ce qui s'est passé.
pub fn load(dir: &Path, mode: GameMode) -> (Profile, Option<String>) {
    let path = file(dir, mode);
    let error = match read(&path) {
        Ok(profile) => return (profile, None),
        Err(error) if error.kind() == io::ErrorKind::NotFound && copies(dir, mode).is_empty() => {
            return (Profile::default(), None);
        }
        Err(error) => error,
    };
    let aside = path.with_extension(format!("{}.damaged", now()));
    let _ = fs::rename(&path, aside);
    let copy = copies(dir, mode)
        .into_iter()
        .rev()
        .find_map(|path| Some((read(&path).ok()?, path)));
    match copy {
        Some((profile, path)) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let text = format!("Profil illisible ({error}) : copie de secours {name} reprise.");
            // Sans cela, le prochain lancement ne trouverait plus de profil.
            let _ = save(dir, mode, &profile);
            (profile, Some(text))
        }
        None => {
            let text =
                format!("Profil illisible ({error}), sans copie de secours : import à refaire.");
            (Profile::default(), Some(text))
        }
    }
}

pub fn save(dir: &Path, mode: GameMode, profile: &Profile) -> io::Result<()> {
    let path = file(dir, mode);
    let (year, month, day) = date(now());
    let name = format!("{}-{year}-{month:02}-{day:02}.json", mode.as_str());
    let copy = backups(dir).join(name);
    fs::create_dir_all(backups(dir))?;
    // État du profil avant le premier changement de la journée.
    if path.exists() && !copy.exists() {
        write(&copy, &fs::read(&path)?)?;
        let daily: Vec<_> = copies(dir, mode)
            .into_iter()
            .filter(|p| !p.to_string_lossy().contains("import"))
            .collect();
        for old in daily.iter().rev().skip(KEPT) {
            let _ = fs::remove_file(old);
        }
    }
    write(&path, &serde_json::to_vec_pretty(profile)?)
}

/// Copie à part avant un import, qui change beaucoup de choses d'un coup.
pub fn keep_before_import(dir: &Path, mode: GameMode, profile: &Profile) -> io::Result<()> {
    fs::create_dir_all(backups(dir))?;
    let (year, month, day) = date(now());
    let name = format!(
        "{}-{year}-{month:02}-{day:02}-import-{}.json",
        mode.as_str(),
        now()
    );
    write(
        &backups(dir).join(name),
        &serde_json::to_vec_pretty(profile)?,
    )
}

#[cfg(test)]
mod tests {
    use tmo_core::QuestState;

    use super::*;

    const MODE: GameMode = GameMode::Pve;

    #[test]
    fn a_damaged_profile_falls_back_to_the_last_copy() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert!(load(dir, MODE) == (Profile::default(), None));
        let mut profile = Profile::default();
        profile.set_quest("a", Some(QuestState::Done), 5);
        save(dir, MODE, &profile).unwrap();
        let first = profile.clone();
        profile.set_quest("b", Some(QuestState::Taken), 6);
        save(dir, MODE, &profile).unwrap();
        assert!(load(dir, MODE) == (profile.clone(), None));
        // Une écriture coupée ne touche pas au fichier.
        fs::write(dir.join("profiles/pve.json.tmp"), "{").unwrap();
        assert!(load(dir, MODE) == (profile, None));

        fs::write(dir.join("profiles/pve.json"), "{\"ready\":").unwrap();
        let (found, notice) = load(dir, MODE);
        assert!(found == first && notice.is_some());
        let mut names = fs::read_dir(dir.join("profiles")).unwrap().flatten();
        assert!(names.any(|e| e.file_name().to_string_lossy().ends_with(".damaged")));
        // Disparu : la copie aussi le remplace.
        fs::remove_file(dir.join("profiles/pve.json")).unwrap();
        let (found, notice) = load(dir, MODE);
        assert!(found == first && notice.is_some());
        assert!(load(dir, MODE) == (first, None));
        // L'autre mode n'est pas concerné.
        assert!(load(dir, GameMode::Regular) == (Profile::default(), None));
    }

    #[test]
    fn old_copies_are_removed_but_not_those_of_an_import() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        keep_before_import(dir, MODE, &Profile::default()).unwrap();
        for day in 1..=20 {
            fs::write(
                backups(dir).join(format!("pve-2020-01-{day:02}.json")),
                "{}",
            )
            .unwrap();
        }
        save(dir, MODE, &Profile::default()).unwrap();
        save(dir, MODE, &Profile::default()).unwrap();
        let left = copies(dir, MODE);
        assert_eq!(left.len(), KEPT + 1);
        assert!(left.iter().any(|p| p.to_string_lossy().contains("import")));
    }
}
