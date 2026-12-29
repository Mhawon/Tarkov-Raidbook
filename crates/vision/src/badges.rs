//! Pastilles de la planque : un hexagone presque noir, cerné d'un halo, avec le dessin d'une
//! construction au milieu et son niveau en bas à droite.

use crate::Image;

/// Tout se mesure dans une image réduite, où le jeu en 2560 × 1440 est ramené à la moitié.
const REDUCED: f32 = 0.5;
/// Hexagone, pointe en haut, dans l'image réduite : demi-largeur et demi-hauteur.
const HALF: (f32, f32) = (21.0, 24.0);
/// Côté du dessin comparé, dans l'image réduite.
const SIDE: usize = 34;
/// Tailles essayées : chaque dessin a la sienne dans le jeu.
const ZOOMS: [f32; 6] = [0.75, 0.82, 0.9, 1.0, 1.08, 1.16];
/// Le dessin peut être décalé d'autant de pixels.
const SHIFT: i32 = 2;
/// Écart de clarté entre le halo et l'intérieur, au moins, sur les quatre bords contrôlés.
const EDGE: f32 = 7.0;
/// Ressemblance demandée, de 0 à 1.
const ALIKE: f32 = 0.7;
/// Avance sur la deuxième construction la plus ressemblante.
const LEAD: f32 = 0.08;
/// En dessous, le dessin est éteint : construction verrouillée.
const LIT: f32 = 110.0;

/// Dessin à reconnaître, ramené à une moyenne nulle et à une longueur de un.
#[derive(Debug, Clone)]
pub struct Glyph(Vec<f32>);

impl Glyph {
    /// D'après une image carrée à fond transparent, quatre octets par pixel.
    pub fn new(side: usize, rgba: &[u8]) -> Option<Self> {
        if side == 0 || rgba.len() != side * side * 4 {
            return None;
        }
        let light = |x: usize, y: usize| {
            let at = (y * side + x) * 4;
            let most = rgba[at..at + 3].iter().max().copied().unwrap_or(0);
            f32::from(most) * f32::from(rgba[at + 3]) / 255.0
        };
        let plane = Plane {
            width: side,
            height: side,
            light: (0..side * side)
                .map(|i| light(i % side, i / side))
                .collect(),
        };
        let step = side as f32 / SIDE as f32;
        Self::of(&plane.resize(SIDE, SIDE, step))
    }

    /// D'après un dessin en deux tons, `#` pour le clair.
    pub fn drawn(rows: &str) -> Option<Self> {
        let rows: Vec<_> = rows.lines().map(str::as_bytes).collect();
        let (width, height) = (rows.first()?.len(), rows.len());
        if rows.iter().any(|row| row.len() != width) || width == 0 {
            return None;
        }
        let light = rows
            .concat()
            .into_iter()
            .map(|c| f32::from(c == b'#') * 255.0);
        let plane = Plane {
            width,
            height,
            light: light.collect(),
        };
        Self::of(&plane.resize(SIDE, SIDE, width.max(height) as f32 / SIDE as f32))
    }

    fn of(plane: &Plane) -> Option<Self> {
        let light = compared().map(|(x, y)| plane.light[y * plane.width + x]);
        unit(light.collect()).map(Self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    /// Milieu, en pixels de l'image.
    pub x: usize,
    pub y: usize,
    /// Rang du dessin reconnu.
    pub glyph: usize,
    pub score: f32,
    /// Dessin allumé ; sinon la construction est verrouillée.
    pub lit: bool,
}

/// Clarté seule : le canal le plus fort, pour que le halo rouge compte comme le blanc.
struct Plane {
    width: usize,
    height: usize,
    light: Vec<f32>,
}

impl Plane {
    /// Entre quatre pixels.
    fn at(&self, x: f32, y: f32) -> f32 {
        let split = |v: f32, size: usize| {
            let v = v.clamp(0.0, (size - 1) as f32);
            let low = v as usize;
            (low, (low + 1).min(size - 1), v - low as f32)
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (split(x, self.width), split(y, self.height));
        let row = |y: usize| {
            let row = y * self.width;
            self.light[row + x0] * (1.0 - fx) + self.light[row + x1] * fx
        };
        row(y0) * (1.0 - fy) + row(y1) * fy
    }

    /// Moyenne des pixels que recouvre chaque nouveau pixel.
    fn resize(&self, width: usize, height: usize, step: f32) -> Self {
        let span = |i: usize, size: usize| {
            let from = ((i as f32 * step) as usize).min(size - 1);
            let to = (((i + 1) as f32 * step).ceil() as usize).clamp(from + 1, size);
            from..to
        };
        let mut light = Vec::with_capacity(width * height);
        for y in 0..height {
            let rows = span(y, self.height);
            for x in 0..width {
                let columns = span(x, self.width);
                let count = rows.len() * columns.len();
                let sum: f32 = rows
                    .clone()
                    .map(|y| {
                        let row = y * self.width;
                        self.light[row + columns.start..row + columns.end]
                            .iter()
                            .sum::<f32>()
                    })
                    .sum();
                light.push(sum / count as f32);
            }
        }
        Self {
            width,
            height,
            light,
        }
    }
}

/// Points comparés : sans les coins ni le bas, où le jeu ajoute un éclair, un engrenage, une jauge
/// et le niveau.
fn compared() -> impl Iterator<Item = (usize, usize)> {
    let half = SIDE as f32 / 2.0;
    let all = (0..SIDE * SIDE).map(|i| (i % SIDE, i / SIDE));
    all.filter(move |(x, y)| {
        let (x, y) = (*x as f32 + 0.5 - half, *y as f32 + 0.5 - half);
        x.hypot(y) <= 15.5 && y < 12.0
    })
}

fn unit(mut values: Vec<f32>) -> Option<Vec<f32>> {
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    values.iter_mut().for_each(|v| *v -= mean);
    let length = values.iter().map(|v| v * v).sum::<f32>().sqrt();
    (length > 1.0).then(|| values.into_iter().map(|v| v / length).collect())
}

/// Points des bords contrôlés, juste dedans et juste dehors. Le coin en bas à droite porte le
/// niveau, celui en haut à gauche un éclair.
fn edges() -> [Vec<[(f32, f32); 2]>; 4] {
    let (w, h) = HALF;
    let corners = [
        [(-w, -h * 0.4), (-w, h * 0.4)],
        [(w, -h * 0.4), (w, h * 0.2)],
        [(w * 0.15, -h * 0.93), (w * 0.9, -h * 0.55)],
        [(-w * 0.9, h * 0.55), (-w * 0.15, h * 0.93)],
    ];
    corners.map(|[a, b]| {
        (0..6)
            .map(|i| {
                let part = i as f32 / 5.0;
                let at = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
                [0.87, 1.13].map(|k| (at.0 * k, at.1 * k))
            })
            .collect()
    })
}

/// `scale` : hauteur du cadre du jeu, sur 1440.
pub fn find_badges(image: &Image, scale: f32, glyphs: &[Glyph]) -> Vec<Badge> {
    let step = scale / REDUCED;
    let (width, height) = (
        (image.width as f32 / step) as usize,
        (image.height as f32 / step) as usize,
    );
    let margin = (HALF.0 as usize + 4, HALF.1 as usize + 4);
    if width <= margin.0 * 2 || height <= margin.1 * 2 || step < 0.5 {
        return Vec::new();
    }
    let pixels = image.rgb.as_chunks::<3>().0;
    let plane = Plane {
        width: image.width,
        height: image.height,
        light: pixels
            .iter()
            .map(|p| f32::from(p[0].max(p[1]).max(p[2])))
            .collect(),
    };
    let plane = plane.resize(width, height, step);
    let edges = edges().map(|edge| {
        let place = |(x, y): (f32, f32)| (y.round() as isize) * width as isize + x.round() as isize;
        edge.into_iter()
            .map(|pair| pair.map(place))
            .collect::<Vec<_>>()
    });

    let mut found: Vec<(f32, usize, usize)> = Vec::new();
    for y in margin.1..height - margin.1 {
        for x in margin.0..width - margin.0 {
            let here = y * width + x;
            let mut least = f32::MAX;
            for edge in &edges {
                let (mut inside, mut outside) = (0.0, 0.0);
                for [a, b] in edge {
                    inside += plane.light[here.wrapping_add_signed(*a)];
                    outside += plane.light[here.wrapping_add_signed(*b)];
                }
                least = least.min((outside - inside) / edge.len() as f32);
                if least < EDGE {
                    break;
                }
            }
            if least < EDGE {
                continue;
            }
            // Une seule pastille par endroit : la plus nette.
            let close = |f: &&mut (f32, usize, usize)| x.abs_diff(f.1) < 14 && y.abs_diff(f.2) < 14;
            match found.iter_mut().find(close) {
                Some(known) if known.0 < least => *known = (least, x, y),
                Some(_) => {}
                None => found.push((least, x, y)),
            }
        }
    }
    let badge = |(_, x, y): (f32, usize, usize)| {
        let (glyph, score, light) = recognize(&plane, x, y, glyphs)?;
        let real = |v: usize| (v as f32 * step).round() as usize;
        Some(Badge {
            x: real(x),
            y: real(y),
            glyph,
            score,
            lit: light >= LIT,
        })
    };
    found.into_iter().filter_map(badge).collect()
}

fn recognize(plane: &Plane, x: usize, y: usize, glyphs: &[Glyph]) -> Option<(usize, f32, f32)> {
    let mut best = vec![0.0_f32; glyphs.len()];
    let mut light = 0.0;
    let half = SIDE as f32 / 2.0;
    let points: Vec<_> = compared().collect();
    for zoom in ZOOMS {
        for dy in -SHIFT..=SHIFT {
            for dx in -SHIFT..=SHIFT {
                let (cx, cy) = (x as f32 + dx as f32, y as f32 + dy as f32);
                let place = |i: usize| (i as f32 + 0.5 - half) * zoom;
                let cut: Vec<_> = points
                    .iter()
                    .map(|(x, y)| plane.at(cx + place(*x), cy + place(*y)))
                    .collect();
                if (dx, dy, zoom) == (0, 0, 1.0) {
                    let mut sorted = cut.clone();
                    sorted.sort_by(f32::total_cmp);
                    light = sorted[sorted.len() * 95 / 100];
                }
                let Some(cut) = unit(cut) else { continue };
                for (best, Glyph(glyph)) in best.iter_mut().zip(glyphs) {
                    let alike = cut.iter().zip(glyph).map(|(a, b)| a * b).sum();
                    *best = best.max(alike);
                }
            }
        }
    }
    let mut order: Vec<_> = (0..glyphs.len()).collect();
    order.sort_by(|a, b| best[*b].total_cmp(&best[*a]));
    let first = *order.first()?;
    let second = order.get(1).map_or(0.0, |i| best[*i]);
    (best[first] >= ALIKE && best[first] - second >= LEAD).then_some((first, best[first], light))
}
