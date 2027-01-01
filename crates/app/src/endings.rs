//! Écrans de fin de partie, lus à l'écran : issue, éliminations, statistiques.
//!
//! Seulement après une partie, et si le jeu est la fenêtre active. Tant que le titre « Raid
//! terminé » n'est pas là, seul un petit morceau d'écran est regardé.

use std::time::{Duration, Instant};

use tmo_core::{EndPage, Word, end_page, is_end_title, missing_values};
use tmo_vision::{Image, Line, Reader};

use crate::diary;
use crate::platform;
use crate::state::{Ended, Shared};
use crate::traders::Frame;

const IDLE: Duration = Duration::from_secs(1);
const PERIOD: Duration = Duration::from_millis(700);
/// Titre et sous-titre, dans le cadre.
const TITLE: [f32; 4] = [880.0, 0.0, 800.0, 110.0];
/// Un chiffre seul, au bord droit des statistiques : début et largeur.
const VALUE: (f32, f32) = (1870.0, 56.0);
const PAGE: [f32; 4] = [0.0, 0.0, 2560.0, 1440.0];

/// Textes d'une page, ramenés au cadre de référence.
fn words(lines: Vec<Line>, scale: f32) -> Vec<Word> {
    let word = |line: Line| Word {
        x: line.x as f32 / scale,
        y: line.y as f32 / scale,
        text: line.text,
    };
    lines.into_iter().map(word).collect()
}

fn read(reader: &Reader, image: &Image, frame: Frame) -> Option<EndPage> {
    let title = frame.cut(image, TITLE);
    let title = reader.read(&title).ok()?;
    if !title.iter().any(|line| is_end_title(line)) {
        return None;
    }
    let lines = reader.read_lines(&frame.cut(image, PAGE)).ok()?;
    let mut words = words(lines, frame.scale());
    if matches!(end_page(&words), Some(EndPage::Stats(_))) {
        for y in missing_values(&words) {
            let value = reader.read_line(&frame.cut(image, [VALUE.0, y - 5.0, VALUE.1, 40.0]));
            let value: String = value.ok()?.chars().filter(char::is_ascii_digit).collect();
            if !value.is_empty() {
                words.push(Word {
                    text: value,
                    x: VALUE.0,
                    y,
                });
            }
        }
    }
    end_page(&words)
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    let mut reader = None;
    loop {
        std::thread::sleep(if reader.is_some() { PERIOD } else { IDLE });
        let wanted = |ended: &Ended| ended.until.is_some_and(|until| Instant::now() < until);
        let Some(ended) = shared.lock().ended.filter(wanted) else {
            reader = None;
            continue;
        };
        if !platform::game_in_front() {
            continue;
        }
        if reader.is_none() {
            reader = diary::reader("fin de partie");
        }
        let (Some(reader), Some([left, top, width, height])) = (&reader, platform::front_area())
        else {
            continue;
        };
        let frame = Frame::new(width as usize, height as usize);
        // Le titre d'abord : la page entière n'est prise que si c'en est une.
        let [x, y, w, h] = frame.place(TITLE);
        let Some(title) = platform::capture([left + x, top + y, w, h]) else {
            continue;
        };
        let title = reader.read(&title).unwrap_or_default();
        if !title.iter().any(|line| is_end_title(line)) {
            continue;
        }
        let Some(image) = platform::capture([left, top, width, height]) else {
            continue;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            continue;
        }
        let Some(page) = read(reader, &image, frame) else {
            continue;
        };
        let mut state = shared.lock();
        // Une autre partie a pu commencer, ou l'issue être corrigée, pendant la lecture.
        if state.ended != Some(ended) {
            continue;
        }
        let known = state.ended_raid().map(|raid| raid.as_ref().clone());
        let changed = known.is_some_and(|mut raid| raid.read(page.clone()));
        if changed && let Some(raid) = state.edit_ended() {
            raid.read(page);
            drop(state);
            shared.settle_raid();
            repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use tmo_core::Raid;

    use super::*;

    /// Sur de vraies captures, absentes du dépôt :
    /// `TMO_ENDS="<image> <image>" cargo test --release -p tmo-app endings -- --ignored --nocapture`
    #[test]
    #[ignore = "captures du jeu nécessaires"]
    fn endings_of_screenshots() {
        let reader = Reader::new().unwrap();
        let paths = std::env::var("TMO_ENDS").expect("TMO_ENDS");
        for (width, height) in [(3440, 1440), (2580, 1080), (1920, 1080), (5160, 2160)] {
            let mut raid = Raid::default();
            for path in paths.split_whitespace() {
                let image = image::open(path).unwrap().to_rgb8();
                // En 16:9, le jeu garde le même cadre sans les bords.
                let real = image.height() * width / height;
                let left = (image.width() - real) / 2;
                let image = image::imageops::crop_imm(&image, left, 0, real, image.height());
                let filter = image::imageops::FilterType::Triangle;
                let image = image::imageops::resize(&image.to_image(), width, height, filter);
                let image = Image {
                    width: width as usize,
                    height: height as usize,
                    rgb: image.into_raw(),
                };
                let frame = Frame::new(image.width, image.height);
                let start = Instant::now();
                let page = read(&reader, &image, frame).expect("écran de fin");
                println!("{width} × {height} : {:?}", start.elapsed());
                raid.read(page);
            }
            println!("{:?} éliminations\n{raid:?}", raid.kill_count());
        }
    }
}
