//! Contrôle du catalogue et des pages du wiki sur les vraies données :
//! `cargo run --release -p tmo-core --example items -- <cache> rb-vo`

use tmo_core::{
    Block, Client, GameMode, INSIDE, Kind, Lang, Part, Shelf, Store, article, door_images,
};

fn main() {
    let mut args = std::env::args().skip(1);
    let store = Store::new(args.next().expect("dossier du cache"));
    let query = args.next().unwrap_or_default();
    let client = Client::default();
    let data = tmo_core::load(&client, &store, GameMode::Regular, Lang::Fr).expect("cartes");
    let start = std::time::Instant::now();
    let catalog = tmo_core::load_catalog(&client, &store, Lang::Fr, &data).expect("objets");
    println!("{} objets en {:?}", catalog.items.len(), start.elapsed());
    for shelf in [
        Shelf::Keys,
        Shelf::Ammo,
        Shelf::Weapons,
        Shelf::Mods,
        Shelf::Armor,
        Shelf::Gear,
        Shelf::Meds,
        Shelf::Food,
        Shelf::Barter,
        Shelf::Quests,
        Shelf::Collector,
        Shelf::Hideout,
    ] {
        println!("{shelf:?} : {}", catalog.search("", shelf).len());
        println!("    {:?}", catalog.drawers(shelf));
    }
    for foe in &catalog.foes {
        let parts = [
            Part::Head,
            Part::Face,
            Part::Chest,
            Part::Stomach,
            Part::LeftArm,
        ];
        let parts = parts.map(|p| (foe.health(p), foe.shield(&catalog, p).map(|s| s.class)));
        println!(
            "{} ({}) {parts:?} avec {:?}, chez {:?}",
            foe.name, foe.id, foe.guards, foe.leaders
        );
    }
    // À comparer aux tableaux connus.
    for item in &catalog.items {
        if let (Some(specs), true) = (&item.specs, item.name.contains("M855") || query == "specs") {
            println!("{} : {specs:?}", item.name);
        }
    }
    for item in catalog.search(&query, Shelf::All).into_iter().take(3) {
        let item = &catalog.items[item];
        let id = &item.id;
        println!(
            "\n# {} ({}) {:?} {:?}",
            item.name, item.short, item.english, item.flea
        );
        println!("portes {:?}", catalog.doors(id));
        println!("points {}", catalog.spawns(id).len());
        println!("quêtes {:?}", catalog.uses(id));
        let Some(link) = &item.wiki else { continue };
        let page = article(&client, &store, link).expect("wiki");
        for (name, blocks) in [
            ("où", &page.found),
            ("porte", &page.door),
            ("derrière", &page.inside),
            ("quêtes", &page.quests),
        ] {
            println!("## {name}");
            for block in blocks {
                match block {
                    Block::Images(images) => images
                        .iter()
                        .for_each(|i| println!("  [{}] {}", i.caption, i.preview)),
                    Block::Heading(spans) | Block::Line { spans, .. } => {
                        println!(
                            "  {}",
                            spans.iter().map(|s| s.text.as_str()).collect::<String>()
                        );
                    }
                }
            }
        }
    }
    // Couverture des photos de porte, carte par carte.
    for map in &data.game.maps {
        let locks = map.markers.iter().filter(|m| m.kind == Kind::Lock);
        let mut keys: Vec<_> = locks
            .filter_map(|m| Some((m.key.clone(), m.names.first()?.clone())))
            .collect();
        keys.sort();
        keys.dedup();
        if keys.is_empty() {
            continue;
        }
        let images = door_images(&client, &store, &map.normalized_name, &keys).expect("photos");
        let inside = images
            .iter()
            .filter(|i| i.caption.starts_with(INSIDE))
            .count();
        println!(
            "{} : {} clés, {} photos dont {inside} de l'intérieur",
            map.name,
            keys.len(),
            images.len()
        );
        for (id, name) in keys {
            let shot = images
                .iter()
                .find(|i| i.caption.trim_start_matches(INSIDE) == id);
            println!(
                "    {name} -> {}",
                shot.map_or("aucune", |i| i.url.split('/').nth(7).unwrap_or(&i.url))
            );
        }
    }
}
