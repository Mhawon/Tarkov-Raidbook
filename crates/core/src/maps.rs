//! Configuration des fonds de carte de tarkov.dev (`maps.json`) et projection.
//!
//! L'espace « monde » est en pixels au zoom 0, y vers le bas : au zoom z, tout est multiplié
//! par 2^z. C'est la même convention que Leaflet, utilisé par le site.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    /// Les deux coins peuvent être donnés dans n'importe quel ordre.
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self {
            min: Point {
                x: a.x.min(b.x),
                y: a.y.min(b.y),
            },
            max: Point {
                x: a.x.max(b.x),
                y: a.y.max(b.y),
            },
        }
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    fn union(&self, other: &Self) -> Self {
        Self {
            min: Point {
                x: self.min.x.min(other.min.x),
                y: self.min.y.min(other.min.y),
            },
            max: Point {
                x: self.max.x.max(other.max.x),
                y: self.max.y.max(other.max.y),
            },
        }
    }

    pub fn expand(&self, by: f64) -> Self {
        Self {
            min: Point {
                x: self.min.x - by,
                y: self.min.y - by,
            },
            max: Point {
                x: self.max.x + by,
                y: self.max.y + by,
            },
        }
    }

    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    pub fn center(&self) -> Point {
        Point {
            x: (self.min.x + self.max.x) / 2.0,
            y: (self.min.y + self.max.y) / 2.0,
        }
    }
}

/// Zone couverte par un étage, en coordonnées de jeu ; `bounds` vide = toute la carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Extent {
    pub height: [f64; 2],
    pub bounds: Vec<Rect>,
}

impl Extent {
    fn covers(&self, x: f64, z: f64) -> bool {
        self.bounds.is_empty() || self.bounds.iter().any(|r| r.contains(Point { x, y: z }))
    }

    fn overlaps(&self, bottom: f64, top: f64) -> bool {
        top >= self.height[0] && bottom < self.height[1]
    }

    fn contains(&self, bottom: f64, top: f64) -> bool {
        bottom >= self.height[0] && top <= self.height[1]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub svg_layer: Option<String>,
    pub tile_path: Option<String>,
    pub extents: Vec<Extent>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub x: f64,
    pub z: f64,
    pub text: String,
    pub french: Option<String>,
    pub rotation: f64,
    /// En pourcentage de la taille normale.
    pub size: f64,
    pub bottom: f64,
    pub top: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapConfig {
    pub key: String,
    /// Variantes qui partagent le même fond (usine de nuit, Point zéro 21+…).
    pub alt_maps: Vec<String>,
    pub tile_size: f64,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub transform: [f64; 4],
    pub rotation: f64,
    pub bounds: Rect,
    pub svg_bounds: Rect,
    pub author: Option<String>,
    pub svg_path: Option<String>,
    pub svg_layer: Option<String>,
    pub tile_path: Option<String>,
    pub height_range: [f64; 2],
    pub base_label: Option<String>,
    pub layers: Vec<Layer>,
    pub labels: Vec<Label>,
    /// Étage à montrer d'abord ; `None` pour le niveau de base.
    pub first_layer: Option<usize>,
    pub first_bounds: Option<Rect>,
}

impl MapConfig {
    /// Fond vide, cadré sur ces points : pour une carte que tarkov.dev n'a pas encore dessinée.
    pub fn blank(key: &str, points: impl Iterator<Item = (f64, f64)>) -> Option<Self> {
        let points = points.map(|(x, y)| Point { x, y });
        let area = points
            .map(|p| Rect { min: p, max: p })
            .reduce(|a, b| Rect {
                min: Point {
                    x: a.min.x.min(b.min.x),
                    y: a.min.y.min(b.min.y),
                },
                max: Point {
                    x: a.max.x.max(b.max.x),
                    y: a.max.y.max(b.max.y),
                },
            })?;
        let side = area.width().max(area.height()).max(1.0);
        let bounds = area.expand(side * 0.1);
        Some(Self {
            key: key.to_owned(),
            alt_maps: Vec::new(),
            tile_size: 256.0,
            min_zoom: 1,
            max_zoom: 6,
            transform: [256.0 / side, 0.0, 256.0 / side, 0.0],
            // Le nord en haut, comme presque toutes les cartes.
            rotation: 180.0,
            bounds,
            svg_bounds: bounds,
            author: None,
            svg_path: None,
            svg_layer: None,
            tile_path: None,
            height_range: [f64::NEG_INFINITY, f64::INFINITY],
            base_label: None,
            layers: Vec::new(),
            labels: Vec::new(),
            first_layer: None,
            first_bounds: None,
        })
    }

    pub fn is_blank(&self) -> bool {
        self.svg_path.is_none() && self.tile_path.is_none()
    }

    /// Mention à afficher avec le fond.
    pub fn credit(&self) -> Option<String> {
        let borrowed = self.svg_path.as_deref() == Some(crate::plan::URL);
        let from = if borrowed {
            ", CC BY-NC-SA"
        } else {
            " / tarkov.dev"
        };
        self.author.as_ref().map(|a| format!("© {a}{from}"))
    }

    /// Coordonnées de jeu → monde.
    pub fn project(&self, x: f64, z: f64) -> Point {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let [a, b, c, d] = self.transform;
        Point {
            x: a * (x * cos - z * sin) + b,
            y: -c * (x * sin + z * cos) + d,
        }
    }

    /// Monde → coordonnées de jeu (x, z).
    pub fn unproject(&self, p: Point) -> (f64, f64) {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let [a, b, c, d] = self.transform;
        let (rx, ry) = ((p.x - b) / a, (d - p.y) / c);
        (rx * cos + ry * sin, ry * cos - rx * sin)
    }

    fn project_rect(&self, rect: &Rect) -> Rect {
        // Les quatre coins : une carte peut être tournée d'un angle quelconque.
        let (min, max) = (rect.min, rect.max);
        let one = Rect::from_corners(self.project(min.x, min.y), self.project(max.x, max.y));
        let two = Rect::from_corners(self.project(min.x, max.y), self.project(max.x, min.y));
        one.union(&two)
    }

    pub fn world_rect(&self) -> Rect {
        self.project_rect(&self.bounds)
    }

    /// Partie de la carte à montrer d'abord.
    pub fn first_rect(&self) -> Option<Rect> {
        self.first_bounds.as_ref().map(|r| self.project_rect(r))
    }

    pub fn svg_world_rect(&self) -> Rect {
        self.project_rect(&self.svg_bounds)
    }

    pub fn matches(&self, normalized_name: &str) -> bool {
        self.key == normalized_name || self.alt_maps.iter().any(|m| m == normalized_name)
    }

    /// Niveaux du plus bas au plus haut ; `None` est le niveau de base.
    pub fn floors(&self) -> Vec<Option<usize>> {
        let range = |i: usize| {
            self.layers[i]
                .extents
                .first()
                .map_or([0.0; 2], |e| e.height)
        };
        let mut order: Vec<usize> = (0..self.layers.len()).collect();
        order.sort_by(|a, b| {
            let ([a0, a1], [b0, b1]) = (range(*a), range(*b));
            a0.total_cmp(&b0).then(a1.total_cmp(&b1))
        });
        // Un sous-sol descend « à l'infini » (-1000…) ou commence sous le niveau de base.
        let below = |i: &usize| range(*i)[0] <= -100.0 || range(*i)[0] < self.height_range[0];
        let (under, over): (Vec<_>, Vec<_>) = order.into_iter().partition(below);
        let under = under.into_iter().map(Some);
        under
            .chain([None])
            .chain(over.into_iter().map(Some))
            .collect()
    }

    /// Étage où se trouve un élément ; `None` pour le niveau de base.
    pub fn layer_at(&self, x: f64, z: f64, bottom: f64, top: f64) -> Option<usize> {
        let find = |test: fn(&Extent, f64, f64) -> bool| {
            self.layers.iter().position(|layer| {
                let mut extents = layer.extents.iter();
                extents.any(|e| test(e, bottom, top) && e.covers(x, z))
            })
        };
        find(Extent::contains).or_else(|| find(Extent::overlaps))
    }

    /// L'élément appartient-il au niveau affiché ? Même règle que le site.
    pub fn is_on(&self, layer: Option<usize>, x: f64, z: f64, bottom: f64, top: f64) -> bool {
        if let Some(index) = layer {
            return self.layers.get(index).is_some_and(|l| {
                let mut extents = l.extents.iter();
                extents.any(|e| e.overlaps(bottom, top) && e.covers(x, z))
            });
        }
        let indoors = self
            .layers
            .iter()
            .flat_map(|l| &l.extents)
            .any(|e| !e.bounds.is_empty() && e.contains(bottom, top) && e.covers(x, z));
        !indoors && top >= self.height_range[0] && bottom < self.height_range[1]
    }
}

/// Seul un JSON invalide est une erreur ; une carte mal formée est ignorée.
pub fn parse(bytes: &[u8]) -> Result<Vec<MapConfig>, serde_json::Error> {
    let root: Value = serde_json::from_slice(bytes)?;
    Ok(list(&root)
        .iter()
        .flat_map(|group| list(&group["maps"]))
        .filter(|map| map["projection"] == "interactive")
        .filter_map(map_config)
        .collect())
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// Certains nombres sont écrits sous forme de chaîne.
fn number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::String(s) => s.trim().parse().ok(),
        other => other.as_f64(),
    };
    number.filter(|n| n.is_finite())
}

fn pair(value: &Value) -> Option<[f64; 2]> {
    Some([number(value.get(0)?)?, number(value.get(1)?)?])
}

/// Deux coins, éventuellement suivis d'un nom.
fn rect(value: &Value) -> Option<Rect> {
    let ([ax, ay], [bx, by]) = (pair(value.get(0)?)?, pair(value.get(1)?)?);
    Some(Rect::from_corners(
        Point { x: ax, y: ay },
        Point { x: bx, y: by },
    ))
}

fn map_config(v: &Value) -> Option<MapConfig> {
    let t = &v["transform"];
    let transform = [
        number(&t[0])?,
        number(&t[1])?,
        number(&t[2])?,
        number(&t[3])?,
    ];
    let bounds = rect(&v["bounds"])?;
    let zoom = |key: &str| number(&v[key]).map(|z| z.clamp(0.0, 12.0) as u8);
    (transform[0] != 0.0 && transform[2] != 0.0).then_some(())?;
    let layers: Vec<_> = list(&v["layers"]).iter().filter_map(layer).collect();
    let first = v["firstLayer"].as_str();
    Some(MapConfig {
        first_layer: first.and_then(|n| layers.iter().position(|l| l.name == n)),
        first_bounds: rect(&v["firstBounds"]),
        key: text(&v["key"])?,
        alt_maps: list(&v["altMaps"]).iter().filter_map(text).collect(),
        tile_size: number(&v["tileSize"])
            .filter(|s| *s >= 16.0)
            .unwrap_or(256.0),
        min_zoom: zoom("minZoom").unwrap_or(1),
        max_zoom: zoom("maxZoom").unwrap_or(5),
        transform,
        rotation: number(&v["coordinateRotation"]).unwrap_or(0.0),
        bounds,
        svg_bounds: rect(&v["svgBounds"]).unwrap_or(bounds),
        author: text(&v["author"]),
        svg_path: text(&v["svgPath"]),
        svg_layer: text(&v["svgLayer"]),
        tile_path: text(&v["tilePath"]),
        height_range: pair(&v["heightRange"]).unwrap_or([f64::NEG_INFINITY, f64::INFINITY]),
        base_label: text(&v["layerLabel"]),
        layers,
        labels: list(&v["labels"]).iter().filter_map(label).collect(),
    })
}

fn layer(v: &Value) -> Option<Layer> {
    let extents = list(&v["extents"]).iter().filter_map(|e| {
        Some(Extent {
            height: pair(&e["height"])?,
            bounds: list(&e["bounds"]).iter().filter_map(rect).collect(),
        })
    });
    Some(Layer {
        name: text(&v["name"])?,
        svg_layer: text(&v["svgLayer"]),
        tile_path: text(&v["tilePath"]),
        extents: extents.collect(),
    })
}

fn label(v: &Value) -> Option<Label> {
    let [x, z] = pair(&v["position"])?;
    Some(Label {
        x,
        z,
        text: text(&v["text"])?,
        french: text(&v["fr"]),
        rotation: number(&v["rotation"]).unwrap_or(0.0),
        size: number(&v["size"]).unwrap_or(100.0),
        bottom: number(&v["bottom"]).unwrap_or(f64::NEG_INFINITY),
        top: number(&v["top"]).unwrap_or(f64::INFINITY),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> Vec<MapConfig> {
        parse(include_bytes!("../../../assets/maps.json")).unwrap()
    }

    fn map(key: &str) -> MapConfig {
        bundled().into_iter().find(|m| m.key == key).unwrap()
    }

    #[test]
    fn bundled_maps_are_complete() {
        let maps = bundled();
        assert!(maps.len() >= 13);
        for m in &maps {
            assert!(m.tile_path.is_some() || m.svg_path.is_some(), "{}", m.key);
            let rect = m.world_rect();
            assert!(rect.width() > 10.0 && rect.height() > 10.0, "{}", m.key);
        }
    }

    #[test]
    fn projection_round_trip_for_every_rotation() {
        for m in bundled() {
            let (x, z) = m.unproject(m.project(42.5, -88.25));
            assert!(
                (x - 42.5).abs() < 1e-6 && (z + 88.25).abs() < 1e-6,
                "{}",
                m.key
            );
        }
    }

    #[test]
    fn plan_of_end_of_the_line() {
        let maps = parse(include_bytes!("../../../assets/extra_maps.json")).unwrap();
        let map = &maps[0];
        let labs = map.first_layer;
        assert_eq!(
            labs.map(|i| map.layers[i].name.as_str()),
            Some("Laboratories")
        );
        // Dépôt, laboratoires, logements, Povodyr, transit vers Bois.
        let floor = |y| map.layer_at(0.0, 0.0, y, y).map_or(0, |i| i + 1);
        let heights = [-27.0, -20.8, -11.0, 1.5, 6.2, 9.5, 17.55, 26.4];
        assert_eq!(heights.map(floor), [0, 0, 1, 2, 2, 3, 4, 5]);
        assert_eq!(map.floors().len(), 6);
        // Une unité par mètre, x du jeu vers la gauche, comme dans le dessin.
        let at = map.project(-32.5, 68.0);
        assert!((at.x - 32.5).abs() < 1e-6 && (at.y - 68.0).abs() < 1e-6);
        let (whole, first) = (map.world_rect(), map.first_rect().unwrap());
        assert!(whole.contains(first.min) && whole.contains(first.max));
        // Le dessin embarqué se lit, étage compris.
        assert_eq!(map.svg_path.as_deref(), Some(crate::plan::URL));
        let groups = map.floors().into_iter().map(|floor| match floor {
            None => map.svg_layer.as_deref().unwrap(),
            Some(i) => map.layers[i].svg_layer.as_deref().unwrap(),
        });
        assert!(groups.eq(crate::plan::FLOORS));
        let svg = crate::plan::BUILTIN;
        let group = map.layers[labs.unwrap()].svg_layer.as_deref();
        let plan = crate::SvgLayer::new(svg, group, map.svg_world_rect()).unwrap();
        // Hall : un sol. Au-dehors : rien.
        let alpha = |x: f64, y: f64| {
            let spot = Rect::from_corners(
                Point { x, y },
                Point {
                    x: x + 1.0,
                    y: y + 1.0,
                },
            );
            plan.render(spot, 8).unwrap().rgba[3]
        };
        assert_eq!((alpha(-12.0, 32.0), alpha(60.0, 60.0)), (255, 0));
        for label in &map.labels {
            assert!(label.french.is_some());
            // Chaque étage a son plan : plus d'étiquette pour dire le contraire.
            assert!(!label.text.contains("No plan"), "{}", label.text);
            let at = map.project(label.x, label.z);
            assert!(whole.contains(at), "{}", label.text);
        }
    }

    #[test]
    fn dorms_floors() {
        let customs = map("customs");
        // Dortoirs : bornes (243,190)-(165,125).
        let second = customs.layer_at(180.0, 170.0, 3.0, 4.0).unwrap();
        assert_eq!(customs.layers[second].name, "2nd Floor");
        assert!(customs.is_on(Some(second), 180.0, 170.0, 3.0, 4.0));
        assert!(!customs.is_on(None, 180.0, 170.0, 3.0, 4.0));
        // Même hauteur, mais dehors : niveau de base.
        assert!(customs.is_on(None, -200.0, -100.0, 3.0, 4.0));
        assert_eq!(customs.layer_at(-200.0, -100.0, 3.0, 4.0), None);
    }

    #[test]
    fn floors_are_sorted_by_height() {
        let names = |key: &str| {
            let map = map(key);
            let name =
                |f: Option<usize>| f.map_or("base".to_owned(), |i| map.layers[i].name.clone());
            map.floors().into_iter().map(name).collect::<Vec<_>>()
        };
        let customs = ["Underground", "base", "2nd Floor", "3rd Floor", "4th Floor"];
        assert_eq!(names("customs"), customs);
        assert_eq!(
            names("factory"),
            ["Tunnels", "base", "2nd Floor", "3rd Floor"]
        );
        assert_eq!(names("icebreaker")[3], "base");
        assert_eq!(names("woods"), ["base"]);
    }

    #[test]
    fn malformed_entries_are_skipped() {
        let json = br#"[{"maps":[{"projection":"interactive","key":"cassee"},
            {"projection":"2D","key":"image"},
            {"projection":"interactive","key":"ok","minZoom":1,"maxZoom":3,"transform":[1,0,1,0],
             "bounds":[[10,-5],[-10,5]],"tilePath":"t",
             "labels":[{"text":"sans position"},{"position":["1",2],"text":"a","size":"80"}],
             "layers":[{"name":"n","extents":[{"height":[0,5],"bounds":[[[3,4],[1,2],"nom"],["x"]]}]}]}]}]"#;
        let maps = parse(json).unwrap();
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].labels.len(), 1);
        assert_eq!(maps[0].labels[0].size, 80.0);
        assert_eq!(maps[0].layers[0].extents[0].bounds.len(), 1);
        assert!(parse(b"{").is_err());
    }
}
