//! Conteneurs à fouiller, regroupés en familles, et photos du wiki pour les caches.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::game::Pos;

/// Famille de conteneurs : un bouton chacune.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Loot {
    Cache,
    Bag,
    Suitcase,
    Jacket,
    Body,
    Weapon,
    Ammo,
    Grenade,
    Crate,
    Supply,
    Medical,
    Toolbox,
    Computer,
    Drawer,
    Safe,
    Register,
    /// Type ajouté au jeu depuis.
    Other,
}

impl Loot {
    pub const ALL: [Self; 17] = [
        Self::Cache,
        Self::Bag,
        Self::Suitcase,
        Self::Jacket,
        Self::Body,
        Self::Weapon,
        Self::Ammo,
        Self::Grenade,
        Self::Crate,
        Self::Supply,
        Self::Medical,
        Self::Toolbox,
        Self::Computer,
        Self::Drawer,
        Self::Safe,
        Self::Register,
        Self::Other,
    ];

    /// D'après le nom normalisé de tarkov.dev.
    fn of(name: &str) -> Self {
        match name {
            "buried-barrel-cache" | "ground-cache" | "shturmans-stash" => Self::Cache,
            "duffle-bag" => Self::Bag,
            "plastic-suitcase" => Self::Suitcase,
            "jacket" => Self::Jacket,
            "weapon-box" => Self::Weapon,
            "wooden-ammo-box" => Self::Ammo,
            "grenade-box" => Self::Grenade,
            "wooden-crate" | "padlocked-crate" => Self::Crate,
            "technical-supply-crate" | "ration-supply-crate" => Self::Supply,
            "medbag" | "medcase" | "medical-supply-crate" => Self::Medical,
            "toolbox" => Self::Toolbox,
            "pc-block" => Self::Computer,
            "drawer" => Self::Drawer,
            "safe" | "bank-safe" => Self::Safe,
            "cash-register" | "bank-cash-register" => Self::Register,
            "dead-scav" => Self::Body,
            _ if name.ends_with("-body") => Self::Body,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    pub loot: Loot,
    /// Nom normalisé, qui choisit l'icône.
    pub key: String,
    pub name: String,
    pub pos: Pos,
    /// Fichier du wiki qui montre cette cache.
    pub photo: Option<&'static str>,
}

impl Container {
    pub(crate) fn new(map: &str, key: String, name: String, pos: Pos) -> Self {
        let loot = Loot::of(&key);
        let photo = (loot == Loot::Cache).then(|| photo(map, pos)).flatten();
        Self {
            loot,
            key,
            name,
            pos,
            photo,
        }
    }
}

type Photos = HashMap<String, Vec<(f64, f64, String)>>;

/// Position au sol et photo de chaque cache. Les cartes interactives du wiki sont en pixels : leurs
/// caches ont été rapprochées de celles du jeu une fois pour toutes, sans les cas douteux.
static PHOTOS: LazyLock<Photos> = LazyLock::new(|| {
    serde_json::from_slice(include_bytes!("../../../assets/cache_photos.json")).unwrap_or_default()
});

fn photo(map: &str, pos: Pos) -> Option<&'static str> {
    /// Si le jeu déplace une cache, mieux vaut aucune photo qu'une fausse.
    const SAME: f64 = 1.0;
    let distance = |(x, z, _): &(f64, f64, String)| (x - pos.x).hypot(z - pos.z);
    let near = PHOTOS.get(map)?.iter().filter(|p| distance(p) < SAME);
    let best = near.min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    Some(&best.2)
}

/// Toutes les photos connues pour une carte.
pub fn cache_photos(map: &str) -> Vec<String> {
    let photos = PHOTOS.get(map).into_iter().flatten();
    photos.map(|(_, _, file)| file.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(Loot::of("pmc-body"), Loot::Body);
        assert_eq!(Loot::of("medcase"), Loot::Medical);
        assert_eq!(Loot::of("nouveau"), Loot::Other);
    }

    #[test]
    fn photos() {
        assert_eq!(cache_photos("streets-of-tarkov").len(), 32);
        assert!(cache_photos("factory").is_empty());
        let (x, z, file) = &PHOTOS["woods"][0];
        let at = |x: f64| Pos { x, y: 0.0, z: *z };
        let cache = |x| Container::new("woods", "ground-cache".into(), String::new(), at(x));
        assert_eq!(cache(x + 0.2).photo, Some(file.as_str()));
        assert_eq!(cache(x + 500.0).photo, None);
        let bag = Container::new("woods", "duffle-bag".into(), String::new(), at(*x));
        assert_eq!(bag.photo, None);
    }
}
