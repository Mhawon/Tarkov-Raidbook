//! Textes de l'interface.

use tmo_core::{GameMode, Group, Kind, Lang, Loot};

pub fn tr<'a>(lang: Lang, fr: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Fr => fr,
        Lang::En => en,
    }
}

pub fn mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Regular => "PvP",
        GameMode::Pve => "PvE",
    }
}

pub fn kind_name(lang: Lang, kind: Kind) -> &'static str {
    match kind {
        Kind::ExtractPmc => tr(lang, "Extractions PMC", "PMC extracts"),
        Kind::ExtractScav => tr(lang, "Extractions Scav", "Scav extracts"),
        Kind::ExtractShared => tr(lang, "Extractions communes", "Shared extracts"),
        Kind::Transit => tr(lang, "Transits", "Transits"),
        Kind::SpawnPmc => tr(lang, "Apparitions PMC", "PMC spawns"),
        Kind::SpawnScav => tr(lang, "Apparitions Scav", "Scav spawns"),
        Kind::Boss => tr(lang, "Boss", "Bosses"),
        Kind::Lock => tr(lang, "Portes à clé", "Locked doors"),
        Kind::Hazard => tr(lang, "Dangers", "Hazards"),
        Kind::Switch => tr(lang, "Interrupteurs", "Switches"),
    }
}

/// Version courte, pour les boutons posés sur la carte.
pub fn kind_short(lang: Lang, kind: Kind) -> &'static str {
    match kind {
        Kind::ExtractPmc => tr(lang, "Sorties PMC", "PMC exits"),
        Kind::ExtractScav => tr(lang, "Sorties Scav", "Scav exits"),
        Kind::ExtractShared => tr(lang, "Communes", "Shared"),
        Kind::Transit => "Transits",
        Kind::SpawnPmc => "Spawn PMC",
        Kind::SpawnScav => "Spawn Scav",
        Kind::Boss => "Boss",
        Kind::Lock => tr(lang, "Clés", "Keys"),
        Kind::Hazard => tr(lang, "Dangers", "Hazards"),
        Kind::Switch => tr(lang, "Leviers", "Levers"),
    }
}

pub fn loot_name(lang: Lang, loot: Loot) -> &'static str {
    match loot {
        Loot::Cache => tr(lang, "Caches", "Hidden caches"),
        Loot::Bag => tr(lang, "Sacs de sport", "Duffle bags"),
        Loot::Suitcase => tr(lang, "Valises", "Suitcases"),
        Loot::Jacket => tr(lang, "Vestes", "Jackets"),
        Loot::Body => tr(lang, "Corps", "Bodies"),
        Loot::Weapon => tr(lang, "Caisses d'armes", "Weapon boxes"),
        Loot::Ammo => tr(lang, "Caisses de munitions", "Ammo boxes"),
        Loot::Grenade => tr(lang, "Caisses de grenades", "Grenade boxes"),
        Loot::Crate => tr(lang, "Caisses militaires", "Wooden crates"),
        Loot::Supply => tr(
            lang,
            "Caisses de fournitures et de rations",
            "Technical and ration crates",
        ),
        Loot::Medical => tr(lang, "Matériel médical", "Medical supplies"),
        Loot::Toolbox => tr(lang, "Boîtes à outils", "Toolboxes"),
        Loot::Computer => tr(lang, "Ordinateurs", "Computers"),
        Loot::Drawer => tr(lang, "Tiroirs", "Drawers"),
        Loot::Safe => tr(lang, "Coffres-forts", "Safes"),
        Loot::Register => tr(lang, "Caisses enregistreuses", "Cash registers"),
        Loot::Other => tr(lang, "Autres conteneurs", "Other containers"),
    }
}

/// Les étages les plus courants ; les autres gardent leur nom d'origine.
pub fn floor_name(lang: Lang, name: Option<&str>) -> String {
    let Some(name) = name else {
        return tr(lang, "Rez-de-chaussée", "Ground").to_owned();
    };
    if lang == Lang::En {
        return name.to_owned();
    }
    // Même numérotation que les textes français du jeu : « 3rd Floor » y est le « 3e étage ».
    match name {
        "2nd Floor" | "Second Level" => "2e étage",
        "3rd Floor" => "3e étage",
        "4th Floor" => "4e étage",
        "5th Floor" => "5e étage",
        "Underground" => "Sous-sol",
        "Tunnels" => "Tunnels",
        "Garage" => "Garage",
        "Bunkers" => "Bunkers",
        "Technical" => "Niveau technique",
        other => other,
    }
    .to_owned()
}

/// Genre d'un objet ; vide si ce n'est rien de particulier.
pub fn group_name(lang: Lang, group: Group) -> &'static str {
    match group {
        Group::Key => tr(lang, "Clé", "Key"),
        Group::Card => tr(lang, "Carte d'accès", "Keycard"),
        Group::Map => tr(lang, "Plan de carte", "Map plan"),
        Group::Quest => tr(lang, "Objet de quête", "Quest item"),
        Group::Other => "",
    }
}

/// Marchands qui donnent des quêtes, par identifiant ; les noms sont ceux du jeu.
pub fn trader_name(lang: Lang, id: &str) -> &'static str {
    match id {
        "54cb50c76803fa8b248b4571" => "Prapor",
        "54cb57776803fa99248b456e" => tr(lang, "La Toubib", "Therapist"),
        "579dc571d53a0658a154fbec" => "Fence",
        "58330581ace78e27b8b10cee" => "Skier",
        "5935c25fb3acc3127c3d8cd9" => "Peacekeeper",
        "5a7c2eca46aef81a7ca2145d" => tr(lang, "Le Mécano", "Mechanic"),
        "5ac3b934156ae10c4430e83c" => "Ragman",
        "5c0647fdd443bc2504c2d371" => "Jaeger",
        "638f541a29ffd1183d187f57" => "Lightkeeper",
        "656f0f98d80a697f855d34b1" => tr(lang, "Conducteur du BTR", "BTR Driver"),
        "6617beeaa9cfa777ca915b7c" => "Ref",
        _ => tr(lang, "Autre marchand", "Other trader"),
    }
}
