//! État partagé entre les deux fenêtres et le fil de travail.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use tmo_core::{
    Article, Catalog, Client, Dataset, End, Error, ExitPage, GameMap, GameMode, Kind, Objective,
    Pace, PaceError, Pos, Profile, Progress, QuestEvent, QuestRecord, QuestState, Raid, Ritual,
    Side, Store, StoryPage, WikiImage, article, cache_images, door_images, exit_pages,
    finished_steps, load_catalog, named_images, now, quest_images, visited,
};

use crate::bundle::Bundle;
use crate::diary;
use crate::engine::Command;
use crate::hotkey::Action;
use crate::journal::Past;
use crate::market::Market;
use crate::position::Fix;
use crate::prices::Prices;
use crate::quest_hud::News;
use crate::report::{Group, Outcome, Report, Settled, Start, outcome};
use crate::settings::{Pending, Settings};
use crate::store;
use crate::text::tr;
use crate::traders::Session;
use crate::update::{Ask, Update};

/// Le temps de revenir au jeu et d'y rouvrir la liste.
const RESYNC_SCAN: Duration = Duration::from_secs(45);
/// Une position plus ancienne ne dit plus où l'étape a été faite.
const NOTICE_FIX: Duration = Duration::from_secs(8);
/// Le temps de passer les écrans de fin.
const END_SCAN: Duration = Duration::from_secs(900);
/// La notification d'un lieu déjà validé par la position arrive dans ce délai.
const NOTICE_ECHO: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, PartialEq)]
pub enum TrackerStatus {
    /// Pas de token.
    #[default]
    Off,
    Connecting,
    Connected {
        name: Option<String>,
        can_write: bool,
    },
    Failed(String),
}

/// Recherche à l'écran de la liste des extractions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExitScan {
    #[default]
    Off,
    Until(Instant),
    /// Rien trouvé dans le temps imparti.
    Missed,
}

/// Notification d'étape terminée, quand plusieurs étapes de la quête peuvent convenir.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub mode: GameMode,
    pub quest: String,
    /// Étapes possibles.
    pub steps: Vec<String>,
    at: Instant,
}

/// Essai de la lecture des notifications sur ce PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trial {
    #[default]
    Off,
    Running,
    /// Durée d'une lecture.
    Done(Duration),
    Failed,
}

/// Mesure de la vitesse, lancée à la main : la marche, puis la course, chacune entre deux captures du
/// jeu.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Measure {
    pub running: bool,
    /// Départ, et heure de sa capture.
    from: Option<(Pos, SystemTime)>,
    /// Dernière vitesse obtenue, ou ce qui a manqué.
    pub last: Option<Result<f64, PaceError>>,
    /// Les deux vitesses sont connues.
    pub over: bool,
}

impl Measure {
    pub fn started(&self) -> bool {
        self.from.is_some()
    }

    /// Une capture de plus : le départ, ou l'arrivée.
    fn shot(&mut self, pace: &mut Pace, pos: &Pos, at: SystemTime) {
        if self.over {
            return;
        }
        let Some((from, start)) = self.from.take() else {
            self.from = Some((*pos, at));
            self.last = None;
            return;
        };
        let seconds = at.duration_since(start).map_or(0.0, |d| d.as_secs_f64());
        let speed = pace.measure(self.running, &from, pos, seconds);
        if speed.is_ok() {
            self.over = self.running;
            self.running = true;
        }
        self.last = Some(speed);
    }
}

/// Extractions du joueur pour la partie en cours.
#[derive(Debug, Clone, PartialEq)]
pub struct Exits {
    pub map: String,
    /// Type et nom interne de chacune.
    pub keys: Vec<(Kind, String)>,
}

impl Exits {
    /// Ajoute les extractions d'une lecture. Une fois le camp certain, celles de l'autre, prises
    /// d'abord pour les siennes à cause d'un nom commun, sont retirées.
    pub fn add(&mut self, keys: Vec<(Kind, String)>, game: &GameMap) {
        for key in keys {
            if !self.keys.contains(&key) {
                self.keys.push(key);
            }
        }
        let other = match self.side(game) {
            Some(Side::Pmc) => Kind::ExtractScav,
            Some(Side::Scav) => Kind::ExtractPmc,
            None => return,
        };
        self.keys.retain(|(kind, _)| *kind != other);
    }

    /// Camp de ces extractions. Celles qui sont communes, ou dont l'autre camp a une du même nom, ne
    /// disent rien ; si les deux camps restent, la lecture est douteuse.
    pub fn side(&self, game: &GameMap) -> Option<Side> {
        let own = |own: Kind, other: Kind| {
            let mine = self.keys.iter().filter(|(kind, _)| *kind == own);
            let mut names = mine.filter_map(|(kind, key)| {
                let mut markers = game.markers.iter();
                let marker = markers.find(|m| m.kind == *kind && m.key == *key)?;
                Some(&marker.names)
            });
            let others = || game.markers.iter().filter(|m| m.kind == other);
            names.any(|names| !others().any(|m| m.names.iter().any(|n| names.contains(n))))
        };
        let pmc = own(Kind::ExtractPmc, Kind::ExtractScav);
        let scav = own(Kind::ExtractScav, Kind::ExtractPmc);
        match (pmc, scav) {
            (true, false) => Some(Side::Pmc),
            (false, true) => Some(Side::Scav),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub enum Wiki {
    Loading,
    Ready(Arc<Vec<WikiImage>>),
    Failed,
}

/// Ce qui se charge à la demande, sur un fil à part.
pub enum Load<T> {
    Loading,
    Ready(Arc<T>),
    Failed(String),
}

impl<T> Clone for Load<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Loading => Self::Loading,
            Self::Ready(value) => Self::Ready(Arc::clone(value)),
            Self::Failed(error) => Self::Failed(error.clone()),
        }
    }
}

/// Objet épinglé sur la carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    pub item: String,
    pub name: String,
    /// Carte (nom normalisé), endroit, et vrai pour une porte.
    pub spots: Vec<(String, Pos, bool)>,
}

/// Page du tableau de bord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Quests,
    Items,
    /// Tout ce que les quêtes demandent.
    Needs,
    Market,
    /// Planque : constructions et leurs niveaux.
    Hideout,
    /// Cercle des cultistes.
    Cultists,
    Profile,
    Settings,
}

/// Quête à montrer sur la carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus {
    /// Nom normalisé.
    pub map: String,
    pub quest: String,
    pub objective: Option<String>,
}

/// Rang d'un mode de jeu dans les tableaux de `State`.
pub fn rank(mode: GameMode) -> usize {
    match mode {
        GameMode::Regular => 0,
        GameMode::Pve => 1,
    }
}

#[derive(Clone, Default)]
pub struct Profiles([Arc<Profile>; 2]);

impl Profiles {
    pub fn new(pvp: Profile, pve: Profile) -> Self {
        Self([Arc::new(pvp), Arc::new(pve)])
    }

    pub fn get(&self, mode: GameMode) -> &Arc<Profile> {
        &self.0[rank(mode)]
    }

    pub fn set(&mut self, mode: GameMode, profile: Arc<Profile>) {
        self.0[rank(mode)] = profile;
    }

    pub fn edit(&mut self, mode: GameMode) -> &mut Profile {
        Arc::make_mut(&mut self.0[rank(mode)])
    }
}

/// Changement de quêtes à annuler : ce qu'elles étaient avant.
#[derive(Clone)]
pub struct Undo {
    pub mode: GameMode,
    /// À citer dans le message ; les autres ont été déduites.
    pub quests: Vec<String>,
    pub state: Option<QuestState>,
    before: Vec<(String, Option<QuestRecord>)>,
    /// Objets réunis retirés du compte par la validation.
    spent: Vec<(String, u32)>,
}

impl Undo {
    /// Nombre de quêtes changées sans être citées.
    pub fn implied(&self) -> usize {
        self.before.len() - self.quests.len()
    }
}

/// D'où vient le camp de la partie, du moins sûr au plus sûr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// Écrans vus avant la partie, d'après les journaux.
    Menus,
    /// Extractions lues à l'écran.
    Exits,
    /// Personnage nommé par les serveurs du jeu.
    Server,
}

/// Dernière partie finie, dont les écrans de fin peuvent encore être lus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ended {
    pub mode: GameMode,
    /// `Raid::at`.
    pub at: u64,
    /// Regarder l'écran jusque-là.
    pub until: Option<Instant>,
}

pub struct State {
    pub settings: Settings,
    pub data: Option<Arc<Dataset>>,
    pub data_error: Option<String>,
    /// Progression du joueur, tenue ici ; `App` l'enregistre.
    pub profiles: Profiles,
    pub tracker: TrackerStatus,
    /// Progression du site, lue seulement pour un import.
    pub site: Option<Arc<Progress>>,
    /// Import en préparation, par mode de jeu : rien n'est pris dans les journaux d'ici là.
    pub importing: [bool; 2],
    /// Quêtes vues dans les journaux, par mode de jeu, pas encore reportées dans le profil.
    pub history: [Vec<QuestEvent>; 2],
    /// Les anciennes sessions du jeu ont été relues.
    pub history_read: bool,
    /// Numéro de la dernière relecture demandée : une plus ancienne qui finit après est ignorée.
    pub history_run: u64,
    /// Parties retrouvées dans les journaux, à reporter dans les profils.
    pub past: Vec<Past>,
    /// Demande de les relire en entier, pour un nouvel import.
    pub reread: bool,
    /// Dernier échec d'envoi vers TarkovTracker, ou d'enregistrement.
    pub notice: Option<String>,
    /// Derniers changements de quêtes, pour pouvoir annuler.
    pub undo: Option<Undo>,
    /// Profil illisible au lancement, ou impossible à enregistrer.
    pub profile_notice: Option<String>,
    /// Journaux du jeu trouvés ou non ; `None` avant la première recherche.
    pub journal: Option<bool>,
    /// Carte de la partie en cours, si le journal l'a donnée.
    pub raid_map: Option<String>,
    /// Mode de jeu annoncé par le journal.
    pub game_mode: Option<GameMode>,
    /// Début de la partie en cours, d'après le journal.
    pub raid: Option<Instant>,
    /// Progression au début de cette partie.
    pub start: Option<Start>,
    /// Partie finie, à confirmer.
    pub report: Option<Report>,
    /// Issue déjà reportée dans le profil, pour la dernière partie finie.
    pub settled: Option<Settled>,
    /// Lecture de la page des marchands.
    pub session: Option<Session>,
    /// Prix de l'objet inspecté dans le jeu.
    pub prices: Prices,
    pub market: Market,
    pub exit_scan: ExitScan,
    /// Lecture du temps restant, jusque-là.
    pub clock_scan: Option<Instant>,
    /// Fin de la partie, d'après le minuteur du jeu.
    pub raid_end: Option<Instant>,
    pub exits: Option<Exits>,
    /// Montrer quand même toutes les extractions.
    pub all_exits: bool,
    /// Demande de tout relire ; prise en compte par le fil des journaux.
    pub resync: bool,
    /// Positions de la partie, de la plus ancienne à la dernière.
    pub trail: Vec<Fix>,
    /// Le compte à rebours du joueur a été vu : sans lui, la partie est peut-être jouée en Scav.
    pub countdown: bool,
    /// PMC ou Scav, si on le sait.
    side: Option<(Origin, Side)>,
    pub ended: Option<Ended>,
    /// Départ de la partie qui vient de finir, si elle continue ailleurs.
    left: Option<Start>,
    /// Lieux reconnus pendant la partie : jamais une seconde fois, même après une annulation.
    pub visited: BTreeSet<String>,
    /// Ceux qui viennent d'être validés, à annoncer.
    pub visits: Vec<(GameMode, String)>,
    /// Quêtes dont un lieu vient d'être validé par la position : sa notification est attendue.
    echoes: Vec<(String, Instant)>,
    /// Notifications dont l'étape reste à préciser.
    pub notices: Vec<Notice>,
    /// Quêtes prises ou rendues hors partie, à résumer par-dessus le jeu.
    pub news: Option<News>,
    pub measure: Option<Measure>,
    pub trial: Trial,
    /// Nombre de positions reçues, pour repérer une nouvelle.
    pub fixes: u64,
    /// Images du wiki, par quête ou par `caches_key`, une fois demandées.
    pub wiki: HashMap<String, Wiki>,
    /// Catalogue des objets, propre aux données chargées.
    pub catalog: Option<Load<Catalog>>,
    /// Pages du wiki, par chapitre de l'histoire.
    pub story: HashMap<&'static str, Load<StoryPage>>,
    /// Recettes du cercle des cultistes.
    pub rituals: Option<Load<Vec<Ritual>>>,
    /// La planque a été lue dans le jeu depuis le lancement, dans ce mode.
    pub hideout_read: Option<GameMode>,
    /// Pages du wiki, par objet.
    pub articles: HashMap<String, Load<Article>>,
    /// Extractions et transits d'après le wiki, par carte.
    pub exit_pages: HashMap<String, Load<Vec<ExitPage>>>,
    /// Objet que la page « Encyclopédie » doit ouvrir.
    pub item: Option<String>,
    /// Boss ou groupe dont elle doit ouvrir la fiche : identifiants, le premier connu convient.
    pub foe: Option<&'static [&'static str]>,
    pub pin: Option<Arc<Pin>>,
    /// La carte (nom normalisé) doit se cadrer sur l'objet épinglé.
    pub show_pin: Option<String>,
    /// La carte est ouverte.
    pub visible: bool,
    /// La carte doit prendre le clavier et la souris à sa prochaine image.
    pub activate: bool,
    /// À montrer sur la carte dès sa prochaine image.
    pub focus: Option<Focus>,
    /// Image du wiki ouverte sur la carte.
    pub picture: Option<WikiImage>,
    /// Clé dont cette image montre la porte.
    pub picture_key: Option<String>,
    pub page: Page,
    /// Le tableau de bord doit passer devant.
    pub raise: bool,
    /// Quête dont le tableau de bord doit ouvrir l'arbre.
    pub tree: Option<String>,
    pub actions: VecDeque<Action>,
    pub update: Update,
    pub update_ask: Option<Ask>,
    /// Les réglages doivent montrer la mise à jour.
    pub show_update: bool,
    /// Rapport de fonctionnement, créé depuis les réglages.
    pub bundle: Bundle,
    /// Remplacé par une nouvelle version : l'outil doit se fermer.
    pub quit: bool,
}

/// Objets que des validations ont retirés du compte.
fn spent(before: &BTreeMap<String, u32>, profile: &Profile) -> Vec<(String, u32)> {
    let left = |(key, count): (&String, &u32)| {
        let spent = count.saturating_sub(profile.owned(key));
        (spent > 0).then(|| (key.clone(), spent))
    };
    before.iter().filter_map(left).collect()
}

/// Le site ne distingue que « faite », « échouée » et le reste.
fn to_send(
    before: &[(String, Option<QuestRecord>)],
    after: &[(String, Option<QuestState>)],
) -> Vec<(String, Option<QuestState>)> {
    let visible = |state: Option<QuestState>| state.filter(|s| *s != QuestState::Taken);
    let changed = before
        .iter()
        .zip(after)
        .filter(|((_, old), (_, new))| visible(old.map(|q| q.state)) != visible(*new));
    changed
        .map(|(_, (id, new))| (id.clone(), visible(*new)))
        .collect()
}

impl State {
    /// Le setup prend la place des pages.
    pub fn setting_up(&self) -> bool {
        self.importing[rank(self.settings.mode)]
    }

    pub fn profile(&self) -> &Arc<Profile> {
        self.profiles.get(self.settings.mode)
    }

    /// Reporte dans un profil ce que les journaux du jeu ont donné ; rend ce qui a changé.
    pub fn apply_events(&mut self, mode: GameMode, events: &[QuestEvent]) -> Vec<QuestEvent> {
        let old = self.profiles.get(mode).clone();
        let Some(data) = self.data.clone() else {
            return Vec::new();
        };
        let changed = self.profiles.edit(mode).apply(events, &data.game);
        let closed = changed.iter().filter(|e| e.state != QuestState::Taken);
        let ids: Vec<_> = closed.map(|e| (e.id.clone(), Some(e.state))).collect();
        self.forget_pending(mode, &ids);
        let done = changed.iter().filter(|e| e.state == QuestState::Done);
        let quests: Vec<_> = done.map(|e| e.id.clone()).collect();
        if !quests.is_empty() {
            let spent = spent(&old.owned, self.profiles.get(mode));
            let before = quests
                .iter()
                .map(|id| (id.clone(), old.quests.get(id).copied()));
            self.undo = Some(Undo {
                mode,
                before: before.collect(),
                quests,
                state: Some(QuestState::Done),
                spent,
            });
        }
        changed
    }

    /// Prépare le résumé des quêtes que les journaux viennent d'annoncer. En partie, rien ne doit
    /// apparaître par-dessus le jeu.
    pub fn announce(&mut self, mode: GameMode, changed: &[QuestEvent]) {
        if self.settings.quest_news && self.raid.is_none() && mode == self.settings.mode {
            self.news = News::add(self.news.take(), mode, changed);
        }
    }

    /// Une quête faite ou échouée n'attend plus la fin de la partie.
    pub fn forget_pending(&mut self, mode: GameMode, changes: &[(String, Option<QuestState>)]) {
        let pending = &mut self.settings.pending_mut(mode).quests;
        for (id, _) in changes {
            pending.remove(id);
        }
    }

    /// Montre l'arbre d'une quête dans le tableau de bord.
    pub fn open_tree(&mut self, quest: &str) {
        self.tree = Some(quest.to_owned());
        self.open_page(Page::Quests);
    }

    /// Montre un objet dans le tableau de bord.
    pub fn open_item(&mut self, item: &str) {
        self.foe = None;
        self.item = Some(item.to_owned());
        self.open_page(Page::Items);
    }

    /// Montre la fiche d'un boss, de ses gardes ou d'un groupe.
    pub fn open_foe(&mut self, ids: &'static [&'static str]) {
        self.item = None;
        self.foe = Some(ids);
        self.open_page(Page::Items);
    }

    /// Montre un objet sur la carte, à commencer par celle de ce nom.
    pub fn pin(&mut self, pin: Pin, map: &str) {
        self.pin = Some(Arc::new(pin));
        self.show_pin = Some(map.to_owned());
        self.visible = true;
    }

    /// Reporte des niveaux lus dans la planque. Dit s'il y a du neuf à afficher.
    pub fn read_stations(&mut self, read: &[(String, u32)], data: &Dataset) -> bool {
        let mode = self.settings.mode;
        let known = &self.profiles.get(mode).hideout;
        let first = self.hideout_read != Some(mode);
        self.hideout_read = Some(mode);
        // `edit` note un profil à enregistrer : seulement s'il change.
        if read.iter().all(|(id, level)| known.get(id) == Some(level)) {
            return first;
        }
        let profile = self.profiles.edit(mode);
        for (id, level) in read {
            profile.set_station(id, *level, &data.game.stations);
        }
        // Relevé directement : l'emporte sur ce qu'un autre niveau laissait supposer.
        for (id, level) in read {
            profile.hideout.insert(id.clone(), *level);
        }
        true
    }

    pub fn open_page(&mut self, page: Page) {
        self.page = page;
        self.raise = true;
    }

    /// Ouvre la carte, sur une quête s'il le faut.
    pub fn open_map(&mut self, focus: Option<Focus>) {
        self.visible = true;
        self.focus = focus;
    }

    pub fn clear_trail(&mut self) {
        self.trail.clear();
    }

    /// Nouvelle partie : rien de la précédente ne vaut encore.
    pub fn new_raid(&mut self) {
        self.news = None;
        // Transit : la partie continue sur une autre carte.
        if self.raid.is_some()
            && let (Some(start), Some(map)) = (&mut self.start, &self.raid_map)
        {
            start.maps.push(map.clone());
        } else {
            self.start = None;
            self.left = None;
            self.side = None;
            self.notices.clear();
        }
        // Ses écrans de fin ne sont plus là.
        if let Some(ended) = &mut self.ended {
            ended.until = None;
        }
        self.echoes.clear();
        self.clear_trail();
        self.countdown = false;
        self.visited.clear();
        self.visits.clear();
        self.end_raid();
    }

    /// Notifications encore à préciser. Une étape faite entre-temps répond à la question.
    pub fn open_notices(&self) -> Vec<Notice> {
        let mode = self.settings.mode;
        let done = |id: &String| {
            let record = self.profile().objectives.get(id);
            record.is_some_and(|o| o.complete)
                || self.settings.pending(mode).objectives.contains(id)
        };
        let taken = |n: &Notice| self.profile().state(&n.quest) == Some(QuestState::Taken);
        let open = self.notices.iter().filter(|n| n.mode == mode && taken(n));
        open.filter(|n| !n.steps.iter().any(done))
            .cloned()
            .collect()
    }

    /// Note une étape faite pendant la partie ; vrai si elle est acquise tout de suite.
    fn settle(&mut self, mode: GameMode, step: &Objective, sure: bool) -> bool {
        self.visited.insert(step.id.clone());
        let now = sure && step.immediate();
        if now {
            self.visits.push((mode, step.id.clone()));
        } else {
            let pending = self.settings.pending_mut(mode);
            pending.objectives.insert(step.id.clone());
        }
        now
    }

    /// Étapes possibles pour une notification de cette quête, d'après la dernière position.
    fn noticed(&self, data: &Dataset, quest: &str) -> Vec<Objective> {
        let raid = self.raid_map.as_deref();
        let mut maps = data.game.maps.iter();
        let map = maps.find(|m| Some(m.normalized_name.as_str()) == raid);
        let quest = data.game.quests.iter().find(|q| q.id == quest);
        let (Some(map), Some(quest)) = (map, quest) else {
            return Vec::new();
        };
        let fix = self.trail.last();
        let fix = fix.filter(|f| f.map == map.normalized_name && f.at.elapsed() < NOTICE_FIX);
        let pending = self.settings.pending(self.settings.mode);
        let todo = |o: &Objective| {
            let record = self.profile().objectives.get(&o.id);
            !record.is_some_and(|o| o.complete) && !pending.objectives.contains(&o.id)
        };
        let steps = finished_steps(quest, &map.id, fix.map(|f| &f.pos), todo);
        steps.into_iter().cloned().collect()
    }

    pub fn origin(&self) -> Option<(Origin, Side)> {
        self.side
    }

    pub fn side(&self) -> Option<Side> {
        self.side.map(|(_, side)| side)
    }

    /// Une source moins sûre que la précédente ne change rien.
    pub fn set_side(&mut self, side: Option<(Origin, Side)>) {
        if let Some(new) = side
            && self.side.is_none_or(|old| new.0 >= old.0)
        {
            self.side = side;
        }
    }

    /// Dernière partie finie, telle qu'elle est notée.
    pub fn ended_raid(&self) -> Option<&Arc<Raid>> {
        let ended = self.ended?;
        self.profiles.get(ended.mode).raid(ended.at)
    }

    pub fn edit_ended(&mut self) -> Option<&mut Raid> {
        let ended = self.ended?;
        self.profiles.edit(ended.mode).edit_raid(ended.at)
    }

    /// Issue de la partie finie, si elle suffit à reporter ce qui l'attendait sans rien demander.
    fn sure_outcome(&self) -> Option<bool> {
        let ended = self.ended.filter(|e| e.mode == self.settings.mode)?;
        if self.raid.is_some() || self.importing[rank(ended.mode)] {
            return None;
        }
        let raid = self.ended_raid()?;
        // Camp inconnu et compte à rebours manqué : peut-être un Scav, au joueur de le dire.
        if raid.side != Some(Side::Pmc) && (raid.side.is_some() || !self.countdown) {
            return None;
        }
        raid.end?.survived()
    }

    /// L'issue de la partie ne décide plus de cette étape ou de cette quête.
    pub fn detach(&mut self, id: &str) {
        if let Some(settled) = &mut self.settled {
            settled.steps.retain(|s| s != id);
            settled.quests.retain(|q| q != id);
        }
    }

    /// Camp de la partie finie, corrigé à la main.
    fn correct_side(&mut self, side: Side) {
        if let Some(raid) = self.edit_ended() {
            raid.side = Some(side);
        }
        if let Some(report) = &mut self.report {
            report.side = Some(side);
        }
    }

    /// Transit : le jeu a écrit une fin de partie, puis annonce la carte suivante.
    pub fn resume_raid(&mut self) {
        let Some(start) = self.left.take() else {
            return;
        };
        self.profiles
            .edit(start.mode)
            .raids
            .retain(|r| r.at != start.date);
        self.ended = None;
        self.report = None;
        self.settled = None;
        self.start = Some(start);
        self.raid = Some(Instant::now());
    }

    /// Partie commencée à cette heure d'après les journaux, peut-être avant l'ouverture de l'outil.
    pub fn start_raid_at(&mut self, date: u64) {
        let new = self.start.is_none();
        self.start_raid();
        let late = Duration::from_millis(now().saturating_sub(date));
        if let Some(start) = self.start.as_mut().filter(|_| new && date > 0) {
            start.date = date;
            start.at = start.at.checked_sub(late).unwrap_or(start.at);
        }
    }

    /// Fin de partie écrite à cette heure. Déjà ancienne, elle est relue au lancement : c'est
    /// `past_raids` qui la note, et il n'y a plus rien à demander.
    pub fn leave_raid_at(&mut self, date: u64) {
        const LATE: u64 = 120_000;
        if date > 0 && now().saturating_sub(date) > LATE {
            self.start = None;
            self.end_raid();
        } else {
            self.leave_raid();
        }
    }

    pub fn start_raid(&mut self) {
        self.raid = Some(Instant::now());
        // Ce qui n'a pas été confirmé reste en attente.
        self.report = None;
        self.settled = None;
        if self.start.is_none() {
            self.start = Some(Start::new(self.settings.mode, self.profile()));
        }
    }

    /// Prépare le rapport, s'il y a de quoi.
    fn report(&mut self) {
        let Some(mut start) = self.start.take() else {
            return;
        };
        let mode = self.settings.mode;
        if self.importing[rank(start.mode)] {
            return;
        }
        self.left = Some(start.clone());
        start.maps.extend(self.raid_map.clone());
        start.maps.dedup();
        let at = start.date;
        let side = self.side();
        self.profiles.edit(start.mode).add_raid(Raid {
            at,
            maps: start.maps.clone(),
            side,
            seconds: start.at.elapsed().as_secs(),
            ..Raid::default()
        });
        let until = self.settings.read_end.then(|| Instant::now() + END_SCAN);
        self.ended = Some(Ended {
            mode: start.mode,
            at,
            until,
        });
        if !self.settings.raid_report || start.mode != mode {
            return;
        }
        let report = Report {
            side,
            start,
            flipped: BTreeSet::new(),
        };
        self.report = Some(report);
        // Sans passer devant le jeu.
        self.page = Page::Quests;
    }

    /// Fin annoncée par le jeu. Il l'écrit aussi dans les menus, d'où la vérification.
    pub fn leave_raid(&mut self) {
        if self.raid.is_some() {
            self.report();
            if self.settings.close_after_raid {
                self.visible = false;
            }
        }
        self.end_raid();
    }

    pub fn end_raid(&mut self) {
        self.raid = None;
        self.exits = None;
        self.all_exits = false;
        self.exit_scan = ExitScan::Off;
        self.clock_scan = None;
        self.raid_end = None;
    }

    /// Cherche la liste des extractions à l'écran pendant ce temps.
    pub fn scan_exits(&mut self, time: Duration) {
        if self.settings.read_exits {
            self.exit_scan = ExitScan::Until(Instant::now() + time);
        }
        self.scan_clock(time);
    }

    /// Capture du jeu pendant une mesure de vitesse.
    pub fn measure_shot(&mut self, pos: &Pos, at: SystemTime) {
        if let Some(measure) = &mut self.measure {
            measure.shot(self.settings.pace_mut(), pos, at);
        }
    }

    /// Cherche seulement le temps restant.
    pub fn scan_clock(&mut self, time: Duration) {
        if self.settings.read_exits {
            self.clock_scan = Some(Instant::now() + time);
        }
    }
}

/// Place des photos des caches d'une carte dans `State::wiki`.
pub fn caches_key(map: &str) -> String {
    format!("caches-{map}")
}

/// Place des photos de ses portes.
pub fn doors_key(map: &str) -> String {
    format!("doors-{map}")
}

#[derive(Clone)]
pub struct Shared {
    state: Arc<Mutex<State>>,
    /// Dossier des réglages et des profils.
    dir: PathBuf,
    pub commands: Sender<Command>,
}

impl Shared {
    pub fn new(
        mut settings: Settings,
        profiles: Profiles,
        dir: PathBuf,
        commands: Sender<Command>,
    ) -> Self {
        // Traversée par la souris dès le lancement, la carte semblerait bloquée.
        settings.locked &= !settings.click_through;
        let importing = [GameMode::Regular, GameMode::Pve].map(|mode| !profiles.get(mode).ready);
        let state = State {
            settings,
            data: None,
            data_error: None,
            profiles,
            tracker: TrackerStatus::Off,
            site: None,
            importing,
            history: Default::default(),
            history_read: false,
            history_run: 0,
            past: Vec::new(),
            reread: false,
            notice: None,
            undo: None,
            profile_notice: None,
            journal: None,
            raid_map: None,
            game_mode: None,
            raid: None,
            session: None,
            prices: Prices::default(),
            market: Market::default(),
            exit_scan: ExitScan::Off,
            clock_scan: None,
            raid_end: None,
            exits: None,
            all_exits: false,
            resync: false,
            trail: Vec::new(),
            start: None,
            report: None,
            settled: None,
            countdown: false,
            side: None,
            ended: None,
            left: None,
            visited: BTreeSet::new(),
            visits: Vec::new(),
            echoes: Vec::new(),
            notices: Vec::new(),
            news: None,
            measure: None,
            trial: Trial::Off,
            fixes: 0,
            wiki: HashMap::new(),
            catalog: None,
            story: HashMap::new(),
            rituals: None,
            hideout_read: None,
            articles: HashMap::new(),
            exit_pages: HashMap::new(),
            item: None,
            foe: None,
            pin: None,
            show_pin: None,
            visible: false,
            activate: false,
            focus: None,
            picture: None,
            picture_key: None,
            page: Page::Quests,
            raise: false,
            tree: None,
            actions: VecDeque::new(),
            update: Update::default(),
            update_ask: None,
            show_update: false,
            bundle: Bundle::default(),
            quit: false,
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            dir,
            commands,
        }
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// À garder le moins longtemps possible : le fil de travail attend aussi ce verrou.
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Change l'état de quêtes, puis l'envoie à TarkovTracker. `implied` les suit sans être cité.
    pub fn set_quests(
        &self,
        quests: Vec<String>,
        state: Option<QuestState>,
        implied: Vec<(String, QuestState)>,
    ) {
        let mut shared = self.lock();
        let mode = shared.settings.mode;
        let mut changes: Vec<_> = implied.into_iter().map(|(id, s)| (id, Some(s))).collect();
        changes.extend(quests.iter().map(|id| (id.clone(), state)));
        let data = shared.data.clone();
        let profile = shared.profiles.edit(mode);
        let at = now();
        let mut before = Vec::new();
        let stash = profile.owned.clone();
        for (id, state) in &changes {
            let old = profile.quests.get(id).copied();
            before.push((id.clone(), old));
            profile.set_quest(id, *state, at);
            // Les prérequis datent d'avant : leur réputation est déjà comptée.
            if let Some(data) = data.as_ref().filter(|_| quests.contains(id)) {
                profile.credit(id, old.map(|q| q.state), at, &data.game);
            }
        }
        let spent = spent(&stash, profile);
        diary::note(&format!(
            "Quêtes modifiées ({}) : {changes:?}",
            mode.as_str()
        ));
        let sent = to_send(&before, &changes);
        shared.forget_pending(mode, &changes);
        shared.undo = Some(Undo {
            mode,
            quests,
            state,
            before,
            spent,
        });
        drop(shared);
        self.send_quests(mode, sent);
    }

    /// Remplace le profil, après une copie de secours. Sans elle, rien n'est changé.
    pub fn accept_import(&self, mode: GameMode, profile: Profile) {
        let mut state = self.lock();
        let old = state.profiles.get(mode);
        if **old != Profile::default()
            && let Err(error) = store::keep_before_import(&self.dir, mode, old)
        {
            let text = tr(
                state.settings.lang,
                "Import annulé, copie de secours impossible :",
                "Import cancelled, no backup possible:",
            );
            state.profile_notice = Some(format!("{text} {error}"));
            return;
        }
        let seen = profile.seen;
        let mut profile = profile;
        profile.retaken.clear();
        *state.profiles.edit(mode) = profile;
        state.importing[rank(mode)] = false;
        // Arrivé depuis le résumé : pas encore dans ce profil.
        state.history[rank(mode)].retain(|e| e.at > seen);
        state.profile_notice = None;
        state.undo = None;
    }

    pub fn undo(&self) {
        let mut state = self.lock();
        let Some(undo) = state.undo.take() else {
            return;
        };
        let data = state.data.clone();
        let profile = state.profiles.edit(undo.mode);
        let at = now();
        let mut now = Vec::new();
        // À l'envers : une quête citée deux fois retrouve son tout premier état.
        for (id, record) in undo.before.iter().rev() {
            let old = profile.quests.get(id).copied();
            now.push((id.clone(), old));
            match record {
                Some(record) => profile.quests.insert(id.clone(), *record),
                None => profile.quests.remove(id),
            };
            if let Some(data) = data.as_ref().filter(|_| undo.quests.contains(id)) {
                profile.credit(id, old.map(|q| q.state), at, &data.game);
            }
        }
        for (key, count) in &undo.spent {
            profile.set_owned(key, profile.owned(key).saturating_add(*count));
        }
        let changes = undo.before.into_iter().rev();
        let changes: Vec<_> = changes.map(|(id, r)| (id, r.map(|r| r.state))).collect();
        drop(state);
        self.send_quests(undo.mode, to_send(&now, &changes));
    }

    fn send_quests(&self, mode: GameMode, quests: Vec<(String, Option<QuestState>)>) {
        if !quests.is_empty() {
            self.send(Command::Send {
                mode,
                objectives: Vec::new(),
                quests,
            });
        }
    }

    pub fn set_objective(&self, id: &str, complete: bool) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        let objectives = &mut state.profiles.edit(mode).objectives;
        objectives.entry(id.to_owned()).or_default().complete = complete;
        drop(state);
        self.send(Command::Send {
            mode,
            objectives: vec![(id.to_owned(), complete)],
            quests: Vec::new(),
        });
    }

    /// Fait les lieux à visiter où se trouve le joueur. Ce qui dépend de la sortie attend la fin de
    /// la partie, comme une validation à la main.
    pub fn visit(&self, pos: &Pos) {
        let mut done = Vec::new();
        {
            let mut state = self.lock();
            let mode = state.settings.mode;
            let other_mode = state.game_mode.is_some_and(|m| m != mode);
            if !state.settings.auto_quests
                || state.raid.is_none()
                // Un Scav n'avance pas les quêtes.
                || state.side() == Some(Side::Scav)
                || other_mode
                || state.importing[rank(mode)]
            {
                return;
            }
            let (Some(data), Some(map)) = (state.data.clone(), state.raid_map.clone()) else {
                return;
            };
            let Some(map) = data.game.maps.iter().find(|m| m.normalized_name == map) else {
                return;
            };
            for objective in visited(&data.game, state.profile(), &map.id, pos) {
                if state.visited.contains(&objective.id) {
                    continue;
                }
                let id = objective.id.clone();
                // La notification est déjà là, ou va arriver : elle ne parle pas d'une autre étape.
                if let Some(at) = state.notices.iter().position(|n| n.steps.contains(&id)) {
                    state.notices.remove(at);
                } else {
                    let quests = data.game.quests.iter();
                    let mut quests = quests.filter(|q| q.objectives.iter().any(|o| o.id == id));
                    let quest = quests.next().map(|q| (q.id.clone(), Instant::now()));
                    state.echoes.extend(quest);
                }
                let sure = state.countdown || state.side() == Some(Side::Pmc);
                if state.settle(mode, objective, sure) {
                    done.push(id);
                }
            }
        }
        for id in done {
            self.set_objective(&id, true);
        }
    }

    /// Le jeu annonce une étape terminée de cette quête. Il ne dit pas laquelle : sans certitude,
    /// la question est posée.
    pub fn notice(&self, quest: &str) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        let other_mode = state.game_mode.is_some_and(|m| m != mode);
        if state.raid.is_none() || other_mode || state.importing[rank(mode)] {
            return;
        }
        state.echoes.retain(|(_, at)| at.elapsed() < NOTICE_ECHO);
        if let Some(at) = state.echoes.iter().position(|(id, _)| id == quest) {
            state.echoes.remove(at);
            return;
        }
        let Some(data) = state.data.clone() else {
            return;
        };
        if state.settings.pending(mode).quests.contains(quest) {
            return;
        }
        match &state.noticed(&data, quest)[..] {
            [] => {}
            [step] => {
                // Un Scav n'avance pas les quêtes : pas de doute, même sans compte à rebours.
                let now = state.settle(mode, step, true);
                drop(state);
                if now {
                    self.set_objective(&step.id, true);
                }
            }
            steps => {
                let steps = steps.iter().map(|o| o.id.clone()).collect();
                state.notices.push(Notice {
                    mode,
                    quest: quest.to_owned(),
                    steps,
                    at: Instant::now(),
                });
            }
        }
    }

    /// Une position arrivée juste après une notification peut dire de quelle étape il s'agit.
    pub fn locate_notices(&self) {
        let mut state = self.lock();
        let Some(data) = state.data.clone() else {
            return;
        };
        let mut found = Vec::new();
        for notice in state.open_notices() {
            if notice.at.elapsed() >= NOTICE_FIX {
                continue;
            }
            let steps = state.noticed(&data, &notice.quest);
            if let [step] = &steps[..] {
                found.push((notice, step.clone()));
            } else if let Some(open) = state.notices.iter_mut().find(|n| **n == notice)
                && !steps.is_empty()
            {
                open.steps = steps.into_iter().map(|o| o.id).collect();
            }
        }
        drop(state);
        for (notice, step) in found {
            self.answer(&notice, Some(&step));
        }
    }

    /// Étape choisie pour une notification ; `None` : aucune.
    pub fn answer(&self, notice: &Notice, step: Option<&Objective>) {
        let mut state = self.lock();
        if let Some(at) = state.notices.iter().position(|n| n == notice) {
            state.notices.remove(at);
        }
        let Some(step) = step else { return };
        // Elle ne peut plus répondre à une autre notification.
        for other in &mut state.notices {
            other.steps.retain(|id| *id != step.id);
        }
        state.notices.retain(|n| !n.steps.is_empty());
        // Après la partie, l'issue est déjà reportée : plus rien ne viendrait valider l'attente.
        let settled = state.settled.as_ref().filter(|s| s.mode == notice.mode);
        let outcome = settled.map(|s| s.survived);
        if state.raid.is_none()
            && let Some(survived) = outcome
        {
            drop(state);
            if survived || step.immediate() {
                self.set_objective(&step.id, true);
            }
            return;
        }
        let now = state.settle(notice.mode, step, true);
        drop(state);
        if now {
            self.set_objective(&step.id, true);
        }
    }

    /// Le dernier « + » termine l'objectif, sauf s'il dépend encore de la sortie.
    pub fn set_count(&self, objective: &Objective, count: u32) {
        let complete = count >= objective.count && objective.immediate();
        let mut state = self.lock();
        let mode = state.settings.mode;
        let objectives = &mut state.profiles.edit(mode).objectives;
        let entry = objectives.entry(objective.id.clone()).or_default();
        entry.count = count;
        entry.complete = complete;
        drop(state);
        self.send(Command::SetCount {
            mode,
            id: objective.id.clone(),
            count,
            complete,
        });
    }

    /// Partie réussie : ce qui attendait est acquis.
    pub fn finish_raid(&self) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        let pending = std::mem::take(state.settings.pending_mut(mode));
        let profile = state.profiles.edit(mode);
        for id in &pending.objectives {
            profile.objectives.entry(id.clone()).or_default().complete = true;
        }
        drop(state);
        if !pending.objectives.is_empty() {
            self.send(Command::Send {
                mode,
                objectives: pending
                    .objectives
                    .into_iter()
                    .map(|id| (id, true))
                    .collect(),
                quests: Vec::new(),
            });
        }
        if !pending.quests.is_empty() {
            let quests = pending.quests.into_iter().collect();
            self.set_quests(quests, Some(QuestState::Done), Vec::new());
        }
    }

    /// L'écran de fin vient d'être lu : reporte ce qui attendait l'issue, si elle est sûre. Une
    /// lecture suivante peut corriger la première, jamais le joueur.
    pub fn settle_raid(&self) {
        let mut state = self.lock();
        let Some(survived) = state.sure_outcome() else {
            return;
        };
        if let Some(settled) = &mut state.settled {
            if settled.by_hand || settled.survived == survived {
                return;
            }
            settled.survived = survived;
            drop(state);
            self.write_settled();
            return;
        }
        let mode = state.settings.mode;
        let (Some(data), Some(raid)) = (state.data.clone(), state.ended_raid().cloned()) else {
            return;
        };
        // Sans rapport à l'écran, le même calcul dit ce qui attendait.
        let report = state.report.clone().or_else(|| {
            let start = state.left.clone()?;
            Some(Report {
                start,
                side: raid.side,
                flipped: BTreeSet::new(),
            })
        });
        let Some(report) = report else {
            return;
        };
        let lines = report.lines(&data, state.profile(), state.settings.pending(mode), None);
        let mut settled = Settled {
            mode,
            survived,
            ..Settled::default()
        };
        let mut undone = Vec::new();
        for line in &lines {
            let id = line.id().to_owned();
            match line.group {
                Group::Gained if !line.on => undone.push(id),
                Group::Waiting | Group::Left if line.on => match line.step {
                    Some(_) => settled.steps.push(id),
                    None => settled.quests.push(id),
                },
                _ => {}
            }
        }
        *state.settings.pending_mut(mode) = Pending::default();
        state.visits.clear();
        state.settled = Some(settled);
        if let Some(report) = &mut state.report {
            report.flipped = undone.iter().cloned().collect();
        }
        drop(state);
        for id in &undone {
            self.set_objective(id, false);
        }
        self.write_settled();
    }

    /// Met le profil en accord avec l'issue : mort, seul ce qui est acquis sur place est gardé ; en
    /// Scav, rien.
    fn write_settled(&self) {
        let mut state = self.lock();
        let (Some(settled), Some(data)) = (state.settled.clone(), state.data.clone()) else {
            return;
        };
        let mode = settled.mode;
        if mode != state.settings.mode {
            return;
        }
        let scav = state
            .ended_raid()
            .is_some_and(|r| r.side == Some(Side::Scav));
        let immediate = |id: &str| {
            let mut steps = data.game.quests.iter().flat_map(|q| &q.objectives);
            steps.find(|o| o.id == id).is_some_and(Objective::immediate)
        };
        let profile = state.profiles.edit(mode);
        let mut objectives = Vec::new();
        for id in settled.steps {
            let complete = !scav && (settled.survived || immediate(&id));
            let known = profile.objectives.get(&id).is_some_and(|o| o.complete);
            if known != complete {
                profile.objectives.entry(id.clone()).or_default().complete = complete;
                objectives.push((id, complete));
            }
        }
        let done = !scav && settled.survived;
        let mut quests = settled.quests;
        quests.retain(|id| (profile.state(id) == Some(QuestState::Done)) != done);
        // L'annulation rend aussi les objets et la réputation d'avant.
        let undo = state.undo.as_ref().filter(|u| !done && u.mode == mode);
        let undo = undo.is_some_and(|u| u.state == Some(QuestState::Done) && u.quests == quests);
        drop(state);
        if !objectives.is_empty() {
            self.send(Command::Send {
                mode,
                objectives,
                quests: Vec::new(),
            });
        }
        if undo {
            self.undo();
        } else if !quests.is_empty() {
            let state = if done {
                QuestState::Done
            } else {
                QuestState::Taken
            };
            self.set_quests(quests, Some(state), Vec::new());
        }
    }

    /// Le joueur corrige l'issue déjà reportée.
    pub fn correct_outcome(&self, survived: bool) {
        let mut state = self.lock();
        let Some(settled) = &mut state.settled else {
            return;
        };
        (settled.survived, settled.by_hand) = (survived, true);
        if let Some(raid) = state.edit_ended() {
            raid.end = Some(if survived { End::Survived } else { End::Killed });
        }
        // Les écrans de fin ne doivent plus la changer.
        if let Some(ended) = &mut state.ended {
            ended.until = None;
        }
        drop(state);
        self.write_settled();
    }

    pub fn correct_side(&self, side: Side) {
        self.lock().correct_side(side);
        self.write_settled();
        self.settle_raid();
    }

    /// Réponse à « Sortie réussie ? », avec ou sans rapport.
    pub fn raid_over(&self, survived: bool) {
        let report = {
            let mut state = self.lock();
            // Une lecture de l'écran n'y reviendra pas.
            let mode = state.settings.mode;
            state.settled = state.ended.filter(|e| e.mode == mode).map(|_| Settled {
                mode,
                survived,
                by_hand: true,
                hidden: true,
                ..Settled::default()
            });
            // Sans autre source, la réponse du joueur dit l'issue.
            if let Some(raid) = state.edit_ended()
                && raid.side != Some(Side::Scav)
                && raid.end.is_none()
            {
                raid.end = Some(if survived { End::Survived } else { End::Killed });
            }
            let report = state.report.as_ref();
            report.is_some_and(|r| r.side != Some(Side::Scav))
        };
        if report {
            self.close_report(survived);
        } else if survived {
            self.finish_raid();
        } else {
            let mut state = self.lock();
            let mode = state.settings.mode;
            *state.settings.pending_mut(mode) = Pending::default();
        }
    }

    /// Reporte ce qui est coché dans le rapport, selon l'issue de la partie, et le ferme.
    pub fn close_report(&self, survived: bool) {
        let mut state = self.lock();
        let mode = state.settings.mode;
        let (Some(report), Some(data)) = (state.report.take(), state.data.clone()) else {
            return;
        };
        let lines = report.lines(&data, state.profile(), state.settings.pending(mode), None);
        let Outcome { quests, objectives } = outcome(&lines, survived);
        *state.settings.pending_mut(mode) = Pending::default();
        state.visits.clear();
        let profile = state.profiles.edit(mode);
        for (id, complete) in &objectives {
            profile.objectives.entry(id.clone()).or_default().complete = *complete;
        }
        drop(state);
        if !objectives.is_empty() {
            self.send(Command::Send {
                mode,
                objectives,
                quests: Vec::new(),
            });
        }
        if !quests.is_empty() {
            self.set_quests(quests, Some(QuestState::Done), Vec::new());
        }
    }

    /// Tout relire : connexion au site, carte de la partie et extractions.
    pub fn resync(&self) {
        let mut state = self.lock();
        state.resync = true;
        state.all_exits = false;
        state.scan_exits(RESYNC_SCAN);
        drop(state);
        self.send(Command::Connect);
    }

    /// Cherche les photos des caches d'une carte, rangées avec celles des quêtes.
    pub fn load_caches(&self, map: &str, cache: PathBuf, repaint: impl FnOnce() + Send + 'static) {
        let map = map.to_owned();
        self.load_images(caches_key(&map), repaint, move || {
            cache_images(&Client::default(), &Store::new(cache), &map)
        });
    }

    /// Cherche une photo par porte d'une carte.
    pub fn load_doors(
        &self,
        map: &str,
        keys: Vec<(String, String)>,
        cache: PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        let map = map.to_owned();
        self.load_images(doors_key(&map), repaint, move || {
            door_images(&Client::default(), &Store::new(cache), &map, &keys)
        });
    }

    /// Cherche des photos du wiki choisies d'avance, sous ce nom.
    pub fn load_named(
        &self,
        name: &'static str,
        files: Vec<&'static str>,
        cache: PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        self.load_images(name.to_owned(), repaint, move || {
            named_images(&Client::default(), &Store::new(cache), name, &files)
        });
    }

    /// Charge le catalogue des objets. Sans effet s'il l'est déjà, ou en cours.
    pub fn load_catalog(
        &self,
        data: &Arc<Dataset>,
        cache: PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        let lang = {
            let mut state = self.lock();
            if matches!(state.catalog, Some(Load::Loading | Load::Ready(_))) {
                return;
            }
            state.catalog = Some(Load::Loading);
            state.settings.lang
        };
        let (shared, data) = (self.clone(), Arc::clone(data));
        std::thread::spawn(move || {
            let loaded = load_catalog(&Client::default(), &Store::new(cache), lang, &data);
            let mut state = shared.lock();
            // Langue ou mode changés entre-temps : ce catalogue ne vaut plus.
            if state.data.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                state.catalog = Some(match loaded {
                    Ok(catalog) => Load::Ready(Arc::new(catalog)),
                    Err(error) => Load::Failed(error.to_string()),
                });
            }
            drop(state);
            repaint();
        });
    }

    /// Lit la page du wiki d'un objet.
    pub fn load_article(
        &self,
        item: String,
        link: String,
        cache: PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        self.lock().articles.insert(item.clone(), Load::Loading);
        let shared = self.clone();
        std::thread::spawn(move || {
            let loaded = article(&Client::default(), &Store::new(cache), &link);
            let loaded = loaded.map_or_else(
                |error| Load::Failed(error.to_string()),
                |article| Load::Ready(Arc::new(article)),
            );
            shared.lock().articles.insert(item, loaded);
            repaint();
        });
    }

    /// Cherche les photos et les conditions des sorties d'une carte.
    pub fn load_exits(&self, map: &str, cache: PathBuf, repaint: impl FnOnce() + Send + 'static) {
        let map = map.to_owned();
        self.lock().exit_pages.insert(map.clone(), Load::Loading);
        let shared = self.clone();
        std::thread::spawn(move || {
            let loaded = exit_pages(&Client::default(), &Store::new(cache), &map);
            let loaded = loaded.map_or_else(
                |error| Load::Failed(error.to_string()),
                |pages| Load::Ready(Arc::new(pages)),
            );
            shared.lock().exit_pages.insert(map, loaded);
            repaint();
        });
    }

    /// Cherche les images d'une quête, sur un fil à part.
    pub fn load_wiki(
        &self,
        quest: String,
        link: String,
        cache: PathBuf,
        repaint: impl FnOnce() + Send + 'static,
    ) {
        self.load_images(quest, repaint, move || {
            quest_images(&Client::default(), &Store::new(cache), &link)
        });
    }

    pub fn load_images(
        &self,
        key: String,
        repaint: impl FnOnce() + Send + 'static,
        load: impl FnOnce() -> Result<Vec<WikiImage>, Error> + Send + 'static,
    ) {
        self.lock().wiki.insert(key.clone(), Wiki::Loading);
        let shared = self.clone();
        std::thread::spawn(move || {
            let wiki = load().map_or(Wiki::Failed, |images| Wiki::Ready(Arc::new(images)));
            shared.lock().wiki.insert(key, wiki);
            repaint();
        });
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;

    const MODE: GameMode = GameMode::Regular;

    fn shared(dir: &std::path::Path) -> (Shared, Receiver<Command>) {
        let (sender, receiver) = channel();
        let profiles = Profiles::default();
        let shared = Shared::new(Settings::default(), profiles, dir.to_owned(), sender);
        (shared, receiver)
    }

    fn event(id: &str, at: u64) -> QuestEvent {
        QuestEvent {
            id: id.into(),
            state: QuestState::Taken,
            at,
        }
    }

    #[test]
    fn a_place_is_visited_once_and_waits_if_needed() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, commands) = shared(dir.path());
        let maps = br#"{"data":{"maps":[{"id":"m","name":"m","normalizedName":"bois"}]}}"#;
        let step = |id: &str| {
            format!(
                r#"{{"id":"{id}","description":"{id}","type":"visit","maps":["m"],"zones":[{{"map":"m",
                "position":{{"x":1,"y":1,"z":1}},"top":2,"bottom":0,"outline":[{{"x":0,"y":0,"z":0}},
                {{"x":4,"y":0,"z":0}},{{"x":4,"y":0,"z":4}},{{"x":0,"y":0,"z":4}}]}}]}}"#
            )
        };
        let tasks = format!(
            r#"{{"data":{{"tasks":[{{"id":"a","name":"a","trader":"t","objectives":[{}]}},
            {{"id":"b","name":"b","trader":"t","objectives":[{},{{"id":"b2","description":"b2",
            "type":"extract","maps":[]}}]}}]}}}}"#,
            step("a1"),
            step("b1")
        );
        let texts = tmo_core::Texts::new(vec![br#"{"data":{}}"#]).unwrap();
        let game = tmo_core::GameData::parse(maps, tasks.as_bytes(), &texts).unwrap();
        let data = Dataset {
            configs: Vec::new(),
            game,
            mode: MODE,
            stale: false,
        };
        shared.lock().data = Some(Arc::new(data));
        shared.lock().importing = [false; 2];
        shared.set_quests(
            vec!["a".into(), "b".into()],
            Some(QuestState::Taken),
            Vec::new(),
        );
        let pos = Pos {
            x: 2.0,
            y: 1.0,
            z: 2.0,
        };
        let complete = |id: &str| {
            let state = shared.lock();
            let record = state.profile().objectives.get(id);
            record.is_some_and(|o| o.complete)
        };
        // Hors partie, rien ne change.
        shared.lock().raid_map = Some("bois".into());
        shared.visit(&pos);
        assert!(!complete("a1"));
        shared.lock().raid = Some(Instant::now());
        shared.lock().countdown = true;
        shared.visit(&pos);
        assert!(complete("a1") && !complete("b1"));
        assert!(commands.try_recv().is_ok());
        let waiting = || shared.lock().settings.pending(MODE).objectives.clone();
        assert_eq!(waiting().into_iter().collect::<Vec<_>>(), ["b1"]);
        // Annulé à la main : la capture suivante au même endroit n'y revient pas.
        shared.set_objective("a1", false);
        shared.visit(&pos);
        assert!(!complete("a1"));
        // Notifications : « a1 » est la seule étape possible de « a ».
        shared.notice("a");
        assert!(!complete("a1"), "déjà validé par la position");
        shared.notice("a");
        assert!(complete("a1"));
        shared.set_objective("a1", false);
        shared.lock().visits.clear();
        // Fin de partie : « a1 » reste à faire, « b1 » attend, et « b2 » est l'extraction.
        let finish = |flip: &[&str], survived: bool| {
            let mut state = shared.lock();
            state.start_raid();
            state.settings.pending_mut(MODE).objectives = ["b1".to_owned()].into();
            state.leave_raid();
            let data = state.data.clone().unwrap();
            let report = state.report.as_mut().unwrap();
            report.flipped = flip.iter().map(|id| id.to_string()).collect();
            let report = report.clone();
            let pending = state.settings.pending(MODE);
            let lines = report.lines(&data, state.profile(), pending, None);
            let lines = lines.iter().map(|l| (l.id().to_owned(), l.group));
            let lines: Vec<_> = lines.collect();
            drop(state);
            shared.close_report(survived);
            assert!(waiting().is_empty() && shared.lock().report.is_none());
            lines
        };
        use crate::report::Group::{Left, Waiting};
        let expected = [("a1", Left), ("b1", Waiting), ("b2", Left)];
        let expected = expected.map(|(id, group)| (id.to_owned(), group));
        // Mort : seul « a1 », coché, est acquis sans s'extraire.
        assert_eq!(finish(&["a1", "b2"], false), expected);
        assert!(complete("a1") && !complete("b1") && !complete("b2"));
        shared.set_objective("a1", false);
        // Sorti : ce qui attendait est validé, sauf « b2 », pas coché.
        assert_eq!(finish(&[], true), expected);
        assert!(!complete("a1") && complete("b1") && !complete("b2"));
        shared.set_objective("b1", false);
        // Sans compte à rebours, peut-être un Scav : à confirmer.
        shared.lock().new_raid();
        shared.lock().raid = Some(Instant::now());
        shared.visit(&pos);
        assert!(!complete("a1") && waiting().contains("a1"));
        // Session relue au lancement : une partie finie depuis longtemps n'est pas notée ici.
        let mut state = shared.lock();
        let (count, hour) = (state.profile().raids.len(), 3_600_000);
        state.new_raid();
        state.start_raid_at(now() - hour);
        state.leave_raid_at(now() - hour / 2);
        assert_eq!(state.profile().raids.len(), count);
        assert!(state.report.is_none() && state.raid.is_none());
        // Toujours en cours : elle garde l'heure du journal.
        state.start_raid_at(now() - hour);
        state.leave_raid_at(now());
        let raid = state.ended_raid().unwrap();
        assert!(raid.at + hour <= now() && raid.seconds.abs_diff(3600) < 5);
        // Transit : la même partie continue, une seule est notée.
        let count = state.profile().raids.len();
        state.resume_raid();
        state.raid_map = Some("bois".into());
        state.new_raid();
        state.raid_map = Some("usine".into());
        state.start_raid();
        state.leave_raid();
        assert_eq!(state.profile().raids.len(), count);
        assert_eq!(state.ended_raid().unwrap().maps, ["bois", "usine"]);
        state.report = None;
        state.raid_map = Some("bois".into());
        drop(state);
        // En Scav, rien n'avance, et le rapport ne demande rien.
        let mut state = shared.lock();
        state.settings.pending_mut(MODE).objectives.clear();
        state.visits.clear();
        state.new_raid();
        state.set_side(Some((Origin::Exits, Side::Scav)));
        state.set_side(Some((Origin::Menus, Side::Pmc)));
        assert_eq!(
            state.side(),
            Some(Side::Scav),
            "la source la plus sûre l'emporte"
        );
        state.countdown = true;
        state.raid = Some(Instant::now());
        state.start_raid();
        drop(state);
        shared.visit(&pos);
        assert!(!complete("a1") && waiting().is_empty());
        let before = shared.lock().profile().raids.len();
        let mut state = shared.lock();
        state.leave_raid();
        assert_eq!(state.profile().raids.len(), before + 1);
        assert_eq!(state.ended_raid().unwrap().side, Some(Side::Scav));
        let report = state.report.clone().unwrap();
        let data = state.data.clone().unwrap();
        assert!(report.is_empty(&data, state.profile(), state.settings.pending(MODE)));
        // Corrigé à la main : les questions reviennent, et la réponse donne l'issue.
        state.correct_side(Side::Pmc);
        let report = state.report.clone().unwrap();
        assert!(!report.is_empty(&data, state.profile(), state.settings.pending(MODE)));
        drop(state);
        shared.raid_over(false);
        let state = shared.lock();
        assert_eq!(state.ended_raid().unwrap().end, Some(End::Killed));
        assert!(state.report.is_none());
    }

    #[test]
    fn a_step_named_after_the_raid_follows_its_outcome() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, _commands) = shared(dir.path());
        let step = Objective {
            id: "o".into(),
            text: String::new(),
            kind: "visit".into(),
            optional: false,
            count: 1,
            maps: Vec::new(),
            places: Vec::new(),
            needs: Vec::new(),
            same_raid: true,
        };
        let answer = |survived| {
            let notice = Notice {
                mode: MODE,
                quest: "q".into(),
                steps: vec!["o".into()],
                at: Instant::now(),
            };
            shared.lock().settled = Some(Settled {
                mode: MODE,
                survived,
                ..Settled::default()
            });
            shared.answer(&notice, Some(&step));
            let state = shared.lock();
            assert!(state.settings.pending(MODE).is_empty());
            let record = state.profile().objectives.get("o");
            record.is_some_and(|o| o.complete)
        };
        // Mort : une étape qui demandait de sortir est perdue.
        assert!(!answer(false));
        assert!(answer(true));
    }

    #[test]
    fn walking_then_running_are_measured() {
        let (mut measure, mut pace) = (Measure::default(), Pace::default());
        let mut shot = |x, seconds| {
            let pos = Pos { x, y: 0.0, z: 0.0 };
            let at = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            measure.shot(&mut pace, &pos, at);
            measure.clone()
        };
        assert!(shot(0.0, 100).started());
        // Trop court : la marche est à refaire.
        let short = shot(5.0, 110);
        assert_eq!(short.last, Some(Err(PaceError::Short)));
        assert!(!short.running && !short.started());
        shot(0.0, 200);
        let walked = shot(60.0, 220);
        assert!(walked.last == Some(Ok(3.0)) && walked.running && !walked.over);
        shot(0.0, 300);
        assert!(shot(100.0, 320).over);
        // Les captures suivantes ne changent plus rien.
        shot(500.0, 400);
        assert_eq!((pace.walk, pace.run), (Some(3.0), Some(5.0)));
    }

    #[test]
    fn a_known_outcome_asks_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, _commands) = shared(dir.path());
        let maps = br#"{"data":{"maps":[{"id":"m","name":"m","normalizedName":"bois"}]}}"#;
        // « a1 » est acquis sur place ; « b1 » demande de sortir ; « c » est validée d'un bloc.
        let tasks = br#"{"data":{"tasks":[
            {"id":"a","name":"a","trader":"t","objectives":[
                {"id":"a1","description":"a1","type":"visit","maps":["m"]}]},
            {"id":"b","name":"b","trader":"t","objectives":[
                {"id":"b1","description":"b1","type":"visit","maps":["m"]},
                {"id":"b2","description":"b2","type":"extract","maps":[]}]},
            {"id":"c","name":"c","trader":"t","objectives":[]}]}}"#;
        let texts = tmo_core::Texts::new(vec![br#"{"data":{}}"#]).unwrap();
        let game = tmo_core::GameData::parse(maps, tasks, &texts).unwrap();
        shared.lock().data = Some(Arc::new(Dataset {
            configs: Vec::new(),
            game,
            mode: MODE,
            stale: false,
        }));
        shared.lock().importing = [false; 2];
        let ids = ["a", "b", "c"].map(str::to_owned);
        shared.set_quests(ids.into(), Some(QuestState::Taken), Vec::new());
        let play = |side: Option<Side>, end: Option<End>| {
            let mut state = shared.lock();
            state.profiles.edit(MODE).objectives.clear();
            state
                .profiles
                .edit(MODE)
                .set_quest("c", Some(QuestState::Taken), now());
            state.raid = None;
            state.new_raid();
            state.raid_map = Some("bois".into());
            state.start_raid();
            // Deux parties de la même milliseconde seraient la même.
            state.start.as_mut().unwrap().date += state.profile().raids.len() as u64 + 1;
            state.set_side(side.map(|side| (Origin::Server, side)));
            let pending = state.settings.pending_mut(MODE);
            pending.objectives = ["a1", "b1"].map(str::to_owned).into();
            pending.quests = ["c".to_owned()].into();
            state.leave_raid();
            state.edit_ended().unwrap().end = end;
            drop(state);
            shared.settle_raid();
        };
        let done = || {
            let state = shared.lock();
            let step = |id: &str| {
                let record = state.profile().objectives.get(id);
                record.is_some_and(|o| o.complete)
            };
            let quest = state.profile().state("c") == Some(QuestState::Done);
            (step("a1"), step("b1"), quest)
        };
        let waits = || !shared.lock().settings.pending(MODE).is_empty();
        let pmc = Some(Side::Pmc);
        // Sorti : tout est acquis, et le rapport reste là, sans question.
        play(pmc, Some(End::Survived));
        assert_eq!(done(), (true, true, true));
        assert!(!waits() && shared.lock().report.is_some());
        // Corrigé à la main ; l'écran, relu, n'y revient pas.
        shared.correct_outcome(false);
        assert_eq!(done(), (true, false, false));
        shared.lock().edit_ended().unwrap().end = Some(End::Survived);
        shared.settle_raid();
        assert_eq!(done(), (true, false, false));
        shared.correct_outcome(true);
        assert_eq!(done(), (true, true, true));
        // Finalement un Scav, puis non.
        shared.correct_side(Side::Scav);
        assert_eq!(done(), (false, false, false));
        shared.correct_side(Side::Pmc);
        assert_eq!(done(), (true, true, true));
        // Une étape décochée à la main ne revient pas avec l'issue.
        shared.lock().detach("b1");
        shared.set_objective("b1", false);
        shared.correct_outcome(false);
        shared.correct_outcome(true);
        assert_eq!(done(), (true, false, true));
        // Mort : seul ce qui est acquis sur place reste.
        play(pmc, Some(End::Killed));
        assert_eq!(done(), (true, false, false));
        assert!(!waits());
        // La seconde lecture corrige la première.
        shared.lock().edit_ended().unwrap().end = Some(End::Survived);
        shared.settle_raid();
        assert_eq!(done(), (true, true, true));
        // Rien de sûr : la question reste posée, et sa réponse est définitive.
        play(pmc, None);
        assert!(waits());
        play(pmc, Some(End::RunThrough));
        assert!(waits());
        play(Some(Side::Scav), Some(End::Survived));
        assert!(waits() && done() == (false, false, false));
        play(None, Some(End::Survived));
        assert!(waits() && done() == (false, false, false));
        shared.raid_over(false);
        shared.lock().edit_ended().unwrap().side = pmc;
        shared.settle_raid();
        assert!(!waits() && done() == (true, false, false));
        // Sans rapport à l'écran, l'issue suffit aussi.
        shared.lock().settings.raid_report = false;
        play(pmc, Some(End::Survived));
        assert!(shared.lock().report.is_none());
        assert_eq!(done(), (true, true, true));
    }

    #[test]
    fn undo_restores_the_quest_and_its_prerequisites() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, commands) = shared(dir.path());
        shared.set_quests(vec!["a".into()], Some(QuestState::Taken), Vec::new());
        // Le site ne connaît pas « prise » : rien à envoyer.
        assert!(commands.try_recv().is_err());
        let before = shared.lock().profile().quests.clone();
        let implied = vec![
            ("a".into(), QuestState::Done),
            ("b".into(), QuestState::Done),
        ];
        shared.set_quests(vec!["c".into()], Some(QuestState::Taken), implied);
        assert_eq!(shared.lock().undo.as_ref().unwrap().implied(), 2);
        let sent = |command: Command| match command {
            Command::Send { quests, .. } => quests,
            other => panic!("{other:?}"),
        };
        let done = Some(QuestState::Done);
        assert_eq!(
            sent(commands.recv().unwrap()),
            [("a".into(), done), ("b".into(), done)]
        );
        shared.undo();
        assert!(shared.lock().profile().quests == before);
        assert_eq!(
            sent(commands.recv().unwrap()),
            [("b".into(), None), ("a".into(), None)]
        );
    }

    #[test]
    fn a_finished_raid_keeps_what_was_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, _commands) = shared(dir.path());
        {
            let mut state = shared.lock();
            let pending = state.settings.pending_mut(MODE);
            pending.quests.insert("q".into());
            pending.objectives.insert("o".into());
        }
        shared.finish_raid();
        let state = shared.lock();
        assert!(state.settings.pending(MODE).is_empty());
        assert_eq!(state.profile().state("q"), Some(QuestState::Done));
        assert!(state.profile().objectives["o"].complete);
    }

    #[test]
    fn a_lost_raid_forgets_what_was_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, _commands) = shared(dir.path());
        let pending = |shared: &Shared| shared.lock().settings.pending(MODE).clone();
        let wait = |shared: &Shared| {
            let mut state = shared.lock();
            state.settings.pending_mut(MODE).quests.insert("q".into());
        };
        wait(&shared);
        shared.raid_over(false);
        assert!(pending(&shared).is_empty());
        assert_eq!(shared.lock().profile().state("q"), None);
        wait(&shared);
        shared.raid_over(true);
        assert!(pending(&shared).is_empty());
        assert_eq!(shared.lock().profile().state("q"), Some(QuestState::Done));
    }

    #[test]
    fn events_arriving_during_an_import_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, _commands) = shared(dir.path());
        shared.lock().history[0] = vec![event("ancienne", 10), event("nouvelle", 20)];
        let profile = Profile {
            ready: true,
            seen: 10,
            ..Profile::default()
        };
        shared.accept_import(MODE, profile);
        let state = shared.lock();
        assert_eq!(state.history[0], [event("nouvelle", 20)]);
        assert!(!state.importing[0] && state.importing[1]);
    }
}
