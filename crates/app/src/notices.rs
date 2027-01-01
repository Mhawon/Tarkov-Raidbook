//! Étapes de quête terminées, lues dans les notifications du jeu, en bas à droite.
//!
//! Partie du suivi automatique des quêtes. Seulement en partie, et si le jeu est la fenêtre active. Le texte n'est
//! lu que si l'icône jaune d'une notification est là : le reste du temps, un petit morceau d'écran
//! est regardé chaque seconde, sans plus.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use tmo_core::{QuestState, finished_quests};
use tmo_vision::{Image, Reader};

use crate::diary;
use crate::platform;
use crate::state::{Shared, Trial};
use crate::traders::Frame;

const PERIOD: Duration = Duration::from_secs(1);
/// Le jeu les empile au bord droit d'un cadre 16:9 centré (vu en 3440 × 1440).
const PLACE: [f32; 4] = [1840.0, 1200.0, 720.0, 240.0];
/// Colonne des icônes, dans cette zone.
const ICONS: [f32; 2] = [50.0, 95.0];
/// Pixels jaunes d'une icône, à l'échelle 1 : environ 200.
const LIT: f32 = 40.0;
/// Lectures sans une notification avant de la croire partie.
const GONE: u32 = 3;
/// Jeu quitté des yeux plus longtemps : ses notifications d'avant ont disparu. Plus tôt, l'une d'elles
/// pourrait encore être là, et serait comptée deux fois.
const AWAY: Duration = Duration::from_secs(15);
/// Une lecture plus longue pourrait se sentir en jeu.
pub const SLOW: Duration = Duration::from_millis(250);

/// Notifications à l'écran, par quête : chacune y reste plusieurs lectures.
#[derive(Default)]
struct Watcher(BTreeMap<String, (usize, u32)>);

impl Watcher {
    /// Jeu hors de vue depuis ce temps.
    fn away(&mut self, time: Duration) {
        if time >= AWAY {
            self.0.clear();
        }
    }

    /// Celles qui viennent d'arriver, d'après les quêtes lues à l'instant.
    fn see(&mut self, quests: &[String]) -> Vec<String> {
        let mut new = Vec::new();
        for id in quests {
            self.0.entry(id.clone()).or_default();
        }
        self.0.retain(|id, (known, missed)| {
            let count = quests.iter().filter(|q| *q == id).count();
            if count >= *known {
                new.extend(std::iter::repeat_n(id.clone(), count - *known));
                (*known, *missed) = (count, 0);
            } else {
                *missed += 1;
                if *missed >= GONE {
                    (*known, *missed) = (count, 0);
                }
            }
            *known > 0
        });
        new
    }
}

fn lit(image: &Image, scale: f32) -> bool {
    let column = ICONS.map(|x| ((x * scale) as usize).min(image.width));
    let yellow = |[r, g, b]: [u8; 3]| r > 170 && g > 145 && b < 110 && r.abs_diff(g) < 70;
    let rows = (0..image.height).flat_map(|y| (column[0]..column[1]).map(move |x| (x, y)));
    let count = rows.filter(|(x, y)| yellow(image.pixel(*x, *y))).count();
    count as f32 >= LIT * scale * scale
}

/// Durée d'une lecture sur ce PC, avec une image de la taille habituelle.
fn trial() -> Option<Duration> {
    let reader = Reader::new().ok()?;
    let image = |width: usize, height: usize| Image {
        width,
        height,
        rgb: (0..width * height * 3).map(|i| (i % 61) as u8).collect(),
    };
    let (zone, line) = (image(PLACE[2] as usize, PLACE[3] as usize), image(480, 34));
    let mut times = Vec::new();
    for _ in 0..6 {
        let start = Instant::now();
        reader.read(&zone).ok()?;
        reader.read_line(&line).ok()?;
        times.push(start.elapsed());
    }
    // La première prépare la mémoire.
    times.remove(0);
    times.sort();
    Some(times[times.len() / 2])
}

pub fn run(shared: &Shared, repaint: impl Fn()) {
    let mut reader = None;
    let mut watcher = Watcher::default();
    let mut left: Option<Instant> = None;
    loop {
        std::thread::sleep(PERIOD);
        if shared.lock().trial == Trial::Running {
            let result = trial().map_or(Trial::Failed, Trial::Done);
            shared.lock().trial = result;
            repaint();
        }
        let data = {
            let state = shared.lock();
            let on = state.settings.auto_quests && state.raid.is_some();
            state.data.clone().filter(|_| on)
        };
        let Some(data) = data else {
            (reader, watcher) = (None, Watcher::default());
            continue;
        };
        if !platform::game_in_front() {
            watcher.away(left.get_or_insert_with(Instant::now).elapsed());
            continue;
        }
        left = None;
        let Some([x0, top, width, height]) = platform::front_area() else {
            continue;
        };
        let frame = Frame::new(width as usize, height as usize);
        let [x, y, w, h] = frame.place(PLACE);
        let y = y + height - frame.place([0.0, 0.0, 0.0, 1440.0])[3];
        let Some(image) = platform::capture([x0 + x, top + y, w, h]) else {
            continue;
        };
        // L'utilisateur a pu changer de fenêtre juste avant la capture.
        if !platform::game_in_front() {
            continue;
        }
        let mut lines = Vec::new();
        if lit(&image, frame.scale()) {
            if reader.is_none() {
                reader = diary::reader("notifications");
            }
            let read = reader.as_ref().and_then(|r| r.read(&image).ok());
            lines = read.unwrap_or_default();
        }
        let quests: Vec<_> = {
            let state = shared.lock();
            let profile = state.profile();
            let taken = data.game.quests.iter().filter(|q| {
                let record = profile.quests.get(&q.id);
                q.suits(profile.faction.as_deref())
                    && record.is_some_and(|r| r.state == QuestState::Taken)
            });
            taken.collect()
        };
        let found = finished_quests(&quests, &lines).into_iter();
        let found: Vec<_> = found.map(|q| q.id.clone()).collect();
        let new = watcher.see(&found);
        for quest in &new {
            shared.notice(quest);
        }
        if !new.is_empty() {
            repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_counts_once() {
        let mut watcher = Watcher::default();
        let mut see = |ids: &[&str]| {
            let ids: Vec<_> = ids.iter().map(|id| (*id).to_owned()).collect();
            watcher.see(&ids).len()
        };
        // Une lecture ratée au milieu n'en fait pas une nouvelle.
        assert_eq!(
            [see(&["a"]), see(&["a"]), see(&[]), see(&["a"])],
            [1, 0, 0, 0]
        );
        // Seconde étape de la même quête, puis une autre quête.
        assert_eq!([see(&["a", "a"]), see(&["a", "a", "b"])], [1, 1]);
        // Partie, puis une vraie nouvelle.
        assert_eq!([see(&[]), see(&[]), see(&[]), see(&["a"])], [0, 0, 0, 1]);
    }

    #[test]
    fn a_notice_seen_before_leaving_the_game_is_forgotten() {
        let mut watcher = Watcher::default();
        let notice = ["a".to_owned()];
        assert_eq!(watcher.see(&notice).len(), 1);
        // Coup d'œil ailleurs : c'est encore la même.
        watcher.away(Duration::from_secs(3));
        assert_eq!(watcher.see(&notice).len(), 0);
        watcher.away(AWAY);
        assert_eq!(watcher.see(&notice).len(), 1);
    }

    /// Sur une vraie capture, absente du dépôt :
    /// `TMO_NOTICE=<image> cargo test --release -p tmo-app notice_of -- --ignored --nocapture`
    #[test]
    #[ignore = "capture du jeu nécessaire"]
    fn notice_of_a_screenshot() {
        let image = image::open(std::env::var("TMO_NOTICE").unwrap()).unwrap();
        let image = image.to_rgb8();
        let start = Instant::now();
        let reader = Reader::new().unwrap();
        println!("modèles : {:?}, essai : {:?}", start.elapsed(), trial());
        for height in [image.height(), 1080, 2160] {
            let width = image.width() * height / image.height();
            let filter = image::imageops::FilterType::Triangle;
            let image = image::imageops::resize(&image, width, height, filter);
            let image = Image {
                width: width as usize,
                height: height as usize,
                rgb: image.into_raw(),
            };
            let frame = Frame::new(image.width, image.height);
            let zone = frame.cut(&image, PLACE);
            let start = Instant::now();
            let on = lit(&zone, frame.scale());
            let gate = start.elapsed();
            let lines = reader.read(&zone).unwrap();
            println!(
                "{height} : {on} en {gate:?}, {lines:?} en {:?}",
                start.elapsed()
            );
            assert!(on && lines.iter().any(|l| l.contains("Livraison à risque")));
            // Sans la notification, rien n'est lu.
            let above = frame.cut(&image, [PLACE[0], 900.0, PLACE[2], PLACE[3]]);
            assert!(!lit(&above, frame.scale()));
        }
    }
}
