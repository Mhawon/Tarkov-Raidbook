//! Télécharge les vraies données et dessine une carte avec ses marqueurs, pour vérifier le calage.
//! Usage : render <dossier-cache> <carte> <sortie.png> [étage]

use tmo_core::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, key, out, ..] = args.as_slice() else {
        return Err("usage : render <cache> <carte> <sortie.png> [étage]".into());
    };
    let (client, store) = (Client::default(), Store::new(dir));
    let data = load(&client, &store, GameMode::Regular, Lang::Fr)?;
    println!(
        "{} fonds, {} cartes, {} quêtes, {} ignorés",
        data.configs.len(),
        data.game.maps.len(),
        data.game.quests.len(),
        data.game.skipped
    );
    let profile = Profile::default();
    let rules = Rules::new(&data.game.quests, &profile, 0);
    for map in &data.game.maps {
        let quests = on_map(&data.game, &rules, &map.id, Filter::All).len();
        let config = data.config(&map.normalized_name).map(|c| c.key.as_str());
        println!(
            "  {} → {config:?}, {} marqueurs, {quests} quêtes",
            map.name,
            map.markers.len()
        );
    }
    let map = data
        .game
        .maps
        .iter()
        .find(|m| m.normalized_name == *key)
        .ok_or("carte inconnue")?;
    let config = data.config(key).ok_or("pas de fond")?;
    let url = config.svg_path.as_deref().ok_or("pas de SVG")?;
    let svg = String::from_utf8(load_resource(&client, &store, url)?)?;
    let group = args
        .get(3)
        .map(String::as_str)
        .or(config.svg_layer.as_deref());
    let layer = SvgLayer::new(&svg, group, config.svg_world_rect())?;

    let world = config.world_rect();
    let side = world.width().max(world.height());
    let square = Rect::from_corners(
        world.min,
        Point {
            x: world.min.x + side,
            y: world.min.y + side,
        },
    );
    const SIZE: u32 = 1400;
    let start = std::time::Instant::now();
    let raster = layer.render(square, SIZE).ok_or("rendu impossible")?;
    println!("carte entière : {:?}", start.elapsed());
    let tile = Rect::from_corners(
        world.center(),
        Point {
            x: world.center().x + 16.0,
            y: world.center().y + 16.0,
        },
    );
    let start = std::time::Instant::now();
    layer.render(tile, 512);
    println!("une tuile au zoom 5 : {:?}", start.elapsed());

    let mut image = image::RgbaImage::from_raw(SIZE, SIZE, raster.rgba).ok_or("image")?;
    for p in image.pixels_mut() {
        p.0[3] = 255;
    }
    let mut dot = |pos: Pos, color: [u8; 3]| {
        let p = config.project(pos.x, pos.z);
        let scale = f64::from(SIZE) / side;
        let (x, y) = ((p.x - world.min.x) * scale, (p.y - world.min.y) * scale);
        for dx in -4..=4 {
            for dy in -4..=4 {
                let (x, y) = (x as i64 + dx, y as i64 + dy);
                if x >= 0 && y >= 0 && x < SIZE.into() && y < SIZE.into() {
                    image.put_pixel(
                        x as u32,
                        y as u32,
                        image::Rgba([color[0], color[1], color[2], 255]),
                    );
                }
            }
        }
    };
    for marker in &map.markers {
        match marker.kind {
            Kind::ExtractPmc | Kind::ExtractShared => dot(marker.pos, [0, 255, 0]),
            Kind::Lock => dot(marker.pos, [255, 220, 0]),
            Kind::Transit => dot(marker.pos, [255, 0, 255]),
            _ => {}
        }
    }
    for view in on_map(&data.game, &rules, &map.id, Filter::All) {
        for (objective, _) in view.objectives {
            for place in objective.places.iter().filter(|p| p.map == map.id) {
                dot(place.pos, [255, 40, 40]);
            }
        }
    }
    image.save(out)?;
    Ok(())
}
