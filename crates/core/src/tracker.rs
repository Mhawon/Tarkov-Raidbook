//! Client de l'API TarkovTracker (<https://api.tarkovtracker.org>).

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Deserializer};

use crate::profile::{QuestState, TraderRecord};

const BASE_URL: &str = "https://api.tarkovtracker.org";
const MAX_BODY: u64 = 8 * 1024 * 1024;

/// Aucun message ne contient le token.
#[derive(Debug, thiserror::Error)]
pub enum TrackerError {
    #[error("token TarkovTracker refusé")]
    Unauthorized,
    #[error("ce token TarkovTracker n'a pas le droit nécessaire")]
    Forbidden,
    #[error("quota TarkovTracker atteint, nouvel essai dans {retry_after} s")]
    RateLimited { retry_after: u64 },
    #[error("TarkovTracker a répondu HTTP {0}")]
    Status(u16),
    #[error("TarkovTracker injoignable : {0}")]
    Network(String),
    #[error("réponse TarkovTracker illisible : {0}")]
    Parse(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TaskState {
    #[serde(deserialize_with = "nullable")]
    pub complete: bool,
    #[serde(deserialize_with = "nullable")]
    pub active: bool,
    #[serde(deserialize_with = "nullable")]
    pub failed: bool,
    #[serde(deserialize_with = "nullable")]
    pub invalid: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ObjectiveState {
    pub complete: bool,
    pub count: u32,
}

#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub tasks: HashMap<String, TaskState>,
    pub objectives: HashMap<String, ObjectiveState>,
    pub name: Option<String>,
    pub level: Option<u32>,
    pub faction: Option<String>,
    /// Marchands enregistrés sur le site ; les autres sont au niveau 1.
    pub traders: Vec<(String, TraderRecord)>,
    /// Le serveur a calculé lui-même les quêtes accessibles (`TaskState::active`).
    pub availability_known: bool,
}

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

pub fn parse_progress(bytes: &[u8]) -> Result<Progress, serde_json::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Body {
        data: Data,
        #[serde(default, deserialize_with = "nullable")]
        meta: Meta,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        #[serde(default, deserialize_with = "nullable")]
        tasks_progress: Vec<Task>,
        #[serde(default, deserialize_with = "nullable")]
        task_objectives_progress: Vec<Objective>,
        #[serde(default, deserialize_with = "nullable")]
        traders_progress: Vec<Trader>,
        display_name: Option<String>,
        player_level: Option<u32>,
        pmc_faction: Option<String>,
    }
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Meta {
        task_availability: Option<String>,
    }
    #[derive(Deserialize)]
    struct Task {
        id: String,
        #[serde(flatten)]
        state: TaskState,
    }
    #[derive(Deserialize)]
    struct Trader {
        id: String,
        level: Option<u32>,
        reputation: Option<f64>,
    }
    #[derive(Deserialize)]
    struct Objective {
        id: String,
        #[serde(default, deserialize_with = "nullable")]
        complete: bool,
        count: Option<f64>,
    }
    let Body { data, meta } = serde_json::from_slice(bytes)?;
    let objective = |o: Objective| {
        let state = ObjectiveState {
            complete: o.complete,
            count: o.count.unwrap_or(0.0) as u32,
        };
        (o.id, state)
    };
    Ok(Progress {
        tasks: data
            .tasks_progress
            .into_iter()
            .map(|t| (t.id, t.state))
            .collect(),
        objectives: data
            .task_objectives_progress
            .into_iter()
            .map(objective)
            .collect(),
        name: data.display_name,
        level: data.player_level,
        faction: data.pmc_faction,
        traders: data
            .traders_progress
            .into_iter()
            .map(|t| {
                let record = TraderRecord {
                    estimated: false,
                    level: t.level.unwrap_or(1),
                    reputation: t.reputation.unwrap_or(0.0),
                };
                (t.id, record)
            })
            .collect(),
        availability_known: meta.task_availability.as_deref() == Some("tracker"),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenInfo {
    pub can_read: bool,
    pub can_write: bool,
    /// « pvp », « pve » ou « seasonal ».
    pub game_mode: String,
}

pub struct Tracker {
    agent: ureq::Agent,
    base_url: String,
    token: String,
}

impl fmt::Debug for Tracker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tracker")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

type Response = ureq::http::Response<ureq::Body>;

impl Tracker {
    pub fn new(token: &str) -> Self {
        Self::with_base_url(BASE_URL, token)
    }

    pub fn with_base_url(base_url: impl Into<String>, token: &str) -> Self {
        Self {
            agent: crate::api::agent(),
            base_url: base_url.into(),
            token: token.trim().to_owned(),
        }
    }

    fn authorization(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn progress(&self) -> Result<Progress, TrackerError> {
        let mut response = self.get("/api/v2/progress")?;
        Ok(parse_progress(&body(&mut response)?)?)
    }

    pub fn token_info(&self) -> Result<TokenInfo, TrackerError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Body {
            permissions: Vec<String>,
            game_mode: Option<String>,
        }
        let mut response = self.get("/api/v2/token")?;
        let info: Body = serde_json::from_slice(&body(&mut response)?)?;
        let has = |wanted: &str| info.permissions.iter().any(|p| p == wanted);
        Ok(TokenInfo {
            can_read: has("GP"),
            can_write: has("WP"),
            game_mode: info.game_mode.unwrap_or_default(),
        })
    }

    pub fn set_objective(&self, id: &str, complete: bool) -> Result<(), TrackerError> {
        if !safe_id(id) {
            return Err(TrackerError::Status(400));
        }
        let state = state_name(complete);
        self.post(
            &format!("/api/v2/progress/task/objective/{id}"),
            format!(r#"{{"state":"{state}"}}"#),
        )
    }

    /// Enregistre l'avancement d'un objectif, et le termine s'il est complet.
    pub fn set_count(&self, id: &str, count: u32, complete: bool) -> Result<(), TrackerError> {
        if !safe_id(id) {
            return Err(TrackerError::Status(400));
        }
        let state = if complete {
            r#","state":"completed""#
        } else {
            ""
        };
        self.post(
            &format!("/api/v2/progress/task/objective/{id}"),
            format!(r#"{{"count":{count}{state}}}"#),
        )
    }

    /// Change l'état de quêtes entières, en un seul envoi (le quota compte les envois).
    pub fn set_quests(&self, quests: &[(String, Option<QuestState>)]) -> Result<(), TrackerError> {
        if quests.is_empty() {
            return Ok(());
        }
        if !quests.iter().all(|(id, _)| safe_id(id)) {
            return Err(TrackerError::Status(400));
        }
        let item = |(id, state): &(String, Option<QuestState>)| {
            let state = match state {
                Some(QuestState::Done) => "completed",
                Some(QuestState::Failed) => "failed",
                _ => "uncompleted",
            };
            format!(r#"{{"id":"{id}","state":"{state}"}}"#)
        };
        let items: Vec<_> = quests.iter().map(item).collect();
        self.post("/api/v2/progress/tasks", format!("[{}]", items.join(",")))
    }

    fn post(&self, path: &str, body: String) -> Result<(), TrackerError> {
        let response = self
            .agent
            .post(format!("{}{path}", self.base_url))
            .header("Authorization", self.authorization())
            .content_type("application/json")
            .send(body)
            .map_err(network)?;
        check(response).map(|_| ())
    }

    fn get(&self, path: &str) -> Result<Response, TrackerError> {
        let request = self
            .agent
            .get(format!("{}{path}", self.base_url))
            .header("Authorization", self.authorization());
        check(request.call().map_err(network)?)
    }
}

fn state_name(complete: bool) -> &'static str {
    if complete { "completed" } else { "uncompleted" }
}

/// Les identifiants sont placés tels quels dans l'adresse ou le corps.
fn safe_id(id: &str) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    !id.is_empty() && id.chars().all(safe)
}

fn network(error: ureq::Error) -> TrackerError {
    TrackerError::Network(error.to_string())
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers().get(name)?.to_str().ok()
}

fn body(response: &mut Response) -> Result<Vec<u8>, TrackerError> {
    let body = response.body_mut().with_config().limit(MAX_BODY);
    body.read_to_vec().map_err(network)
}

fn check(response: Response) -> Result<Response, TrackerError> {
    match response.status().as_u16() {
        200..=299 => Ok(response),
        401 => Err(TrackerError::Unauthorized),
        403 => Err(TrackerError::Forbidden),
        429 => Err(TrackerError::RateLimited {
            retry_after: header(&response, "retry-after")
                .and_then(|v| v.parse().ok())
                .unwrap_or(60),
        }),
        status => Err(TrackerError::Status(status)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::*;

    /// Sert une réponse par connexion et rend les requêtes reçues.
    fn serve(responses: Vec<&'static str>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let answer = |response: &str| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&request);
                    // Seul le POST a un corps ; il se termine par « } » ou « ] ».
                    let complete = text.contains("\r\n\r\n")
                        && (!text.starts_with("POST") || text.ends_with(['}', ']']));
                    if n == 0 || complete {
                        break;
                    }
                }
                stream.write_all(response.as_bytes()).unwrap();
                String::from_utf8(request).unwrap()
            };
            responses.into_iter().map(answer).collect()
        });
        (url, thread)
    }

    #[test]
    fn progress_is_tolerant() {
        let progress = parse_progress(
            br#"{"success":true,"data":{"tasksProgress":[{"id":"a","complete":true,"failed":null},
            {"id":"b","complete":false,"active":true}],"taskObjectivesProgress":[
            {"id":"o","complete":false,"count":3.0}],"displayName":"X","playerLevel":12,"pmcFaction":"USEC",
            "tradersProgress":[{"id":"t","level":3,"reputation":0.25}]},
            "meta":{"self":"u","taskAvailability":"tracker"}}"#,
        )
        .unwrap();
        assert!(progress.tasks["a"].complete && progress.tasks["b"].active);
        assert_eq!(progress.objectives["o"].count, 3);
        assert_eq!(progress.level, Some(12));
        let trader = progress.traders[0].1;
        assert_eq!((trader.level, trader.reputation), (3, 0.25));
        assert!(progress.availability_known);
        let empty = parse_progress(br#"{"data":{"tasksProgress":null}}"#).unwrap();
        assert!(empty.tasks.is_empty() && !empty.availability_known);
    }

    #[test]
    fn the_token_is_sent_but_never_shown() {
        let (url, server) = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"data\":{}}",
        ]);
        let tracker = Tracker::with_base_url(url, " PVP_secret\n");
        tracker.progress().unwrap();
        assert!(!format!("{tracker:?}").contains("secret"));
        let requests = server.join().unwrap();
        let request = requests[0].to_lowercase();
        assert!(request.contains("authorization: bearer pvp_secret\r\n"));
    }

    #[test]
    fn errors() {
        let (url, server) = serve(vec![
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 429 Too Many\r\nRetry-After: 42\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let tracker = Tracker::with_base_url(url, "x");
        let first = tracker.token_info();
        assert!(matches!(first, Err(TrackerError::Unauthorized)));
        let second = tracker.token_info();
        let retry = matches!(second, Err(TrackerError::RateLimited { retry_after: 42 }));
        assert!(retry);
        server.join().unwrap();
    }

    #[test]
    fn quests_are_sent_together() {
        let (url, server) = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let tracker = Tracker::with_base_url(url, "x");
        let done = Some(QuestState::Done);
        tracker.set_quests(&[]).unwrap();
        assert!(tracker.set_quests(&[("a\"".into(), done)]).is_err());
        let failed = Some(QuestState::Failed);
        let quests = [("a".into(), done), ("b".into(), failed), ("c".into(), None)];
        tracker.set_quests(&quests).unwrap();
        let request = server.join().unwrap().remove(0);
        assert!(request.starts_with("POST /api/v2/progress/tasks "));
        let body = r#"[{"id":"a","state":"completed"},{"id":"b","state":"failed"},{"id":"c","state":"uncompleted"}]"#;
        assert!(request.ends_with(body));
    }

    #[test]
    fn counts() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let (url, server) = serve(vec![ok, ok]);
        let tracker = Tracker::with_base_url(url, "x");
        tracker.set_count("o", 3, false).unwrap();
        tracker.set_count("o", 5, true).unwrap();
        let requests = server.join().unwrap();
        assert!(requests[0].ends_with(r#"{"count":3}"#));
        assert!(requests[1].ends_with(r#"{"count":5,"state":"completed"}"#));
    }

    #[test]
    fn objective_update() {
        let (url, server) = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let tracker = Tracker::with_base_url(url, "x");
        assert!(tracker.set_objective("../token", true).is_err());
        tracker.set_objective("abc123", true).unwrap();
        let request = server.join().unwrap().remove(0);
        assert!(request.starts_with("POST /api/v2/progress/task/objective/abc123 "));
        assert!(request.ends_with(r#"{"state":"completed"}"#));
    }
}
