//! Plan de « End of the Line » par Tarkov Map Pro (CC BY-NC-SA 4.0), téléchargé à l'affichage comme
//! les autres cartes. Il arrive sans couleurs et tourné d'un quart de tour : tout est remis ici
//! dans le repère de `extra_maps.json`. Sans réseau ni cache, ou si le fichier change de forme, le
//! plan livré avec l'outil le remplace.

use crate::api::Fetcher;
use crate::cache::Store;

pub(crate) const URL: &str = "https://tarkovmappro.com/map-assets/end-of-the-line.svg";
pub(crate) const BUILTIN: &str = include_str!("../../../assets/end_of_the_line.svg");

/// Cadre du dessin d'origine, à deux unités par mètre.
const FRAME: &str = r#"viewBox="0 0 756 644""#;
/// Le nôtre, en mètres, et le passage de l'un à l'autre : x du jeu vers la gauche, z vers le bas.
const OUR_FRAME: &str = r#"viewBox="0 0 322 378""#;
const TURN: &str = "matrix(0 .5 -.5 0 322 0)";

/// Étages, du plus bas au plus haut : mêmes noms dans les deux plans.
pub(crate) const FLOORS: [&str; 6] = [
    "ground",
    "depot-upper-level",
    "terragroup-floor",
    "residential-floor",
    "medical-floor",
    "upper-floor",
];

const STYLE: &str = "<style>\
    .tm-ground{fill:#171f21}\
    .tm-gbuilding{fill:#222b2d;stroke:#56666a;stroke-width:.5}\
    .tm-gwall{fill:#b9c4bf}\
    .tm-iwall{fill:#8f9c97}\
    .tm-bwall,.tm-fwall{fill:#66767a}\
    .tm-door{fill:#e2b65c}\
    .tm-g-water{fill:#16384a;stroke:#2b5a73;stroke-width:.5}\
    .tm-g-rail{fill:#55615f}\
    .tm-p{fill:#2c3638;stroke:#4a5759;stroke-width:.12}\
    .tm-p-low,.tm-p-heap,.tm-p-bin,.tm-p-ring,.tm-p-rock{fill:#222b2c;stroke:#313c3d}\
    .tm-p-pipe,.tm-p-pipeins{fill:#3b3029;stroke:#6b4a38}\
    .tm-p-cont{fill:#3d3628;stroke:#776343}\
    .tm-p-veh,.tm-p-railcar,.tm-p-wagon{fill:#2f4049;stroke:#5f8296}\
    .tm-p-barrier{fill:#4b5552;stroke:#8d9893}\
    .tm-p-stair{fill:#4a4020;stroke:#c99f3d}\
    .tm-p-stairstep{fill:#c99f3d;stroke:none}\
    .tm-quests{display:none}\
    </style>";

pub(crate) fn load(fetcher: &dyn Fetcher, store: &Store) -> Vec<u8> {
    let plan = crate::dataset::translated(fetcher, store, URL, |body| {
        adapt(std::str::from_utf8(body).ok()?)
    });
    plan.unwrap_or_else(|| BUILTIN.to_owned()).into_bytes()
}

/// `None` si le fichier n'a plus la forme connue : mieux vaut un plan simple qu'un plan décalé.
fn adapt(svg: &str) -> Option<String> {
    let (head, body) = svg.split_once(FRAME)?;
    let body = body.replacen('>', &format!(">{STYLE}"), 1);
    let mut out = format!("{head}{OUR_FRAME}{body}");
    for floor in FLOORS {
        let group = format!(r#"<g id="{floor}""#);
        if out.matches(&group).count() != 1 {
            return None;
        }
        out = out.replace(&group, &format!(r#"{group} transform="{TURN}""#));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::{Point, Rect};

    fn sample() -> String {
        let floors: String = FLOORS
            .iter()
            .map(|id| {
                format!(r#"<g id="{id}"><path class="tm-gwall" d="M296 400h20v10h-20z"/></g>"#)
            })
            .collect();
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {FRAME} class="tm-map">{floors}</svg>"#)
    }

    #[test]
    fn every_floor_lands_where_the_game_says() {
        let maps = crate::maps::parse(include_bytes!("../../../assets/extra_maps.json")).unwrap();
        let map = &maps[0];
        let svg = adapt(&sample()).unwrap();
        for floor in FLOORS {
            let plan = crate::SvgLayer::new(&svg, Some(floor), map.svg_world_rect()).unwrap();
            // Le mur va de l'origine du jeu à x = 5, z = 10.
            let alpha = |x: f64, z: f64| {
                let at = map.project(x, z);
                let end = Point {
                    x: at.x + 0.5,
                    y: at.y + 0.5,
                };
                plan.render(Rect::from_corners(at, end), 8).unwrap().rgba[3]
            };
            assert_eq!(alpha(2.5, 5.0), 255, "{floor}");
            assert_eq!((alpha(-2.0, 5.0), alpha(2.5, 12.0)), (0, 0), "{floor}");
        }
    }

    #[test]
    fn an_unknown_shape_is_refused() {
        assert!(adapt("<svg/>").is_none());
        assert!(adapt(&sample().replace("0 0 756 644", "0 0 800 644")).is_none());
        assert!(adapt(&sample().replace("medical-floor", "floor-5")).is_none());
    }
}
