//! Textes de l'interface.

use tmo_core::{
    Catalog, Chapter, ChapterRecord, Cover, Drawer, GameMode, Group, Kind, Lang, Loot, Shelf,
};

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

/// Version courte, pour les cases du panneau d'affichage.
pub fn kind_short(lang: Lang, kind: Kind) -> &'static str {
    match kind {
        Kind::ExtractPmc => "PMC",
        Kind::ExtractScav => "Scav",
        Kind::ExtractShared => tr(lang, "Communes", "Shared"),
        Kind::Transit => "Transits",
        Kind::SpawnPmc => "Spawn PMC",
        Kind::SpawnScav => "Spawn Scav",
        Kind::Boss => "Boss",
        Kind::Lock => tr(lang, "Portes", "Doors"),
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
        "Depot" => "Dépôt ferroviaire",
        "Walkways" => "Passerelles",
        "Laboratories" => "Laboratoires",
        "Level 03" => "Niveau 03, logements",
        "Level 02" => "Niveau 02, médical",
        "Level 01" => "Niveau 01, sorties",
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

/// Catégorie de la page « Encyclopédie ».
pub fn shelf_name(lang: Lang, shelf: Shelf) -> &'static str {
    match shelf {
        Shelf::All => tr(lang, "Tout", "All"),
        Shelf::Bosses => "Boss",
        Shelf::Keys => tr(lang, "Clés", "Keys"),
        Shelf::Ammo => tr(lang, "Munitions", "Ammo"),
        Shelf::Weapons => tr(lang, "Armes", "Weapons"),
        Shelf::Mods => tr(lang, "Accessoires", "Weapon parts"),
        Shelf::Armor => "Protections",
        Shelf::Gear => tr(lang, "Équipement", "Gear"),
        Shelf::Meds => tr(lang, "Soins", "Medical"),
        Shelf::Food => tr(lang, "Vivres", "Provisions"),
        Shelf::Barter => tr(lang, "Troc", "Barter"),
        Shelf::Quests => tr(lang, "Quêtes", "Quests"),
        Shelf::Collector => tr(lang, "Collection", "Collector"),
        Shelf::Hideout => tr(lang, "Planque", "Hideout"),
    }
}

pub fn shelf_about(lang: Lang, shelf: Shelf) -> &'static str {
    match shelf {
        Shelf::All => tr(lang, "Tous les objets", "Every item"),
        Shelf::Bosses => tr(
            lang,
            "Santé, protection, équipement et apparitions des boss et de leurs gardes",
            "Health, armor, equipment and spawns of bosses and their guards",
        ),
        Shelf::Keys => tr(
            lang,
            "Clés de porte, cartes d'accès et plans des cartes",
            "Door keys, keycards and map plans",
        ),
        Shelf::Ammo => tr(
            lang,
            "Comparer les munitions par calibre, et les grenades",
            "Compare rounds by caliber, and grenades",
        ),
        Shelf::Weapons => tr(lang, "Armes à feu et couteaux", "Firearms and knives"),
        Shelf::Mods => tr(
            lang,
            "Viseurs, chargeurs, crosses et autres pièces d'arme",
            "Sights, magazines, stocks and other weapon parts",
        ),
        Shelf::Armor => tr(
            lang,
            "Comparer gilets, plaques, casques et visières",
            "Compare body armor, plates, helmets and visors",
        ),
        Shelf::Gear => tr(
            lang,
            "Sacs, gilets tactiques, casques audio et objets spéciaux",
            "Backpacks, chest rigs, headsets and special items",
        ),
        Shelf::Meds => tr(
            lang,
            "Soins, médicaments et stimulants",
            "Medkits, drugs and stimulants",
        ),
        Shelf::Food => tr(lang, "Nourriture et boissons", "Food and drinks"),
        Shelf::Barter => tr(
            lang,
            "Objets à échanger, à fabriquer ou à vendre",
            "Items to trade, craft with or sell",
        ),
        Shelf::Quests => tr(
            lang,
            "Objets de quête, et objets demandés par une quête",
            "Quest items, and items asked by a quest",
        ),
        Shelf::Collector => tr(
            lang,
            "Objets de la quête Collectionneur",
            "Items of the Collector quest",
        ),
        Shelf::Hideout => tr(
            lang,
            "Demandés ou fabriqués dans la planque",
            "Needed or crafted in the hideout",
        ),
    }
}

/// Subdivision d'une catégorie.
pub fn drawer_name(lang: Lang, drawer: &Drawer, catalog: &Catalog) -> String {
    let name = match drawer {
        Drawer::None => "",
        Drawer::Group(Group::Key) => tr(lang, "Clés", "Keys"),
        Drawer::Group(Group::Card) => tr(lang, "Cartes d'accès", "Keycards"),
        Drawer::Group(Group::Map) => tr(lang, "Plans", "Map plans"),
        Drawer::Group(group) => group_name(lang, *group),
        Drawer::Caliber(id) => return caliber_name(lang, id),
        Drawer::Grenade => "Grenades",
        Drawer::OtherAmmo => tr(lang, "Boîtes, fusées et autres", "Boxes, flares and more"),
        Drawer::Cover(Cover::Vest) => tr(lang, "Gilets pare-balles", "Body armor"),
        Drawer::Cover(Cover::Carrier) => tr(lang, "Porte-plaques", "Plate carriers"),
        Drawer::Cover(Cover::Plate) => tr(lang, "Plaques", "Plates"),
        Drawer::Cover(Cover::Helmet) => tr(lang, "Casques", "Helmets"),
        Drawer::Cover(Cover::Attachment) => tr(lang, "Pièces de casque", "Helmet parts"),
        Drawer::Cover(Cover::Face) => tr(lang, "Masques et lunettes", "Masks and glasses"),
        Drawer::Category(id) => catalog.category(id).unwrap_or("?"),
    };
    name.to_owned()
}

/// Calibres, dans l'ordre affiché : fusils, pistolets, gros calibres, fusils à pompe.
pub const CALIBERS: [(&str, &str); 28] = [
    ("Caliber545x39", "5.45x39"),
    ("Caliber556x45NATO", "5.56x45"),
    ("Caliber762x39", "7.62x39"),
    ("Caliber762x35", ".300 BLK"),
    ("Caliber762x51", "7.62x51"),
    ("Caliber762x54R", "7.62x54R"),
    ("Caliber68x51", "6.8x51"),
    ("Caliber58x42", "5.8x42"),
    ("Caliber9x39", "9x39"),
    ("Caliber366TKM", ".366 TKM"),
    ("Caliber127x55", "12.7x55"),
    ("Caliber9x18PM", "9x18"),
    ("Caliber9x19PARA", "9x19"),
    ("Caliber9x21", "9x21"),
    ("Caliber762x25TT", "7.62x25"),
    ("Caliber1143x23ACP", ".45 ACP"),
    ("Caliber46x30", "4.6x30"),
    ("Caliber57x28", "5.7x28"),
    ("Caliber9x33R", ".357"),
    ("Caliber127x33", ".50 AE"),
    ("Caliber784x49", ".308 ME"),
    ("Caliber86x70", ".338"),
    ("Caliber93x64", "9.3x64"),
    ("Caliber127x99", ".50 BMG"),
    ("Caliber12g", "12/70"),
    ("Caliber20g", "20/70"),
    ("Caliber23x75", "23x75"),
    ("Caliber40x46", "40x46"),
];

fn caliber_name(lang: Lang, id: &str) -> String {
    let known = CALIBERS.iter().find(|(known, _)| *known == id);
    // Un calibre arrivé avec une mise à jour du jeu.
    let name = known.map_or(id.trim_start_matches("Caliber"), |(_, name)| name);
    match lang {
        Lang::Fr if !name.starts_with('.') => name.replace('.', ","),
        _ => name.to_owned(),
    }
}

pub fn material_name(lang: Lang, id: &str) -> &str {
    match id {
        "Aramid" => tr(lang, "Aramide", "Aramid"),
        "Combined" => tr(lang, "Composite", "Combined"),
        "Titan" => tr(lang, "Titane", "Titanium"),
        "ArmoredSteel" => tr(lang, "Acier", "Steel"),
        "Ceramic" => tr(lang, "Céramique", "Ceramic"),
        "Glass" => tr(lang, "Verre", "Glass"),
        other => other,
    }
}

/// Nom d'un chapitre de l'histoire ; un inconnu garde celui lu dans le jeu.
pub fn chapter_name(lang: Lang, id: &str, record: Option<&ChapterRecord>) -> String {
    match (Chapter::known(id), record) {
        (Some(chapter), _) => tr(lang, chapter.french, chapter.english).to_owned(),
        (None, Some(record)) if !record.name.is_empty() => record.name.clone(),
        _ => id.to_owned(),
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
