//! Accès HTTP aux données publiques (json.tarkov.dev, fonds de carte).

use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const MAX_BODY: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("réseau indisponible pour {url} : {message}")]
    Network { url: String, message: String },
    #[error("HTTP {status} pour {url}")]
    Status { status: u16, url: String },
    #[error("données illisibles ({what}) : {source}")]
    Parse {
        what: &'static str,
        source: serde_json::Error,
    },
    #[error("aucune carte utilisable dans les données")]
    NoMaps,
    #[error("aucune quête dans les données")]
    NoQuests,
    #[error("fichier reçu inutilisable : {0}")]
    Unusable(String),
    #[error("carte SVG illisible : {0}")]
    Svg(String),
    #[error("mise à jour refusée : {0}")]
    Update(String),
    #[error("cache disque : {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    #[default]
    Regular,
    Pve,
}

impl GameMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Pve => "pve",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Fetched {
    /// La version déjà en cache est toujours valable.
    NotModified,
    Body {
        bytes: Vec<u8>,
        etag: Option<String>,
    },
}

/// Source des données, remplaçable dans les tests.
pub trait Fetcher: Sync {
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error>;
}

static FAILURE: OnceLock<fn(&str)> = OnceLock::new();

/// Fait suivre à `tell` chaque échec du réseau, même ceux dont l'appelant ne dit rien.
pub fn on_failure(tell: fn(&str)) {
    let _ = FAILURE.set(tell);
}

pub(crate) fn tell(text: &str) {
    if let Some(tell) = FAILURE.get() {
        tell(text);
    }
}

pub struct Client {
    agent: ureq::Agent,
}

/// Agent HTTP commun ; son identifiant ne contient rien de personnel.
pub(crate) fn agent() -> ureq::Agent {
    agent_config().build().into()
}

pub(crate) fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("tarkov-raidbook/", env!("CARGO_PKG_VERSION")))
}

impl Default for Client {
    fn default() -> Self {
        Self { agent: agent() }
    }
}

impl Fetcher for Client {
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        let result = self.get(url, etag);
        if let Err(error) = &result {
            tell(&error.to_string());
        }
        result
    }
}

impl Client {
    fn get(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        let network = |e: ureq::Error| Error::Network {
            url: url.to_owned(),
            message: e.to_string(),
        };
        let mut request = self.agent.get(url);
        if let Some(etag) = etag {
            request = request.header("If-None-Match", etag);
        }
        let mut response = request.call().map_err(network)?;
        match response.status().as_u16() {
            304 => Ok(Fetched::NotModified),
            200..=299 => {
                let etag = response
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit(MAX_BODY)
                    .read_to_vec()
                    .map_err(network)?;
                Ok(Fetched::Body { bytes, etag })
            }
            status => Err(Error::Status {
                status,
                url: url.to_owned(),
            }),
        }
    }
}
