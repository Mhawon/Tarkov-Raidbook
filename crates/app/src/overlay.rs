//! Fenêtre transparente affichée par-dessus le jeu : carte, étages, marqueurs et quêtes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, Pos2, RichText, Sense, Shape,
    Stroke, Vec2, ViewportCommand, ViewportId,
};
use tmo_core::{
    Boss, Carried, Catalog, Container, Dataset, ExitPage, Filter, GameMap, INSIDE, Kind, Lang,
    Loot, MapConfig, Marker, Need, NeedKind, Objective, Place, Point, Pos, Profile, Quest,
    QuestState, QuestView, Rect, Rules, Side, Spawn, Status, WikiImage, exit_page, exit_twin, now,
    on_map, same_spot, short_text, to_carry,
};

use crate::dossier::larger;
use crate::exit_marks::{BADGE, badge, facts, is_exit, is_extract, short_names, shown_name};
use crate::hotkey::Action;
use crate::platform;
use crate::position::Fix;
use crate::quest_card::{
    Card, GREY, Scope, WAITING, kind_color, need_icon, need_row, numbers_of, paint_image,
    quest_color, quest_suffix, trader_icon,
};
use crate::settings::{DEFAULT_POSITION, DEFAULT_SIZE, Settings, Style};
use crate::settings_page::measure_text;
use crate::state::{ExitScan, Exits, Focus, Load, Page, Pin, Shared, Wiki, caches_key, doors_key};
use crate::text::{floor_name, kind_name, kind_short, loot_name, tr};
use crate::theme;
use crate::tiles::{Image, Tiles, decode, sheets};
use crate::widgets::{cell, choice, cross, disc, look, paint_padlock, slider, tag};

pub const TITLE: &str = "Tarkov Raidbook - Carte";

pub fn map_id() -> ViewportId {
    ViewportId::from_hash_of("map")
}

/// Redessine les deux fenêtres. Celle qui n'existe pas est ignorée.
pub fn wake(ctx: &egui::Context) {
    ctx.request_repaint_of(ViewportId::ROOT);
    ctx.request_repaint_of(map_id());
}

const BACKGROUND: Color32 = theme::GROUND;
/// Position et trajet du joueur.
const PLAYER: Color32 = Color32::from_rgb(255, 70, 200);
/// À sa première image, la fenêtre n'est pas encore à l'écran et ne peut pas prendre la main.
const ACTIVATE_FRAMES: u8 = 3;
/// Distance de survol d'un marqueur, en points.
const REACH: f32 = 13.0;

#[derive(Clone, Copy)]
struct View {
    center: Point,
    /// log2 du nombre de points par unité monde, comme les niveaux de zoom des tuiles.
    zoom: f64,
}

struct MapUi {
    tiles: Tiles,
    /// Une vue par fond de carte, conservée quand on change de carte.
    views: HashMap<String, View>,
    layer: Option<usize>,
    /// Carte à laquelle `layer` se rapporte.
    layer_map: String,
    selected: Option<String>,
    /// Puzzle affiché après le clic sur un spawn PMC du Labyrinth.
    labyrinth_chamber: Option<u8>,
    /// Le panneau d'affichage est ouvert.
    layers: bool,
    /// Quête à montrer dès que sa carte est affichée, et l'objectif s'il est connu.
    goal: Option<Focus>,
    /// Se cadrer sur l'objet épinglé dès que sa carte est affichée.
    show_pin: bool,
    /// Étapes demandées alors qu'elles étaient en attente : leurs points sont montrés tant que
    /// leur quête reste choisie.
    recalled: Vec<String>,
    /// Dernière position déjà prise en compte (voir `State::fixes`).
    seen_fix: u64,
    /// Vérifier que la fenêtre est sur un écran.
    check_screen: bool,
    /// Images pendant lesquelles la fenêtre doit encore prendre la main.
    activate: u8,
    loot: LootIcons,
    /// Cible du menu ouvert au clic droit.
    menu: Option<What>,
}

#[derive(Clone)]
pub struct Overlay {
    shared: Shared,
    map: Arc<Mutex<MapUi>>,
    /// Dossier du cache, pour les images du wiki.
    cache: PathBuf,
}

/// Élément survolable, dans l'ordre de dessin.
struct Hit<'a> {
    at: Pos2,
    title: String,
    lines: Vec<String>,
    needs: Vec<(&'a Need, u32)>,
    /// Objets des autres objectifs de la quête, qui n'ont pas leur propre marqueur.
    others: Vec<(&'a Need, u32)>,
    quest: Option<&'a str>,
    trader: Option<&'a str>,
    photo: Option<Shot<'a>>,
    /// Ce que le clic droit peut cacher.
    what: Option<What>,
    /// Chambre du Labyrinth associée à un spawn PMC.
    labyrinth_chamber: Option<u8>,
    /// Distance d'un point de quête, si la position est connue.
    meters: Option<f64>,
}

const LABYRINTH: &str = "the-labyrinth";
/// Toujours utiles dans le Labyrinthe : montrés dès l'arrivée.
const LABYRINTH_KINDS: [Kind; 4] = [Kind::SpawnPmc, Kind::Lock, Kind::Switch, Kind::Hazard];
const LABYRINTH_KEY_01: &str = "679baa2c61f588ae2b062a24";
const LABYRINTH_KEY_02: &str = "679baa4f59b8961f370dd683";
const LABYRINTH_KEY_03: &str = "679baa5a59b8961f370dd685";
const LABYRINTH_KEY_04: &str = "679baa9091966fe40408f149";
const LABYRINTH_VALVE: &str = "678fa929819ddc4c350c0317";
const LABYRINTH_TORCH: &str = "67ab3d4b83869afd170fdd3f";

fn labyrinth_chamber(game: &GameMap, marker: &Marker) -> Option<u8> {
    if game.normalized_name != LABYRINTH || marker.kind != Kind::SpawnPmc {
        return None;
    }
    // Les chambres 1 à 4 ont leur porte numérotée près du départ ; la cinquième n'en a pas.
    let keys = [
        LABYRINTH_KEY_01,
        LABYRINTH_KEY_02,
        LABYRINTH_KEY_03,
        LABYRINTH_KEY_04,
    ];
    let mut nearest: Option<(f64, u8)> = None;
    for (number, key) in (1..).zip(keys) {
        let mut doors = game.markers.iter();
        // Une porte absente des données : impossible de dire quelle chambre est la cinquième.
        let door = doors.find(|m| m.kind == Kind::Lock && m.key == key)?;
        let distance = flat(&marker.pos, &door.pos);
        if nearest.is_none_or(|(least, _)| distance < least) {
            nearest = Some((distance, number));
        }
    }
    let near = nearest.filter(|(distance, _)| *distance <= 25.0);
    Some(near.map_or(5, |(_, number)| number))
}

fn flat(a: &Pos, b: &Pos) -> f64 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// Points d'un objet propres à cette chambre : le chalumeau sert dans deux d'entre elles.
fn labyrinth_points<'a>(
    game: &GameMap,
    spots: impl Iterator<Item = &'a Pos>,
    item: &str,
    chamber: u8,
) -> Vec<&'a Pos> {
    let uses = |number: u8| {
        let mut guides = LABYRINTH_CHAMBERS.iter();
        guides.any(|g| g.number == number && g.items.iter().any(|(id, ..)| *id == item))
    };
    let starts = game.markers.iter().filter_map(|m| {
        let number = labyrinth_chamber(game, m)?;
        uses(number).then_some((&m.pos, number))
    });
    let starts: Vec<_> = starts.collect();
    spots
        .filter(|spot| {
            let nearest = starts
                .iter()
                .min_by(|a, b| flat(a.0, spot).total_cmp(&flat(b.0, spot)));
            nearest.is_some_and(|(_, number)| *number == chamber)
        })
        .collect()
}

struct LabyrinthChamber {
    number: u8,
    name_fr: &'static str,
    name_en: &'static str,
    /// Photos : noms de fichiers du wiki, chargées à l'affichage.
    photo: &'static str,
    steps: &'static [Step],
    items: &'static [(&'static str, &'static str, &'static str, &'static str)],
    /// Où peut être l'objet à trouver, le dernier de `items`.
    finds: &'static [Find],
}

struct Step {
    fr: &'static str,
    en: &'static str,
    /// Vide si le wiki n'en a pas ; l'icône de l'objet la remplace.
    photo: &'static str,
    item: &'static str,
}

struct Find {
    file: &'static str,
    fr: &'static str,
    en: &'static str,
}

/// Place des photos du guide dans `State::wiki`.
const GUIDE: &str = "labyrinth-guide";

fn guide_files() -> Vec<&'static str> {
    let files = LABYRINTH_CHAMBERS.iter().flat_map(|c| {
        let steps = c.steps.iter().map(|s| s.photo);
        let finds = c.finds.iter().map(|f| f.file);
        std::iter::once(c.photo).chain(steps).chain(finds)
    });
    files.filter(|f| !f.is_empty()).collect()
}

const LABYRINTH_CHAMBERS: [LabyrinthChamber; 5] = [
    LabyrinthChamber {
        number: 1,
        name_fr: "Bassin toxique",
        name_en: "Toxic pool",
        photo: "The Labyrinth Chamber 1 - Toxic pool.png",
        steps: &[
            Step {
                fr: "Trouver la clé 01 dans la chambre.",
                en: "Find Key 01 in the chamber.",
                photo: "",
                item: LABYRINTH_KEY_01,
            },
            Step {
                fr: "Ouvrir la porte de la pièce latérale gauche.",
                en: "Unlock the door in the left side room.",
                photo: "Key 01 door.png",
                item: "",
            },
            Step {
                fr: "Presser le bouton au mur pour neutraliser le bassin.",
                en: "Press the wall button to disable the pool hazard.",
                photo: "Key 01 room.png",
                item: "",
            },
        ],
        items: &[(
            LABYRINTH_KEY_01,
            "Clé 01",
            "Key 01",
            "https://raidsignal.com/items/key-01",
        )],
        finds: &[],
    },
    LabyrinthChamber {
        number: 2,
        name_fr: "Vapeur",
        name_en: "Steam",
        photo: "The Labyrinth Chamber 2 - Steam hazard.png",
        steps: &[
            Step {
                fr: "Trouver la clé 02.",
                en: "Find Key 02.",
                photo: "",
                item: LABYRINTH_KEY_02,
            },
            Step {
                fr: "Ouvrir la porte rouge.",
                en: "Unlock the red door.",
                photo: "Key 02 door.png",
                item: "",
            },
            Step {
                fr: "Monter au 2e étage et récupérer la roue de vanne.",
                en: "Go to the second floor and pick up the valve handwheel.",
                photo: "Key 02 room.png",
                item: "",
            },
            Step {
                fr: "Installer la roue sur le tuyau près de la porte jaune au 1er étage.",
                en: "Fit it to the pipe beside the yellow door on the first floor.",
                photo: "",
                item: LABYRINTH_VALVE,
            },
        ],
        items: &[
            (
                LABYRINTH_KEY_02,
                "Clé 02",
                "Key 02",
                "https://raidsignal.com/items/key-02",
            ),
            (
                LABYRINTH_VALVE,
                "Roue de vanne",
                "Valve handwheel",
                "https://raidsignal.com/items/valve-handwheel?mode=regular",
            ),
        ],
        finds: &[
            Find {
                file: "Valve handwheel spawn 1.png",
                fr: "Dans le coin, près de l'escalier",
                en: "In the corner next to the stairs",
            },
            Find {
                file: "Valve handwheel spawn 2.png",
                fr: "Dans le conduit d'aération proche",
                en: "Tucked in the close ventilation shaft",
            },
            Find {
                file: "Valve handwheel spawn 3.png",
                fr: "Sur l'étagère métallique",
                en: "On the metal shelf",
            },
            Find {
                file: "Valve handwheel spawn 4.png",
                fr: "À côté des étagères métalliques empilées",
                en: "Next to the stacked metal shelves",
            },
            Find {
                file: "Valve handwheel spawn 5.png",
                fr: "Sur le conduit d'aération du fond",
                en: "On the far ventilation shaft",
            },
        ],
    },
    LabyrinthChamber {
        number: 3,
        name_fr: "Flammes",
        name_en: "Fire",
        photo: "The Labyrinth Chamber 3 - Fire hazard.png",
        steps: &[
            Step {
                fr: "Trouver la clé 03.",
                en: "Find Key 03.",
                photo: "",
                item: LABYRINTH_KEY_03,
            },
            Step {
                fr: "Ouvrir la porte du fond.",
                en: "Unlock the far door.",
                photo: "Key 03 door.png",
                item: "",
            },
            Step {
                fr: "Récupérer le chalumeau BBQ-S43 dans la zone ouverte.",
                en: "Pick up the BBQ-S43 torch in the area beyond.",
                photo: "Key 03 room.png",
                item: "",
            },
            Step {
                fr: "Couper la porte au départ avec le chalumeau.",
                en: "Use it to cut the starting door.",
                photo: "",
                item: LABYRINTH_TORCH,
            },
            Step {
                fr: "Presser le bouton de l'armoire électrique.",
                en: "Press the button on the electrical cabinet.",
                photo: "",
                item: "",
            },
        ],
        items: &[
            (
                LABYRINTH_KEY_03,
                "Clé 03",
                "Key 03",
                "https://raidsignal.com/items/key-03",
            ),
            (
                LABYRINTH_TORCH,
                "Chalumeau BBQ-S43",
                "BBQ-S43 torch",
                "https://raidsignal.com/items/bbq-s43-gas-torch",
            ),
        ],
        finds: &[
            Find {
                file: "Gas torch chamber 3 spawn 1.png",
                fr: "Dans le pot de peinture, près de la porte",
                en: "In the paint bucket next to the door",
            },
            Find {
                file: "Gas torch chamber 3 spawn 2.png",
                fr: "Derrière la grille, dans l'escalier",
                en: "Behind the grate door in the staircase",
            },
            Find {
                file: "Gas torch chamber 3 spawn 3.png",
                fr: "Entre les caisses en bois",
                en: "Between the wooden crates",
            },
            Find {
                file: "Gas torch chamber 3 spawn 4.png",
                fr: "Près de la poutre aux bougies",
                en: "Next to the wooden beam with candles",
            },
            Find {
                file: "Gas torch chamber 3 spawn 5.png",
                fr: "Derrière la balance",
                en: "Behind the scale",
            },
        ],
    },
    LabyrinthChamber {
        number: 4,
        name_fr: "Piège à fusil à pompe",
        name_en: "Shotgun trap",
        photo: "The Labyrinth Chamber 4 - Shotgun trap.png",
        steps: &[
            Step {
                fr: "Trouver la clé 04.",
                en: "Find Key 04.",
                photo: "",
                item: LABYRINTH_KEY_04,
            },
            Step {
                fr: "Ouvrir la deuxième porte.",
                en: "Unlock the second door.",
                photo: "Key 04 door.png",
                item: "",
            },
            Step {
                fr: "Ramper dans la pièce adjacente.",
                en: "Crawl into the connected room.",
                photo: "Key 04 room.png",
                item: "",
            },
            Step {
                fr: "Tirer le levier au mur, à gauche de la porte.",
                en: "Pull the wall lever to the left of the door.",
                photo: "",
                item: "",
            },
            Step {
                fr: "Forcer la porte pour sortir.",
                en: "Breach the door to get out.",
                photo: "",
                item: "",
            },
        ],
        items: &[(
            LABYRINTH_KEY_04,
            "Clé 04",
            "Key 04",
            "https://raidsignal.com/items/key-04",
        )],
        finds: &[],
    },
    LabyrinthChamber {
        number: 5,
        name_fr: "Flaque toxique",
        name_en: "Toxic puddle",
        photo: "The Labyrinth Chamber 5 - Toxic puddle.png",
        steps: &[
            Step {
                fr: "Trouver le chalumeau BBQ-S43 dans la pièce de droite.",
                en: "Find the BBQ-S43 torch in the room on the right.",
                photo: "",
                item: LABYRINTH_TORCH,
            },
            Step {
                fr: "Couper le cadenas de la porte ronde dans la pièce de gauche.",
                en: "Cut the padlock on the round door in the room on the left.",
                photo: "",
                item: "",
            },
            Step {
                fr: "Tirer le levier au mur.",
                en: "Pull the wall lever.",
                photo: "",
                item: "",
            },
        ],
        items: &[(
            LABYRINTH_TORCH,
            "Chalumeau BBQ-S43",
            "BBQ-S43 torch",
            "https://raidsignal.com/items/bbq-s43-gas-torch",
        )],
        finds: &[
            Find {
                file: "Gas torch chamber 5 spawn 1.png",
                fr: "Au sol à droite, en sortant du tunnel",
                en: "On the ground to the right after leaving the tunnel",
            },
            Find {
                file: "Gas torch chamber 5 spawn 2.png",
                fr: "Au sol à droite, près de la poutre",
                en: "Next to the wooden beam on the ground to the right",
            },
            Find {
                file: "Gas torch chamber 5 spawn 3.png",
                fr: "Entre les barils, sur les palettes",
                en: "Between the barrels on the pallets",
            },
            Find {
                file: "Gas torch chamber 5 spawn 4.png",
                fr: "Au sol, à côté des barils sur les palettes",
                en: "On the ground next to the barrels on the pallets",
            },
            Find {
                file: "Gas torch chamber 5 spawn 5.png",
                fr: "Dans un pot de peinture, au fond à gauche",
                en: "Inside a paint bucket in the far left corner",
            },
        ],
    },
];

/// Ce qui est sous la souris au clic droit.
#[derive(Clone, PartialEq)]
enum What {
    Quest(String),
    /// Avec la clé, pour une porte.
    Kind(Kind, Option<String>),
    Boss(String),
    Loot(Loot),
    Ground,
}

/// Photo du wiki à montrer au survol.
#[derive(Clone, Copy)]
enum Shot<'a> {
    /// Nom du fichier.
    Cache(&'a str),
    /// Identifiant de la clé.
    Door(&'a str),
    /// Extraction ou transit.
    Exit(&'a Marker),
    /// Fichier du guide du Labyrinthe.
    Guide(&'a str),
}

/// Sortie hors de la vue, repérée au bord de la carte.
struct Far<'a> {
    at: Pos2,
    /// Place de la sortie sur la carte.
    world: Point,
    marker: &'a Marker,
    meters: Option<f64>,
}

enum Photo {
    /// Vrai si elle montre l'intérieur, faute de photo de la porte.
    Url(WikiImage, bool),
    Loading,
    Missing,
    /// Le wiki n'en a pas : rien à en dire.
    None,
}

/// Passage du monde à l'écran.
#[derive(Clone, Copy)]
struct Camera {
    rect: egui::Rect,
    view: View,
}

impl Camera {
    fn scale(&self) -> f64 {
        self.view.zoom.exp2()
    }

    fn to_screen(self, p: Point) -> Pos2 {
        let scale = self.scale();
        self.rect.center()
            + Vec2::new(
                ((p.x - self.view.center.x) * scale) as f32,
                ((p.y - self.view.center.y) * scale) as f32,
            )
    }

    fn to_world(self, p: Pos2) -> Point {
        let offset = p - self.rect.center();
        let scale = self.scale();
        Point {
            x: self.view.center.x + f64::from(offset.x) / scale,
            y: self.view.center.y + f64::from(offset.y) / scale,
        }
    }

    fn visible(self) -> Rect {
        Rect::from_corners(self.to_world(self.rect.min), self.to_world(self.rect.max))
    }

    /// Vue qui montre `area` en entier.
    fn fit(rect: egui::Rect, area: Rect) -> View {
        let zoom = (f64::from(rect.width()) / area.width().max(1e-3))
            .min(f64::from(rect.height()) / area.height().max(1e-3));
        View {
            center: area.center(),
            zoom: zoom.max(1e-3).log2(),
        }
    }
}

/// La carte, sans bordure et par-dessus le jeu.
pub fn viewport(position: [f32; 2], size: [f32; 2], always_on_top: bool) -> egui::ViewportBuilder {
    let window = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_position(position)
        .with_inner_size(size)
        .with_min_inner_size([320.0, 240.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_has_shadow(false)
        // Le tableau de bord y est déjà.
        .with_taskbar(false)
        // Le jeu garde le clavier ; `State::activate` le prend quand il le faut.
        .with_active(false);
    if always_on_top {
        window.with_always_on_top()
    } else {
        window
    }
}

impl Overlay {
    pub fn new(shared: Shared, cache: PathBuf, ctx: egui::Context) -> Self {
        let loot = LootIcons::new(&ctx);
        let tiles = Tiles::new(cache.clone(), move || {
            ctx.request_repaint_of(map_id());
        });
        let map = MapUi {
            tiles,
            views: HashMap::new(),
            layer: None,
            layer_map: String::new(),
            selected: None,
            labyrinth_chamber: None,
            layers: false,
            goal: None,
            show_pin: false,
            recalled: Vec::new(),
            seen_fix: 0,
            check_screen: true,
            activate: 0,
            loot,
            menu: None,
        };
        Self {
            shared,
            map: Arc::new(Mutex::new(map)),
            cache,
        }
    }

    /// La fenêtre va être créée : ce qui a été réglé sur la précédente ne vaut plus.
    pub fn opening(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.remove::<bool>(passthrough_id()));
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        map.check_screen = true;
    }

    /// À appeler à chaque image tant que la fenêtre doit exister.
    pub fn show(&self, ctx: &egui::Context, window: egui::ViewportBuilder) {
        let this = self.clone();
        ctx.show_viewport_deferred(map_id(), window, move |ui, _| this.ui(ui));
    }

    fn ui(&self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Copies de travail : le verrou n'est pas gardé pendant le dessin.
        let (pin, show_pin) = {
            let mut state = self.shared.lock();
            (state.pin.clone(), state.show_pin.take())
        };
        let (mut settings, data, profile, error, activate, trail, fixes, focus) = {
            let mut state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.data_error.clone(),
                std::mem::take(&mut state.activate),
                state.trail.clone(),
                state.fixes,
                state.focus.take(),
            )
        };
        if ctx.input(|i| i.viewport().close_requested()) {
            self.shared.lock().visible = false;
            wake(&ctx);
        }
        let (exits, all_exits, exit_scan, side, raid_end) = {
            let state = self.shared.lock();
            let raid = state.raid.and(state.raid_map.clone());
            let side = state.side().zip(raid);
            let exits = state.exits.clone();
            let (scan, end) = (state.exit_scan, state.raid_end);
            (exits, state.all_exits, scan, side, end)
        };
        let before = settings.clone();
        ctx.send_viewport_cmd_if_changed(settings.passthrough());
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        if activate {
            map.activate = ACTIVATE_FRAMES;
        }
        if map.activate > 0 {
            map.activate -= 1;
            platform::activate(TITLE);
            ctx.request_repaint();
        }
        if std::mem::take(&mut map.check_screen) && !platform::on_screen(TITLE) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(DEFAULT_POSITION.into()));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(DEFAULT_SIZE.into()));
        }
        if let Some(focus) = focus {
            settings.map.clone_from(&focus.map);
            map.selected = Some(focus.quest.clone());
            let pending = settings.pending(settings.mode);
            let whole = pending.quests.contains(&focus.quest);
            let quests = data.iter().flat_map(|data| &data.game.quests);
            let steps = quests.filter(|q| q.id == focus.quest);
            let steps = steps.flat_map(|q| &q.objectives).filter(|o| {
                focus.objective.as_ref().is_none_or(|id| o.id == *id)
                    && (whole || pending.objectives.contains(&o.id))
            });
            map.recalled = steps.map(|o| o.id.clone()).collect();
            map.goal = Some(focus);
        }

        if let Some(name) = show_pin {
            settings.map = name;
            map.show_pin = true;
        }

        let opacity = if settings.passthrough() {
            settings.locked_opacity
        } else {
            settings.opacity
        };
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, BACKGROUND.gamma_multiply(opacity));

        let rules = data
            .as_deref()
            .map(|data| Rules::new(&data.game.quests, &profile, now()));
        let mut frame = MapFrame {
            shared: &self.shared,
            repaint: ctx.clone(),
            settings: &mut settings,
            profile: &profile,
            rules: rules.as_ref(),
            cache: &self.cache,
            opacity,
            trail: &trail,
            pin: pin.as_deref(),
            fixes,
            exits: exits.as_ref(),
            all_exits,
            exit_scan,
            raid_end,
            side,
        };
        let current = data.as_deref().and_then(|data| {
            let map = frame.current_map(data)?;
            Some((data, map, data.config(&map.normalized_name)?))
        });
        if !frame.settings.locked {
            frame.bar(ui, &mut map, data.as_deref());
        }
        match current {
            Some((data, game, config)) => frame.content(ui, &mut map, data, game, config),
            None => {
                let lang = frame.settings.lang;
                ui.centered_and_justified(|ui| match &error {
                    Some(error) => ui.colored_label(theme::GOLD, error),
                    None => ui.label(tr(lang, "Chargement des cartes…", "Loading maps…")),
                });
            }
        }
        if !settings.locked {
            resize_grip(ui);
        } else if !settings.click_through {
            unlock_button(&ctx, &mut settings);
        }
        drop(map);

        let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
        let mut state = self.shared.lock();
        if settings != before {
            // Seulement ce que cette fenêtre modifie : l'autre a pu changer le reste entre-temps.
            // La carte change aussi toute seule, au chargement d'une partie.
            if settings.map != before.map {
                state.settings.map = settings.map;
            }
            state.settings.style = settings.style;
            state.settings.panel = settings.panel;
            state.settings.needs = settings.needs;
            state.settings.filter = settings.filter;
            state.settings.quests = settings.quests;
            state.settings.shown = settings.shown;
            state.settings.labyrinth_off = settings.labyrinth_off;
            state.settings.bosses = settings.bosses;
            state.settings.loot = settings.loot;
            state.settings.opacity = settings.opacity;
            state.settings.locked = settings.locked;
            wake(&ctx);
        }
        if let (true, Some(outer), Some(inner)) = (state.visible, outer, inner) {
            // Une fenêtre réduite est annoncée très loin de l'écran.
            if outer.min.x > -30_000.0 && inner.width() >= 100.0 {
                let position = [outer.min.x, outer.min.y];
                let size = [inner.width(), inner.height()];
                if (state.settings.position, state.settings.size) != (position, size) {
                    state.settings.position = position;
                    state.settings.size = size;
                    // C'est l'autre fenêtre qui enregistre.
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            }
        }
    }
}

struct MapFrame<'a> {
    shared: &'a Shared,
    repaint: egui::Context,
    settings: &'a mut Settings,
    profile: &'a Profile,
    /// Absent tant que les données ne sont pas chargées.
    rules: Option<&'a Rules<'a>>,
    cache: &'a Path,
    opacity: f32,
    trail: &'a [Fix],
    /// Objet épinglé depuis la page « Encyclopédie ».
    pin: Option<&'a Pin>,
    fixes: u64,
    exits: Option<&'a Exits>,
    all_exits: bool,
    /// Camp du joueur, et carte de la partie.
    side: Option<(Side, String)>,
    exit_scan: ExitScan,
    /// Fin de la partie, si le minuteur du jeu a été lu.
    raid_end: Option<Instant>,
}

impl<'a> MapFrame<'a> {
    /// La quête à montrer seule, tant qu'elle est à faire : rendue, elle rend la carte aux autres.
    fn focus(&self) -> Option<&'a Quest> {
        let rules = self.rules?;
        let quest = rules.quest(self.settings.focus.as_deref()?)?;
        let open = matches!(rules.status(quest), Status::Taken | Status::Available);
        open.then_some(quest)
    }
}

impl MapFrame<'_> {
    fn lang(&self) -> Lang {
        self.settings.lang
    }

    fn card(&self) -> Card<'_> {
        Card {
            shared: self.shared,
            ctx: &self.repaint,
            settings: self.settings,
            profile: self.profile,
            rules: self.rules,
            cache: self.cache,
        }
    }

    /// Tant qu'aucune quête n'est connue comme prise, la carte serait vide sans raison visible.
    fn filter(&self) -> Filter {
        let mut quests = self.profile.quests.values();
        let any = quests.any(|q| q.state == QuestState::Taken);
        match self.settings.filter {
            Filter::Taken if !any => Filter::Available,
            filter => filter,
        }
    }

    /// Ouvre le tableau de bord sur une page.
    fn dashboard(&self, page: Page) {
        self.shared.lock().open_page(page);
        self.repaint.request_repaint_of(ViewportId::ROOT);
    }

    /// La carte choisie, ou la première qui a un fond.
    fn current_map<'d>(&self, data: &'d Dataset) -> Option<&'d GameMap> {
        let drawable = |m: &&GameMap| data.config(&m.normalized_name).is_some();
        let mut maps = data.game.maps.iter().filter(drawable);
        let first = maps.clone().next();
        maps.find(|m| m.normalized_name == self.settings.map)
            .or(first)
    }

    fn bar(&mut self, ui: &mut egui::Ui, map: &mut MapUi, data: Option<&Dataset>) {
        let frame = Frame::new()
            .fill(theme::BLACK)
            .inner_margin(Margin::symmetric(8, 5));
        egui::Panel::top("bar").frame(frame).show(ui, |ui| {
            // Avant les boutons, pour qu'ils restent au-dessus. `click_and_drag` attend un vrai
            // mouvement : avec `drag` seul, appuyer sur un bouton déplaçait déjà la fenêtre.
            let place = ui.scope_id().with("drag");
            let drag = ui.interact(ui.max_rect(), place, Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            let lang = self.lang();
            // Peu de place : les libellés deviennent des symboles.
            let narrow = ui.available_width() < 520.0;
            ui.horizontal(|ui| {
                self.map_picker(ui, data, narrow);
                self.layers_button(ui, map, narrow);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let key = &self.settings.hotkey_toggle;
                    let hint = format!("{} ({key})", tr(lang, "Masquer", "Hide"));
                    if ui.button("×").on_hover_text(hint).clicked() {
                        self.shared.lock().actions.push_back(Action::Toggle);
                        wake(&self.repaint);
                    }
                    let settings = ui.button("⚙");
                    if settings
                        .on_hover_text(tr(lang, "Réglages", "Settings"))
                        .clicked()
                    {
                        self.dashboard(Page::Settings);
                    }
                    let hint = tr(
                        lang,
                        "Resynchroniser la progression, la carte de la partie et les extractions. Pour \
                         ces dernières, afficher la liste dans le jeu (touche O, deux fois).",
                        "Resync progress, raid map and extracts. For the extracts, show the list in \
                         the game (O key, twice).",
                    );
                    if ui.button("⟳").on_hover_text(hint).clicked() {
                        self.shared.resync();
                        self.repaint.request_repaint();
                    }
                    let text = if self.settings.click_through {
                        tr(
                            lang,
                            "Verrouiller : la souris traverse la carte. Pour déverrouiller :",
                            "Lock: the mouse goes through the map. To unlock:",
                        )
                    } else {
                        tr(
                            lang,
                            "Verrouiller : la fenêtre est fixée et sa barre masquée. Pour \
                             déverrouiller : le cadenas, ou",
                            "Lock: the window is fixed and its bar hidden. To unlock: the \
                             padlock, or",
                        )
                    };
                    let hint = format!("{text} {}", self.settings.hotkey_lock);
                    let lock = if narrow {
                        padlock(ui)
                    } else {
                        ui.button(tr(lang, "Verrouiller", "Lock"))
                    };
                    if lock.on_hover_text(hint).clicked() {
                        self.settings.locked = true;
                    }
                    if !narrow {
                        let text = tr(lang, "Tableau de bord", "Dashboard");
                        if ui.button(text).clicked() {
                            self.dashboard(Page::Quests);
                        }
                    }
                });
            });
        });
    }

    /// Ouvre ou ferme le panneau d'affichage.
    fn layers_button(&self, ui: &mut egui::Ui, map: &mut MapUi, narrow: bool) {
        let lang = self.lang();
        let text = if narrow {
            "☰"
        } else {
            tr(lang, "Affichage", "Display")
        };
        let hint = tr(
            lang,
            "Choisir ce que la carte montre",
            "Choose what the map shows",
        );
        if cell(ui, text, map.layers).on_hover_text(hint).clicked() {
            map.layers = !map.layers;
        }
    }

    /// Panneau d'affichage, à la place de la liste des quêtes : ce qui se montre ou se cache sur
    /// la carte, en cases à image, pour tenir d'un coup d'œil sans défiler. Ce qui se règle une
    /// fois (noms, objets à emmener) est dans les réglages.
    fn layers(
        &mut self,
        ctx: &egui::Context,
        rect: egui::Rect,
        map: &mut MapUi,
        game: &GameMap,
        config: &MapConfig,
    ) {
        let lang = self.lang();
        egui::Area::new(egui::Id::unique("map-corner"))
            .fixed_pos(rect.min + Vec2::splat(10.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(316f32.min(rect.width() - 40.0));
                    ui.horizontal(|ui| {
                        ui.label(theme::title(tr(lang, "Affichage", "Display"), 16.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let hint = tr(lang, "Fermer (Échap)", "Close (Esc)");
                            if cross(ui).on_hover_text(hint).clicked() {
                                map.layers = false;
                            }
                        });
                    });
                    let height = (rect.height() - 80.0).max(80.0);
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .min_scrolled_height(height)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                            self.layer_groups(ui, map, game, config);
                        });
                });
            });
    }

    fn layer_groups(
        &mut self,
        ui: &mut egui::Ui,
        map: &mut MapUi,
        game: &GameMap,
        config: &MapConfig,
    ) {
        let lang = self.lang();
        ui.horizontal_wrapped(|ui| {
            self.style_picker(ui, Some(config));
            let text = tr(lang, "Voir toute la carte", "Show the whole map");
            if ui.button(text).clicked() {
                map.views.remove(&config.key);
            }
        });
        heading(ui, tr(lang, "Quêtes", "Quests"));
        let s = &mut *self.settings;
        let mut quests = s.quests.then_some(s.filter);
        let filters = [
            (None, tr(lang, "Aucune", "None")),
            (Some(Filter::Taken), tr(lang, "Prises", "Taken")),
            (
                Some(Filter::Available),
                tr(lang, "Disponibles", "Available"),
            ),
            (Some(Filter::All), tr(lang, "Toutes", "All")),
        ];
        if choice(ui, &mut quests, &filters) {
            s.quests = quests.is_some();
            s.filter = quests.unwrap_or(s.filter);
        }
        let exits = [
            Kind::ExtractPmc,
            Kind::ExtractScav,
            Kind::ExtractShared,
            Kind::Transit,
        ];
        self.kinds(ui, tr(lang, "Sorties", "Exits"), &exits, game);
        if !game.bosses.is_empty() {
            heading(ui, tr(lang, "Boss", "Bosses"));
            ui.horizontal_wrapped(|ui| {
                for boss in &game.bosses {
                    let places = game.boss_places(&boss.name);
                    let on = self.settings.bosses.contains(&boss.name);
                    if boss_tile(ui, &mut map.tiles, boss, places, on, lang) {
                        self.settings.toggle_boss(&boss.name);
                    }
                }
            });
        }
        let places = [
            Kind::Lock,
            Kind::Switch,
            Kind::Hazard,
            Kind::SpawnPmc,
            Kind::SpawnScav,
        ];
        self.kinds(ui, tr(lang, "Lieux", "Places"), &places, game);
        self.containers_group(ui, map, game);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr(lang, "Opacité", "Opacity"));
            let percent = |value: f32| format!("{:.0} %", value * 100.0);
            slider(ui, &mut self.settings.opacity, 0.2..=1.0, 150.0, percent);
        });
    }

    /// Une case par type de marqueur présent sur la carte.
    fn kinds(&mut self, ui: &mut egui::Ui, title: &str, kinds: &[Kind], game: &GameMap) {
        let lang = self.lang();
        let first = |kind: Kind| game.markers.iter().find(move |m| m.kind == kind);
        let here = kinds.iter().filter_map(|kind| Some((*kind, first(*kind)?)));
        let here: Vec<_> = here.collect();
        if here.is_empty() {
            return;
        }
        heading(ui, title);
        ui.horizontal_wrapped(|ui| {
            for (kind, marker) in here {
                let on = self.kind_shown(kind, game);
                let size = Vec2::new(TILE, 42.0);
                let tile = tile(ui, size, on, kind_short(lang, kind), |painter, rect| {
                    let color = kind_color(kind);
                    if is_exit(kind) {
                        badge(painter, rect.center(), marker, color);
                    } else {
                        painter.circle_filled(rect.center(), 6.0, color);
                    }
                });
                let count = game.markers.iter().filter(|m| m.kind == kind).count();
                let mut hint = format!("{} ({count})", kind_name(lang, kind));
                if kind == Kind::Lock {
                    hint.push('\n');
                    hint.push_str(tr(
                        lang,
                        "Survoler une porte affiche sa photo, un clic l'agrandit.",
                        "Hover a door to see its photo, click to enlarge it.",
                    ));
                }
                if kind == Kind::SpawnPmc && game.normalized_name == LABYRINTH {
                    hint.push('\n');
                    hint.push_str(tr(
                        lang,
                        "Cliquer sur un spawn ouvre le guide de sa chambre.",
                        "Click a spawn to open its chamber guide.",
                    ));
                }
                if tile.on_hover_text(hint).clicked() {
                    self.toggle_kind(kind, game);
                    if kind == Kind::Lock {
                        self.retry(&doors_key(&game.normalized_name));
                    }
                }
            }
        });
    }

    /// Un nouvel essai si le wiki n'avait pas répondu.
    fn retry(&self, place: &str) {
        let wiki = &mut self.shared.lock().wiki;
        if matches!(wiki.get(place), Some(Wiki::Failed)) {
            wiki.remove(place);
        }
    }

    /// Une case par famille de conteneurs présente sur la carte. Trop nombreuses pour porter leur
    /// nom : celui de la case survolée s'écrit à côté du titre.
    fn containers_group(&mut self, ui: &mut egui::Ui, map: &MapUi, game: &GameMap) {
        let lang = self.lang();
        let mut counts = HashMap::new();
        for container in &game.containers {
            *counts.entry(container.loot).or_insert(0) += 1;
        }
        if counts.is_empty() {
            return;
        }
        let photos = game.containers.iter().any(|c| c.photo.is_some());
        let title = heading(ui, tr(lang, "Conteneurs", "Containers"));
        ui.horizontal_wrapped(|ui| {
            for loot in Loot::ALL {
                let Some(count) = counts.get(&loot) else {
                    continue;
                };
                let on = self.settings.loot.contains(&loot);
                let tile = tile(ui, Vec2::new(36.0, 32.0), on, "", |painter, rect| {
                    if let Some(icon) = map.loot.of_family(loot) {
                        let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        painter.image(icon.id(), rect, uv, Color32::WHITE);
                    }
                });
                if tile.hovered() {
                    let text = format!("{} ({count})", loot_name(lang, loot));
                    let at = title.right_center() + Vec2::new(8.0, 0.0);
                    let font = FontId::proportional(12.5);
                    ui.painter()
                        .text(at, Align2::LEFT_CENTER, text, font, theme::BONE);
                }
                if tile.clicked() {
                    self.settings.toggle_loot(loot);
                    self.retry(&caches_key(&game.normalized_name));
                }
                if photos && loot == Loot::Cache {
                    tile.on_hover_text(tr(
                        lang,
                        "Survoler une cache affiche sa photo, un clic l'agrandit.",
                        "Hover a cache to see its photo, click to enlarge it.",
                    ));
                }
            }
        });
    }

    fn map_picker(&mut self, ui: &mut egui::Ui, data: Option<&Dataset>, narrow: bool) {
        let Some(data) = data else { return };
        let current = self.current_map(data).map_or("", |m| m.name.as_str());
        egui::ComboBox::from_id_salt("map")
            .selected_text(RichText::new(current).strong())
            .width(if narrow { 90.0 } else { 130.0 })
            .truncate()
            .height(500.0)
            .show_ui(ui, |ui| {
                let mut maps: Vec<_> = data
                    .game
                    .maps
                    .iter()
                    .filter(|m| data.config(&m.normalized_name).is_some())
                    .collect();
                maps.sort_by(|a, b| a.name.cmp(&b.name));
                for map in maps {
                    // Quêtes restantes, pour choisir où aller.
                    let filter = match self.filter() {
                        Filter::All => Filter::Available,
                        filter => filter,
                    };
                    let left = self
                        .rules
                        .map_or(0, |r| on_map(&data.game, r, &map.id, filter).len());
                    let label = format!("{} ({left})", map.name);
                    let value = map.normalized_name.clone();
                    ui.selectable_value(&mut self.settings.map, value, label);
                }
            });
    }

    fn style_picker(&mut self, ui: &mut egui::Ui, config: Option<&MapConfig>) {
        if config.is_some_and(|c| c.tile_path.is_some() && c.svg_path.is_some()) {
            let style = &mut self.settings.style;
            let styles = [(Style::Abstract, "Plan"), (Style::Satellite, "Satellite")];
            choice(ui, style, &styles);
        }
    }

    fn content(
        &mut self,
        ui: &mut egui::Ui,
        map: &mut MapUi,
        data: &Dataset,
        game: &GameMap,
        config: &MapConfig,
    ) {
        if game.normalized_name != LABYRINTH {
            map.labyrinth_chamber = None;
        }
        if map.layer_map != config.key {
            map.layer_map.clone_from(&config.key);
            // Là où est le joueur, s'il est connu.
            let here = self.trail.last();
            map.layer = match here.filter(|f| f.map == game.normalized_name) {
                Some(f) => config.layer_at(f.pos.x, f.pos.z, f.pos.y, f.pos.y),
                None => config.first_layer,
            };
            // Tout est rallumé à chaque arrivée.
            self.settings.labyrinth_off.clear();
        }
        let Some(rules) = self.rules else { return };
        let mut quests = on_map(&data.game, rules, &game.id, self.filter());
        // Demandées depuis le tableau de bord : montrées même si le filtre les écarte.
        let focus = self.focus().map(|q| q.id.clone());
        for id in map.selected.iter().chain(&focus) {
            if quests.iter().any(|v| v.quest.id == *id) {
                continue;
            }
            let mut all = on_map(&data.game, rules, &game.id, Filter::All);
            all.retain(|v| v.quest.id == *id);
            quests.extend(all);
        }
        let rect = ui.available_rect_before_wrap();
        self.follow(rect, map, game, config);
        if let Some(goal) = map.goal.take_if(|goal| goal.map == game.normalized_name)
            && let Some(view) = quests.iter().find(|v| v.quest.id == goal.quest)
        {
            let wanted = |o: &&Objective| goal.objective.as_ref().is_none_or(|id| o.id == *id);
            let objectives = view.objectives.iter().map(|(o, _)| *o).filter(wanted);
            let places = objectives.flat_map(|o| places_on(o, game));
            self.go_to(rect, map, config, &places.collect::<Vec<_>>());
        }
        if std::mem::take(&mut map.show_pin)
            && let Some(pin) = self.pin
        {
            self.show_pin(rect, map, game, config, pin);
        }
        let selected = map.selected.clone();
        self.map(ui, map, game, config, &quests);
        self.clock(ui, rect);
        if !self.settings.passthrough() {
            self.labyrinth_guide(ui.ctx(), rect, map, game);
        }
        // Un marqueur cliqué ouvre sa fiche, à la même place.
        map.layers &= map.selected.is_none() || map.selected == selected;
        if !self.settings.passthrough() {
            if map.layers {
                self.layers(ui.ctx(), rect, map, game, config);
            } else if let Some(places) = self.corner(ui.ctx(), rect, map, &quests, game) {
                self.go_to(rect, map, config, &places);
                ui.ctx().request_repaint();
            }
            self.status(ui.ctx(), rect, game);
            self.picture(ui.ctx(), rect, &mut map.tiles);
        }
    }

    fn catalog(&self) -> Option<Arc<Catalog>> {
        match self.shared.lock().catalog.as_ref() {
            Some(Load::Ready(catalog)) => Some(Arc::clone(catalog)),
            _ => None,
        }
    }

    fn load_labyrinth_catalog(&self) {
        let data = {
            let state = self.shared.lock();
            state
                .catalog
                .is_none()
                .then(|| state.data.clone())
                .flatten()
        };
        let Some(data) = data else { return };
        let repaint = self.repaint.clone();
        self.shared
            .load_catalog(&data, self.cache.to_path_buf(), move || {
                repaint.request_repaint_of(map_id());
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn labyrinth_spots(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        layer: Option<usize>,
        game: &GameMap,
        catalog: &Catalog,
        chamber: u8,
    ) {
        let Some(guide) = LABYRINTH_CHAMBERS
            .iter()
            .find(|guide| guide.number == chamber)
        else {
            return;
        };
        for (id, name_fr, name_en, _) in guide.items {
            let label = tr(self.lang(), name_fr, name_en);
            let color = match *id {
                LABYRINTH_VALVE => Color32::from_rgb(90, 195, 255),
                LABYRINTH_TORCH => Color32::from_rgb(255, 142, 72),
                _ => theme::GOLD,
            };
            let spots = catalog.spawns(id).iter();
            let spots = spots.filter(|spot| spot.map == game.normalized_name);
            for pos in labyrinth_points(game, spots.map(|s| &s.pos), id, chamber) {
                let at = camera.to_screen(config.project(pos.x, pos.z));
                if !painter.clip_rect().expand(15.0).contains(at) {
                    continue;
                }
                let on = config.is_on(layer, pos.x, pos.z, pos.y, pos.y);
                let color = color.gamma_multiply(if on { 1.0 } else { 0.3 });
                painter.circle_stroke(at, 9.0, Stroke::new(1.5, Color32::from_black_alpha(220)));
                painter.circle_filled(at, 5.0, color);
                shadowed(painter, at + Vec2::new(0.0, 13.0), label, 10.0, color);
            }
        }
    }

    fn labyrinth_guide(
        &self,
        ctx: &egui::Context,
        bounds: egui::Rect,
        map: &mut MapUi,
        game: &GameMap,
    ) {
        if game.normalized_name != LABYRINTH {
            return;
        }
        let Some(number) = map.labyrinth_chamber else {
            return;
        };
        let Some(guide) = LABYRINTH_CHAMBERS
            .iter()
            .find(|guide| guide.number == number)
        else {
            return;
        };
        let lang = self.lang();
        // Jeté avec les cartes quand la langue ou le mode de jeu change.
        self.load_labyrinth_catalog();
        let catalog_state = self.shared.lock().catalog.clone();
        let catalog = match &catalog_state {
            Some(Load::Ready(catalog)) => Some(Arc::clone(catalog)),
            _ => None,
        };
        let mut close = false;
        let mut clicked = None;
        let width = 400.0f32.min((bounds.width() - 24.0).max(200.0));
        // Le cadenas d'une fenêtre verrouillée et le temps restant sont dans ce coin.
        let clock = self.clock_area(bounds).is_some();
        let top = if self.settings.locked || clock {
            52.0
        } else {
            12.0
        };
        egui::Area::new(egui::Id::unique("labyrinth-chamber-guide"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(bounds.right() - width - 12.0, bounds.top() + top))
            .constrain_to(bounds)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 24.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::title(
                            format!(
                                "{} {} — {}",
                                tr(lang, "Chambre", "Chamber"),
                                number,
                                tr(lang, guide.name_fr, guide.name_en)
                            ),
                            15.0,
                        ));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = cross(ui)
                                .on_hover_text(tr(lang, "Fermer", "Close"))
                                .clicked();
                        });
                    });
                    ui.separator();
                    let room = bounds.height() - top - 60.0;
                    egui::ScrollArea::vertical()
                        .max_height(room.max(120.0))
                        .show(ui, |ui| {
                            let hero = (width - 24.0) * 9.0 / 16.0;
                            clicked = self.chamber(ui, &mut map.tiles, game, guide, hero, true);
                            ui.add_space(5.0);
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Points marqués sur la carte :",
                                    "Spots marked on the map:",
                                ))
                                .strong(),
                            );
                            if let Some(catalog) = &catalog {
                                for (id, name_fr, name_en, reference) in guide.items {
                                    let spots = catalog.spawns(id).iter();
                                    let spots =
                                        spots.filter(|spot| spot.map == game.normalized_name);
                                    let spots = spots.map(|s| &s.pos);
                                    let count = labyrinth_points(game, spots, id, number).len();
                                    ui.label(format!(
                                        "{} · {} {}",
                                        tr(lang, name_fr, name_en),
                                        count,
                                        tr(lang, "points", "spots")
                                    ));
                                    // Les autres ont leurs photos juste au-dessus.
                                    if matches!(*id, LABYRINTH_VALVE | LABYRINTH_TORCH) {
                                        continue;
                                    }
                                    ui.hyperlink_to(
                                        format!(
                                            "{} — {}",
                                            tr(lang, "Captures", "Screenshots"),
                                            tr(lang, name_fr, name_en)
                                        ),
                                        reference,
                                    );
                                }
                                ui.label(
                            RichText::new(tr(
                                lang,
                                "Repères issus des données de carte; apparitions non garanties.",
                                "Map data spots; the item is not guaranteed to spawn.",
                            ))
                            .small()
                            .color(GREY),
                        );
                            } else if let Some(Load::Failed(error)) = &catalog_state {
                                ui.colored_label(GREY, error);
                                if ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                                    self.shared.lock().catalog = None;
                                    self.load_labyrinth_catalog();
                                }
                            } else {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Chargement des emplacements…",
                                        "Loading item locations…",
                                    ))
                                    .small()
                                    .color(GREY),
                                );
                            }
                        });
                });
            });
        if let Some(image) = clicked {
            let mut state = self.shared.lock();
            state.picture = Some(image);
            state.picture_key = None;
        }
        if close {
            map.labyrinth_chamber = None;
        }
    }

    /// Chambre du Labyrinthe en images : la pièce, les étapes, puis où chercher l'objet. Renvoie la
    /// photo cliquée.
    fn chamber(
        &self,
        ui: &mut egui::Ui,
        tiles: &mut Tiles,
        game: &GameMap,
        guide: &LabyrinthChamber,
        hero: f32,
        click: bool,
    ) -> Option<WikiImage> {
        const THUMB: Vec2 = Vec2::new(96.0, 54.0);
        let lang = self.lang();
        let sense = if click {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut clicked = None;
        let mut picture = |ui: &mut egui::Ui, size: Vec2, file: &str, about: &str| {
            let (rect, response) = ui.allocate_exact_size(size, sense);
            ui.painter().rect_filled(rect, 0.0, theme::BLACK);
            match self.photo(game, Shot::Guide(file)) {
                Photo::Url(image, _) => {
                    match tiles.image(&image.preview) {
                        Image::Ready(texture, _) => lit(ui.painter(), rect, texture),
                        Image::Loading => waiting(ui, rect, "…"),
                        Image::Missing => waiting(ui, rect, "×"),
                    }
                    if click {
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if response.on_hover_text(about).clicked() {
                            let caption = about.to_owned();
                            clicked = Some(WikiImage { caption, ..image });
                        }
                    }
                }
                Photo::Loading => waiting(ui, rect, "…"),
                Photo::Missing | Photo::None => waiting(ui, rect, "×"),
            }
            rect
        };
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        let width = ui.available_width();
        if hero >= 60.0 {
            let name = tr(lang, guide.name_fr, guide.name_en);
            picture(ui, Vec2::new(width, hero), guide.photo, name);
        }
        let mut icons = Vec::new();
        for (step, number) in guide.steps.iter().zip(1..) {
            let text = tr(lang, step.fr, step.en);
            ui.horizontal(|ui| {
                if step.photo.is_empty() {
                    // Même largeur que les photos, pour aligner les textes.
                    let size = Vec2::new(THUMB.x, 30.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    if !step.item.is_empty() {
                        icons.push((rect, step.item));
                    }
                } else {
                    picture(ui, THUMB, step.photo, text);
                }
                ui.label(
                    RichText::new(number.to_string())
                        .font(theme::heavy(17.0))
                        .color(theme::GOLD),
                );
                ui.add(
                    egui::Label::new(RichText::new(text).size(13.0).color(theme::BRIGHT)).wrap(),
                );
            });
        }
        if let Some((_, name_fr, name_en, _)) =
            guide.items.last().filter(|_| !guide.finds.is_empty())
        {
            let place = tr(lang, "un de ces endroits", "one of these places");
            let text = format!("{}\u{a0}: {place}", tr(lang, name_fr, name_en));
            ui.add_space(2.0);
            ui.label(RichText::new(text).size(12.5).color(theme::GOLD));
            // Tous sur une ligne au survol ; plus grands, et nommés, une fois la fiche ouverte.
            let columns = if click { 2 } else { guide.finds.len() };
            let side = (width - 4.0 * (columns - 1) as f32) / columns as f32;
            for row in guide.finds.chunks(columns) {
                ui.horizontal_top(|ui| {
                    for find in row {
                        let about = tr(lang, find.fr, find.en);
                        ui.vertical(|ui| {
                            ui.set_width(side);
                            picture(ui, Vec2::new(side, side * 9.0 / 16.0), find.file, about);
                            if click {
                                let text = RichText::new(about).size(11.5).color(theme::BONE);
                                ui.add(egui::Label::new(text).wrap());
                            }
                        });
                    }
                });
            }
        }
        for (rect, item) in icons {
            if let Some(texture) = tiles.icon(item) {
                let square =
                    egui::Rect::from_center_size(rect.center(), Vec2::splat(rect.height()));
                ui.painter().image(texture, square, WHOLE, Color32::WHITE);
            }
        }
        let credit = tr(
            lang,
            "Photos éclaircies : wiki, CC BY-NC-SA",
            "Brightened photos: wiki, CC BY-NC-SA",
        );
        ui.label(RichText::new(credit).size(10.5).color(GREY));
        clicked
    }

    /// La même chose au survol, tenue dans la fenêtre : la grande photo prend la place qui reste.
    fn chamber_tooltip(
        &self,
        ctx: &egui::Context,
        bounds: egui::Rect,
        hit: &Hit,
        guide: &LabyrinthChamber,
        game: &GameMap,
        tiles: &mut Tiles,
    ) {
        let width = 400f32.min(bounds.width() - 24.0);
        let steps = guide.steps.iter();
        let steps: f32 = steps
            .map(|s| if s.photo.is_empty() { 34.0 } else { 58.0 })
            .sum();
        let finds = if guide.finds.is_empty() {
            0.0
        } else {
            26.0 + width / 5.0 * 9.0 / 16.0
        };
        let hero = (bounds.height() - steps - finds - 110.0).min(width * 9.0 / 16.0);
        // Du côté où il reste de la place, sans couvrir le point survolé.
        let beside = hit.at.x + 16.0 + width + 14.0;
        let left = if beside < bounds.right() {
            hit.at.x + 16.0
        } else {
            hit.at.x - 30.0 - width
        };
        egui::Area::new(egui::Id::unique("chamber-tooltip"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .constrain_to(bounds)
            .fixed_pos(Pos2::new(left, hit.at.y - 60.0))
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width - 14.0);
                    ui.label(theme::title(&hit.title, 15.0));
                    self.chamber(ui, tiles, game, guide, hero, false);
                    let hint = tr(
                        self.lang(),
                        "Cliquer pour garder la fiche et agrandir les photos",
                        "Click to keep this sheet and enlarge the photos",
                    );
                    ui.label(RichText::new(hint).size(11.5).color(GREY));
                });
            });
    }

    /// Cadre la carte sur la porte de la clé épinglée, à défaut sur les points d'apparition.
    fn show_pin(
        &self,
        rect: egui::Rect,
        map: &mut MapUi,
        game: &GameMap,
        config: &MapConfig,
        pin: &Pin,
    ) {
        let on = |door: bool| -> Vec<Place> {
            let here =
                |(map, _, d): &&(String, Pos, bool)| *map == game.normalized_name && *d == door;
            let place = |(map, pos, _): &(String, Pos, bool)| Place {
                map: map.clone(),
                pos: *pos,
                bottom: pos.y,
                top: pos.y,
                outline: Vec::new(),
            };
            pin.spots.iter().filter(here).map(place).collect()
        };
        let doors = on(true);
        let places = if doors.is_empty() { on(false) } else { doors };
        self.go_to(rect, map, config, &places.iter().collect::<Vec<_>>());
    }

    /// Portes et points d'apparition de l'objet épinglé.
    fn pinned<'d>(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        layer: Option<usize>,
        game: &GameMap,
        hits: &mut Vec<Hit<'d>>,
    ) where
        Self: 'd,
    {
        let Some(pin) = self.pin else { return };
        let here = pin.spots.iter().filter(|s| s.0 == game.normalized_name);
        let mut here: Vec<_> = here.collect();
        // Les portes par-dessus.
        here.sort_by_key(|(.., door)| *door);
        let lang = self.lang();
        for (_, pos, door) in here {
            let at = camera.to_screen(config.project(pos.x, pos.z));
            if !painter.clip_rect().expand(30.0).contains(at) {
                continue;
            }
            let on = config.is_on(layer, pos.x, pos.z, pos.y, pos.y);
            let color = fade(if *door { theme::GOLD } else { theme::CYAN }, on);
            let dark = Stroke::new(1.5, fade(Color32::from_black_alpha(220), on));
            if *door {
                painter.circle_stroke(at, 12.0, Stroke::new(4.5, dark.color));
                painter.circle_stroke(at, 12.0, Stroke::new(2.5, color));
                painter.circle(at, 4.0, color, dark);
                shadowed(painter, at + Vec2::new(0.0, 15.0), &pin.name, 12.0, color);
            } else {
                painter.circle(at, 5.0, color, dark);
            }
            let line = if *door {
                kind_name(lang, Kind::Lock)
            } else {
                tr(lang, "Apparition possible", "Possible spawn")
            };
            hits.push(Hit {
                at,
                title: pin.name.clone(),
                lines: vec![line.to_owned()],
                needs: Vec::new(),
                others: Vec::new(),
                quest: None,
                trader: None,
                photo: None,
                what: None,
                labyrinth_chamber: None,
                meters: None,
            });
        }
    }

    /// Conteneurs des familles choisies ; renvoie celui sous la souris.
    #[allow(clippy::too_many_arguments)]
    fn containers<'d>(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        map: &MapUi,
        game: &'d GameMap,
        pointer: Option<Pos2>,
    ) -> Option<Hit<'d>> {
        if self.settings.loot.is_empty() {
            return None;
        }
        let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let visible = painter.clip_rect().expand(20.0);
        let mut near: Option<(f32, &Container, Pos2)> = None;
        for container in &game.containers {
            if !self.settings.loot.contains(&container.loot) {
                continue;
            }
            let pos = container.pos;
            let at = camera.to_screen(config.project(pos.x, pos.z));
            if !visible.contains(at) {
                continue;
            }
            let on = config.is_on(map.layer, pos.x, pos.z, pos.y, pos.y);
            let tint = Color32::from_white_alpha(if on { 255 } else { 70 });
            let rect = egui::Rect::from_center_size(at, Vec2::splat(18.0));
            if let Some(icon) = map.loot.of(container) {
                painter.image(icon.id(), rect, uv, tint);
            }
            let distance = pointer.map_or(f32::MAX, |p| p.distance(at));
            if distance < near.map_or(REACH, |(best, ..)| best) {
                near = Some((distance, container, at));
            }
        }
        let (_, container, at) = near?;
        Some(Hit {
            at,
            title: container.name.clone(),
            lines: Vec::new(),
            needs: Vec::new(),
            others: Vec::new(),
            quest: None,
            trader: None,
            photo: container.photo.map(Shot::Cache),
            what: Some(What::Loot(container.loot)),
            labyrinth_chamber: None,
            meters: None,
        })
    }

    /// Image du wiki ouverte : petite fenêtre à déplacer, redimensionner et fermer.
    fn picture(&self, ctx: &egui::Context, bounds: egui::Rect, tiles: &mut Tiles) {
        let (image, key) = {
            let state = self.shared.lock();
            (state.picture.clone(), state.picture_key.clone())
        };
        let Some(image) = image else { return };
        let lang = self.lang();
        let escape =
            |i: &mut egui::InputState| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        let mut open = !ctx.input_mut(escape);
        let room = bounds.size() - Vec2::splat(24.0);
        let width = 640f32.min(room.x);
        egui::Window::new(theme::title(&image.caption, 14.0))
            .id(egui::Id::unique("picture"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(width, (width * 0.62).min(room.y)))
            .min_size(Vec2::new(220.0, 160.0))
            .max_size(room)
            .default_pos(bounds.center() - Vec2::new(width, width * 0.62) / 2.0)
            .constrain_to(bounds)
            .show(ctx, |ui| {
                let size = ui.available_size() - Vec2::new(0.0, 32.0);
                let (rect, _) = ui.allocate_exact_size(size.max(Vec2::splat(60.0)), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, theme::BLACK);
                // La grande version si elle est arrivée, la petite en attendant.
                let large = tiles.image(&larger(&image.preview));
                let ready = match large {
                    Image::Ready(..) => large,
                    _ => tiles.image(&image.preview),
                };
                match ready {
                    Image::Ready(texture, real) => {
                        let scale = (rect.size() / real).min_elem();
                        let place = egui::Rect::from_center_size(rect.center(), real * scale);
                        let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        ui.painter().image(texture, place, uv, Color32::WHITE);
                    }
                    state => {
                        let text = match state {
                            Image::Missing => tr(lang, "Image indisponible", "Image unavailable"),
                            _ => tr(lang, "Chargement…", "Loading…"),
                        };
                        let font = FontId::proportional(14.0);
                        let at = rect.center();
                        ui.painter()
                            .text(at, Align2::CENTER_CENTER, text, font, GREY);
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(tr(lang, "Ouvrir l'original", "Open the original"))
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&image.url));
                    }
                    if let Some(key) = &key {
                        let text = tr(lang, "Fiche de la clé", "Key details");
                        if ui.button(text).clicked() {
                            self.open_item(key);
                        }
                    }
                    let text = "Wiki, CC BY-NC-SA";
                    ui.label(RichText::new(text).small().color(GREY));
                });
            });
        if !open {
            let mut state = self.shared.lock();
            state.picture = None;
            state.picture_key = None;
            drop(state);
            ctx.request_repaint();
        }
    }

    /// Ouvre la fiche d'un objet dans le tableau de bord.
    fn open_item(&self, item: &str) {
        self.shared.lock().open_item(item);
        self.repaint.request_repaint_of(ViewportId::ROOT);
    }

    /// Ce que le wiki dit des sorties d'une carte, demandé la première fois.
    fn exit_pages(&self, map: &str) -> Load<Vec<ExitPage>> {
        if let Some(known) = self.shared.lock().exit_pages.get(map) {
            return known.clone();
        }
        let ctx = self.repaint.clone();
        let done = move || wake(&ctx);
        self.shared.load_exits(map, self.cache.to_owned(), done);
        Load::Loading
    }

    /// Infobulle d'une sortie : distance, puis conditions du wiki.
    fn exit_facts(
        &self,
        game: &GameMap,
        marker: &Marker,
        meters: Option<f64>,
    ) -> Vec<(String, Color32)> {
        let lang = self.lang();
        let mut lines = Vec::new();
        if let Some(meters) = meters {
            lines.extend(self.travel(meters, true));
        }
        if let Load::Ready(pages) = self.exit_pages(&game.normalized_name)
            && let Some(page) = exit_page(&pages, marker)
        {
            let facts = facts(lang, marker, page).into_iter();
            lines.extend(facts.map(|(text, limits)| {
                let color = if limits { theme::GOLD } else { theme::GREEN };
                (text, color)
            }));
        }
        lines
    }

    /// Distance, temps de trajet estimés et, pour une sortie, ce qu'il resterait de la partie.
    fn travel(&self, meters: f64, exit: bool) -> Vec<(String, Color32)> {
        let lang = self.lang();
        let pace = self.settings.pace();
        let (walk, run) = (pace.walking(meters), pace.running(meters));
        let mut text = format!("{} {meters:.0} m", tr(lang, "À", "At"));
        let named = [
            (walk, tr(lang, "marche", "walk")),
            (run, tr(lang, "course", "run")),
        ];
        for (time, name) in named {
            if let Some(time) = time {
                text.push_str(&format!(" · {name} ≈ {}", about_time(time)));
            }
        }
        let mut lines = vec![(text, theme::BRIGHT)];
        let age = self.trail.last().map_or(0, |f| f.at.elapsed().as_secs());
        if age >= 60 {
            let minutes = age / 60;
            let text = match lang {
                Lang::Fr => format!("D'après une position d'il y a {minutes} min"),
                Lang::En => format!("From a position {minutes} min old"),
            };
            lines.push((text, GREY));
        }
        let left = self
            .raid_end
            .map(|end| end.saturating_duration_since(Instant::now()));
        if exit && let (Some(left), Some(time)) = (left, run.or(walk)) {
            let spare = left.as_secs_f64() - time;
            if spare < 0.0 {
                let text = tr(
                    lang,
                    "Trop loin pour le temps restant",
                    "Too far for the time left",
                );
                lines.push((text.to_owned(), theme::RED));
            } else if spare < 180.0 {
                let text = tr(lang, "Temps restant à l'arrivée :", "Time left on arrival:");
                lines.push((format!("{text} ≈ {}", about_time(spare)), theme::GOLD));
            }
        }
        lines
    }

    /// Mètres entre la dernière position connue et une sortie.
    fn meters_to(&self, game: &GameMap, marker: &Marker) -> Option<f64> {
        self.meters_from(game, &marker.pos)
    }

    fn meters_from(&self, game: &GameMap, to: &Pos) -> Option<f64> {
        let here = self
            .trail
            .last()
            .filter(|f| f.map == game.normalized_name)?;
        Some((here.pos.x - to.x).hypot(here.pos.z - to.z))
    }

    /// Photo d'une cache ou d'une porte, d'après la liste du wiki, demandée la première fois.
    fn photo(&self, game: &GameMap, shot: Shot) -> Photo {
        let map = &game.normalized_name;
        let (place, wanted) = match shot {
            Shot::Cache(name) => (caches_key(map), name),
            Shot::Door(key) => (doors_key(map), key),
            Shot::Guide(file) => (GUIDE.to_owned(), file),
            Shot::Exit(marker) => {
                return match self.exit_pages(map) {
                    Load::Loading => Photo::Loading,
                    Load::Failed(_) => Photo::Missing,
                    Load::Ready(pages) => exit_page(&pages, marker)
                        .and_then(|page| page.photo.clone())
                        .map_or(Photo::None, |image| Photo::Url(image, false)),
                };
            }
        };
        let wiki = self.shared.lock().wiki.get(&place).cloned();
        match wiki {
            Some(Wiki::Ready(images)) => {
                let shown = images.iter().find_map(|image| {
                    let inside = image.caption.strip_prefix(INSIDE);
                    let name = inside.unwrap_or(&image.caption);
                    (name == wanted).then(|| Photo::Url(image.clone(), inside.is_some()))
                });
                shown.unwrap_or(Photo::Missing)
            }
            Some(Wiki::Loading) => Photo::Loading,
            Some(Wiki::Failed) => Photo::Missing,
            None => {
                let ctx = self.repaint.clone();
                let done = move || wake(&ctx);
                let cache = self.cache.to_owned();
                match shot {
                    Shot::Cache(_) => self.shared.load_caches(map, cache, done),
                    Shot::Guide(_) => self.shared.load_named(GUIDE, guide_files(), cache, done),
                    Shot::Door(_) | Shot::Exit(_) => {
                        let locks = game.markers.iter().filter(|m| m.kind == Kind::Lock);
                        let key = |m: &Marker| Some((m.key.clone(), m.names.first()?.clone()));
                        let mut keys: Vec<_> = locks.filter_map(key).collect();
                        keys.sort();
                        keys.dedup();
                        self.shared.load_doors(map, keys, cache, done);
                    }
                }
                Photo::Loading
            }
        }
    }

    /// Coin en bas à droite : extractions de la partie, objet épinglé.
    fn status(&self, ctx: &egui::Context, rect: egui::Rect, game: &GameMap) {
        const WIDTH: f32 = 220.0;
        let lang = self.lang();
        egui::Area::new(egui::Id::unique("map-status"))
            .pivot(Align2::RIGHT_BOTTOM)
            // Au-dessus du crédit de la carte et du coin de redimensionnement.
            .fixed_pos(rect.right_bottom() + Vec2::new(-10.0, -22.0))
            .constrain_to(rect)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                self.measure_status(ui);
                self.exit_status(ui, game);
                if let Some(pin) = self.pin {
                    let text = tr(lang, "Retirer", "Remove");
                    let text = format!("{text} : {}", pin.name);
                    let text = RichText::new(text).size(11.5).color(theme::GOLD);
                    if ui.add(egui::Button::new(text).truncate()).clicked() {
                        self.shared.lock().pin = None;
                        self.repaint.request_repaint();
                    }
                }
            });
    }

    /// Objets à emmener pour les quêtes montrées sur la carte, avec de quoi les replier.
    fn needs(&mut self, ui: &mut egui::Ui, map: &mut MapUi, quests: &[QuestView], size: f32) {
        let lang = self.lang();
        let mut todo = Vec::new();
        for view in quests {
            for objective in self.shown_objectives(map.selected.as_deref(), view) {
                todo.push((view.quest, objective, self.card().count(objective)));
            }
        }
        let carried = to_carry(todo);
        if carried.is_empty() {
            return;
        }
        let frame = theme::glass_frame();
        frame.show(ui, |ui| {
            let open = self.settings.needs;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                let hint = if open {
                    tr(
                        lang,
                        "Masquer les objets à emmener",
                        "Hide the items to bring",
                    )
                } else {
                    tr(
                        lang,
                        "Afficher les objets à emmener",
                        "Show the items to bring",
                    )
                };
                let mut toggle = fold_button(ui, open, if open { size } else { 16.0 });
                if !open {
                    let text = tr(lang, "Objets à emmener", "Items to bring");
                    let text = format!("{text} ({})", carried.len());
                    let label = egui::Label::new(RichText::new(text).size(12.5));
                    toggle |= ui.add(label.sense(Sense::click()));
                }
                if toggle.on_hover_text(hint).clicked() {
                    self.settings.needs = !open;
                }
                if !open {
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    for item in &carried {
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                        need_icon(ui.painter(), rect, &mut map.tiles, item.need, item.count);
                        let response = response.on_hover_ui(|ui| need_details(ui, item, lang));
                        if response.clicked() {
                            map.selected = item.quests.first().map(|q| q.id.clone());
                        }
                    }
                });
            });
        });
    }

    /// Objectifs à montrer pour une quête : ceux de la quête choisie, et ceux des quêtes à faire
    /// non masquées. Ce qui est fait ou en attente n'y est plus.
    fn shown_objectives<'d>(
        &self,
        selected: Option<&str>,
        view: &QuestView<'d>,
    ) -> Vec<&'d Objective> {
        let quest = view.quest;
        let wanted = matches!(view.status, Status::Taken | Status::Available)
            && match self.focus() {
                Some(focus) => focus.id == quest.id,
                None => !self.settings.quest_hidden(&quest.id),
            };
        let pending = self.settings.pending(self.settings.mode);
        if (selected != Some(view.quest.id.as_str()) && !wanted)
            || pending.quests.contains(&view.quest.id)
        {
            return Vec::new();
        }
        let todo = |(o, done): &&(&Objective, bool)| !done && !pending.objectives.contains(&o.id);
        let shown = view.objectives.iter().filter(todo);
        shown.map(|(o, _)| *o).collect()
    }

    /// Coin en haut à gauche : objets à emmener, puis noms des quêtes ou fiche de celle qui est
    /// choisie. Aucune question ni annonce : elles sont dans le tableau de bord.
    fn corner<'d>(
        &mut self,
        ctx: &egui::Context,
        rect: egui::Rect,
        map: &mut MapUi,
        quests: &[QuestView<'d>],
        game: &GameMap,
    ) -> Option<Vec<&'d Place>> {
        let lang = self.lang();
        let mut target = None;
        // Une couche à part : la molette et les clics n'y atteignent pas la carte.
        let area = egui::Area::new(egui::Id::unique("map-corner"))
            .fixed_pos(rect.min + Vec2::splat(10.0))
            .constrain_to(rect);
        area.show(ctx, |ui| {
            // La place à droite est réservée au temps restant.
            ui.set_max_width((rect.width() - 200.0).max(134.0));
            let size = if rect.width() < 430.0 { 28.0 } else { 40.0 };
            self.needs(ui, map, quests, size);
            ui.set_max_width(290.0);
            let height = (rect.height() - 300.0).max(80.0);
            let selected = quests
                .iter()
                .find(|v| map.selected.as_ref() == Some(&v.quest.id));
            let Some(view) = selected else {
                self.quest_names(ui, map, quests, height);
                return;
            };
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(276.0);
                ui.horizontal(|ui| {
                    trader_icon(ui, &mut map.tiles, &view.quest.trader);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = cross(ui);
                        let hint = tr(lang, "Revenir à la liste", "Back to the list");
                        self.card().focus_button(ui, view.quest);
                        if close.on_hover_text(hint).clicked() {
                            map.selected = None;
                        }
                        let title = RichText::new(&view.quest.name).strong();
                        let title = title.color(quest_color(&view.quest.id));
                        let left = Layout::left_to_right(Align::Center);
                        ui.with_layout(left, |ui| ui.add(egui::Label::new(title).truncate()));
                    });
                });
                egui::ScrollArea::vertical()
                    .max_height(height)
                    // Sinon la hauteur reste bloquée à celle de la première image.
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        let scope = Scope::Map(game);
                        let clicked = self.card().quest_body(ui, &mut map.tiles, view, scope);
                        target = clicked.map(|o| places_on(o, game).collect());
                    });
                // Masquée depuis son menu : plus rien à montrer d'elle.
                let id = &view.quest.id;
                if !self.settings.quest_hidden(id) && self.shared.lock().settings.quest_hidden(id) {
                    map.selected = None;
                }
            });
        });
        target
    }

    /// Objets que la quête demande ailleurs que sur ses marqueurs.
    fn other_needs<'d>(&self, view: &QuestView<'d>, objective: &Objective) -> Vec<(&'d Need, u32)> {
        const MAX: usize = 4;
        let mut found: Vec<(&Need, u32)> = Vec::new();
        let all = view.objectives.iter().chain(&view.elsewhere);
        let others = all.filter(|(o, done)| !done && o.id != objective.id && o.places.is_empty());
        for (need, count) in others.flat_map(|(o, _)| self.card().needs_of(o)) {
            let known = objective.needs.iter().any(|n| n.ids == need.ids)
                || found.iter().any(|(n, _)| n.ids == need.ids);
            if !known && found.len() < MAX {
                found.push((need, count));
            }
        }
        found
    }

    /// Noms des quêtes de la carte ; un clic ouvre la fiche. Celles qui sont masquées y restent,
    /// estompées, avec l'œil qui les remet.
    fn quest_names(&mut self, ui: &mut egui::Ui, map: &mut MapUi, all: &[QuestView], height: f32) {
        let lang = self.lang();
        let focus = self.focus();
        let listed = |v: &&QuestView| focus.is_none_or(|focus| v.quest.id == focus.id);
        let quests: Vec<_> = all.iter().filter(listed).collect();
        let hidden = |v: &QuestView| focus.is_none() && self.settings.quest_hidden(&v.quest.id);
        let shown = quests.iter().filter(|v| !hidden(v)).count();
        let frame = theme::glass_frame();
        frame.show(ui, |ui| {
            let open = self.settings.panel;
            ui.horizontal(|ui| {
                let mut toggle = fold_button(ui, open, 16.0);
                let text = format!("{} ({})", tr(lang, "Quêtes", "Quests"), shown);
                let label = egui::Label::new(RichText::new(text).size(12.5));
                toggle |= ui.add(label.sense(Sense::click()));
                let hint = tr(lang, "Raccourci : Q", "Shortcut: Q");
                if toggle.on_hover_text(hint).clicked() {
                    self.settings.panel = !open;
                }
            });
            if let Some(focus) = focus.filter(|_| open) {
                if quests.is_empty() {
                    let text = tr(
                        lang,
                        "rien à faire sur cette carte",
                        "nothing to do on this map",
                    );
                    let text = format!("{} : {text}", focus.name);
                    ui.label(RichText::new(text).size(12.5).color(GREY));
                }
                let text = tr(lang, "Montrer toutes les quêtes", "Show all quests");
                if ui.button(RichText::new(text).size(12.5)).clicked() {
                    self.shared.lock().settings.focus = None;
                    self.card().changed();
                }
            }
            if !open || quests.is_empty() {
                return;
            }
            if focus.is_none() && self.filter() != self.settings.filter {
                let text = tr(
                    lang,
                    "Aucune quête prise connue : les quêtes disponibles sont affichées.",
                    "No taken quest known: available quests are shown.",
                );
                ui.label(RichText::new(text).small().color(GREY));
            }
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| {
                    for view in quests {
                        ui.horizontal(|ui| {
                            trader_icon(ui, &mut map.tiles, &view.quest.trader);
                            let quest = view.quest;
                            let hidden = focus.is_none() && self.settings.quest_hidden(&quest.id);
                            if !hidden {
                                self.card().focus_button(ui, quest);
                            }
                            if hidden {
                                self.card().hide_button(ui, quest);
                            }
                            let suffix = quest_suffix(self.settings, view);
                            let color = match view.status {
                                _ if hidden => GREY,
                                Status::Taken | Status::Available => quest_color(&view.quest.id),
                                _ => GREY,
                            };
                            let text = RichText::new(format!("{}{suffix}", view.quest.name));
                            let label = egui::Label::new(text.size(12.5).color(color)).truncate();
                            let row = ui.add(label.sense(Sense::click()));
                            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
                            self.card().context(&row, view);
                            if row.clicked() {
                                map.selected = Some(view.quest.id.clone());
                            }
                        });
                    }
                });
        });
    }

    /// Centre la carte sur des endroits et passe au bon étage.
    fn go_to(&self, rect: egui::Rect, map: &mut MapUi, config: &MapConfig, places: &[&Place]) {
        let points: Vec<_> = places
            .iter()
            .map(|p| config.project(p.pos.x, p.pos.z))
            .collect();
        let (Some(first), Some(place)) = (points.first(), places.first()) else {
            return;
        };
        let area = points.iter().fold(
            Rect {
                min: *first,
                max: *first,
            },
            |area, p| Rect {
                min: Point {
                    x: area.min.x.min(p.x),
                    y: area.min.y.min(p.y),
                },
                max: Point {
                    x: area.max.x.max(p.x),
                    y: area.max.y.max(p.y),
                },
            },
        );
        let whole = Camera::fit(rect, config.world_rect()).zoom;
        let mut view = Camera::fit(rect, area);
        // Un peu de marge, sans coller au marqueur ni dézoomer plus que la carte entière.
        view.zoom = (view.zoom - 0.7).clamp(whole, whole + 3.0);
        map.views.insert(config.key.clone(), view);
        map.layer = floor_of(config, place.pos.x, place.pos.z, place.bottom, place.top);
    }

    /// Nouvelle position : bon étage et carte recentrée, sans toucher au zoom.
    fn follow(&self, rect: egui::Rect, map: &mut MapUi, game: &GameMap, config: &MapConfig) {
        if map.seen_fix == self.fixes {
            return;
        }
        let last = self.trail.last();
        let Some(fix) = last.filter(|f| f.map == game.normalized_name) else {
            return;
        };
        map.seen_fix = self.fixes;
        if !self.settings.follow {
            return;
        }
        let whole = Camera::fit(rect, config.world_rect());
        let zoom = map.views.get(&config.key).unwrap_or(&whole).zoom;
        let view = View {
            center: config.project(fix.pos.x, fix.pos.z),
            zoom,
        };
        map.views.insert(config.key.clone(), view);
        map.layer = floor_of(config, fix.pos.x, fix.pos.z, fix.pos.y, fix.pos.y);
    }

    /// Trajet et position du joueur.
    fn player(&self, painter: &egui::Painter, camera: Camera, config: &MapConfig, game: &GameMap) {
        let here = |fix: &&Fix| fix.map == game.normalized_name;
        let at = |x: f64, z: f64| camera.to_screen(config.project(x, z));
        let fixes: Vec<_> = self.trail.iter().filter(here).collect();
        let points: Vec<_> = fixes.iter().map(|f| at(f.pos.x, f.pos.z)).collect();
        let (Some(fix), Some(tip)) = (fixes.last(), points.last()) else {
            return;
        };
        for point in &points[..points.len() - 1] {
            painter.circle_filled(*point, 3.0, PLAYER.gamma_multiply(0.7));
        }
        let line = Stroke::new(2.0, PLAYER.gamma_multiply(0.45));
        painter.add(Shape::line(points.clone(), line));

        // La carte peut être tournée : la direction passe par la projection.
        let [x, z] = fix.facing;
        let ahead = at(fix.pos.x + x, fix.pos.z + z) - *tip;
        let edge = Stroke::new(2.0, Color32::WHITE);
        if ahead.length() < 1e-4 {
            // Regard à la verticale.
            painter.circle(*tip, 7.0, PLAYER, edge);
            return;
        }
        let front = ahead.normalized();
        let side = front.rot90();
        let shape = [
            front * 15.0,
            side * 9.0 - front * 9.0,
            front * -4.0,
            side * -9.0 - front * 9.0,
        ];
        let corners: Vec<_> = shape.iter().map(|v| *tip + *v).collect();
        // Deux triangles : la flèche n'est pas convexe.
        for half in [[0, 1, 2], [0, 2, 3]] {
            let points = half.map(|i| corners[i]).to_vec();
            painter.add(Shape::convex_polygon(points, PLAYER, Stroke::NONE));
        }
        painter.add(Shape::closed_line(corners, edge));
    }

    fn map(
        &mut self,
        ui: &mut egui::Ui,
        map: &mut MapUi,
        game: &GameMap,
        config: &MapConfig,
        quests: &[QuestView],
    ) {
        let rect = ui.available_rect_before_wrap();
        let whole = Camera::fit(rect, config.world_rect());
        // Un seul étage dessiné : s'y cadrer, plutôt que sur tout le bâtiment.
        let first = config
            .first_rect()
            .filter(|_| map.layer == config.first_layer);
        let start = first.map_or(whole, |r| Camera::fit(rect, r));
        let view = map.views.entry(config.key.clone()).or_insert(start);
        let mut camera = Camera { rect, view: *view };
        let response = ui.interact(rect, ui.scope_id().with("map"), Sense::click_and_drag());
        let pointer = response.hover_pos();

        if !self.settings.passthrough() {
            if response.dragged() {
                let delta = response.drag_delta();
                camera.view.center.x -= f64::from(delta.x) / camera.scale();
                camera.view.center.y -= f64::from(delta.y) / camera.scale();
            }
            if let Some(pointer) = pointer {
                let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
                let step = f64::from(scroll) / 120.0 + f64::from(pinch).log2();
                if step != 0.0 {
                    // Le point sous la souris ne bouge pas.
                    let fixed = camera.to_world(pointer);
                    camera.view.zoom = (camera.view.zoom + step).clamp(whole.zoom - 1.0, 9.0);
                    let moved = camera.to_world(pointer);
                    camera.view.center.x += fixed.x - moved.x;
                    camera.view.center.y += fixed.y - moved.y;
                }
            }
            // On ne peut pas perdre la carte hors de la fenêtre.
            let bounds = config.world_rect();
            let center = &mut camera.view.center;
            center.x = center.x.clamp(bounds.min.x, bounds.max.x);
            center.y = center.y.clamp(bounds.min.y, bounds.max.y);
            self.keyboard(ui, map, config);
        }
        map.views.insert(config.key.clone(), camera.view);

        let painter = ui.painter_at(rect);
        let sheets = sheets(config, self.settings.style, map.layer);
        map.tiles.draw(
            &painter,
            &sheets,
            camera.visible(),
            camera.scale(),
            self.opacity,
            |p| camera.to_screen(p),
        );

        if config.is_blank() {
            blank(&painter, camera, config, self.lang());
        }

        let mut hits = Vec::new();
        if self.settings.labels {
            self.labels(&painter, camera, config, map.layer);
        }
        // Sous les autres marqueurs, plus rares et plus importants.
        let container = self.containers(&painter, camera, config, map, game, pointer);
        let short = short_names(game);
        let mut bosses = Vec::new();
        for marker in game.markers.iter().filter(|m| self.is_shown(m, game)) {
            match &marker.spawn {
                Some(spawn) => {
                    // Zone partagée par plusieurs boss : dessinée une fois.
                    let same = |(_, s): &(&Marker, &Spawn)| s.center == spawn.center;
                    if bosses.iter().any(same) {
                        bosses.push((marker, spawn));
                        continue;
                    }
                    self.spawn_area(&painter, camera, config, map.layer, marker, spawn);
                    bosses.push((marker, spawn));
                }
                None => {
                    self.marker(
                        &painter, camera, config, map.layer, game, marker, &short, &mut hits,
                    );
                }
            }
        }
        // Les pastilles par-dessus toutes les zones.
        let mut places = Vec::new();
        for (marker, spawn) in bosses {
            let at = camera.to_screen(config.project(marker.pos.x, marker.pos.z));
            if !painter.clip_rect().expand(40.0).contains(at) {
                continue;
            }
            let shared = places
                .iter()
                .filter(|p: &&Pos2| p.distance(at) < 12.0)
                .count();
            places.push(at);
            let on = config.is_on(
                map.layer,
                marker.pos.x,
                marker.pos.z,
                marker.bottom,
                marker.top,
            );
            let boss = game.bosses.iter().find(|b| b.name == marker.key);
            let hit = self.boss(
                &painter,
                &mut map.tiles,
                (at, shared),
                marker,
                spawn,
                boss,
                on,
            );
            hits.push(hit);
        }
        if self.settings.quests {
            self.quest_markers(&painter, camera, config, map, game, quests, &mut hits);
        }
        if game.normalized_name == LABYRINTH
            && let Some(chamber) = map.labyrinth_chamber
            && let Some(catalog) = self.catalog()
        {
            self.labyrinth_spots(&painter, camera, config, map.layer, game, &catalog, chamber);
        }
        self.pinned(&painter, camera, config, map.layer, game, &mut hits);
        self.player(&painter, camera, config, game);
        let pins = self.far_exits(&painter, camera, config, game, &short);

        if self.settings.passthrough() {
            return;
        }
        hits.extend(container);
        let near = pointer.and_then(|pointer| {
            let distance = |hit: &&Hit| hit.at.distance(pointer);
            let close = hits.iter().rev().filter(|hit| {
                let reach = if hit.labyrinth_chamber.is_some() {
                    22.0
                } else {
                    REACH
                };
                distance(hit) < reach
            });
            close.min_by(|a, b| distance(a).total_cmp(&distance(b)))
        });
        if response.secondary_clicked() {
            let quest = near
                .and_then(|h| h.quest)
                .map(|q| What::Quest(q.to_owned()));
            let what = quest.or_else(|| near.and_then(|h| h.what.clone()));
            map.menu = Some(what.unwrap_or(What::Ground));
        }
        if let Some(what) = map.menu.clone() {
            response.context_menu(|ui| self.context(ui, map, game, config, quests, &what));
        }
        let near = near.filter(|_| !response.context_menu_opened());
        if let Some(hit) = near {
            let photo = hit.photo.map(|shot| self.photo(game, shot));
            let facts = match hit.photo {
                Some(Shot::Exit(marker)) => {
                    self.exit_facts(game, marker, self.meters_to(game, marker))
                }
                _ => hit.meters.map_or(Vec::new(), |m| self.travel(m, false)),
            };
            let key = match hit.photo {
                Some(Shot::Door(key)) => Some(key),
                _ => None,
            };
            if response.clicked()
                && let Some(chamber) = hit.labyrinth_chamber
            {
                map.labyrinth_chamber = Some(chamber);
                self.load_labyrinth_catalog();
                self.retry(GUIDE);
            }
            if let Some(Photo::Url(image, _)) = &photo {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    let caption = hit.title.clone();
                    let image = image.clone();
                    let mut state = self.shared.lock();
                    state.picture = Some(WikiImage { caption, ..image });
                    state.picture_key = key.map(str::to_owned);
                }
            } else if let Some(key) = key {
                // Sans photo, la fiche dit au moins où est la porte et à quoi sert la clé.
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    self.open_item(key);
                }
            }
            // Elle cacherait la photo ouverte.
            let chamber = hit.labyrinth_chamber;
            let guide = LABYRINTH_CHAMBERS
                .iter()
                .find(|c| chamber == Some(c.number));
            let picture = self.shared.lock().picture.is_some();
            if let Some(guide) = guide {
                // Déjà ouverte à côté.
                if !picture && map.labyrinth_chamber != chamber {
                    self.chamber_tooltip(ui.ctx(), rect, hit, guide, game, &mut map.tiles);
                }
            } else if !picture {
                let about = About {
                    photo,
                    facts,
                    go: false,
                };
                tooltip(ui.ctx(), rect, hit, about, &mut map.tiles, self.lang());
            }
            if hit.quest.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if hit.labyrinth_chamber.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let pin = pointer
            .filter(|_| near.is_none())
            .and_then(|pointer| pins.iter().find(|pin| pin.at.distance(pointer) < REACH));
        if let Some(pin) = pin {
            if self.shared.lock().picture.is_none() {
                let about = About {
                    photo: Some(self.photo(game, Shot::Exit(pin.marker))),
                    facts: self.exit_facts(game, pin.marker, pin.meters),
                    go: true,
                };
                let hit = self.plain_hit(pin.at, pin.marker, game);
                tooltip(ui.ctx(), rect, &hit, about, &mut map.tiles, self.lang());
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                let zoom = camera.view.zoom;
                let center = pin.world;
                map.views.insert(config.key.clone(), View { center, zoom });
                ui.ctx().request_repaint();
            }
            self.floors(ui, rect, map, config);
            credits(&painter, rect, config);
            return;
        }
        // Une photo s'ouvre sans fermer la fiche.
        if response.clicked() && near.is_none_or(|h| h.photo.is_none()) {
            map.selected = near.and_then(|h| h.quest).map(str::to_owned);
        }
        self.floors(ui, rect, map, config);
        credits(&painter, rect, config);
    }

    /// Menu du clic droit sur la carte.
    fn context(
        &mut self,
        ui: &mut egui::Ui,
        map: &mut MapUi,
        game: &GameMap,
        config: &MapConfig,
        quests: &[QuestView],
        what: &What,
    ) {
        let lang = self.lang();
        ui.set_min_width(190.0);
        let title = |ui: &mut egui::Ui, text: &str| {
            ui.label(RichText::new(text).size(12.5).color(GREY));
        };
        let hide = tr(lang, "Masquer de la carte", "Hide from the map");
        match what {
            What::Quest(id) => {
                if let Some(view) = quests.iter().find(|v| v.quest.id == *id) {
                    self.card().menu(ui, view);
                }
            }
            What::Kind(kind, key) => {
                title(ui, kind_name(lang, *kind));
                if let Some(key) = key
                    && ui.button(tr(lang, "Fiche de la clé", "Key page")).clicked()
                {
                    self.open_item(key);
                }
                if self.kind_shown(*kind, game) && ui.button(hide).clicked() {
                    self.toggle_kind(*kind, game);
                }
            }
            What::Boss(name) => {
                title(ui, name);
                if ui.button(hide).clicked() {
                    self.settings.toggle_boss(name);
                }
            }
            What::Loot(loot) => {
                title(ui, loot_name(lang, *loot));
                if ui.button(hide).clicked() {
                    self.settings.toggle_loot(*loot);
                }
            }
            What::Ground => {
                let text = tr(lang, "Voir toute la carte", "Show the whole map");
                if ui.button(text).clicked() {
                    map.views.remove(&config.key);
                }
                let text = tr(lang, "Choisir ce qui est affiché", "Choose what is shown");
                if ui.button(text).clicked() {
                    map.layers = true;
                }
                if !self.trail.is_empty()
                    && ui
                        .button(tr(lang, "Effacer le trajet", "Clear trail"))
                        .clicked()
                {
                    self.shared.lock().clear_trail();
                    self.repaint.request_repaint();
                }
                let hidden = |v: &&QuestView| self.settings.quest_hidden(&v.quest.id);
                let hidden: Vec<_> = quests.iter().filter(hidden).map(|v| &v.quest.id).collect();
                if !hidden.is_empty() {
                    let text = tr(
                        lang,
                        "Remettre les quêtes masquées",
                        "Put hidden quests back",
                    );
                    if ui.button(format!("{text} ({})", hidden.len())).clicked() {
                        let mut state = self.shared.lock();
                        for id in hidden {
                            state.settings.toggle_quest(id);
                        }
                        drop(state);
                        self.card().changed();
                    }
                }
            }
        }
    }

    /// Sorties montrées mais hors de la vue : leur icône au bord, dans leur direction, avec la
    /// distance au joueur si elle est connue, et leur nom selon les réglages.
    fn far_exits<'d>(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        game: &'d GameMap,
        short: &HashMap<&str, String>,
    ) -> Vec<Far<'d>> {
        let rect = camera.rect;
        let inner = rect.shrink(14.0);
        if inner.width() < 60.0 || inner.height() < 60.0 {
            return Vec::new();
        }
        let middle = rect.center();
        // Les panneaux posés sur la carte cacheraient les repères.
        let mut panels = Vec::new();
        if !self.settings.passthrough() {
            let ids = ["map-corner", "map-status"].map(egui::Id::unique);
            let areas = ids.map(|id| painter.ctx().memory(|m| m.area_rect(id)));
            panels.extend(areas.into_iter().flatten());
            panels.extend(floors_area(painter.ctx(), rect, config));
        }
        panels.extend(self.clock_area(rect));
        let mut exits = Vec::new();
        for marker in game.markers.iter().filter(|m| is_exit(m.kind)) {
            if !self.is_shown(marker, game) {
                continue;
            }
            let world = config.project(marker.pos.x, marker.pos.z);
            let target = camera.to_screen(world);
            if rect.contains(target) {
                continue;
            }
            let meters = self.meters_to(game, marker);
            let rank = meters.unwrap_or(f64::from(target.distance(middle)));
            exits.push((rank, meters, marker, world, target));
        }
        // La plus proche est la mieux placée, et garde son texte si la place manque.
        exits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut pins: Vec<Far> = Vec::new();
        for (_, meters, marker, world, target) in exits {
            let ideal = edge_point(inner, &panels, target);
            // Le long du bord, là où il reste de la place.
            let flat =
                (ideal.y - inner.top()).abs() < 1.0 || (ideal.y - inner.bottom()).abs() < 1.0;
            let slide = if flat { Vec2::X } else { Vec2::Y };
            let step = BADGE + 7.0;
            let free = |at: &Pos2| {
                inner.expand(1.0).contains(*at)
                    && pins.iter().all(|p| p.at.distance(*at) >= step - 1.0)
                    && !panels.iter().any(|p| p.shrink(1.0).contains(*at))
            };
            let mut tries = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0].into_iter();
            let Some(at) = tries.find_map(|n| Some(ideal + slide * n * step).filter(free)) else {
                continue;
            };
            pins.push(Far {
                at,
                world,
                marker,
                meters,
            });
        }
        let mut taken: Vec<egui::Rect> = Vec::new();
        for pin in &pins {
            let (at, marker) = (pin.at, pin.marker);
            let color = kind_color(marker.kind);
            let front = (camera.to_screen(pin.world) - at).normalized();
            let side = front.rot90();
            let tip = vec![
                at + front * (BADGE / 2.0 + 9.0),
                at + front * (BADGE / 2.0 + 1.0) + side * 6.0,
                at + front * (BADGE / 2.0 + 1.0) - side * 6.0,
            ];
            let edge = Stroke::new(1.0, Color32::from_black_alpha(220));
            painter.add(Shape::convex_polygon(tip, color, edge));
            badge(painter, at, marker, color);
            let name = shown_name(self.settings.far_names, marker, short);
            let distance = pin.meters.map(|m| format!("{m:.0} m"));
            let text = match (name, distance) {
                (Some(name), Some(distance)) => format!("{name} {distance}"),
                (Some(name), None) => name.to_owned(),
                (None, Some(distance)) => distance,
                (None, None) => continue,
            };
            let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), color);
            // Vers l'intérieur, à côté de l'icône.
            let half = galley.size() / 2.0;
            let reach = half + Vec2::splat(BADGE / 2.0 + 5.0);
            let away = at - inner.center();
            let sides = (away.x.abs() / inner.width()) > (away.y.abs() / inner.height());
            let center = if sides {
                at - Vec2::new(reach.x * away.x.signum(), 0.0)
            } else {
                at - Vec2::new(0.0, reach.y * away.y.signum())
            };
            let mut place = egui::Rect::from_center_size(center, galley.size()).expand(2.0);
            let room = rect.shrink(4.0);
            place = place.translate(Vec2::new(
                (room.left() - place.left()).max(0.0) + (room.right() - place.right()).min(0.0),
                (room.top() - place.top()).max(0.0) + (room.bottom() - place.bottom()).min(0.0),
            ));
            let hidden = |other: &egui::Rect| other.intersects(place);
            let mut others = pins.iter().map(|p| p.at).filter(|p| *p != at);
            let on_icon = others.any(|p| place.expand(BADGE / 2.0).contains(p));
            if on_icon || taken.iter().any(hidden) || panels.iter().any(hidden) {
                continue;
            }
            painter.rect_filled(place, 2.0, Color32::from_black_alpha(170));
            painter.galley(place.min + Vec2::splat(2.0), galley, color);
            taken.push(place);
        }
        pins
    }

    /// Extractions de la partie connues : elles seules, même si leur type est décoché.
    fn is_shown(&self, marker: &Marker, game: &GameMap) -> bool {
        // Le même véhicule sous deux noms : un seul suffit.
        if is_extract(marker.kind)
            && exit_twin(&game.markers, marker).is_some_and(|twin| self.is_shown(twin, game))
        {
            return false;
        }
        let extract = is_extract(marker.kind);
        match self.exits {
            Some(exits) if extract && !self.all_exits && exits.map == game.normalized_name => {
                let mine =
                    |(kind, key): &(Kind, String)| *kind == marker.kind && *key == marker.key;
                exits.keys.iter().any(mine)
            }
            None if !self.all_exits && self.other_side(marker.kind, game) => false,
            _ if self.scav_exit(marker.kind, game) => true,
            _ if marker.kind == Kind::Boss => self.settings.bosses.contains(&marker.key),
            _ => self.kind_shown(marker.kind, game),
        }
    }

    /// Le Labyrinthe a ses propres interrupteurs, allumés à l'arrivée : ceux des autres cartes ne
    /// changent pas.
    fn kind_shown(&self, kind: Kind, game: &GameMap) -> bool {
        if game.normalized_name == LABYRINTH && LABYRINTH_KINDS.contains(&kind) {
            !self.settings.labyrinth_off.contains(&kind)
        } else {
            self.settings.shown.contains(&kind)
        }
    }

    fn toggle_kind(&mut self, kind: Kind, game: &GameMap) {
        if game.normalized_name == LABYRINTH && LABYRINTH_KINDS.contains(&kind) {
            self.settings.toggle_labyrinth(kind);
        } else {
            self.settings.toggle(kind);
        }
    }

    /// En Scav, les sorties utiles se montrent même si leur case est décochée, comme elle l'est au
    /// départ.
    fn scav_exit(&self, kind: Kind, game: &GameMap) -> bool {
        let here = self.side.as_ref();
        here.is_some_and(|(side, map)| *side == Side::Scav && *map == game.normalized_name)
            && matches!(kind, Kind::ExtractScav | Kind::ExtractShared)
    }

    /// Extraction de l'autre camp, inutile dans cette partie.
    fn other_side(&self, kind: Kind, game: &GameMap) -> bool {
        let here = self.side.as_ref();
        let side = here.filter(|(_, map)| *map == game.normalized_name);
        match side {
            Some((Side::Pmc, _)) => kind == Kind::ExtractScav,
            Some((Side::Scav, _)) => kind == Kind::ExtractPmc,
            None => false,
        }
    }

    /// Mesure de la vitesse, lancée depuis les réglages : quoi faire maintenant.
    fn measure_status(&self, ui: &mut egui::Ui) {
        let Some(measure) = self.shared.lock().measure.clone() else {
            return;
        };
        let lang = self.lang();
        let (text, color) = measure_text(lang, &measure);
        theme::glass_frame().show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let hint = tr(lang, "Fermer", "Dismiss");
                if cross(ui).on_hover_text(hint).clicked() {
                    self.shared.lock().measure = None;
                    self.repaint.request_repaint();
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let text = RichText::new(text).size(11.5).color(color);
                    ui.add(egui::Label::new(text).wrap());
                });
            });
        });
    }

    /// Où en est la lecture des extractions, et de quoi les remontrer toutes.
    fn exit_status(&self, ui: &mut egui::Ui, game: &GameMap) {
        let lang = self.lang();
        let small = |text: String, color| RichText::new(text).size(11.5).color(color);
        let here = self.exits.filter(|e| e.map == game.normalized_name);
        if let Some(exits) = here {
            let count = exits.keys.len();
            let mine = tr(lang, "Extractions de la partie", "Raid extracts");
            let (text, hint) = if self.all_exits {
                (
                    tr(lang, "Toutes les extractions", "All extracts").to_owned(),
                    tr(
                        lang,
                        "N'afficher que celles de la partie",
                        "Only show this raid's extracts",
                    ),
                )
            } else {
                (
                    format!("{mine} ({count})"),
                    tr(lang, "Afficher toutes les extractions", "Show all extracts"),
                )
            };
            let text = small(text, kind_color(Kind::ExtractPmc));
            if ui.button(text).on_hover_text(hint).clicked() {
                self.shared.lock().all_exits = !self.all_exits;
                self.repaint.request_repaint();
            }
        }
        let side = self.side.as_ref();
        if let Some((side, _)) =
            side.filter(|(_, map)| here.is_none() && *map == game.normalized_name)
        {
            let kind = match side {
                Side::Pmc => Kind::ExtractPmc,
                Side::Scav => Kind::ExtractScav,
            };
            let (text, hint) = if self.all_exits {
                (
                    tr(lang, "Toutes les extractions", "All extracts"),
                    tr(
                        lang,
                        "Cacher celles de l'autre camp",
                        "Hide the other side's",
                    ),
                )
            } else {
                (
                    kind_name(lang, kind),
                    tr(lang, "Afficher toutes les extractions", "Show all extracts"),
                )
            };
            let text = small(text.to_owned(), kind_color(kind));
            if ui.button(text).on_hover_text(hint).clicked() {
                self.shared.lock().all_exits = !self.all_exits;
                self.repaint.request_repaint();
            }
        }
        let missed = matches!(self.exit_scan, ExitScan::Missed);
        let text = match self.exit_scan {
            ExitScan::Off => return,
            ExitScan::Until(_) => tr(
                lang,
                "Lecture des extractions en cours. Pour afficher la liste dans le jeu : touche O, \
                 deux fois.",
                "Reading the extracts. To show the list in the game: O key, twice.",
            ),
            ExitScan::Missed => tr(
                lang,
                "Extractions non détectées. Pour relancer la lecture : ⟳, puis touche O deux fois \
                 dans le jeu. La carte ne doit pas recouvrir la liste.",
                "Extracts not detected. To read them again: ⟳, then the O key twice in the game. \
                 The map must not cover the list.",
            ),
        };
        let frame = theme::glass_frame();
        frame.show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let hint = tr(lang, "Fermer", "Dismiss");
                if missed && cross(ui).on_hover_text(hint).clicked() {
                    self.shared.lock().exit_scan = ExitScan::Off;
                    self.repaint.request_repaint();
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add(egui::Label::new(small(text.to_owned(), WAITING)).wrap());
                });
            });
        });
    }

    fn keyboard(&mut self, ui: &egui::Ui, map: &mut MapUi, config: &MapConfig) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Q)) {
            self.settings.panel = !self.settings.panel;
        }
        // L'image ouverte se ferme d'abord.
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.shared.lock().picture.is_none() {
            if map.labyrinth_chamber.take().is_some() {
                // Fermer d'abord la fiche du puzzle.
            } else if map.layers {
                map.layers = false;
            } else {
                map.selected = None;
            }
        }
        let step = ui.input(|i| {
            i32::from(i.key_pressed(egui::Key::PageUp))
                - i32::from(i.key_pressed(egui::Key::PageDown))
        });
        if step != 0 {
            let floors = config.floors();
            let current = floors.iter().position(|f| *f == map.layer).unwrap_or(0) as i32;
            let next = (current + step).clamp(0, floors.len() as i32 - 1);
            map.layer = floors[next as usize];
        }
    }

    /// Boutons d'étage, le plus haut en haut, en bas à droite de la carte.
    fn floors(&self, ui: &mut egui::Ui, rect: egui::Rect, map: &mut MapUi, config: &MapConfig) {
        let Some(area) = floors_area(ui.ctx(), rect, config) else {
            return;
        };
        let mut button = |ui: &mut egui::Ui, floor: Option<usize>| {
            let name = match floor {
                Some(i) => floor_name(self.lang(), Some(&config.layers[i].name)),
                None => floor_name(self.lang(), config.base_label.as_deref()),
            };
            let button = egui::Button::new(name).selected(map.layer == floor);
            if ui.add(button).clicked() {
                map.layer = floor;
            }
        };
        let floors = config.floors();
        let fits = area.height() >= floors.len() as f32 * FLOOR;
        let builder = egui::UiBuilder::new().max_rect(area);
        if fits {
            // Posés sur le bas, le plus bas d'abord.
            let layout = Layout::bottom_up(Align::Max);
            let mut ui = ui.new_child(builder.layout(layout));
            ui.spacing_mut().item_spacing.y = 3.0;
            for floor in floors {
                button(&mut ui, floor);
            }
            return;
        }
        let mut child = ui.new_child(builder);
        egui::ScrollArea::vertical().show(&mut child, |ui| {
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for floor in floors.into_iter().rev() {
                    button(ui, floor);
                }
            });
        });
    }

    /// Temps restant de la partie, en haut à droite. Montré aussi quand la souris traverse.
    fn clock(&self, ui: &egui::Ui, rect: egui::Rect) {
        let (Some(end), Some(area)) = (self.raid_end, self.clock_area(rect)) else {
            return;
        };
        let left = end.saturating_duration_since(Instant::now());
        let color = match left.as_secs() {
            0..300 => theme::RED,
            300..600 => theme::GOLD,
            _ => theme::BRIGHT,
        };
        let painter = ui.painter();
        painter.rect_filled(area, 0.0, theme::glass());
        let edge = egui::Rect::from_min_max(area.min, Pos2::new(area.left() + 2.0, area.bottom()));
        painter.rect_filled(edge, 0.0, color);
        let font = theme::heavy(19.0);
        let text = time_left(left);
        painter.text(area.center(), Align2::CENTER_CENTER, text, font, color);
        // À la prochaine seconde.
        let next = Duration::from_millis(u64::from(left.subsec_millis()) + 5);
        ui.ctx().request_repaint_after(next);
    }

    fn clock_area(&self, rect: egui::Rect) -> Option<egui::Rect> {
        self.raid_end.filter(|end| *end > Instant::now())?;
        // À gauche du cadenas, quand il est là.
        let padlock = self.settings.locked && !self.settings.click_through;
        let right = if padlock { 42.0 } else { 10.0 };
        let size = Vec2::new(82.0, 30.0);
        let corner = rect.right_top() + Vec2::new(-right - size.x, 10.0);
        Some(egui::Rect::from_min_size(corner, size))
    }

    fn labels(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        layer: Option<usize>,
    ) {
        for label in &config.labels {
            let at = camera.to_screen(config.project(label.x, label.z));
            // Une étiquette sans hauteur vaut pour tous les étages.
            let height = (label.bottom.is_finite() || label.top.is_finite())
                && !config.is_on(layer, label.x, label.z, label.bottom, label.top);
            if height || !painter.clip_rect().contains(at) {
                continue;
            }
            let text = place_name(self.lang(), label);
            let size = (label.size / 100.0 * 12.0).clamp(8.0, 18.0) as f32;
            let color = Color32::from_white_alpha(200).gamma_multiply(self.opacity.max(0.6));
            let font = FontId::proportional(size);
            let shadow = Color32::from_black_alpha(200);
            let angle = label.rotation.to_radians() as f32;
            for (offset, color) in [(Vec2::splat(1.0), shadow), (Vec2::ZERO, color)] {
                let galley = painter.layout_no_wrap(text.clone(), font.clone(), color);
                let half = egui::emath::Rot2::from_angle(angle) * (galley.size() / 2.0);
                let shape = egui::epaint::TextShape::new(at - half + offset, galley, color);
                painter.add(shape.with_angle(angle));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn marker<'d>(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        layer: Option<usize>,
        game: &GameMap,
        marker: &'d Marker,
        short: &HashMap<&str, String>,
        hits: &mut Vec<Hit<'d>>,
    ) {
        let on = config.is_on(layer, marker.pos.x, marker.pos.z, marker.bottom, marker.top);
        let color = fade(kind_color(marker.kind), on);
        let at = camera.to_screen(config.project(marker.pos.x, marker.pos.z));
        if marker.kind == Kind::Hazard {
            outline(painter, camera, config, &marker.outline, color);
        }
        if !painter.clip_rect().expand(20.0).contains(at) {
            return;
        }
        let edge = Stroke::new(1.5, fade(Color32::from_black_alpha(220), on));
        let square = |size: f32| egui::Rect::from_center_size(at, Vec2::splat(size));
        match marker.kind {
            Kind::ExtractPmc | Kind::ExtractScav | Kind::ExtractShared | Kind::Transit => {
                badge(painter, at, marker, color);
            }
            Kind::Lock | Kind::Switch => {
                painter.rect(square(8.0), 1.0, color, edge, egui::StrokeKind::Outside);
            }
            Kind::Boss | Kind::SpawnPmc | Kind::SpawnScav | Kind::Hazard => {
                painter.circle(at, 3.5, color, edge);
            }
        }
        // Les sorties doivent se lire sans la souris, surtout en mode verrouillé.
        let exit = is_exit(marker.kind);
        if exit && let Some(name) = shown_name(self.settings.exit_names, marker, short) {
            // Entier même au bord de la carte.
            let font = FontId::proportional(11.0);
            let half = painter
                .layout_no_wrap(name.to_owned(), font, color)
                .size()
                .x
                / 2.0
                + 3.0;
            let clip = painter.clip_rect();
            let x = at.x.min(clip.right() - half).max(clip.left() + half);
            let at = Pos2::new(x, at.y + BADGE / 2.0 + 3.0);
            shadowed(painter, at, name, 11.0, color);
        }
        hits.push(self.plain_hit(at, marker, game));
    }

    /// Marqueur survolé : son nom, sa sorte, et la photo à chercher.
    fn plain_hit<'d>(&self, at: Pos2, marker: &'d Marker, game: &GameMap) -> Hit<'d> {
        let door = marker.kind == Kind::Lock && !marker.key.is_empty();
        let chamber = labyrinth_chamber(game, marker);
        let photo = if door {
            Some(Shot::Door(&marker.key))
        } else {
            is_exit(marker.kind).then_some(Shot::Exit(marker))
        };
        let kind = kind_name(self.lang(), marker.kind).to_owned();
        let (title, lines) = if let Some(chamber) = chamber {
            let guide = &LABYRINTH_CHAMBERS[usize::from(chamber - 1)];
            let title = format!(
                "{} · {} {} — {}",
                kind_name(self.lang(), marker.kind),
                tr(self.lang(), "chambre", "chamber"),
                chamber,
                tr(self.lang(), guide.name_fr, guide.name_en)
            );
            (title, Vec::new())
        } else if marker.name.is_empty() {
            (kind, vec![])
        } else {
            (marker.name.clone(), vec![kind])
        };
        Hit {
            at,
            title,
            lines,
            needs: Vec::new(),
            others: Vec::new(),
            quest: None,
            trader: None,
            photo,
            what: Some(What::Kind(marker.kind, door.then(|| marker.key.clone()))),
            labyrinth_chamber: chamber,
            meters: None,
        }
    }

    /// Zone d'un boss : ses points d'apparition connus et le cercle qui les contient.
    fn spawn_area(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        layer: Option<usize>,
        marker: &Marker,
        spawn: &Spawn,
    ) {
        let at = |x: f64, z: f64| camera.to_screen(config.project(x, z));
        let [x, z] = spawn.center;
        let center = at(x, z);
        let radius = center.distance(at(x + spawn.radius, z));
        if !painter.clip_rect().expand(radius).contains(center) {
            return;
        }
        let on = config.is_on(layer, marker.pos.x, marker.pos.z, marker.bottom, marker.top);
        let red = fade(kind_color(Kind::Boss), on);
        // Plus petit que la pastille : il ne dirait rien.
        if radius > 16.0 {
            let edge = Stroke::new(1.5, red.gamma_multiply(0.8));
            painter.circle(center, radius, red.gamma_multiply(0.08), edge);
            for spot in &spawn.spots {
                painter.circle_filled(at(spot.x, spot.z), 2.5, red);
            }
        }
    }

    /// Pastille d'un boss : portrait, nom et chance de le trouver dans cette zone.
    #[allow(clippy::too_many_arguments)]
    fn boss<'d>(
        &self,
        painter: &egui::Painter,
        tiles: &mut Tiles,
        (at, shared): (Pos2, usize),
        marker: &Marker,
        spawn: &Spawn,
        boss: Option<&Boss>,
        on: bool,
    ) -> Hit<'d> {
        const RADIUS: f32 = 15.0;
        let lang = self.lang();
        let red = fade(kind_color(Kind::Boss), on);
        // Plusieurs boss au même endroit : côte à côte, et leurs noms l'un sous l'autre.
        let shift = Vec2::new(shared as f32 * (RADIUS * 2.0 + 3.0), 0.0);
        let portrait = boss.and_then(|b| b.portrait.as_ref());
        let texture = portrait.and_then(|url| match tiles.image(url) {
            Image::Ready(texture, _) => Some(texture),
            _ => None,
        });
        let tint = Color32::from_white_alpha(if on { 255 } else { 110 });
        disc(
            painter,
            at + shift,
            RADIUS,
            texture,
            Stroke::new(2.0, red),
            tint,
        );
        let chance = format!("{:.0} %", spawn.chance * 100.0);
        let name = format!("{} {chance}", marker.name);
        let down = Vec2::new(0.0, RADIUS + 3.0 + 16.0 * shared as f32);
        let galley = painter.layout_no_wrap(name, theme::heavy(12.0), red);
        let place = Align2::CENTER_TOP.anchor_size(at + down, galley.size());
        let back = fade(Color32::from_black_alpha(190), on);
        painter.rect_filled(place.expand2(Vec2::new(4.0, 0.0)), 0.0, back);
        painter.galley(place.min, galley, red);
        let mut lines = vec![format!(
            "{} {chance}",
            tr(
                lang,
                "Chance de le trouver dans cette zone :",
                "Chance to find it in this area:"
            )
        )];
        let spots = spawn.spots.len();
        lines.push(match lang {
            Lang::Fr if spots == 1 => "1 point d'apparition connu".to_owned(),
            Lang::En if spots == 1 => "1 known spawn point".to_owned(),
            Lang::Fr => format!(
                "{spots} points d'apparition connus, dans un rayon de {:.0} m",
                spawn.radius
            ),
            Lang::En => format!("{spots} known spawn points, within {:.0} m", spawn.radius),
        });
        Hit {
            at: at + shift,
            title: marker.name.clone(),
            lines,
            needs: Vec::new(),
            others: Vec::new(),
            quest: None,
            trader: None,
            photo: None,
            what: Some(What::Boss(marker.key.clone())),
            labyrinth_chamber: None,
            meters: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn quest_markers<'d>(
        &self,
        painter: &egui::Painter,
        camera: Camera,
        config: &MapConfig,
        map: &mut MapUi,
        game: &GameMap,
        quests: &[QuestView<'d>],
        hits: &mut Vec<Hit<'d>>,
    ) {
        // Dessinés après tous les points, la quête choisie d'abord.
        let mut labels = Vec::new();
        for view in quests {
            let quest = view.quest;
            let selected = map.selected.as_ref() == Some(&quest.id);
            let color = quest_color(&quest.id);
            let numbers = numbers_of(view, game);
            let mut shown = self.shown_objectives(map.selected.as_deref(), view);
            if selected {
                let asked = view.objectives.iter().filter(|(o, done)| {
                    !done && map.recalled.contains(&o.id) && shown.iter().all(|s| s.id != o.id)
                });
                let asked: Vec<_> = asked.map(|(o, _)| *o).collect();
                shown.extend(asked);
            }
            let spots = spots(shown, game);
            for Spot { place, objectives } in spots {
                let on = config.is_on(map.layer, place.pos.x, place.pos.z, place.bottom, place.top);
                let color = fade(color, on);
                outline(painter, camera, config, &place.outline, color);
                let at = camera.to_screen(config.project(place.pos.x, place.pos.z));
                if !painter.clip_rect().expand(20.0).contains(at) {
                    continue;
                }
                let mut needs: Vec<(&Need, u32)> = Vec::new();
                for need in objectives.iter().flat_map(|o| self.card().needs_of(o)) {
                    if !needs.iter().any(|(n, _)| n.ids == need.0.ids) {
                        needs.push(need);
                    }
                }
                let number = numbers.get(objectives[0].id.as_str());
                let label = number.map_or("!".to_owned(), usize::to_string);
                // L'objet à poser ou à trouver ici dit plus qu'un point.
                let main = needs.iter().min_by_key(|(need, _)| match need.kind {
                    NeedKind::Item => 0,
                    NeedKind::Find => 1,
                    NeedKind::Key => 2,
                    NeedKind::Weapon => 3,
                });
                let icon = main.and_then(|(need, _)| map.tiles.icon(need.ids.first()?));
                quest_spot(painter, at, icon, &label, color, selected, on);
                let mut lines: Vec<_> = objectives.iter().map(|o| o.text.clone()).collect();
                lines.dedup();
                let same = objectives[0].places.iter().filter(|p| p.map == game.id);
                let same = same.count();
                if same > 1 {
                    let text = tr(
                        self.lang(),
                        "endroits pour cet objectif",
                        "places for this objective",
                    );
                    lines.push(format!("{same} {text}"));
                }
                let near = nearest_label(self.lang(), config, place);
                if let Some(near) = near {
                    lines.push(format!("{} {near}", tr(self.lang(), "Près de :", "Near:")));
                }
                if !on {
                    let floor = floor_of(config, place.pos.x, place.pos.z, place.bottom, place.top);
                    let name = match floor {
                        Some(i) => floor_name(self.lang(), Some(&config.layers[i].name)),
                        None => floor_name(self.lang(), config.base_label.as_deref()),
                    };
                    lines.push(format!("{} {name}", tr(self.lang(), "Niveau :", "Floor:")));
                }
                if self.settings.quest_labels && (selected || (on && number.is_some())) {
                    let mut text = short_text(&objectives[0].text, &game.name);
                    // « à l'endroit spécifié » : le lieu le plus proche en dit plus.
                    let vague = ["spécifié", "specified", "designated"];
                    if let Some(near) = near.filter(|_| vague.iter().any(|w| text.contains(w))) {
                        text = format!("{text} ({near})");
                    }
                    labels.push((!selected, &quest.id, text, at, color));
                }
                let mut others = self.other_needs(view, objectives[0]);
                others.retain(|(need, _)| !needs.iter().any(|(n, _)| n.ids == need.ids));
                hits.push(Hit {
                    at,
                    title: quest.name.clone(),
                    lines,
                    needs,
                    others,
                    quest: Some(&quest.id),
                    trader: Some(&quest.trader),
                    photo: None,
                    what: None,
                    labyrinth_chamber: None,
                    meters: self.meters_from(game, &place.pos),
                });
            }
        }
        labels.sort_by_key(|(other, ..)| *other);
        let mut taken: Vec<egui::Rect> = Vec::new();
        let mut written: Vec<(&String, String)> = Vec::new();
        for (_, quest, text, at, color) in labels {
            // Les endroits possibles d'un même objectif ont le même nom : une fois suffit.
            if written.iter().any(|(q, t)| *q == quest && *t == text) {
                continue;
            }
            let font = FontId::proportional(11.0);
            let galley = painter.layout(text.clone(), font.clone(), color, 170.0);
            let half = galley.size().y / 2.0;
            let mut corner = at + Vec2::new(12.0, -half);
            if corner.x + galley.size().x > painter.clip_rect().right() {
                corner = at - Vec2::new(12.0 + galley.size().x, half);
            }
            let place = egui::Rect::from_min_size(corner, galley.size()).expand(2.0);
            // Plus de place en zoomant.
            if taken.iter().any(|other| other.intersects(place)) {
                continue;
            }
            painter.rect_filled(place, 3.0, Color32::from_black_alpha(170));
            painter.galley(corner, galley, color);
            taken.push(place);
            written.push((quest, text));
        }
    }
}

/// Point de quête : l'objet concerné dans un cadre à la couleur de la quête, ou un simple disque.
fn quest_spot(
    painter: &egui::Painter,
    at: Pos2,
    icon: Option<egui::TextureId>,
    label: &str,
    color: Color32,
    selected: bool,
    on: bool,
) {
    let black = fade(Color32::BLACK, on);
    let white = Stroke::new(2.0, fade(Color32::WHITE, on));
    let Some(icon) = icon else {
        if selected {
            painter.circle_stroke(at, 13.0, white);
        }
        painter.circle(at, 8.0, color, Stroke::new(1.5, black));
        let font = FontId::proportional(13.0);
        painter.text(at, Align2::CENTER_CENTER, label, font, black);
        return;
    };
    let rect = egui::Rect::from_center_size(at, Vec2::splat(26.0));
    let outside = egui::StrokeKind::Outside;
    if selected {
        painter.rect_stroke(rect.expand(2.0), 0.0, white, outside);
    }
    let edge = Stroke::new(2.0, color);
    painter.rect(rect, 0.0, fade(theme::BLACK, on), edge, outside);
    let uv = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let tint = Color32::from_white_alpha(if on { 255 } else { 90 });
    painter.image(icon, rect, uv, tint);
    tag(painter, rect.left_top(), label, 11.0, color, black);
}

/// Lieu écrit sur la carte le plus proche d'un point, s'il est vraiment à côté.
fn nearest_label<'a>(lang: Lang, config: &'a MapConfig, place: &Place) -> Option<&'a str> {
    /// En mètres.
    const REACH: f64 = 60.0;
    let distance = |l: &tmo_core::Label| (l.x - place.pos.x).hypot(l.z - place.pos.z);
    // Pas une salle d'un autre étage.
    let level = |l: &tmo_core::Label| place.top >= l.bottom && place.bottom < l.top;
    let near = config.labels.iter();
    let near = near.filter(|l| distance(l) < REACH && level(l));
    let label = near.min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    Some(place_name(lang, label).trim())
}

fn places_on<'d>(objective: &'d Objective, game: &GameMap) -> impl Iterator<Item = &'d Place> {
    objective.places.iter().filter(|p| p.map == game.id)
}

/// Un point de quête : tous les objectifs à remplir au même endroit.
struct Spot<'a> {
    place: &'a Place,
    objectives: Vec<&'a Objective>,
}

fn spots<'a>(objectives: Vec<&'a Objective>, game: &GameMap) -> Vec<Spot<'a>> {
    let mut spots: Vec<Spot> = Vec::new();
    for objective in objectives {
        for place in objective.places.iter().filter(|p| p.map == game.id) {
            // Deux endroits proches d'un même objectif restent séparés.
            let near = spots.iter_mut().find(|spot| {
                same_spot(spot.place, place) && spot.objectives.iter().all(|o| o.id != objective.id)
            });
            match near {
                Some(spot) => spot.objectives.push(objective),
                None => spots.push(Spot {
                    place,
                    objectives: vec![objective],
                }),
            }
        }
    }
    spots
}

/// Niveau à afficher pour voir un élément ; le niveau de base est préféré s'il convient.
pub fn floor_of(config: &MapConfig, x: f64, z: f64, bottom: f64, top: f64) -> Option<usize> {
    if config.is_on(None, x, z, bottom, top) {
        return None;
    }
    config.layer_at(x, z, bottom, top)
}

/// Largeur d'une case nommée : cinq par rangée dans le panneau d'affichage.
const TILE: f32 = 60.0;

/// Titre d'un groupe du panneau d'affichage ; renvoie sa place.
fn heading(ui: &mut egui::Ui, text: &str) -> egui::Rect {
    ui.add_space(4.0);
    let text = RichText::new(text).size(13.5).color(theme::BRIGHT);
    ui.label(text).rect
}

/// Case à image du panneau d'affichage : coin replié quand elle est active, estompée sinon.
fn tile(
    ui: &mut egui::Ui,
    size: Vec2,
    on: bool,
    text: &str,
    picture: impl FnOnce(&egui::Painter, egui::Rect),
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, edge, ink) = look(on, response.hovered(), true);
    let inside = egui::StrokeKind::Inside;
    let mut painter = ui.painter_at(rect);
    painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), inside);
    let mut place = rect.shrink(4.0);
    if !text.is_empty() {
        // Un nom un peu long rétrécit ; au-delà, il est abrégé.
        let room = rect.width() - 6.0;
        let whole = painter.layout_no_wrap(text.to_owned(), FontId::proportional(11.0), ink);
        let font = FontId::proportional((11.0 * room / whole.size().x).clamp(9.5, 11.0));
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = painter.layout_job(job);
        place.max.y -= galley.size().y;
        let left = (rect.width() - galley.size().x) / 2.0;
        let at = rect.left_bottom() + Vec2::new(left.max(3.0), -galley.size().y - 3.0);
        painter.galley(at, galley, ink);
    }
    let side = place.width().min(place.height());
    let place = egui::Rect::from_center_size(place.center(), Vec2::splat(side));
    if on {
        theme::fold(&painter, rect, 7.0);
    } else if !response.hovered() {
        painter.multiply_opacity(0.5);
    }
    picture(&painter, place);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// « 60 % », ou « 30–40 % » si plusieurs groupes ont des chances différentes.
pub(crate) fn chance_text(chances: &[f64]) -> Option<String> {
    let percent = |chance: &f64| format!("{:.0}", chance * 100.0);
    let (most, least) = (percent(chances.first()?), percent(chances.last()?));
    Some(if most == least {
        format!("{most} %")
    } else {
        format!("{least}–{most} %")
    })
}

/// Portrait, nom et chance d'apparition d'un boss ; le détail est au survol.
/// Vrai si un clic demande de montrer ou de cacher ses lieux d'apparition.
fn boss_tile(
    ui: &mut egui::Ui,
    tiles: &mut Tiles,
    boss: &Boss,
    places: usize,
    on: bool,
    lang: Lang,
) -> bool {
    let can = places > 0;
    let day = chance_text(&boss.day);
    let night = chance_text(&boss.night);
    let size = Vec2::new(TILE, 58.0);
    let tile = ui.add_enabled_ui(can, |ui| {
        tile(ui, size, on && can, &boss.name, |painter, rect| {
            if let Some(url) = &boss.portrait {
                paint_image(painter, rect, tiles, url);
            }
            let ink = if day.is_none() {
                Color32::from_rgb(140, 170, 255)
            } else {
                theme::BRIGHT
            };
            if let Some(chance) = day.as_ref().or(night.as_ref()) {
                let font = theme::heavy(11.0);
                let galley = painter.layout_no_wrap(chance.clone(), font, ink);
                let corner = rect.right_bottom() + Vec2::new(12.0, 0.0);
                let back = egui::Rect::from_min_max(corner - galley.size(), corner).expand(1.0);
                painter.rect_filled(back, 0.0, theme::BLACK);
                painter.galley(corner - galley.size(), galley, ink);
            }
        })
    });
    let tile = tile.inner;
    let mut hints = vec![boss.name.clone()];
    if day != night {
        let named = [
            (tr(lang, "Jour", "Day"), &day),
            (tr(lang, "Nuit", "Night"), &night),
        ];
        let named = named.into_iter();
        let parts =
            named.filter_map(|(when, chance)| Some(format!("{when} : {}", chance.as_ref()?)));
        hints.push(parts.collect::<Vec<_>>().join(", "));
    }
    hints.push(match (places, on) {
        (0, _) => tr(
            lang,
            "Lieu d'apparition inconnu sur cette carte",
            "Unknown spawn location on this map",
        )
        .to_owned(),
        (_, false) => format!(
            "{} ({places})",
            tr(
                lang,
                "Cliquer : afficher ses lieux d'apparition",
                "Click: show its spawn locations"
            )
        ),
        (_, true) => tr(
            lang,
            "Cliquer : masquer ses lieux d'apparition",
            "Click: hide its spawn locations",
        )
        .to_owned(),
    });
    if boss.day.is_empty() {
        let text = tr(
            lang,
            "Seulement la nuit, de 22 h à 7 h (heure de la partie)",
            "Only at night, from 22:00 to 7:00 (raid time)",
        );
        hints.push(text.to_owned());
    }
    let groups = boss.night.len().max(boss.day.len());
    if groups > 1 {
        let text = tr(
            lang,
            "groupes possibles, chacun avec sa propre chance",
            "possible groups, each with its own chance",
        );
        hints.push(format!("{groups} {text}"));
    }
    let hint = hints.join("\n");
    let clicked = tile.clicked();
    tile.on_hover_text(&hint).on_disabled_hover_text(hint);
    clicked
}

fn need_details(ui: &mut egui::Ui, item: &Carried, lang: Lang) {
    const MAX: usize = 8;
    ui.set_max_width(280.0);
    let kind = match item.need.kind {
        NeedKind::Key => tr(lang, "Clé", "Key"),
        NeedKind::Item => tr(lang, "À poser ou à utiliser", "To place or use"),
        NeedKind::Weapon => tr(lang, "Arme demandée", "Required weapon"),
        NeedKind::Find => tr(lang, "À trouver ou à rendre", "To find or hand over"),
    };
    let title = format!("{kind} · ×{}", item.count);
    ui.label(RichText::new(title).small().color(GREY));
    let mut names = item.need.names.clone();
    names.dedup();
    for (i, name) in names.iter().take(MAX).enumerate() {
        let or = if i > 0 { tr(lang, "ou ", "or ") } else { "" };
        ui.label(RichText::new(format!("{or}{name}")).strong());
    }
    if names.len() > MAX {
        let more = tr(lang, "autres possibles", "more");
        ui.label(format!("+ {} {more}", names.len() - MAX));
    }
    for quest in &item.quests {
        let color = quest_color(&quest.id);
        ui.label(RichText::new(&quest.name).small().color(color));
    }
}

/// Atténue ce qui se trouve à un autre étage.
fn fade(color: Color32, on: bool) -> Color32 {
    if on {
        color
    } else {
        color.gamma_multiply(0.35)
    }
}

fn outline(
    painter: &egui::Painter,
    camera: Camera,
    config: &MapConfig,
    points: &[[f64; 2]],
    color: Color32,
) {
    if points.len() < 3 {
        return;
    }
    let points: Vec<_> = points
        .iter()
        .map(|[x, z]| camera.to_screen(config.project(*x, *z)))
        .collect();
    let bounds = egui::Rect::from_points(&points);
    // Plus petit que le marqueur : inutile.
    if bounds.width().max(bounds.height()) < 16.0 || !bounds.intersects(painter.clip_rect()) {
        return;
    }
    painter.add(Shape::Path(egui::epaint::PathShape {
        points,
        closed: true,
        fill: color.gamma_multiply(0.18),
        stroke: Stroke::new(1.5, color).into(),
    }));
}

fn shadowed(painter: &egui::Painter, at: Pos2, text: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    let shadow = Color32::from_black_alpha(color.a());
    for (offset, color) in [(1.0, shadow), (-1.0, shadow), (0.0, color)] {
        let at = at + Vec2::splat(offset);
        painter.text(at, Align2::CENTER_TOP, text, font.clone(), color);
    }
}

/// Ce qui s'ajoute au nom dans une infobulle.
struct About {
    photo: Option<Photo>,
    /// Lignes en couleur, au-dessus de la photo.
    facts: Vec<(String, Color32)>,
    /// Un clic y mène, au lieu d'agrandir la photo.
    go: bool,
}

fn tooltip(
    ctx: &egui::Context,
    bounds: egui::Rect,
    hit: &Hit,
    about: About,
    tiles: &mut Tiles,
    lang: Lang,
) {
    let About { photo, facts, go } = about;
    let photo = photo.filter(|p| !matches!(p, Photo::None));
    let area = egui::Area::new(egui::Id::unique("marker-tooltip"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .constrain_to(bounds)
        .fixed_pos(hit.at + Vec2::new(14.0, 12.0));
    area.show(ctx, |ui| {
        Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_max_width(if photo.is_some() { 420.0 } else { 280.0 });
            ui.horizontal(|ui| {
                if let Some(trader) = hit.trader {
                    trader_icon(ui, tiles, trader);
                }
                ui.label(RichText::new(&hit.title).strong().color(Color32::WHITE));
            });
            for line in &hit.lines {
                ui.label(RichText::new(line).small());
            }
            for (text, color) in facts {
                ui.label(RichText::new(text).size(12.5).color(color));
            }
            if let Some(photo) = photo {
                wiki_photo(ui, bounds, photo, go, tiles, lang);
            }
            if go {
                let text = tr(lang, "Cliquer pour y aller", "Click to go there");
                ui.label(RichText::new(text).small().color(GREY));
            }
            for (need, count) in &hit.needs {
                need_row(ui, tiles, need, *count, lang);
            }
            if !hit.others.is_empty() {
                let text = tr(lang, "Aussi pour cette quête :", "Also for this quest:");
                ui.label(RichText::new(text).small().color(GREY));
                for (need, count) in &hit.others {
                    need_row(ui, tiles, need, *count, lang);
                }
            }
        });
    });
}

const WHOLE: egui::Rect = egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

/// Photo deux fois plus claire : celles du Labyrinthe sont presque noires. La seconde couche
/// s'ajoute à la première, son opacité étant nulle.
fn lit(painter: &egui::Painter, rect: egui::Rect, texture: egui::TextureId) {
    let more = Color32::from_rgba_premultiplied(255, 255, 255, 0);
    painter.image(texture, rect, WHOLE, Color32::WHITE);
    painter.image(texture, rect, WHOLE, more);
}

fn waiting(ui: &egui::Ui, rect: egui::Rect, text: &str) {
    let font = FontId::proportional(14.0);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, GREY);
}

/// Photo du wiki dans une infobulle, assez petite pour rester entière dans la fenêtre.
fn wiki_photo(
    ui: &mut egui::Ui,
    bounds: egui::Rect,
    photo: Photo,
    go: bool,
    tiles: &mut Tiles,
    lang: Lang,
) {
    if let Photo::Url(_, true) = photo {
        let text = tr(lang, "Derrière la porte :", "Behind the door:");
        ui.label(RichText::new(text).small());
    }
    let image = match photo {
        Photo::Url(image, _) => tiles.image(&image.preview),
        Photo::Loading => Image::Loading,
        Photo::Missing | Photo::None => Image::Missing,
    };
    let text = match image {
        Image::Ready(texture, size) => {
            let room = Vec2::new(420.0, bounds.height() * 0.6).min(bounds.size() * 0.8);
            let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
            ui.image((texture, size * scale));
            if go {
                "Photo : wiki, CC BY-NC-SA"
            } else {
                tr(
                    lang,
                    "Cliquer pour l'agrandir. Photo : wiki, CC BY-NC-SA",
                    "Click to enlarge. Photo: wiki, CC BY-NC-SA",
                )
            }
        }
        Image::Loading => tr(lang, "Photo en cours de chargement…", "Loading the photo…"),
        Image::Missing => tr(lang, "Photo du wiki indisponible", "Wiki photo unavailable"),
    };
    ui.label(RichText::new(text).small().color(GREY));
}

/// Petite flèche qui replie ou déplie ce qui la suit.
fn fold_button(ui: &mut egui::Ui, open: bool, height: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(16.0, height), Sense::click());
    let hovered = response.hovered();
    let fill = Color32::from_white_alpha(if hovered { 30 } else { 8 });
    ui.painter().rect_filled(rect, 3.0, fill);
    // Vers la gauche pour replier, vers la droite pour déplier.
    let way = if open { -1.0 } else { 1.0 };
    let tips = [(-2.5, -4.5), (2.5, 0.0), (-2.5, 4.5)];
    let tips = tips.map(|(x, y)| rect.center() + Vec2::new(x * way, y));
    let color = if hovered { Color32::WHITE } else { GREY };
    ui.painter()
        .add(Shape::line(tips.to_vec(), Stroke::new(2.0, color)));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Icônes des conteneurs, incluses dans le programme.
struct LootIcons(HashMap<&'static str, egui::TextureHandle>);

impl LootIcons {
    fn new(ctx: &egui::Context) -> Self {
        macro_rules! icons {
            ($($name:literal),* $(,)?) => {
                [$(($name, include_bytes!(concat!("../../../assets/loot/", $name, ".png")).as_slice())),*]
            };
        }
        let files = icons![
            "buried-barrel-cache",
            "cash-register",
            "crate",
            "dead-scav",
            "drawer",
            "duffle-bag",
            "grenade-box",
            "ground-cache",
            "jacket",
            "medbag",
            "medcase",
            "pc-block",
            "plastic-suitcase",
            "safe",
            "toolbox",
            "weapon-box",
            "wooden-ammo-box",
            "wooden-crate",
        ];
        let load = |(name, bytes): (&'static str, &[u8])| {
            let options =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            Some((name, ctx.load_texture(name, decode(bytes)?, options)))
        };
        Self(files.into_iter().filter_map(load).collect())
    }

    fn of(&self, container: &Container) -> Option<&egui::TextureHandle> {
        let own = self.0.get(container.key.as_str());
        own.or_else(|| self.of_family(container.loot))
    }

    fn of_family(&self, loot: Loot) -> Option<&egui::TextureHandle> {
        self.0.get(match loot {
            Loot::Cache => "buried-barrel-cache",
            Loot::Bag => "duffle-bag",
            Loot::Suitcase => "plastic-suitcase",
            Loot::Jacket => "jacket",
            Loot::Body => "dead-scav",
            Loot::Weapon => "weapon-box",
            Loot::Ammo => "wooden-ammo-box",
            Loot::Grenade => "grenade-box",
            Loot::Crate => "wooden-crate",
            Loot::Supply | Loot::Other => "crate",
            Loot::Medical => "medcase",
            Loot::Toolbox => "toolbox",
            Loot::Computer => "pc-block",
            Loot::Drawer => "drawer",
            Loot::Safe => "safe",
            Loot::Register => "cash-register",
        })
    }
}

/// Hauteur d'un bouton d'étage, espace compris.
const FLOOR: f32 = 26.0;

/// Place des boutons d'étage : en bas à droite, au-dessus de ce qui s'y affiche déjà.
fn floors_area(ctx: &egui::Context, rect: egui::Rect, config: &MapConfig) -> Option<egui::Rect> {
    let count = config.floors().len();
    if count < 2 {
        return None;
    }
    let status = ctx.memory(|m| m.area_rect(egui::Id::unique("map-status")));
    let bottom = status.map_or(rect.bottom(), |r| r.top() - 6.0);
    // Au-dessus du crédit de la carte ; sous le temps restant.
    let bottom = bottom.min(rect.bottom() - 24.0);
    let top = (bottom - count as f32 * FLOOR).max(rect.top() + 48.0);
    let min = Pos2::new(rect.right() - 178.0, top.min(bottom));
    Some(egui::Rect::from_min_max(
        min,
        Pos2::new(rect.right() - 10.0, bottom),
    ))
}

/// « 45 s », « 1 min 20 » : une estimation, à cinq secondes près.
fn about_time(seconds: f64) -> String {
    let seconds = (seconds / 5.0).ceil().max(1.0) as u64 * 5;
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s:02}"),
    }
}

/// « 38:24 », ou « 1:02:05 ».
fn time_left(left: Duration) -> String {
    let seconds = left.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Où quitter le cadre en allant de son centre vers un point extérieur, sans passer sous un
/// panneau. Un panneau qui couvre le centre ne compte pas.
fn edge_point(frame: egui::Rect, panels: &[egui::Rect], target: Pos2) -> Pos2 {
    let from = frame.center();
    let way = target - from;
    // Part du trajet à laquelle la droite entre dans un rectangle, et en sort.
    let span = |rect: egui::Rect| {
        let axis = |from: f32, way: f32, min: f32, max: f32| {
            if way.abs() < 1e-3 {
                let inside = from >= min && from <= max;
                return if inside {
                    (f32::NEG_INFINITY, f32::INFINITY)
                } else {
                    (f32::INFINITY, f32::NEG_INFINITY)
                };
            }
            let (a, b) = ((min - from) / way, (max - from) / way);
            (a.min(b), a.max(b))
        };
        let x = axis(from.x, way.x, rect.left(), rect.right());
        let y = axis(from.y, way.y, rect.top(), rect.bottom());
        (x.0.max(y.0), x.1.min(y.1))
    };
    let mut end = span(frame).1.min(1.0);
    for panel in panels {
        let (enter, leave) = span(panel.expand(12.0));
        if enter > 0.0 && enter < leave {
            end = end.min(enter);
        }
    }
    from + way * end
}

/// Fenêtre verrouillée : le cadenas, en haut à droite, est tout ce qui reste de la barre.
fn unlock_button(ctx: &egui::Context, settings: &mut Settings) {
    let lang = settings.lang;
    egui::Area::new(egui::Id::unique("unlock"))
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(ctx.content_rect().right_top() + Vec2::new(-10.0, 10.0))
        .show(ctx, |ui| {
            let text = tr(lang, "Déverrouiller", "Unlock");
            let hint = format!("{text} ({})", settings.hotkey_lock);
            if padlock(ui).on_hover_text(hint).clicked() {
                settings.locked = false;
            }
        });
}

/// Quadrillage à la place du fond, pour juger des distances.
fn blank(painter: &egui::Painter, camera: Camera, config: &MapConfig, lang: Lang) {
    const STEP: f64 = 50.0;
    let area = config.bounds;
    let line = Stroke::new(1.0, Color32::from_white_alpha(22));
    let at = |x: f64, z: f64| camera.to_screen(config.project(x, z));
    let steps = |from: f64, to: f64| {
        let range = (from / STEP).ceil() as i32..=(to / STEP).floor() as i32;
        range.map(|i| f64::from(i) * STEP)
    };
    for x in steps(area.min.x, area.max.x) {
        painter.line_segment([at(x, area.min.y), at(x, area.max.y)], line);
    }
    for z in steps(area.min.y, area.max.y) {
        painter.line_segment([at(area.min.x, z), at(area.max.x, z)], line);
    }
    let text = tr(
        lang,
        "Fond de carte pas encore disponible, carreaux de 50 m",
        "Map background not available yet, 50 m grid",
    );
    painter.text(
        painter.clip_rect().center_bottom() - Vec2::new(0.0, 6.0),
        Align2::CENTER_BOTTOM,
        text,
        FontId::proportional(12.0),
        Color32::from_white_alpha(150),
    );
}

/// Nom d'un lieu : ceux de tarkov.dev n'existent qu'en anglais.
fn place_name(lang: Lang, label: &tmo_core::Label) -> &String {
    let french = label.french.as_ref().filter(|_| lang == Lang::Fr);
    french.unwrap_or(&label.text)
}

/// Auteur du fond de carte, exigé par la licence CC BY-NC-SA.
fn credits(painter: &egui::Painter, rect: egui::Rect, config: &MapConfig) {
    if config.is_blank() {
        return;
    }
    let credit = config.credit();
    painter.text(
        rect.right_bottom() - Vec2::new(22.0, 4.0),
        Align2::RIGHT_BOTTOM,
        credit.as_deref().unwrap_or("© tarkov.dev"),
        FontId::proportional(10.0),
        Color32::from_white_alpha(110),
    );
}

/// Bouton cadenas, dessiné : aucune de nos polices n'a ce symbole.
fn padlock(ui: &mut egui::Ui) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(Vec2::new(24.0, 0.0)));
    let color = ui.style().interact(&response).text_color();
    let middle = response.rect.center();
    paint_padlock(ui.painter(), middle, color);
    response
}

/// Coin en bas à droite pour redimensionner : la fenêtre n'a pas de bordure.
fn resize_grip(ui: &mut egui::Ui) {
    let corner = ui.ctx().content_rect().right_bottom();
    let rect = egui::Rect::from_min_max(corner - Vec2::splat(18.0), corner);
    let grip = ui.interact(rect, ui.scope_id().with("resize"), Sense::drag());
    if grip.drag_started() {
        let direction = egui::ResizeDirection::SouthEast;
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
    let color = if grip.hovered() { Color32::WHITE } else { GREY };
    grip.on_hover_cursor(egui::CursorIcon::ResizeSouthEast);
    let triangle = vec![
        corner - Vec2::new(3.0, 14.0),
        corner - Vec2::splat(3.0),
        corner - Vec2::new(14.0, 3.0),
    ];
    let shape = Shape::convex_polygon(triangle, color, Stroke::NONE);
    ui.ctx().layer_painter(ui.layer_id()).add(shape);
}

fn passthrough_id() -> egui::Id {
    egui::Id::unique("overlay-passthrough")
}

/// Évite de renvoyer la même commande à chaque image, ce qui bouclerait sans fin.
trait Passthrough {
    fn send_viewport_cmd_if_changed(&self, passthrough: bool);
}

impl Passthrough for egui::Context {
    fn send_viewport_cmd_if_changed(&self, passthrough: bool) {
        let id = passthrough_id();
        if self.data(|d| d.get_temp::<bool>(id)) != Some(passthrough) {
            self.data_mut(|d| d.insert_temp(id, passthrough));
            self.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_points_avoid_panels() {
        let rect = |x0, y0, x1, y1| egui::Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
        let frame = rect(0.0, 0.0, 200.0, 100.0);
        let right = Pos2::new(1100.0, 50.0);
        assert_eq!(edge_point(frame, &[], right), Pos2::new(200.0, 50.0));
        assert!(edge_point(frame, &[], Pos2::new(100.0, -950.0)).y.abs() < 0.01);
        let panel = rect(162.0, 0.0, 200.0, 100.0);
        let at = edge_point(frame, &[panel], right);
        assert!((at.x - 150.0).abs() < 0.01 && at.y == 50.0, "{at}");
        // De l'autre côté, ou sur le centre : sans effet.
        assert!(edge_point(frame, &[panel], Pos2::new(-900.0, 50.0)).x.abs() < 0.01);
        assert_eq!(edge_point(frame, &[frame], right).x, 200.0);
    }

    fn labyrinth() -> GameMap {
        let marker = |kind, key: &str, x, z| Marker {
            kind,
            name: String::new(),
            key: key.into(),
            names: Vec::new(),
            pos: Pos { x, y: 0.0, z },
            bottom: 0.0,
            top: 0.0,
            outline: Vec::new(),
            spawn: None,
        };
        // Places des données de tarkov.dev.
        let markers = vec![
            marker(Kind::Lock, LABYRINTH_KEY_01, -31.0, 58.9),
            marker(Kind::Lock, LABYRINTH_KEY_02, -2.5, -34.2),
            marker(Kind::Lock, LABYRINTH_KEY_03, -30.1, -15.5),
            marker(Kind::Lock, LABYRINTH_KEY_04, 17.1, 62.9),
            marker(Kind::SpawnPmc, "", -37.4, 73.8),
            marker(Kind::SpawnPmc, "", 6.0, -33.5),
            marker(Kind::SpawnPmc, "", -50.3, -15.9),
            marker(Kind::SpawnPmc, "", 23.4, 51.9),
            marker(Kind::SpawnPmc, "", 42.9, 31.5),
        ];
        GameMap {
            id: String::new(),
            name: String::new(),
            normalized_name: LABYRINTH.into(),
            name_id: None,
            scene_path: None,
            markers,
            bosses: Vec::new(),
            containers: Vec::new(),
        }
    }

    #[test]
    fn each_labyrinth_start_has_its_chamber() {
        let mut game = labyrinth();
        let chambers = |game: &GameMap| {
            let all = game.markers.iter().filter(|m| m.kind == Kind::SpawnPmc);
            all.map(|m| labyrinth_chamber(game, m)).collect::<Vec<_>>()
        };
        assert_eq!(chambers(&game), [1, 2, 3, 4, 5].map(Some));
        // Sans l'une des portes, rien n'est affirmé.
        game.markers.remove(0);
        assert_eq!(chambers(&game), [None; 5]);
    }

    #[test]
    fn estimated_times_are_rounded() {
        let shown = [0.0, 41.0, 58.0, 80.0, 121.0].map(about_time);
        assert_eq!(shown, ["5 s", "45 s", "1 min", "1 min 20", "2 min 05"]);
    }

    #[test]
    fn guide_photos_fit_one_request() {
        let mut files = guide_files();
        let count = files.len();
        files.sort_unstable();
        files.dedup();
        assert!(
            count == files.len() && (20..=50).contains(&count),
            "{count}"
        );
    }

    #[test]
    fn a_torch_belongs_to_one_chamber() {
        let game = labyrinth();
        let at = |x, z| Pos { x, y: 0.0, z };
        // Le dernier est plus près du départ de la chambre 4, qui ne s'en sert pas.
        let spots = [
            at(-27.8, -15.2),
            at(-41.4, -18.2),
            at(37.2, 45.2),
            at(33.9, 55.9),
        ];
        let found = |chamber| {
            let found = labyrinth_points(&game, spots.iter(), LABYRINTH_TORCH, chamber);
            found.iter().map(|p| p.x).collect::<Vec<_>>()
        };
        assert_eq!(found(3), [-27.8, -41.4]);
        assert_eq!(found(5), [37.2, 33.9]);
        assert!(found(4).is_empty());
    }
}
