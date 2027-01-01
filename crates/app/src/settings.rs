//! Réglages de l'utilisateur, enregistrés en JSON.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tmo_core::{Filter, GameMode, Kind, Lang, Loot, Pace};

use crate::update::VERSION;

pub const DEFAULT_POSITION: [f32; 2] = [60.0, 60.0];
pub const DEFAULT_SIZE: [f32; 2] = [1000.0, 700.0];
pub const DASHBOARD_SIZE: [f32; 2] = [1360.0, 860.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Satellite,
    #[default]
    Abstract,
}

/// Fait pendant la partie, mais à n'envoyer qu'une fois sorti. Gardé sur le disque pour survivre
/// à un redémarrage.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pending {
    pub quests: BTreeSet<String>,
    pub objectives: BTreeSet<String>,
}

impl Pending {
    pub fn is_empty(&self) -> bool {
        self.quests.is_empty() && self.objectives.is_empty()
    }
}

/// Nom d'une sortie sur la carte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Names {
    /// L'icône seule.
    Icon,
    Short,
    Full,
}

/// Objet suivi au marché, dans un mode de jeu : PvP et PvE ont leurs prix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    pub mode: GameMode,
    pub item: String,
    /// Prévenir quand l'offre la plus basse descend à ce prix.
    #[serde(default)]
    pub below: Option<u64>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: GameMode,
    pub lang: Lang,
    /// Tokens TarkovTracker ; chacun est lié à un mode de jeu.
    pub token_pvp: String,
    pub token_pve: String,
    pub pending_pvp: Pending,
    pub pending_pve: Pending,
    /// Ouvrir la fenêtre de la carte quand une partie se charge, et la refermer à la fin.
    pub open_on_raid: bool,
    pub close_after_raid: bool,
    /// Montrer sa position à chaque capture d'écran du jeu.
    pub track: bool,
    /// Proposer un rapport à la fin de chaque partie.
    pub raid_report: bool,
    /// Résumer par-dessus le jeu les quêtes prises ou rendues hors partie.
    pub quest_news: bool,
    /// Recentrer alors la carte sur soi.
    pub follow: bool,
    /// Puis mettre la capture à la corbeille.
    pub clean_shots: bool,
    /// Vitesse et compétences du personnage de chaque mode, pour les temps de trajet.
    pub pace_pvp: Pace,
    pub pace_pve: Pace,
    /// Lire à l'écran, en début de partie, la liste des extractions.
    pub read_exits: bool,
    /// Lire les écrans de fin de partie.
    pub read_end: bool,
    /// Lire les niveaux des constructions quand la planque est ouverte dans le jeu.
    pub read_hideout: bool,
    /// Suivi des quêtes : prises, rendues ou échouées d'après les journaux, étapes terminées
    /// d'après les notifications du jeu, lieux à visiter d'après la position.
    pub auto_quests: bool,
    /// Chercher au lancement une nouvelle version de l'outil.
    pub check_updates: bool,
    /// Version dont les nouveautés ont été vues ; vide si l'outil date d'avant cet écran.
    pub last_version: String,
    /// Dossier du jeu, si Windows ne le connaît pas.
    pub game_dir: String,
    pub hotkey_toggle: String,
    pub hotkey_lock: String,
    /// Prix de l'objet inspecté, par-dessus le jeu.
    pub prices: bool,
    pub hotkey_prices: String,
    /// La souris traverse la fenêtre de prix.
    pub price_position: Option<[f32; 2]>,
    /// Objets suivis dans la page « Marché ».
    pub watched: Vec<Watch>,
    /// Offres et prix minimum de ses classements.
    pub market_offers: u32,
    pub market_price: u64,
    /// Fenêtre de la carte.
    pub position: [f32; 2],
    pub size: [f32; 2],
    /// Tableau de bord ; sans position, Windows choisit.
    pub dashboard_position: Option<[f32; 2]>,
    pub dashboard_size: [f32; 2],
    /// Opacité, puis celle de la carte que la souris traverse.
    pub opacity: f32,
    pub locked_opacity: f32,
    /// La fenêtre ne bouge plus et n'a plus de barre ; la carte reste utilisable.
    pub locked: bool,
    /// Garder la fenêtre de la carte au-dessus des autres fenêtres.
    #[serde(default = "default_always_on_top")]
    pub always_on_top: bool,
    /// Verrouillée, elle laisse aussi passer la souris : seul le raccourci la reprend.
    pub click_through: bool,
    /// Nom normalisé de la carte affichée.
    pub map: String,
    pub style: Style,
    /// Noms des quêtes sur la carte, dépliés ou non.
    pub panel: bool,
    pub filter: Filter,
    /// Quêtes masquées de la carte.
    pub hidden_quests: Vec<String>,
    /// La seule quête à montrer sur la carte.
    pub focus: Option<String>,
    pub quests: bool,
    pub labels: bool,
    /// Texte des extractions et des transits, puis de leurs repères au bord de la carte.
    pub exit_names: Names,
    pub far_names: Names,
    /// Nom court à côté des points d'une quête qui en a plusieurs.
    pub quest_labels: bool,
    /// Objets à emmener en raid, en haut à gauche.
    pub needs: bool,
    /// `Kind::Boss` n'y sert pas : voir `bosses`.
    pub shown: Vec<Kind>,
    /// Éteints à la main dans le Labyrinthe, jusqu'à la prochaine arrivée sur cette carte.
    #[serde(skip)]
    pub labyrinth_off: Vec<Kind>,
    /// Noms des boss dont les lieux d'apparition sont sur la carte.
    pub bosses: Vec<String>,
    /// Familles de conteneurs montrées.
    pub loot: Vec<Loot>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: GameMode::Regular,
            lang: Lang::Fr,
            token_pvp: String::new(),
            token_pve: String::new(),
            open_on_raid: true,
            close_after_raid: false,
            track: true,
            raid_report: true,
            quest_news: true,
            follow: true,
            clean_shots: true,
            pace_pvp: Pace::default(),
            pace_pve: Pace::default(),
            read_exits: true,
            read_end: true,
            read_hideout: true,
            auto_quests: true,
            check_updates: true,
            last_version: String::new(),
            game_dir: String::new(),
            pending_pvp: Pending::default(),
            pending_pve: Pending::default(),
            hotkey_toggle: "F3".to_owned(),
            hotkey_lock: "F4".to_owned(),
            prices: false,
            hotkey_prices: "F2".to_owned(),
            price_position: None,
            watched: Vec::new(),
            market_offers: 10,
            market_price: 10_000,
            position: DEFAULT_POSITION,
            size: DEFAULT_SIZE,
            dashboard_position: None,
            dashboard_size: DASHBOARD_SIZE,
            opacity: 0.95,
            locked_opacity: 0.6,
            locked: false,
            always_on_top: true,
            click_through: false,
            map: "customs".to_owned(),
            style: Style::default(),
            panel: true,
            filter: Filter::Taken,
            hidden_quests: Vec::new(),
            focus: None,
            quests: true,
            exit_names: Names::Short,
            far_names: Names::Icon,
            labels: true,
            quest_labels: true,
            needs: true,
            bosses: Vec::new(),
            loot: Vec::new(),
            labyrinth_off: Vec::new(),
            shown: vec![Kind::ExtractPmc, Kind::ExtractShared, Kind::Transit],
        }
    }
}

fn default_always_on_top() -> bool {
    true
}

impl Settings {
    pub fn pace(&self) -> &Pace {
        match self.mode {
            GameMode::Regular => &self.pace_pvp,
            GameMode::Pve => &self.pace_pve,
        }
    }

    pub fn pace_mut(&mut self) -> &mut Pace {
        match self.mode {
            GameMode::Regular => &mut self.pace_pvp,
            GameMode::Pve => &mut self.pace_pve,
        }
    }

    pub fn token(&self) -> &str {
        match self.mode {
            GameMode::Regular => self.token_pvp.trim(),
            GameMode::Pve => self.token_pve.trim(),
        }
    }

    pub fn pending(&self, mode: GameMode) -> &Pending {
        match mode {
            GameMode::Regular => &self.pending_pvp,
            GameMode::Pve => &self.pending_pve,
        }
    }

    pub fn pending_mut(&mut self, mode: GameMode) -> &mut Pending {
        match mode {
            GameMode::Regular => &mut self.pending_pvp,
            GameMode::Pve => &mut self.pending_pve,
        }
    }

    pub fn toggle(&mut self, kind: Kind) {
        flip(&mut self.shown, kind);
    }

    pub fn toggle_labyrinth(&mut self, kind: Kind) {
        flip(&mut self.labyrinth_off, kind);
    }

    /// La souris traverse la carte : plus rien n'y est cliquable.
    pub fn passthrough(&self) -> bool {
        self.locked && self.click_through
    }

    pub fn toggle_loot(&mut self, loot: Loot) {
        flip(&mut self.loot, loot);
    }

    pub fn toggle_boss(&mut self, name: &str) {
        flip(&mut self.bosses, name.to_owned());
    }

    pub fn toggle_watched(&mut self, item: &str) {
        if self.watches(item) {
            let mode = self.mode;
            self.watched
                .retain(|w| (w.mode, w.item.as_str()) != (mode, item));
        } else {
            self.watched.push(Watch {
                mode: self.mode,
                item: item.to_owned(),
                below: None,
            });
        }
    }

    pub fn watches(&self, item: &str) -> bool {
        let mut all = self.watched.iter();
        all.any(|w| w.mode == self.mode && w.item == item)
    }

    /// Prix sous lequel prévenir, pour un objet déjà suivi.
    pub fn alert(&mut self, item: &str, below: Option<u64>) {
        let mode = self.mode;
        let mut all = self.watched.iter_mut();
        if let Some(watch) = all.find(|w| w.mode == mode && w.item == item) {
            watch.below = below;
        }
    }

    /// Ne montre que cette quête, ou de nouveau toutes.
    pub fn toggle_focus(&mut self, id: &str) {
        self.focus = (self.focus.as_deref() != Some(id)).then(|| id.to_owned());
    }

    pub fn toggle_quest(&mut self, id: &str) {
        flip(&mut self.hidden_quests, id.to_owned());
    }

    pub fn quest_hidden(&self, id: &str) -> bool {
        self.hidden_quests.iter().any(|q| q == id)
    }

    pub fn load(dir: &Path) -> Self {
        let file = std::fs::read(dir.join("settings.json"));
        let first = (file.as_ref()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let mut settings: Self = file
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if first {
            // Tout est nouveau : rien à annoncer.
            VERSION.clone_into(&mut settings.last_version);
        }
        settings.size = [settings.size[0].max(320.0), settings.size[1].max(240.0)];
        let [width, height] = settings.dashboard_size;
        settings.dashboard_size = [width.max(820.0), height.max(480.0)];
        settings.opacity = settings.opacity.clamp(0.2, 1.0);
        settings.locked_opacity = settings.locked_opacity.clamp(0.1, 1.0);
        settings
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let temp = dir.join("settings.json.tmp");
        std::fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temp, dir.join("settings.json"))
    }
}

fn flip<T: PartialEq>(list: &mut Vec<T>, item: T) {
    let before = list.len();
    list.retain(|i| *i != item);
    if list.len() == before {
        list.push(item);
    }
}

/// Dossier des réglages et du cache.
pub fn data_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    if let Some(dir) = var("TMO_DIR") {
        return dir;
    }
    if let Some(base) = var("LOCALAPPDATA") {
        return moved(base.join("TarkovMapOverlay"), base.join("TarkovRaidbook"));
    }
    var("HOME")
        .map(|d| d.join(".local/share/tarkov-raidbook"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Jusqu'à la 0.40, l'outil s'appelait Tarkov Map Overlay : son dossier prend le nouveau nom.
/// Si Windows refuse (l'ancienne version tourne encore), l'ancien dossier sert cette fois-ci, et
/// son verrou empêche d'ouvrir les deux versions à la fois.
fn moved(old: PathBuf, new: PathBuf) -> PathBuf {
    if new.exists() || !old.is_dir() || std::fs::rename(&old, &new).is_ok() {
        new
    } else {
        old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_former_folder_is_taken_over_once() {
        let base = std::env::temp_dir().join(format!("raidbook-{}", std::process::id()));
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(old.join("profiles")).unwrap();
        std::fs::write(old.join("profiles/pve.json"), "a").unwrap();
        assert_eq!(moved(old.clone(), new.clone()), new);
        assert!(!old.exists());
        // Un ancien dossier réapparu n'écrase pas le nouveau.
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(moved(old.clone(), new.clone()), new);
        let kept = std::fs::read_to_string(new.join("profiles/pve.json")).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(kept, "a");
    }

    #[test]
    fn bosses_are_hidden_until_clicked() {
        let mut settings = Settings::default();
        assert!(settings.bosses.is_empty());
        settings.toggle_boss("Killa");
        settings.toggle_boss("Tagilla");
        settings.toggle_boss("Killa");
        assert_eq!(settings.bosses, ["Tagilla"]);
    }

    #[test]
    fn one_quest_at_a_time_has_the_focus() {
        let mut settings = Settings::default();
        settings.toggle_focus("a");
        settings.toggle_focus("b");
        assert_eq!(settings.focus.as_deref(), Some("b"));
        settings.toggle_focus("b");
        assert_eq!(settings.focus, None);
    }

    #[test]
    fn quests_are_hidden_one_by_one() {
        let mut settings = Settings::default();
        settings.toggle_quest("q");
        assert!(settings.quest_hidden("q") && !settings.quest_hidden("r"));
        settings.toggle_quest("q");
        assert!(!settings.quest_hidden("q"));
    }

    #[test]
    fn each_mode_watches_its_own_items() {
        let mut settings = Settings::default();
        settings.toggle_watched("a");
        settings.alert("a", Some(5));
        settings.mode = GameMode::Pve;
        assert!(!settings.watches("a"));
        settings.alert("a", None);
        settings.toggle_watched("a");
        settings.toggle_watched("a");
        settings.mode = GameMode::Regular;
        assert!(settings.watches("a") && settings.watched[0].below == Some(5));
    }

    #[test]
    fn round_trip_and_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).last_version, VERSION);
        let settings = Settings {
            mode: GameMode::Pve,
            token_pve: " PVE_x ".into(),
            shown: vec![Kind::Boss],
            ..Default::default()
        };
        settings.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path());
        assert!(loaded == settings);
        assert_eq!(loaded.token(), "PVE_x");
        std::fs::write(dir.path().join("settings.json"), "{").unwrap();
        assert!(Settings::load(dir.path()) == Settings::default());
    }
}
