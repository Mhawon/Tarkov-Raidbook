//! Fenêtre d'inspection d'un objet dans le jeu, repérée à sa barre de titre : une bande de couleur unie, une loupe claire à gauche
//! et une croix rouge à droite. Toutes les tailles sont relatives à la hauteur de la bande,
//! donc rien ne dépend de la résolution.

use crate::Image;

/// Fond de la barre. Celui des conteneurs ouverts est (34, 35, 36).
const BAR: [u8; 3] = [25, 27, 27];
const TOLERANCE: u8 = 4;
const BRIGHT: u8 = 90;
const MIN_RUN: usize = 200;
const MIN_HEIGHT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleBar {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    /// Le nom de l'objet, à lire avec `Reader::read_line`.
    pub title: Image,
}

/// Bande en cours d'assemblage, ligne par ligne.
struct Band {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

fn is_bar(p: [u8; 3]) -> bool {
    p.iter().zip(BAR).all(|(a, b)| a.abs_diff(b) <= TOLERANCE)
}

fn is_red([r, g, b]: [u8; 3]) -> bool {
    let limit = u16::from(r) * 2;
    r > 50 && u16::from(g) * 5 < limit && u16::from(b) * 5 < limit
}

fn is_bright(p: [u8; 3]) -> bool {
    p.iter().any(|&c| c > BRIGHT)
}

/// Barres de titre visibles, la plus basse d'abord.
///
/// Quand deux fenêtres se chevauchent et que leurs deux barres sont visibles, c'est
/// forcément la plus basse qui est au premier plan : sinon l'autre la recouvrirait.
pub fn find_title_bars(image: &Image) -> Vec<TitleBar> {
    let mut open: Vec<Band> = Vec::new();
    let mut found = Vec::new();
    for y in 0..image.height {
        for (left, right) in runs(image, y) {
            // Le titre coupe la bande : seule la partie droite reste continue sur ces lignes.
            match open
                .iter_mut()
                .find(|b| b.bottom + 2 >= y && b.left < right && left < b.right)
            {
                Some(band) => {
                    band.left = band.left.min(left);
                    band.right = band.right.max(right);
                    band.bottom = y;
                }
                None => open.push(Band {
                    left,
                    right,
                    top: y,
                    bottom: y,
                }),
            }
        }
        open.retain(|band| {
            let alive = band.bottom + 2 > y;
            if !alive {
                found.extend(validate(image, band));
            }
            alive
        });
    }
    found.extend(open.iter().filter_map(|band| validate(image, band)));
    found.sort_by_key(|bar| std::cmp::Reverse(bar.y));
    found
}

/// Segments `[début, fin)` de la couleur de la barre, d'au moins `MIN_RUN` pixels.
/// Un segment de cette longueur contient toujours un des points sondés.
fn runs(image: &Image, y: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut x = 0;
    while x < image.width {
        if !is_bar(image.pixel(x, y)) {
            x += MIN_RUN / 2;
            continue;
        }
        let matches = |&px: &usize| is_bar(image.pixel(px, y));
        let left = (0..x).rev().take_while(matches).last().unwrap_or(x);
        let right = (x..image.width).take_while(matches).last().unwrap_or(x) + 1;
        if right - left >= MIN_RUN {
            out.push((left, right));
        }
        x = right + 1;
    }
    out
}

fn validate(image: &Image, band: &Band) -> Option<TitleBar> {
    let height = band.bottom - band.top + 1;
    let width = band.right - band.left;
    if height < MIN_HEIGHT || !(height * 15..height * 80).contains(&width) {
        return None;
    }
    let column = |x: usize, test: fn([u8; 3]) -> bool| {
        (band.top..=band.bottom)
            .filter(|&y| test(image.pixel(x, y)))
            .count()
    };

    // Croix de fermeture, contre le bord droit.
    let mut cross = (band.right.saturating_sub(height * 2)
        ..(band.right + height * 2).min(image.width))
        .filter(|&x| column(x, is_red) * 5 >= height * 2);
    let cross_left = cross.next()?;
    if (cross.count() + 1) * 2 < height {
        return None;
    }

    // Rectangle net, et non un dégradé qui traverse cette couleur : le bord haut est continu
    // jusqu'à la croix et la marge gauche est pleine.
    let edge = (height / 10).max(2);
    let solid_top = (band.top..=band.top + edge).any(|y| {
        runs(image, y)
            .iter()
            .any(|&(left, right)| left <= band.left + edge && right + height / 4 >= cross_left)
    });
    let solid_left =
        (band.left + edge..band.left + height / 4).all(|x| column(x, is_bar) + 2 * edge >= height);
    if !solid_top || !solid_left {
        return None;
    }

    // Loupe, puis titre.
    let title_left = band.left + height * 23 / 20;
    let title_right = cross_left.checked_sub(height / 6)?;
    if !(band.left..title_left).any(|x| column(x, is_bright) > 0) {
        return None;
    }
    let last = (title_left..title_right)
        .rev()
        .find(|&x| column(x, is_bright) > 0)?;
    let title_right = (last + 1 + height / 2).min(title_right);
    Some(TitleBar {
        x: band.left,
        y: band.top,
        width,
        height,
        title: image.part(title_left, band.top, title_right - title_left, height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 3] = [70, 12, 14];
    const WHITE: [u8; 3] = [220, 220, 220];

    struct Canvas(Image);

    impl Canvas {
        fn new(w: usize, h: usize) -> Self {
            Self(Image {
                width: w,
                height: h,
                rgb: [10, 12, 14].repeat(w * h),
            })
        }
        fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: [u8; 3]) {
            for py in y..(y + h).min(self.0.height) {
                for px in x..(x + w).min(self.0.width) {
                    let i = (py * self.0.width + px) * 3;
                    self.0.rgb[i..i + 3].copy_from_slice(&color);
                }
            }
        }
        /// Fenêtre d'inspection dont la barre mesure `s` pixels de haut.
        fn window(&mut self, x: usize, y: usize, s: usize, bar: [u8; 3], cross: bool, lens: bool) {
            self.rect(x, y, s * 40, s * 20, [0, 0, 0]);
            self.rect(x, y, s * 40, s, bar);
            if lens {
                self.rect(x + s / 2, y + s / 4, s / 2, s / 2, WHITE);
            }
            self.rect(x + s * 3 / 2, y + s / 4, s * 6, s / 2, WHITE);
            if cross {
                self.rect(x + s * 38, y + s / 10, s * 5 / 4, s * 4 / 5, RED);
            }
        }
        fn find(&self) -> Vec<(usize, usize, usize)> {
            find_title_bars(&self.0)
                .iter()
                .map(|b| (b.x, b.y, b.height))
                .collect()
        }
    }

    #[test]
    fn finds_the_bar_at_every_size() {
        for (w, h, s) in [
            (1280, 720, 12),
            (1920, 1080, 20),
            (3440, 1440, 26),
            (3840, 2160, 39),
        ] {
            let mut c = Canvas::new(w, h);
            c.window(101, 57, s, BAR, true, true);
            assert_eq!(c.find(), [(101, 57, s)], "{w}x{h}");
        }
    }

    #[test]
    fn front_window_comes_first() {
        let mut c = Canvas::new(3440, 1440);
        c.window(900, 400, 26, BAR, true, true);
        c.window(953, 453, 26, BAR, true, true);
        assert_eq!(c.find(), [(953, 453, 26), (900, 400, 26)]);
    }

    #[test]
    fn works_against_the_screen_edges() {
        let mut c = Canvas::new(1040, 700);
        c.window(0, 0, 26, BAR, true, true);
        assert_eq!(c.find(), [(0, 0, 26)]);
    }

    #[test]
    fn rejects_lookalikes() {
        for (bar, cross, lens) in [
            ([34, 35, 36], true, true),
            (BAR, false, true),
            (BAR, true, false),
        ] {
            let mut c = Canvas::new(1920, 1080);
            c.window(100, 100, 20, bar, cross, lens);
            assert!(c.find().is_empty(), "{bar:?} {cross} {lens}");
        }
        let mut c = Canvas::new(1920, 1080);
        c.rect(0, 0, 1920, 1080, BAR);
        assert!(c.find().is_empty());
    }

    /// Le fond du menu du bas est un dégradé qui passe par la couleur de la barre.
    #[test]
    fn rejects_gradients() {
        let mut c = Canvas::new(1920, 1080);
        for i in 0..20 {
            c.rect(200 + i * 12, 900 + i, 800, 1, BAR);
        }
        c.rect(470, 903, 100, 10, WHITE);
        c.rect(205, 905, 5, 5, WHITE);
        c.rect(1205, 902, 20, 16, RED);
        assert!(c.find().is_empty());
    }
}
