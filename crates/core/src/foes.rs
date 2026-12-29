//! Boss, gardes et groupes spéciaux : santé, équipement et protection de chaque partie du corps.

use std::collections::HashMap;

use serde_json::Value;

use crate::game::{Texts, is_ai_pmc, items, text};
use crate::gear::{Ammo, Specs, penetration_chance};
use crate::items::Catalog;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Crâne, nuque et oreilles.
    Head,
    /// Même santé que la tête, mais souvent découvert.
    Face,
    Chest,
    Stomach,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

impl Part {
    /// Partie de face que couvre une zone de protection du jeu. Le dos, les flancs et le cou n'en
    /// font pas partie.
    pub(crate) fn of(zone: &str) -> Option<Self> {
        if zone.starts_with("Armor Zone Plate_") {
            return zone.ends_with("_chest").then_some(Self::Chest);
        }
        Some(match zone.strip_prefix("Collider Type ")? {
            "ParietalHead" | "BackHead" | "Ears" => Self::Head,
            "HeadCommon" | "Eyes" | "Jaw" => Self::Face,
            "RibcageUp" => Self::Chest,
            "RibcageLow" => Self::Stomach,
            "LeftUpperArm" => Self::LeftArm,
            "RightUpperArm" => Self::RightArm,
            _ => return None,
        })
    }

    fn health_key(self) -> &'static str {
        match self {
            Self::Head | Self::Face => "Head",
            Self::Chest => "Chest",
            Self::Stomach => "Stomach",
            Self::LeftArm => "LeftArm",
            Self::RightArm => "RightArm",
            Self::LeftLeg => "LeftLeg",
            Self::RightLeg => "RightLeg",
        }
    }

    /// Ce que devient le surplus de dégâts d'une partie à zéro, réparti sur tout le corps ; rien
    /// pour celles qui tuent. Coefficients relevés sur le wiki.
    pub fn spread(self) -> Option<f32> {
        match self {
            Self::Head | Self::Face | Self::Chest => None,
            Self::Stomach => Some(1.05),
            Self::LeftArm | Self::RightArm => Some(0.49),
            Self::LeftLeg | Self::RightLeg => Some(0.7),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Slot {
    Weapon,
    Pistol,
    /// Munitions des chargeurs.
    Ammo,
    Head,
    Face,
    Armor,
    Plate,
    Backpack,
}

/// Objet porté.
#[derive(Debug, Clone, PartialEq)]
pub struct Worn {
    pub item: String,
    pub slot: Slot,
    /// Part des tenues connues qui l'ont, de 0 à 1.
    pub share: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Foe {
    pub id: String,
    pub name: String,
    pub english: Option<String>,
    pub portrait: Option<String>,
    /// Affiche avec un vrai décor ; les autres ne sont que des portraits détourés.
    pub poster: Option<String>,
    health: HashMap<String, u32>,
    pub gear: Vec<Worn>,
    /// Noms de ceux qui l'accompagnent.
    pub guards: Vec<String>,
    /// Noms de ceux qu'il accompagne.
    pub leaders: Vec<String>,
}

/// Protection habituelle d'une partie du corps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shield {
    pub class: u32,
    /// Part des dégâts subis même sans être percée.
    pub blunt: f32,
}

impl Foe {
    pub fn health(&self, part: Part) -> u32 {
        self.health.get(part.health_key()).copied().unwrap_or(0)
    }

    pub fn total(&self) -> u32 {
        self.health.values().sum()
    }

    /// Dégâts à infliger à cette seule partie pour tuer. Un membre à zéro ne tue pas : le surplus
    /// se partage entre les autres parties selon leur santé, qui se vident donc ensemble.
    pub fn to_kill(&self, part: Part) -> f32 {
        let own = self.health(part) as f32;
        let rest = self.total() as f32 - own;
        part.spread().map_or(own, |spread| own + rest / spread)
    }

    /// Protection la plus forte portée par au moins la moitié des tenues.
    pub fn shield(&self, catalog: &Catalog, part: Part) -> Option<Shield> {
        let mut found: Vec<(Shield, f32)> = Vec::new();
        for worn in &self.gear {
            let Some(Specs::Armor(armor)) = catalog.item(&worn.item).and_then(|i| i.specs.as_ref())
            else {
                continue;
            };
            if let Some((_, class)) = armor.parts.iter().find(|(p, _)| *p == part) {
                let (class, blunt) = (*class, armor.blunt);
                found.push((Shield { class, blunt }, worn.share));
            }
        }
        found.sort_by_key(|(shield, _)| std::cmp::Reverse(shield.class));
        let mut share = 0.0;
        for (shield, more) in found {
            share += more;
            if share >= 0.5 {
                return Some(shield);
            }
        }
        None
    }
}

/// Balles à placer pour infliger ces dégâts à travers une protection, en moyenne. Estimation : l'usure de la
/// protection n'est pas comptée, et tous les plombs d'une chevrotine touchent.
pub fn shots(needed: f32, ammo: &Ammo, shield: Option<Shield>) -> u32 {
    let through = shield.map_or(1.0, |s| {
        let chance = penetration_chance(ammo.penetration, s.class);
        let (power, resistance) = (ammo.penetration as f32, s.class as f32 * 10.0);
        // Règles d'usage des joueurs : une balle qui perce de justesse perd de sa force, et le
        // choc d'une balle arrêtée faiblit avec l'écart entre elle et la protection.
        let pierced = (power / (resistance + 12.0)).clamp(0.6, 1.0);
        let stopped = s.blunt * (1.0 - 0.03 * (resistance - power)).clamp(0.2, 1.0);
        chance * pierced + (1.0 - chance) * stopped
    });
    let damage = ammo.total() as f32 * through;
    if damage <= 0.0 {
        return u32::MAX;
    }
    (needed / damage).ceil().max(1.0) as u32
}

fn slot(name: &str) -> Option<Slot> {
    Some(match name {
        "FirstPrimaryWeapon" | "SecondPrimaryWeapon" => Slot::Weapon,
        "Holster" => Slot::Pistol,
        "cartridges" => Slot::Ammo,
        "Headwear" => Slot::Head,
        "FaceCover" | "Eyewear" => Slot::Face,
        "ArmorVest" | "TacticalVest" => Slot::Armor,
        "Backpack" => Slot::Backpack,
        name if name.starts_with("mod_equipment") => Slot::Head,
        name if name.to_lowercase().ends_with("_plate") => Slot::Plate,
        _ => return None,
    })
}

/// `data` : la ressource des cartes, qui décrit aussi leurs occupants.
pub(crate) fn foes(data: &Value, texts: &Texts) -> Vec<Foe> {
    let Some(mobs) = data["mobs"].as_object() else {
        return Vec::new();
    };
    let mut leads: Vec<(String, String)> = Vec::new();
    let mut spawning: Vec<String> = Vec::new();
    for boss in items(&data["maps"]).flat_map(|map| items(&map["bosses"])) {
        let Some(mob) = boss["mob"].as_str().filter(|m| !is_ai_pmc(m)) else {
            continue;
        };
        let leader = texts.mob(mob);
        for escort in items(&boss["escorts"]).filter_map(|e| e["mob"].as_str()) {
            let pair = (leader.clone(), texts.mob(escort));
            if pair.0 != pair.1 && !leads.contains(&pair) {
                leads.push(pair);
            }
        }
        if !spawning.contains(&leader) {
            spawning.push(leader);
        }
    }
    let mut all: Vec<Foe> = Vec::new();
    for (id, mob) in mobs {
        let health = items(&mob["health"])
            .filter_map(|h| Some((text(&h["id"])?, h["max"].as_f64()? as u32)))
            .collect::<HashMap<_, _>>();
        let name = texts.mob(id);
        // Le même groupe revient sous plusieurs identifiants.
        if health.is_empty() || is_ai_pmc(id) || all.iter().any(|f| f.name == name) {
            continue;
        }
        let known = |pairs: &dyn Fn(&(String, String)) -> Option<String>| -> Vec<String> {
            leads.iter().filter_map(pairs).collect()
        };
        let guards = known(&|(leader, guard)| (*leader == name).then(|| guard.clone()));
        let leaders = known(&|(leader, guard)| (*guard == name).then(|| leader.clone()));
        let portrait = text(&mob["imagePortraitLink"]);
        all.push(Foe {
            id: id.clone(),
            english: texts.english(id).filter(|e| *e != name).map(str::to_owned),
            name,
            poster: text(&mob["imagePosterLink"])
                .filter(|p| p.starts_with("https://assets.tarkov.dev/") && p.ends_with(".jpg")),
            portrait: portrait.filter(|p| p.starts_with("https://assets.tarkov.dev/")),
            health,
            gear: gear(&mob["equipment"]),
            guards,
            leaders,
        });
    }
    // Les boss, puis les groupes, puis ceux qui les accompagnent.
    all.sort_by_cached_key(|foe| {
        let spawns = spawning.contains(&foe.name);
        (
            !spawns,
            !foe.id.starts_with("boss"),
            foe.name.to_lowercase(),
        )
    });
    all
}

fn gear(list: &Value) -> Vec<Worn> {
    let mut counts: Vec<(String, Slot, u32)> = Vec::new();
    let mut places: HashMap<&str, u32> = HashMap::new();
    for entry in items(list) {
        let (Some(item), Some(name)) = (text(&entry["item"]), entry["attributes"]["slot"].as_str())
        else {
            continue;
        };
        let Some(slot) = slot(name) else { continue };
        if slot != Slot::Ammo {
            *places.entry(name).or_default() += 1;
        }
        match counts.iter_mut().find(|(i, s, _)| *i == item && *s == slot) {
            Some((.., count)) => *count += 1,
            None => counts.push((item, slot, 1)),
        }
    }
    // Un emplacement ne sert qu'une fois par tenue : le plus rempli donne leur nombre.
    let outfits = places.values().copied().max().unwrap_or(1).max(1);
    let mut gear: Vec<Worn> = counts
        .into_iter()
        .map(|(item, slot, count)| Worn {
            item,
            slot,
            share: (count as f32 / outfits as f32).min(1.0),
        })
        .collect();
    gear.sort_by(|a, b| (a.slot.cmp(&b.slot)).then(b.share.total_cmp(&a.share)));
    gear
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ammo(damage: u32, penetration: u32) -> Ammo {
        Ammo {
            caliber: String::new(),
            damage,
            pellets: 1,
            penetration,
            armor_damage: 0,
            fragmentation: 0.0,
            speed: 0,
            accuracy: 0.0,
            recoil: 0.0,
        }
    }

    #[test]
    fn armor_costs_shots() {
        let shield = Some(Shield {
            class: 5,
            blunt: 0.2,
        });
        assert_eq!(shots(210.0, &ammo(54, 31), None), 4);
        assert!(shots(210.0, &ammo(54, 31), shield) > 15);
        assert_eq!(shots(210.0, &ammo(54, 70), shield), 4);
        assert_eq!(shots(70.0, &ammo(200, 1), None), 1);
        // De la chevrotine contre une classe 4 : le choc seul ne suffit pas.
        let shield = Some(Shield {
            class: 4,
            blunt: 0.25,
        });
        assert!(shots(170.0, &ammo(312, 3), shield) > 8);
    }

    #[test]
    fn foes_carry_their_gear_and_their_guards() {
        let data = json!({
            "maps": {"m": {"bosses": [{"mob": "bossA", "escorts": [{"mob": "followerA"}]}]}},
            "mobs": {
                "followerA": {"health": [{"id": "Head", "max": 40}], "equipment": []},
                "bossA": {"health": [{"id": "Head", "max": 70}, {"id": "Chest", "max": 200}],
                    "equipment": [
                        {"item": "gun", "attributes": {"slot": "FirstPrimaryWeapon"}},
                        {"item": "gun", "attributes": {"slot": "FirstPrimaryWeapon"}},
                        {"item": "hat", "attributes": {"slot": "Headwear"}},
                        {"item": "x", "attributes": {"slot": "main"}}]},
                "pmcBEAR": {"health": []}}});
        let en = br#"{"data":{"bossA":"Boss A","followerA":"Guard"}}"#;
        let texts = Texts::new(vec![en]).unwrap();
        let all = foes(&data, &texts);
        assert_eq!(all.len(), 2);
        let boss = &all[0];
        assert_eq!((boss.name.as_str(), boss.total()), ("Boss A", 270));
        assert_eq!(boss.health(Part::Face), 70);
        assert_eq!(boss.to_kill(Part::Chest), 200.0);
        assert_eq!(boss.guards, ["Guard"]);
        assert_eq!(all[1].leaders, ["Boss A"]);
        let shares: Vec<_> = boss
            .gear
            .iter()
            .map(|w| (w.item.as_str(), w.share))
            .collect();
        assert_eq!(shares, [("gun", 1.0), ("hat", 0.5)]);
    }

    #[test]
    fn a_limb_kills_through_the_rest_of_the_body() {
        // Joueur de 440 points, balle de 196 dans une jambe : 65, puis 375 à travers 0,7.
        let health = [
            ("Head", 35),
            ("Chest", 85),
            ("Stomach", 70),
            ("LeftArm", 60),
            ("RightArm", 60),
            ("LeftLeg", 65),
            ("RightLeg", 65),
        ];
        let foe = Foe {
            id: String::new(),
            name: String::new(),
            english: None,
            portrait: None,
            poster: None,
            health: health.map(|(p, h)| (p.to_owned(), h)).into(),
            gear: Vec::new(),
            guards: Vec::new(),
            leaders: Vec::new(),
        };
        let shots = |part| shots(foe.to_kill(part), &ammo(196, 1), None);
        assert_eq!(shots(Part::LeftLeg), 4);
        assert_eq!(shots(Part::LeftArm), 5);
        assert_eq!(shots(Part::Stomach), 3);
        assert_eq!(shots(Part::Chest), 1);
    }

    #[test]
    fn zones_follow_the_names_of_the_game() {
        let part = |zone| Part::of(zone);
        assert_eq!(part("Collider Type HeadCommon"), Some(Part::Face));
        assert_eq!(part("Collider Type RibcageLow"), Some(Part::Stomach));
        assert_eq!(part("Armor Zone Plate_Korund_chest"), Some(Part::Chest));
        assert_eq!(part("Armor Zone Plate_6B13_back"), None);
    }
}
