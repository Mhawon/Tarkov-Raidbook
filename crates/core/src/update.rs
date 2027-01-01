//! Nouvelle version de l'outil, d'après les releases d'un dépôt GitHub public.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::api::{Error, Fetched, Fetcher, agent_config};

pub const GITHUB: &str = "https://api.github.com";
/// Fichier joint à chaque release.
const FILE: &str = "tarkov-raidbook.exe";
/// Au-delà, ce n'est pas l'outil.
const MAX_SIZE: u64 = 200 * 1024 * 1024;

/// Numéro `1.2.3`, avec ou sans « v ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// `None` pour une version d'essai (`1.2.3-beta`) ou tout autre nom.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().trim_start_matches('v').split('.');
        let mut next = || parts.next()?.parse().ok();
        let version = Self([next()?, next()?, next()?]);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    /// Page de la release, pour un téléchargement à la main.
    pub page: String,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    /// `sha256:…`, calculé par GitHub.
    #[serde(default)]
    digest: Option<String>,
}

/// `propriétaire/dépôt` d'une adresse GitHub ; `None` si ce n'en est pas une.
pub fn github_repo(address: &str) -> Option<&str> {
    let repo = address.trim().strip_prefix("https://github.com/")?;
    let repo = repo.trim_end_matches('/').trim_end_matches(".git");
    let (owner, name) = repo.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(repo)
}

/// Dernière release stable. `None` s'il n'y en a pas encore. `api` n'est pas `GITHUB` dans les
/// essais seulement.
pub fn latest_release(
    fetcher: &dyn Fetcher,
    api: &str,
    repo: &str,
) -> Result<Option<Release>, Error> {
    let url = format!("{api}/repos/{repo}/releases/latest");
    let bytes = match fetcher.fetch(&url, None) {
        Ok(Fetched::Body { bytes, .. }) => bytes,
        Ok(Fetched::NotModified) | Err(Error::Status { status: 404, .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let answer: Answer = serde_json::from_slice(&bytes).map_err(|source| Error::Parse {
        what: "release",
        source,
    })?;
    let bad = |text: &str| Error::Update(format!("{} : {text}", answer.tag_name));
    let version = Version::parse(&answer.tag_name).ok_or_else(|| bad("numéro inconnu"))?;
    let asset = answer.assets.iter().find(|a| a.name == FILE);
    let asset = asset.ok_or_else(|| bad("fichier absent"))?;
    let digest = asset.digest.as_deref().unwrap_or_default();
    let sha256 = digest.strip_prefix("sha256:").unwrap_or_default();
    if sha256.len() != 64 {
        return Err(bad("empreinte absente"));
    }
    let own = format!("https://github.com/{repo}/releases/download/");
    if api == GITHUB && !asset.browser_download_url.starts_with(&own) {
        return Err(bad("adresse inattendue"));
    }
    if asset.size > MAX_SIZE {
        return Err(bad("fichier trop gros"));
    }
    Ok(Some(Release {
        version,
        notes: answer.body.unwrap_or_default().trim().to_owned(),
        page: answer.html_url,
        url: asset.browser_download_url.clone(),
        size: asset.size,
        sha256: sha256.to_lowercase(),
    }))
}

/// Nouveautés de toutes les versions après `own`, la plus récente d'abord : une mise à jour peut en
/// sauter plusieurs. `None` si la liste ne peut pas être lue.
pub fn notes_since(
    fetcher: &dyn Fetcher,
    api: &str,
    repo: &str,
    own: Version,
    latest: Version,
) -> Option<String> {
    #[derive(Deserialize)]
    struct Note {
        tag_name: String,
        #[serde(default)]
        body: Option<String>,
    }
    let url = format!("{api}/repos/{repo}/releases?per_page=100");
    let Ok(Fetched::Body { bytes, .. }) = fetcher.fetch(&url, None) else {
        return None;
    };
    let all: Vec<Note> = serde_json::from_slice(&bytes).ok()?;
    let mut notes: Vec<_> = (all.into_iter())
        .filter_map(|note| {
            Some((
                Version::parse(&note.tag_name)?,
                note.body?.trim().to_owned(),
            ))
        })
        .filter(|(version, text)| *version > own && *version <= latest && !text.is_empty())
        .collect();
    notes.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    let texts: Vec<_> = notes.into_iter().map(|(_, text)| text).collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

impl Release {
    /// Télécharge dans `path`, et n'y laisse le fichier que s'il est exactement celui publié.
    pub fn download(&self, path: &Path, progress: impl FnMut(f32)) -> Result<(), Error> {
        let result = self.fetch(path, progress);
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }

    fn fetch(&self, path: &Path, progress: impl FnMut(f32)) -> Result<(), Error> {
        let network = |error: ureq::Error| Error::Network {
            url: self.url.clone(),
            message: error.to_string(),
        };
        // Bien plus long que pour les données : une ligne lente doit pouvoir finir.
        let agent: ureq::Agent = agent_config()
            .timeout_global(Some(Duration::from_secs(30 * 60)))
            .timeout_connect(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut response = agent.get(&self.url).call().map_err(network)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(Error::Status {
                status,
                url: self.url.clone(),
            });
        }
        let mut file = File::create(path)?;
        self.copy(response.body_mut().as_reader(), &mut file, progress)?;
        file.sync_all()?;
        Ok(())
    }

    fn copy(
        &self,
        from: impl Read,
        to: &mut impl Write,
        mut progress: impl FnMut(f32),
    ) -> Result<(), Error> {
        // Un octet de plus que prévu suffit pour le refuser.
        let mut from = from.take(self.size + 1);
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        let mut done = 0;
        loop {
            let read = from.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            to.write_all(&buffer[..read])?;
            done += read as u64;
            progress((done as f32 / self.size.max(1) as f32).min(1.0));
        }
        let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if done != self.size || hash != self.sha256 {
            return Err(Error::Update("fichier reçu incomplet ou modifié".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Result<&'static str, u16>);

    impl Fetcher for Fake {
        fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
            assert_eq!(url, "https://api.github.com/repos/me/map/releases/latest");
            match self.0 {
                Ok(text) => Ok(Fetched::Body {
                    bytes: text.replace("SHA", &"ab".repeat(32)).into_bytes(),
                    etag: None,
                }),
                Err(status) => Err(Error::Status {
                    status,
                    url: url.to_owned(),
                }),
            }
        }
    }

    fn latest(answer: Result<&'static str, u16>) -> Result<Option<Release>, Error> {
        latest_release(&Fake(answer), GITHUB, "me/map")
    }

    #[test]
    fn versions() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("v0.40.0") > version("0.9.12"));
        assert!(version("1.0.0") > version("v0.99.99"));
        assert_eq!(version("v1.2.3").to_string(), "1.2.3");
        for bad in ["v1.2", "1.2.3.4", "v1.2.3-beta", "latest", ""] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn repositories() {
        let repo = github_repo("https://github.com/me/map.git");
        assert_eq!(repo, Some("me/map"));
        assert_eq!(github_repo("https://github.com/me/map/"), Some("me/map"));
        assert_eq!(github_repo(""), None);
        assert_eq!(github_repo("https://github.com/me"), None);
        assert_eq!(github_repo("https://example.org/me/map"), None);
    }

    #[test]
    fn releases() {
        let release = latest(Ok(
            r#"{"tag_name":"v1.2.3","body":" Notes \n","html_url":"p","assets":[
            {"name":"other.zip","size":1,"browser_download_url":"x"},
            {"name":"tarkov-raidbook.exe","size":5,"digest":"sha256:SHA",
             "browser_download_url":"https://github.com/me/map/releases/download/v1.2.3/a.exe"}]}"#,
        ));
        let release = release.unwrap().unwrap();
        assert_eq!(release.version.to_string(), "1.2.3");
        assert_eq!((release.notes.as_str(), release.size), ("Notes", 5));
        // Pas encore de release.
        assert_eq!(latest(Err(404)).unwrap(), None);
        assert!(latest(Err(500)).is_err());
    }

    #[test]
    fn notes_of_every_version_in_between() {
        struct List(&'static str);
        impl Fetcher for List {
            fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
                assert!(url.ends_with("/repos/me/map/releases?per_page=100"));
                Ok(Fetched::Body {
                    bytes: self.0.into(),
                    etag: None,
                })
            }
        }
        let version = |text| Version::parse(text).unwrap();
        let notes = |list| {
            let (own, latest) = (version("0.9.0"), version("0.11.0"));
            notes_since(&List(list), GITHUB, "me/map", own, latest)
        };
        let list = r#"[{"tag_name":"v0.10.0","body":"dix"},{"tag_name":"v0.11.0","body":" onze\n"},
            {"tag_name":"v0.12.0","body":"douze"},{"tag_name":"v0.11.0-beta","body":"essai"},
            {"tag_name":"v0.9.1","body":null},{"tag_name":"v0.9.0","body":"neuf"}]"#;
        assert_eq!(notes(list).as_deref(), Some("onze\n\ndix"));
        assert_eq!(notes("[]"), None);
        assert_eq!(notes("oops"), None);
    }

    #[test]
    fn doubtful_releases_are_refused() {
        for answer in [
            // Sans empreinte, sans fichier, puis hébergé ailleurs.
            r#"{"tag_name":"v1.2.3","html_url":"p","assets":[{"name":"tarkov-raidbook.exe",
             "size":5,"browser_download_url":"https://github.com/me/map/releases/download/a.exe"}]}"#,
            r#"{"tag_name":"v1.2.3","html_url":"p","assets":[]}"#,
            r#"{"tag_name":"v1.2.3","html_url":"p","assets":[{"name":"tarkov-raidbook.exe",
             "size":5,"digest":"sha256:SHA","browser_download_url":"https://example.org/a.exe"}]}"#,
        ] {
            assert!(matches!(latest(Ok(answer)), Err(Error::Update(_))));
        }
    }

    #[test]
    fn only_the_published_file_is_kept() {
        let release = |size| Release {
            version: Version([1, 0, 0]),
            notes: String::new(),
            page: String::new(),
            url: String::new(),
            size,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into(),
        };
        let mut out = Vec::new();
        let mut last = 0.0;
        let copy = release(5).copy(&b"hello"[..], &mut out, |share| last = share);
        assert!(copy.is_ok() && out == b"hello" && last == 1.0);
        for (size, body) in [
            (5, &b"hellO"[..]),
            (5, b"hell"),
            (5, b"hello!"),
            (6, b"hello"),
        ] {
            assert!(release(size).copy(body, &mut Vec::new(), |_| ()).is_err());
        }
    }
}
