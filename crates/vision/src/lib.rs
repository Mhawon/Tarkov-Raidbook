//! Lecture du texte d'une image, avec PP-OCRv6 tiny : une détection des lignes, puis la lecture
//! de chacune. En pur Rust, sans Windows ni interface.

mod badges;
mod inspect;

use std::sync::Arc;

use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

pub use badges::{Badge, Glyph, find_badges};
pub use inspect::{TitleBar, find_title_bars};

const DETECTOR: &[u8] = include_bytes!("../../../assets/models/ppocrv6_tiny_det.onnx");
const READER: &[u8] = include_bytes!("../../../assets/models/ppocrv6_tiny_rec.onnx");
const CHARACTERS: &str = include_str!("../../../assets/models/ppocrv6_tiny_rec.txt");

/// Le jeu tourne à côté : ne pas lui prendre tous les cœurs.
const THREADS: usize = 2;
/// Au-delà, l'image est réduite pour la détection : un écran 4K a de très grandes lettres.
const DETECT_HEIGHT: usize = 736;

// Réglages publiés avec le modèle de détection.
const PIXEL_SCORE: f32 = 0.2;
const BOX_SCORE: f32 = 0.4;
const UNCLIP: f32 = 1.4;
/// Côté minimal d'une ligne, en pixels de l'image de détection.
const MIN_SIDE: usize = 4;

const LINE_HEIGHT: usize = 48;
const MAX_LINE_WIDTH: usize = 1600;

/// Trois octets par pixel, sans remplissage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl Image {
    /// Partie de l'image, ramenée à ses bords.
    pub fn part(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        let (x, y) = (x.min(self.width), y.min(self.height));
        self.crop(Area {
            x,
            y,
            width: width.min(self.width - x),
            height: height.min(self.height - y),
        })
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.width + x) * 3;
        [self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]]
    }

    fn crop(&self, area: Area) -> Self {
        let rows = area.y..area.y + area.height;
        let rgb = rows
            .flat_map(|y| {
                let start = (y * self.width + area.x) * 3;
                self.rgb[start..start + area.width * 3].iter().copied()
            })
            .collect();
        Self {
            width: area.width,
            height: area.height,
            rgb,
        }
    }

    /// Couleur du fond : la plus courante (médiane).
    pub fn back(&self) -> [u8; 3] {
        let pixels = self.rgb.as_chunks::<3>().0;
        if pixels.is_empty() {
            return [0; 3];
        }
        std::array::from_fn(|c| {
            let mut values: Vec<_> = pixels.iter().map(|p| p[c]).collect();
            let middle = values.len() / 2;
            *values.select_nth_unstable(middle).1
        })
    }

    /// Couleur du texte d'une ligne : la moyenne des pixels les plus éloignés du fond.
    fn ink(&self, back: [u8; 3]) -> [u8; 3] {
        let pixels = self.rgb.as_chunks::<3>().0;
        if pixels.is_empty() {
            return [0; 3];
        }
        let far = |p: &[u8; 3]| -> u32 { (0..3).map(|c| u32::from(p[c].abs_diff(back[c]))).sum() };
        let most = pixels.iter().map(far).max().unwrap_or(0);
        let ink: Vec<_> = pixels.iter().filter(|p| far(p) * 5 >= most * 4).collect();
        std::array::from_fn(|c| {
            let total: usize = ink.iter().map(|p| usize::from(p[c])).sum();
            (total / ink.len()) as u8
        })
    }

    /// Image redimensionnée (bilinéaire) : `convert` reçoit chaque valeur et son canal, 0 = bleu,
    /// car les modèles attendent du BGR.
    fn tensor(
        &self,
        width: usize,
        height: usize,
        convert: impl Fn(f32, usize) -> f32,
    ) -> NdTensor<f32, 4> {
        let axis = |i: usize, size: usize, target: usize| {
            let position = ((i as f32 + 0.5) * size as f32 / target as f32 - 0.5).max(0.0);
            let low = (position as usize).min(size - 1);
            (low, (low + 1).min(size - 1), position - low as f32)
        };
        let columns: Vec<_> = (0..width).map(|x| axis(x, self.width, width)).collect();
        let rows: Vec<_> = (0..height).map(|y| axis(y, self.height, height)).collect();
        NdTensor::from_fn([1, 3, height, width], |[_, channel, y, x]| {
            let ((y0, y1, fy), (x0, x1, fx)) = (rows[y], columns[x]);
            let at =
                |x: usize, y: usize| f32::from(self.rgb[(y * self.width + x) * 3 + 2 - channel]);
            let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
            let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
            convert(top * (1.0 - fy) + bottom * fy, channel)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

/// Une ligne de texte et sa place dans l'image, en pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    /// Couleur des lettres, sans leur contour adouci.
    pub color: [u8; 3],
    /// Couleur du fond.
    pub back: [u8; 3],
}

pub struct Reader {
    detector: Model,
    reader: Model,
    /// Classe 0 = « rien » (CTC), puis les caractères, puis l'espace.
    classes: Vec<&'static str>,
    options: RunOptions,
    watch: Option<(&'static str, Watch)>,
}

/// Reçoit le nom donné au lecteur et chaque texte lu, ou l'erreur.
pub type Watch = fn(&'static str, &str);

impl Reader {
    pub fn new() -> Result<Self, String> {
        let load = |bytes: &[u8]| Model::load(bytes.to_vec()).map_err(|e| e.to_string());
        let mut classes = vec![""];
        classes.extend(CHARACTERS.lines());
        classes.push(" ");
        let pool = Arc::new(ThreadPool::with_num_threads(THREADS));
        Ok(Self {
            detector: load(DETECTOR)?,
            reader: load(READER)?,
            classes,
            options: RunOptions::default().with_thread_pool(Some(pool)),
            watch: None,
        })
    }

    /// Fait suivre à `tell` tout ce qui sera lu.
    pub fn watched(mut self, name: &'static str, tell: Watch) -> Self {
        self.watch = Some((name, tell));
        self
    }

    fn tell<T>(&self, read: &Result<T, String>, text: impl FnOnce(&T) -> String) {
        if let Some((name, tell)) = self.watch {
            match read {
                Ok(read) => tell(name, &text(read)),
                Err(error) => tell(name, &format!("! {error}")),
            }
        }
    }

    /// Texte des lignes, de haut en bas.
    pub fn read(&self, image: &Image) -> Result<Vec<String>, String> {
        let lines = self.read_lines(image)?;
        Ok(lines.into_iter().map(|line| line.text).collect())
    }

    /// Lignes de texte, de haut en bas.
    pub fn read_lines(&self, image: &Image) -> Result<Vec<Line>, String> {
        let read = self.lines(image);
        self.tell(&read, |lines| {
            let texts: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
            texts.join(" / ")
        });
        read
    }

    fn lines(&self, image: &Image) -> Result<Vec<Line>, String> {
        if image.width < 32 || image.height < 32 {
            return Ok(Vec::new());
        }
        if image.rgb.len() != image.width * image.height * 3 {
            return Err("image incomplète".to_owned());
        }
        let mut lines = Vec::new();
        for area in self.detect(image)? {
            let part = image.crop(area);
            let text = self.line(&part)?;
            if !text.is_empty() {
                let back = part.back();
                lines.push(Line {
                    text,
                    x: area.x,
                    y: area.y,
                    width: area.width,
                    height: area.height,
                    color: part.ink(back),
                    back,
                });
            }
        }
        Ok(lines)
    }

    fn run(&self, model: &Model, input: &NdTensor<f32, 4>) -> Result<rten::Value, String> {
        let options = Some(self.options.clone());
        model
            .run_one(input.view().into(), options)
            .map_err(|e| e.to_string())
    }

    fn detect(&self, image: &Image) -> Result<Vec<Area>, String> {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];
        let scale = (DETECT_HEIGHT as f32 / image.height as f32).min(1.0);
        // Le modèle veut des multiples de 32.
        let round = |size: usize| ((size as f32 * scale / 32.0).round() as usize).max(1) * 32;
        let (width, height) = (round(image.width), round(image.height));
        let input = image.tensor(width, height, |value, channel| {
            (value / 255.0 - MEAN[channel]) / DEVIATION[channel]
        });
        let output: NdTensor<f32, 4> = self
            .run(&self.detector, &input)?
            .try_into()
            .map_err(|e| format!("{e:?}"))?;
        let scores = output.slice((0, 0));
        let ratio = (
            image.width as f32 / width as f32,
            image.height as f32 / height as f32,
        );
        let mut areas: Vec<_> = boxes(scores)
            .into_iter()
            .map(|area| {
                let x = (area.x as f32 * ratio.0) as usize;
                let y = (area.y as f32 * ratio.1) as usize;
                Area {
                    x,
                    y,
                    width: ((area.width as f32 * ratio.0).ceil() as usize).min(image.width - x),
                    height: ((area.height as f32 * ratio.1).ceil() as usize).min(image.height - y),
                }
            })
            .collect();
        areas.sort_by_key(|area| (area.y, area.x));
        Ok(areas)
    }

    /// Texte d'une image qui ne contient qu'une ligne, sans la chercher.
    pub fn read_line(&self, image: &Image) -> Result<String, String> {
        let read = self.line(image);
        self.tell(&read, String::clone);
        read
    }

    fn line(&self, image: &Image) -> Result<String, String> {
        if image.width == 0 || image.height == 0 {
            return Ok(String::new());
        }
        let width = (image.width * LINE_HEIGHT / image.height).clamp(LINE_HEIGHT, MAX_LINE_WIDTH);
        let input = image.tensor(width, LINE_HEIGHT, |value, _| value / 127.5 - 1.0);
        let output: NdTensor<f32, 3> = self
            .run(&self.reader, &input)?
            .try_into()
            .map_err(|e| format!("{e:?}"))?;
        if output.size(2) != self.classes.len() {
            return Err("le dictionnaire ne correspond pas au modèle".to_owned());
        }
        Ok(self.decode(output.slice(0)))
    }

    /// Décodage CTC : on retire les répétitions et les « rien ».
    fn decode(&self, scores: NdTensorView<f32, 2>) -> String {
        let (mut text, mut previous) = (String::new(), 0);
        for step in 0..scores.size(0) {
            let all = scores.slice(step);
            let best = all.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
            let class = best.map_or(0, |(class, _)| class);
            if class != 0 && class != previous {
                text.push_str(self.classes[class]);
            }
            previous = class;
        }
        text.trim().to_owned()
    }
}

/// Un rectangle par tache de pixels jugés « texte ». Le modèle rétrécit les lignes : on les
/// élargit ensuite. L'interface du jeu est horizontale, inutile de gérer les textes penchés.
fn boxes(scores: NdTensorView<f32, 2>) -> Vec<Area> {
    let [height, width] = scores.shape();
    let mut seen = vec![false; width * height];
    let mut found = Vec::new();
    let mut stack = Vec::new();
    for start in 0..width * height {
        if seen[start] || scores[[start / width, start % width]] <= PIXEL_SCORE {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut left, mut right) = (width, 0);
        let (mut top, mut bottom) = (height, 0);
        let (mut total, mut count) = (0.0, 0.0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % width, i / width);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            total += scores[[y, x]];
            count += 1.0;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = ny * width + nx;
                    if !seen[next] && scores[[ny, nx]] > PIXEL_SCORE {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
        }
        let (w, h) = (right - left + 1, bottom - top + 1);
        if total / count < BOX_SCORE || w < MIN_SIDE || h < MIN_SIDE {
            continue;
        }
        let margin = (w * h) as f32 * UNCLIP / (2 * (w + h)) as f32;
        let margin = margin.ceil() as usize;
        let (x, y) = (left.saturating_sub(margin), top.saturating_sub(margin));
        found.push(Area {
            x,
            y,
            width: (right + 1 + margin).min(width) - x,
            height: (bottom + 1 + margin).min(height) - y,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_boxes() {
        let scores = NdTensor::from_fn([40, 60], |[y, x]| {
            let line = (10..18).contains(&y) && (5..50).contains(&x);
            // Trop petit pour être une ligne.
            let speck = y > 37 && x > 57;
            if line || speck { 0.9 } else { 0.0 }
        });
        let found = boxes(scores.view());
        assert_eq!(found.len(), 1);
        let area = found[0];
        assert!(area.y < 10 && area.x < 5 && area.x + area.width > 50 && area.height > 8);
    }

    #[test]
    fn color_is_the_one_of_the_letters() {
        let mut image = Image {
            width: 40,
            height: 10,
            rgb: [20, 22, 25].repeat(400),
        };
        for x in (4..36).step_by(4) {
            for y in 2..8 {
                let at = (y * 40 + x) * 3;
                image.rgb[at..at + 3].copy_from_slice(&[90, 200, 110]);
                // Bord adouci : à ne pas compter.
                image.rgb[at + 3..at + 6].copy_from_slice(&[55, 110, 67]);
            }
        }
        assert_eq!(image.back(), [20, 22, 25]);
        assert_eq!(image.ink(image.back()), [90, 200, 110]);
        assert_eq!(image.part(38, 8, 50, 50).rgb.len(), 2 * 2 * 3);
    }

    #[test]
    fn models_load_and_an_empty_image_has_no_text() {
        let reader = Reader::new().unwrap();
        let image = |width, height| Image {
            width,
            height,
            rgb: vec![40; width * height * 3],
        };
        assert!(reader.read(&image(321, 203)).unwrap().is_empty());
        assert!(reader.read(&image(0, 0)).unwrap().is_empty());
        // Le dictionnaire correspond au modèle.
        assert!(reader.read_line(&image(200, 30)).is_ok());
    }
}
