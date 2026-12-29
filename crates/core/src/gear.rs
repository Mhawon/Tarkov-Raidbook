//! Ce qui se compare : munitions, protections et grenades, d'après les données publiques.

use serde_json::Value;

use crate::foes::Part;
use crate::game::{items, text};

/// Catégorie « Casque ». Le type « helmet » des données en oublie les deux tiers.
const HEADWEAR: &str = "5a341c4086f77401f2541505";
/// Fusées éclairantes et pistolet jouet : rien à comparer.
const TOYS: [&str; 2] = ["Caliber26x75", "Caliber20x1mm"];

#[derive(Debug, Clone, PartialEq)]
pub struct Ammo {
    /// Identifiant du jeu, comme « Caliber556x45NATO ».
    pub caliber: String,
    /// D'un seul projectile.
    pub damage: u32,
    /// Plusieurs pour la chevrotine.
    pub pellets: u32,
    pub penetration: u32,
    pub armor_damage: u32,
    pub fragmentation: f32,
    /// En mètres par seconde.
    pub speed: u32,
    /// Effets sur l'arme, en proportion : 0,1 pour + 10 %.
    pub accuracy: f32,
    pub recoil: f32,
}

impl Ammo {
    pub fn total(&self) -> u32 {
        self.damage * self.pellets
    }

    /// Classe la plus haute percée au moins une fois sur deux, protection neuve ; 0 si aucune.
    pub fn beats(&self) -> u32 {
        let beaten = |class: &u32| penetration_chance(self.penetration, *class) >= 0.5;
        (1..=6).rev().find(beaten).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Cover {
    Vest,
    /// Gilet tactique qui porte des plaques.
    Carrier,
    Plate,
    Helmet,
    /// Visières, oreilles et autres pièces de casque.
    Attachment,
    /// Masques et lunettes.
    Face,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Armor {
    pub cover: Cover,
    pub class: u32,
    /// Classe de ce qui n'est pas couvert par une plaque, si elle est différente.
    pub soft: Option<u32>,
    pub durability: u32,
    /// Durabilité rapportée au matériau : plus il s'abîme vite, moins elle vaut. `None` quand
    /// elle dépend des plaques montées.
    pub effective: Option<u32>,
    /// Identifiant du matériau, s'il n'y en a qu'un.
    pub material: Option<String>,
    /// Part des dégâts subis même sans être percée.
    pub blunt: f32,
    /// Effets, en proportion : - 0,1 pour - 10 %.
    pub speed: f32,
    pub turn: f32,
    pub ergonomics: f32,
    /// Parties du corps couvertes de face, avec leur classe ; sans les plaques à monter.
    pub parts: Vec<(Part, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blast {
    Frag,
    Impact,
    Flash,
    Smoke,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grenade {
    pub blast: Blast,
    pub fuse: f32,
    /// Distances de l'explosion, en mètres.
    pub range: (f32, f32),
    pub fragments: u32,
    pub contusion: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Specs {
    Ammo(Ammo),
    Armor(Armor),
    Grenade(Grenade),
}

/// Chance de percer une protection neuve au premier tir, entre 0 et 1.
///
/// Le jeu ne publie pas sa formule : celle-ci est l'estimation d'usage chez les joueurs, relevée
/// par des essais. À n'annoncer que comme une estimation.
pub fn penetration_chance(penetration: u32, class: u32) -> f32 {
    let power = penetration as f32;
    // Durabilité de 100 %.
    let armor = (121.0 - 5000.0 / 245.0) * class as f32 * 0.1;
    if power >= armor {
        (1.0 + 0.01 * power / (0.9 * armor - power)).clamp(0.0, 1.0)
    } else if power > armor - 15.0 {
        (0.004 * (armor - power - 15.0).powi(2)).min(1.0)
    } else {
        0.0
    }
}

/// `materials` : `armorMaterials` des données.
pub(crate) fn specs(v: &Value, materials: &Value) -> Option<Specs> {
    let p = &v["properties"];
    let count = |key: &str| p[key].as_f64().map_or(0, |n| n.max(0.0).round() as u32);
    let real = |key: &str| p[key].as_f64().unwrap_or(0.0) as f32;
    let cover = match p["propertiesType"].as_str()? {
        "ItemPropertiesAmmo" => {
            let caliber = text(&p["caliber"])?;
            if p["ammoType"] == "grenade" || TOYS.contains(&caliber.as_str()) {
                return None;
            }
            return Some(Specs::Ammo(Ammo {
                caliber,
                damage: count("damage"),
                pellets: count("projectileCount").max(1),
                penetration: count("penetrationPower"),
                armor_damage: count("armorDamage"),
                fragmentation: real("fragmentationChance"),
                speed: count("initialSpeed"),
                accuracy: real("accuracyModifier"),
                recoil: real("recoilModifier"),
            }));
        }
        "ItemPropertiesGrenade" => {
            return Some(Specs::Grenade(Grenade {
                blast: match p["type"].as_str().unwrap_or_default() {
                    "Smoke" => Blast::Smoke,
                    "Flashbang" => Blast::Flash,
                    "Impact Grenade" => Blast::Impact,
                    _ => Blast::Frag,
                },
                fuse: real("fuse"),
                range: (real("minExplosionDistance"), real("maxExplosionDistance")),
                fragments: count("fragments"),
                contusion: real("contusionRadius"),
            }));
        }
        "ItemPropertiesArmor" => Cover::Vest,
        "ItemPropertiesChestRig" => Cover::Carrier,
        "ItemPropertiesHelmet" if items(&v["categories"]).any(|c| c == HEADWEAR) => Cover::Helmet,
        "ItemPropertiesHelmet" => Cover::Face,
        "ItemPropertiesGlasses" => Cover::Face,
        "ItemPropertiesArmorAttachment" if items(&v["types"]).any(|t| t == "armorPlate") => {
            Cover::Plate
        }
        "ItemPropertiesArmorAttachment" => Cover::Attachment,
        _ => return None,
    };
    let class = count("class");
    if class == 0 {
        return None;
    }
    // Les parties fixes ont un matériau, les emplacements de plaque n'en ont pas.
    let parts: Vec<_> = items(&p["armorSlots"])
        .filter_map(|s| {
            let class = s["class"].as_u64().filter(|c| *c > 0)? as u32;
            Some((
                class,
                s["durability"].as_f64()?,
                s["armorMaterial"].as_str()?,
            ))
        })
        .collect();
    let plates = items(&p["armorSlots"]).any(|s| items(&s["allowedPlates"]).next().is_some());
    let resist = |durability: f64, material: &str| {
        let lost = materials[material]["destructibility"].as_f64()?;
        (lost > 0.0).then(|| durability / lost)
    };
    let mut made: Vec<&str> = parts.iter().map(|(_, _, m)| *m).collect();
    if made.is_empty() {
        made.extend(p["material"].as_str());
    }
    made.sort_unstable();
    made.dedup();
    let effective = if plates {
        None
    } else if parts.is_empty() {
        made.first()
            .and_then(|m| resist(real("durability").into(), m))
    } else {
        parts.iter().map(|(_, d, m)| resist(*d, m)).sum()
    };
    let mut covers: Vec<(Part, u32)> = Vec::new();
    let fixed: Vec<_> = items(&p["armorSlots"])
        .filter(|s| s["class"].is_u64())
        .collect();
    let own = if fixed.is_empty() && !plates {
        vec![p]
    } else {
        fixed
    };
    for piece in own {
        let class = piece["class"].as_u64().unwrap_or(0) as u32;
        for part in items(&piece["zones"]).filter_map(|z| Part::of(z.as_str()?)) {
            match covers.iter_mut().find(|(known, _)| *known == part) {
                Some((_, best)) => *best = class.max(*best),
                None => covers.push((part, class)),
            }
        }
    }
    let soft = parts.iter().map(|(class, ..)| *class).max();
    Some(Specs::Armor(Armor {
        cover,
        class,
        soft: soft.filter(|soft| plates && *soft != class),
        durability: count("durability"),
        effective: effective.map(|n| n.round() as u32),
        material: match made[..] {
            [one] if !plates => Some(one.to_owned()),
            _ => None,
        },
        blunt: real("bluntThroughput"),
        speed: real("speedPenalty"),
        turn: real("turnPenalty"),
        ergonomics: real("ergoPenalty"),
        parts: covers,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_round_beats_its_class_but_not_the_next() {
        // M855 : 31 de pénétration.
        let chance = |class| penetration_chance(31, class);
        assert!(chance(2) > 0.95 && chance(3) > 0.85);
        assert!((0.05..0.25).contains(&chance(4)), "{}", chance(4));
        assert_eq!((chance(5), chance(6)), (0.0, 0.0));
        for class in 1..=6 {
            let all: Vec<_> = (0..=120).map(|p| penetration_chance(p, class)).collect();
            assert!(all.is_sorted(), "classe {class}");
        }
    }

    #[test]
    fn ammo_is_read_and_flares_are_not() {
        let mut v = json!({"properties": {"propertiesType": "ItemPropertiesAmmo",
            "caliber": "Caliber12g", "ammoType": "buckshot", "damage": 25, "projectileCount": 8,
            "penetrationPower": 31, "armorDamage": 26, "initialSpeed": 320,
            "accuracyModifier": -0.1}});
        let Some(Specs::Ammo(ammo)) = specs(&v, &Value::Null) else {
            panic!();
        };
        assert_eq!((ammo.total(), ammo.beats(), ammo.speed), (200, 3, 320));
        v["properties"]["caliber"] = json!("Caliber26x75");
        assert!(specs(&v, &Value::Null).is_none());
    }

    #[test]
    fn weak_materials_lower_the_effective_durability() {
        let materials =
            json!({"Aramid": {"destructibility": 0.25}, "Ceramic": {"destructibility": 0.5}});
        let read = |v: Value| match specs(&v, &materials) {
            Some(Specs::Armor(armor)) => armor,
            other => panic!("{other:?}"),
        };
        let plate = read(json!({"types": ["armorPlate"], "properties": {
            "propertiesType": "ItemPropertiesArmorAttachment", "class": 5, "durability": 50,
            "material": "Ceramic"}}));
        assert_eq!((plate.cover, plate.effective), (Cover::Plate, Some(100)));
        let vest = read(
            json!({"properties": {"propertiesType": "ItemPropertiesArmor", "class": 4,
            "durability": 90, "material": "Aramid", "armorSlots": [
                {"allowedPlates": ["x"]},
                {"class": 2, "durability": 30, "armorMaterial": "Aramid"}]}}),
        );
        assert_eq!(
            (vest.soft, vest.effective, vest.material),
            (Some(2), None, None)
        );
        let helmet = read(json!({"categories": [HEADWEAR], "properties": {
            "propertiesType": "ItemPropertiesHelmet", "class": 4, "durability": 30, "armorSlots": [
                {"class": 4, "durability": 20, "armorMaterial": "Aramid"},
                {"class": 4, "durability": 10, "armorMaterial": "Aramid"}]}}));
        assert_eq!((helmet.soft, helmet.effective), (None, Some(120)));
        // Un gilet sans protection n'est pas une armure.
        let rig = json!({"properties": {"propertiesType": "ItemPropertiesChestRig"}});
        assert!(specs(&rig, &materials).is_none());
    }
}
