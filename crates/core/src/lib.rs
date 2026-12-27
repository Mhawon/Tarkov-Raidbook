//! Données des cartes et des quêtes d'Escape from Tarkov, sans dépendance à l'interface ni à Windows.

mod api;
mod article;
mod cache;
mod chain;
mod check;
mod dataset;
mod exits;
mod extracts;
mod game;
mod items;
mod loot;
mod maps;
mod notice;
mod points;
mod profile;
mod quests;
mod reset;
mod rules_table;
mod screen;
mod svg;
mod time;
mod tracker;
mod tree;
mod update;
mod wiki;

pub use api::{Client, Error, Fetched, Fetcher, GameMode, Lang};
pub use article::{Article, Block, INSIDE, Span, article, door_images};
pub use cache::Store;
pub use chain::{Gains, Wanted, gains, gather};
pub use check::{Doubt, Hint, Question, hints};
pub use dataset::{Dataset, load, load_resource};
pub use exits::{ExitPage, exit_page, exit_pages, exit_twin, short_exits};
pub use extracts::listed_extracts;
pub use game::{
    Boss, GameData, GameMap, Kind, Marker, Need, NeedKind, Objective, Offer, Place, Pos, Quest,
    Requirement, Reward, Spawn, Stack, Texts, Trader, TraderLevel, TraderNeed,
};
pub use items::{
    Barter, Catalog, Craft, Group, Item, Sale, Shelf, Spot, Upgrade, Use, load_catalog,
};
pub use loot::{Container, Loot, cache_photos};
pub use maps::{Extent, Label, Layer, MapConfig, Point, Rect};
pub use notice::{finished_quests, finished_steps};
pub use points::{numbers, same_spot, short_text};
pub use profile::{
    Condition, Gain, MAX_LEVEL, ObjectiveRecord, Profile, QuestEvent, QuestRecord, QuestState,
    Reason, Rules, Status, TraderRecord,
};
pub use quests::{Carried, Filter, QuestView, on_map, to_carry, visited, whole};
pub use reset::{Reset, last_reset};
pub use rules_table::Quota;
pub use screen::{Reading, Row, ScreenImport, Standing, named_quests, reputation, row, same_name};
pub use svg::{Raster, SvgLayer};
pub use time::{date, log_time, now};
pub use tracker::{ObjectiveState, Progress, TaskState, TokenInfo, Tracker, TrackerError};
pub use tree::{Node, Tree};
pub use update::{GITHUB, Release, Version, github_repo, latest_release};
pub use wiki::{WikiImage, cache_images, quest_images};
