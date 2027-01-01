//! Fil de travail : chargement des données et échanges avec TarkovTracker.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tmo_core::{
    Client, EXTRA, GameMode, Lang, Progress, QuestState, Store, Tracker, TrackerError, load,
};

use crate::state::{Shared, TrackerStatus, rank};
use crate::text::tr;

/// Nouvel essai de connexion. Une fois connecté, le site n'est relu que pour un import.
const RETRY: Duration = Duration::from_secs(120);

/// Les clics sur un compteur sont regroupés : 100 envois par jour au plus.
const COUNT_DELAY: Duration = Duration::from_secs(4);

#[derive(Debug)]
pub enum Command {
    /// Mode, langue ou token modifié : relire les réglages.
    Configure,
    /// Vérifier le token, si ce n'est pas déjà fait.
    Connect,
    /// Avancement d'un objectif, par exemple 3 sur 15.
    SetCount {
        mode: GameMode,
        id: String,
        count: u32,
        complete: bool,
    },
    /// Recopier sur TarkovTracker ce qui a changé ici.
    Send {
        mode: GameMode,
        objectives: Vec<(String, bool)>,
        quests: Vec<(String, Option<QuestState>)>,
    },
}

struct Session {
    tracker: Tracker,
    /// Mode de jeu du token : les envois en attente ne doivent jamais aller à l'autre.
    mode: GameMode,
    token: String,
    can_write: bool,
    ready: bool,
}

pub struct Engine {
    shared: Shared,
    client: Client,
    store: Store,
    loaded: Option<(GameMode, Lang)>,
    session: Option<Session>,
    next_try: Instant,
    /// Compteurs pas encore envoyés, et quand les envoyer.
    counts: HashMap<String, (u32, bool)>,
    counts_due: Instant,
}

impl Engine {
    pub fn new(shared: Shared, cache: PathBuf) -> Self {
        Self {
            shared,
            client: Client::default(),
            store: Store::new(cache),
            loaded: None,
            session: None,
            next_try: Instant::now(),
            counts: HashMap::new(),
            counts_due: Instant::now(),
        }
    }

    pub fn run(mut self, commands: Receiver<Command>, repaint: impl Fn()) {
        self.configure(&repaint);
        loop {
            let connected = self.session.as_ref().is_none_or(|s| s.ready);
            // Sans données, on réessaie bien plus souvent.
            let wait = if self.loaded.is_none() {
                Duration::from_secs(15)
            } else if connected {
                Duration::from_secs(3600)
            } else {
                self.next_try.saturating_duration_since(Instant::now())
            };
            let wait = if self.counts.is_empty() {
                wait
            } else {
                wait.min(self.counts_due.saturating_duration_since(Instant::now()))
            };
            let command = commands.recv_timeout(wait);
            // Avant toute autre commande, pour garder l'ordre des clics.
            let counting = matches!(command, Ok(Command::SetCount { .. }));
            if !counting && !self.counts.is_empty() {
                self.send_counts();
                if command.is_err() {
                    repaint();
                    continue;
                }
            }
            match command {
                Ok(Command::SetCount {
                    mode,
                    id,
                    count,
                    complete,
                }) => {
                    // Le site ne connaît pas les quêtes ajoutées par l'outil.
                    let known = !id.starts_with(EXTRA);
                    if known && self.session.as_ref().is_some_and(|s| s.mode == mode) {
                        self.counts.insert(id, (count, complete));
                        self.counts_due = Instant::now() + COUNT_DELAY;
                    }
                }
                Ok(Command::Configure) => self.configure(&repaint),
                Ok(Command::Connect) => {
                    self.shared.lock().notice = None;
                    self.connect();
                }
                Ok(Command::Send {
                    mode,
                    mut objectives,
                    mut quests,
                }) => {
                    objectives.retain(|(id, _)| !id.starts_with(EXTRA));
                    quests.retain(|(id, _)| !id.starts_with(EXTRA));
                    if !objectives.is_empty() || !quests.is_empty() {
                        self.write(mode, |tracker| {
                            for (id, complete) in &objectives {
                                tracker.set_objective(id, *complete)?;
                            }
                            tracker.set_quests(&quests)
                        });
                    }
                }
                Err(RecvTimeoutError::Timeout) if self.loaded.is_none() => self.configure(&repaint),
                Err(RecvTimeoutError::Timeout) => self.connect(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
            repaint();
        }
    }

    fn configure(&mut self, repaint: &impl Fn()) {
        let settings = self.shared.lock().settings.clone();
        let wanted = (settings.mode, settings.lang);

        // Le token d'abord : la progression d'un autre mode ne doit pas rester affichée.
        let token = settings.token();
        if self.session.as_ref().map_or("", |s| &s.token) != token {
            self.session = (!token.is_empty()).then(|| Session {
                tracker: tracker(token),
                mode: settings.mode,
                token: token.to_owned(),
                can_write: false,
                ready: false,
            });
            let mut state = self.shared.lock();
            state.site = None;
            state.notice = None;
            state.tracker = match self.session {
                Some(_) => TrackerStatus::Connecting,
                None => TrackerStatus::Off,
            };
            drop(state);
            repaint();
            self.connect();
            repaint();
        }

        if self.loaded != Some(wanted) {
            {
                let mut state = self.shared.lock();
                state.data = None;
                state.data_error = None;
                state.catalog = None;
            }
            self.loaded = None;
            repaint();
            let result = load(&self.client, &self.store, wanted.0, wanted.1);
            let mut state = self.shared.lock();
            match result {
                Ok(data) => {
                    self.loaded = Some(wanted);
                    if state.profiles.get(wanted.0).holds_any(&data.game.replaced) {
                        state.profiles.edit(wanted.0).adopt(&data.game.replaced);
                    }
                    state.data = Some(Arc::new(data));
                }
                Err(error) => state.data_error = Some(error.to_string()),
            }
            drop(state);
            repaint();
        }
    }

    fn connect(&mut self) {
        self.next_try = Instant::now() + RETRY;
        let (mode, wanted) = {
            let state = self.shared.lock();
            let mode = state.settings.mode;
            (mode, state.importing[rank(mode)] && state.site.is_none())
        };
        // L'import attend cette lecture.
        if wanted {
            self.read_site();
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        let result = session.connect(mode).map(|()| None);
        self.show(result);
    }

    fn read_site(&mut self) {
        self.next_try = Instant::now() + RETRY;
        let mode = self.shared.lock().settings.mode;
        let Some(session) = &mut self.session else {
            return;
        };
        let result = session
            .connect(mode)
            .and_then(|()| Ok(Some(session.tracker.progress()?)));
        self.show(result);
    }

    fn show(&mut self, result: Result<Option<Progress>, Failure>) {
        let mut state = self.shared.lock();
        match result {
            Ok(progress) => {
                if let Some(progress) = progress {
                    state.site = Some(Arc::new(progress));
                }
                state.tracker = TrackerStatus::Connected {
                    name: state.site.as_ref().and_then(|p| p.name.clone()),
                    can_write: self.session.as_ref().is_some_and(|s| s.can_write),
                };
            }
            Err(failure) => {
                if let Some(seconds) = failure.retry_after {
                    self.next_try = Instant::now() + RETRY.max(Duration::from_secs(seconds));
                }
                state.tracker = TrackerStatus::Failed(failure.message);
            }
        }
    }

    fn send_counts(&mut self) {
        let counts = std::mem::take(&mut self.counts);
        let Some(mode) = self.session.as_ref().map(|s| s.mode) else {
            return;
        };
        self.write(mode, |tracker| {
            for (id, (count, complete)) in &counts {
                tracker.set_count(id, *count, *complete)?;
            }
            Ok(())
        });
    }

    /// Le profil est déjà à jour : un échec ne laisse en retard que le site.
    fn write(&mut self, mode: GameMode, send: impl FnOnce(&Tracker) -> Result<(), TrackerError>) {
        let Some(session) = self.session.as_mut().filter(|s| s.mode == mode) else {
            return;
        };
        let result = match session.connect(mode) {
            Ok(()) if !session.can_write => return,
            Ok(()) => send(&session.tracker).map_err(Failure::from),
            Err(failure) => Err(failure),
        };
        let lang = self.shared.lock().settings.lang;
        let text = tr(
            lang,
            "Enregistré dans l'outil, mais pas envoyé à TarkovTracker :",
            "Saved in the tool, but not sent to TarkovTracker:",
        );
        let notice = result.err().map(|e| format!("{text} {}", e.message));
        self.shared.lock().notice = notice;
    }
}

fn tracker(token: &str) -> Tracker {
    // Faux serveur pour les essais, jamais dans l'exécutable publié.
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("TMO_TRACKER_URL") {
        return Tracker::with_base_url(url, token);
    }
    Tracker::new(token)
}

struct Failure {
    message: String,
    retry_after: Option<u64>,
}

impl From<TrackerError> for Failure {
    fn from(error: TrackerError) -> Self {
        Self {
            message: error.to_string(),
            retry_after: match error {
                TrackerError::RateLimited { retry_after } => Some(retry_after),
                _ => None,
            },
        }
    }
}

impl Session {
    /// Vérifie une fois les droits du token et son mode de jeu.
    fn connect(&mut self, mode: GameMode) -> Result<(), Failure> {
        if self.ready {
            return Ok(());
        }
        let info = self.tracker.token_info()?;
        let pve = info.game_mode == "pve";
        let message = if !info.can_read {
            "ce token ne permet pas de lire la progression (droit GP)".to_owned()
        } else if pve != (mode == GameMode::Pve) {
            format!("ce token est pour le mode « {} »", info.game_mode)
        } else {
            self.can_write = info.can_write;
            self.ready = true;
            return Ok(());
        };
        Err(Failure {
            message,
            retry_after: None,
        })
    }
}
