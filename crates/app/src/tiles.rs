//! Tuiles des fonds de carte : téléchargées (satellite) ou dessinées à la demande (SVG), dans des
//! fils séparés pour que la carte reste fluide.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Color32, ColorImage, TextureFilter, TextureHandle, TextureOptions};
use tmo_core::{Client, Error, Fetched, Fetcher, MapConfig, Point, Rect, Store, SvgLayer};

use crate::settings::Style;

const WORKERS: usize = 4;
const MAX_TEXTURES: usize = 500;
const RETRY: Duration = Duration::from_secs(15);
/// Essais avant de croire un refus : le wiki refuse parfois une image demandée avec d'autres.
const REFUSALS: u8 = 4;
const SVG_TILE: u32 = 512;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// Modèle d'adresse avec {z}, {x} et {y}.
    Remote(String),
    /// Image à flouter.
    Soft(String),
    Svg {
        url: String,
        group: Option<String>,
    },
}

/// Un niveau dessinable : un étage dans un style donné.
#[derive(Debug, Clone)]
pub struct Sheet {
    id: u64,
    source: Arc<Source>,
    tile_size: f64,
    min_zoom: u8,
    max_zoom: u8,
    /// Zone couverte, en coordonnées monde.
    rect: Rect,
    svg_rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    sheet: u64,
    z: u8,
    x: i32,
    y: i32,
}

impl Sheet {
    fn new(config: &MapConfig, source: Source) -> Self {
        let mut hasher = DefaultHasher::new();
        config.key.hash(&mut hasher);
        let (tile_size, min_zoom, max_zoom, rect) = match &source {
            Source::Remote(url) | Source::Soft(url) => {
                url.hash(&mut hasher);
                let zooms = (config.min_zoom, config.max_zoom);
                (config.tile_size, zooms.0, zooms.1, config.world_rect())
            }
            Source::Svg { url, group } => {
                (url, group).hash(&mut hasher);
                // Vectoriel : net bien au-delà du zoom des images.
                (f64::from(SVG_TILE), 0, 10, config.svg_world_rect())
            }
        };
        Self {
            id: hasher.finish(),
            source: Arc::new(source),
            tile_size,
            min_zoom,
            max_zoom,
            rect,
            svg_rect: config.svg_world_rect(),
        }
    }

    /// Image seule, chargée par les mêmes fils et le même cache que les tuiles.
    fn image(url: &str) -> Self {
        let url = url.to_owned();
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        Self {
            id: hasher.finish(),
            source: Arc::new(Source::Remote(url)),
            tile_size: 1.0,
            min_zoom: 0,
            max_zoom: 0,
            rect: Rect::default(),
            svg_rect: Rect::default(),
        }
    }

    /// La même image, réduite et floutée : de quoi remplir le fond d'une page.
    fn soft(url: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        ("flou", url).hash(&mut hasher);
        Self {
            id: hasher.finish(),
            source: Arc::new(Source::Soft(url.to_owned())),
            ..Self::image(url)
        }
    }

    fn area(&self, key: Key) -> Rect {
        let side = self.tile_size / f64::from(key.z).exp2();
        let min = Point {
            x: f64::from(key.x) * side,
            y: f64::from(key.y) * side,
        };
        let max = Point {
            x: min.x + side,
            y: min.y + side,
        };
        Rect { min, max }
    }

    fn covering(&self, view: Rect, z: u8) -> Vec<Key> {
        let side = self.tile_size / f64::from(z).exp2();
        let range = |view: (f64, f64), sheet: (f64, f64)| {
            let first = (view.0.max(sheet.0) / side).floor() as i32;
            let last = (view.1.min(sheet.1) / side).ceil() as i32;
            first..last
        };
        let xs = range((view.min.x, view.max.x), (self.rect.min.x, self.rect.max.x));
        let ys = range((view.min.y, view.max.y), (self.rect.min.y, self.rect.max.y));
        let key = |x, y| Key {
            sheet: self.id,
            z,
            x,
            y,
        };
        ys.flat_map(|y| xs.clone().map(move |x| key(x, y)))
            .collect()
    }
}

/// Niveaux à dessiner, du fond vers le dessus. Même choix que tarkov.dev : le style demandé s'il
/// existe, sinon l'autre.
pub fn sheets(config: &MapConfig, style: Style, layer: Option<usize>) -> Vec<Sheet> {
    let pick = |tiles: &Option<String>, group: &Option<String>, svg: Option<&String>| {
        let tiles = tiles.clone().map(Source::Remote);
        let svg = svg.map(|url| Source::Svg {
            url: url.clone(),
            group: group.clone(),
        });
        let source = match style {
            Style::Satellite => tiles.or(svg),
            Style::Abstract => svg.or(tiles),
        };
        source.map(|s| Sheet::new(config, s))
    };
    let base = pick(
        &config.tile_path,
        &config.svg_layer,
        config.svg_path.as_ref(),
    );
    let level = layer.and_then(|i| config.layers.get(i)).and_then(|l| {
        let svg = config.svg_path.as_ref().filter(|_| l.svg_layer.is_some());
        pick(&l.tile_path, &l.svg_layer, svg)
    });
    base.into_iter().chain(level).collect()
}

struct Job {
    key: Key,
    sheet: Sheet,
}

enum Outcome {
    Image(ColorImage),
    /// La tuile n'existe pas : ne plus la demander.
    Missing,
    /// Refusée pour l'instant.
    Refused,
    Failed,
}

#[derive(Default)]
struct Queue {
    /// La dernière est traitée en premier.
    jobs: Vec<Job>,
    running: HashSet<Key>,
    done: Vec<(Key, Outcome)>,
}

struct Worker {
    queue: Mutex<Queue>,
    wake: Condvar,
    client: Client,
    store: Store,
    tiles: PathBuf,
    svgs: Mutex<HashMap<u64, Arc<OnceLock<Option<SvgLayer>>>>>,
}

enum Slot {
    Ready { texture: TextureHandle, used: u64 },
    Missing,
    Retry(Instant),
}

pub enum Image {
    /// La texture et sa taille en pixels.
    Ready(egui::TextureId, egui::Vec2),
    Loading,
    Missing,
}

pub struct Tiles {
    worker: Arc<Worker>,
    slots: HashMap<Key, Slot>,
    refusals: HashMap<Key, u8>,
    /// Icônes demandées depuis le dernier `draw`, qui remplace la file.
    icons: Vec<Job>,
    frame: u64,
}

impl Tiles {
    pub fn new(cache: PathBuf, repaint: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let worker = Arc::new(Worker {
            queue: Mutex::default(),
            wake: Condvar::new(),
            client: Client::default(),
            store: Store::new(cache.join("svg")),
            tiles: cache.join("tiles"),
            svgs: Mutex::default(),
        });
        for _ in 0..WORKERS {
            let (worker, repaint) = (Arc::clone(&worker), repaint.clone());
            std::thread::spawn(move || worker.run(repaint));
        }
        Self {
            worker,
            slots: HashMap::new(),
            refusals: HashMap::new(),
            icons: Vec::new(),
            frame: 0,
        }
    }

    /// Dessine les niveaux et demande les tuiles manquantes. `scale` : pixels d'écran par unité
    /// monde ; `to_screen` place un point du monde dans la fenêtre.
    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        sheets: &[Sheet],
        view: Rect,
        scale: f64,
        opacity: f32,
        to_screen: impl Fn(Point) -> egui::Pos2,
    ) {
        self.frame += 1;
        self.receive(painter.ctx());
        let mut coarse = Vec::new();
        let mut sharp = Vec::new();
        let wanted = (scale * f64::from(painter.ctx().pixels_per_point())).log2();
        for (index, sheet) in sheets.iter().enumerate() {
            // Le rez-de-chaussée s'efface quand un étage est affiché par-dessus.
            let dimmed = index + 1 < sheets.len();
            let alpha = if dimmed { opacity * 0.3 } else { opacity };
            let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
            let z = (wanted - 0.25).ceil() as i32;
            let z = z.clamp(sheet.min_zoom.into(), sheet.max_zoom.into()) as u8;
            // Aperçu de toute la vue, chargé d'abord.
            let low = z.saturating_sub(3).max(sheet.min_zoom);
            for key in sheet.covering(view, low) {
                if self.needed(key) {
                    coarse.push(Job {
                        key,
                        sheet: sheet.clone(),
                    });
                }
            }
            for key in sheet.covering(view, z) {
                if self.needed(key) && z != low {
                    sharp.push(Job {
                        key,
                        sheet: sheet.clone(),
                    });
                }
                if let Some((texture, uv)) = self.find(key, sheet.min_zoom) {
                    let area = sheet.area(key);
                    let rect = egui::Rect::from_min_max(to_screen(area.min), to_screen(area.max));
                    painter.image(texture, rect, uv, tint);
                }
            }
        }
        let center = view.center();
        let distance = |job: &Job| {
            let c = job.sheet.area(job.key).center();
            (c.x - center.x).powi(2) + (c.y - center.y).powi(2)
        };
        sharp.sort_by(|a, b| distance(b).total_cmp(&distance(a)));
        sharp.append(&mut coarse);
        let icons = std::mem::take(&mut self.icons);
        sharp.extend(icons.into_iter().filter(|job| self.needed(job.key)));
        self.worker.replace(sharp);
        self.evict();
    }

    /// Icône d'un objet ; `None` tant qu'elle n'est pas arrivée.
    pub fn icon(&mut self, item: &str) -> Option<egui::TextureId> {
        match self.icon_state(item) {
            Image::Ready(texture, _) => Some(texture),
            Image::Loading | Image::Missing => None,
        }
    }

    pub fn icon_state(&mut self, item: &str) -> Image {
        // Objet décrit par nous : tarkov.dev n'en a pas d'icône.
        if item.starts_with(tmo_core::EXTRA) {
            return Image::Missing;
        }
        self.image(&format!("https://assets.tarkov.dev/{item}-icon.webp"))
    }

    /// Image quelconque, demandée au premier appel.
    pub fn image(&mut self, url: &str) -> Image {
        self.single(Sheet::image(url))
    }

    /// Image floutée, pour un fond.
    pub fn soft(&mut self, url: &str) -> Image {
        self.single(Sheet::soft(url))
    }

    fn single(&mut self, sheet: Sheet) -> Image {
        let key = Key {
            sheet: sheet.id,
            z: 0,
            x: 0,
            y: 0,
        };
        if self.needed(key) && !self.icons.iter().any(|job| job.key == key) {
            let mut queue = self.worker.lock();
            let known = queue.running.contains(&key) || queue.jobs.iter().any(|j| j.key == key);
            if !known {
                let sheet = sheet.clone();
                queue.jobs.push(Job { key, sheet });
                self.worker.wake.notify_one();
            }
            drop(queue);
            self.icons.push(Job { key, sheet });
        }
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { texture, used }) => {
                *used = self.frame;
                Image::Ready(texture.id(), texture.resolution_vec2())
            }
            Some(Slot::Missing) => Image::Missing,
            Some(Slot::Retry(_)) | None => Image::Loading,
        }
    }

    fn needed(&self, key: Key) -> bool {
        match self.slots.get(&key) {
            None => true,
            Some(Slot::Retry(at)) => Instant::now() >= *at,
            Some(_) => false,
        }
    }

    /// La tuile elle-même, ou le morceau correspondant d'une tuile moins détaillée.
    fn find(&mut self, key: Key, min_zoom: u8) -> Option<(egui::TextureId, egui::Rect)> {
        for up in 0..=(key.z - min_zoom) {
            let parent = Key {
                z: key.z - up,
                x: key.x >> up,
                y: key.y >> up,
                ..key
            };
            if let Some(Slot::Ready { texture, used }) = self.slots.get_mut(&parent) {
                *used = self.frame;
                let parts = f32::from(up).exp2();
                let offset = |n: i32, parent: i32| (n - (parent << up)) as f32 / parts;
                let min = egui::pos2(offset(key.x, parent.x), offset(key.y, parent.y));
                let uv = egui::Rect::from_min_size(min, egui::Vec2::splat(1.0 / parts));
                return Some((texture.id(), uv));
            }
        }
        None
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let done = std::mem::take(&mut self.worker.lock().done);
        for (key, outcome) in done {
            let slot = match outcome {
                Outcome::Image(image) => Slot::Ready {
                    // Réduites à l'écran, les captures scintilleraient sans cela.
                    texture: ctx.load_texture(
                        "tuile",
                        image,
                        TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
                    ),
                    used: self.frame,
                },
                Outcome::Missing => Slot::Missing,
                Outcome::Refused if self.refused(key) => Slot::Missing,
                Outcome::Failed | Outcome::Refused => {
                    ctx.request_repaint_after(RETRY);
                    Slot::Retry(Instant::now() + RETRY)
                }
            };
            self.slots.insert(key, slot);
        }
    }

    /// Compte un refus ; vrai s'il y en a eu trop pour insister.
    fn refused(&mut self, key: Key) -> bool {
        let count = self.refusals.entry(key).or_default();
        *count += 1;
        *count >= REFUSALS
    }

    fn evict(&mut self) {
        let mut ages: Vec<_> = self
            .slots
            .iter()
            .filter_map(|(key, slot)| match slot {
                Slot::Ready { used, .. } => Some((*used, *key)),
                _ => None,
            })
            .collect();
        if ages.len() <= MAX_TEXTURES {
            return;
        }
        ages.sort_by_key(|(used, _)| *used);
        for (used, key) in &ages[..ages.len() - MAX_TEXTURES] {
            if *used < self.frame {
                self.slots.remove(key);
            }
        }
    }
}

impl Worker {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Remplace les demandes en attente : ce qui n'est plus à l'écran est abandonné.
    fn replace(&self, jobs: Vec<Job>) {
        let mut queue = self.lock();
        queue.jobs = jobs;
        if !queue.jobs.is_empty() {
            self.wake.notify_all();
        }
    }

    fn run(&self, repaint: impl Fn()) {
        loop {
            let job = {
                let mut queue = self.lock();
                loop {
                    match queue.jobs.pop() {
                        // Déjà en cours, ou finie mais pas encore reçue par l'interface.
                        Some(job)
                            if queue.running.contains(&job.key)
                                || queue.done.iter().any(|(key, _)| *key == job.key) => {}
                        Some(job) => {
                            queue.running.insert(job.key);
                            break job;
                        }
                        None => {
                            queue = self
                                .wake
                                .wait(queue)
                                .unwrap_or_else(PoisonError::into_inner);
                        }
                    }
                }
            };
            let outcome = self.load(&job);
            let mut queue = self.lock();
            queue.running.remove(&job.key);
            queue.done.push((job.key, outcome));
            drop(queue);
            repaint();
        }
    }

    fn load(&self, job: &Job) -> Outcome {
        match &*job.sheet.source {
            Source::Remote(template) => self.remote(&tile_url(template, job.key)),
            Source::Soft(url) => match self.remote(url) {
                Outcome::Image(image) => Outcome::Image(blur(&image)),
                other => other,
            },
            Source::Svg { url, group } => self.svg(job, url, group.as_deref()),
        }
    }

    /// Les adresses contiennent la version de la carte : une tuile en cache reste valable.
    fn remote(&self, url: &str) -> Outcome {
        let path = self.tiles.join(file_name(url));
        if let Some(image) = std::fs::read(&path).ok().and_then(|b| decode(&b)) {
            still_used(&path);
            return Outcome::Image(image);
        }
        match self.client.fetch(url, None) {
            Ok(Fetched::Body { bytes, .. }) => match decode(&bytes) {
                Some(image) => {
                    let _ = std::fs::create_dir_all(&self.tiles);
                    let temp = path.with_extension("tmp");
                    if std::fs::write(&temp, &bytes).is_ok() {
                        let _ = std::fs::rename(temp, path);
                    }
                    Outcome::Image(image)
                }
                None => Outcome::Missing,
            },
            Err(Error::Status { status: 403, .. }) => Outcome::Refused,
            Err(Error::Status { status, .. }) if (400..500).contains(&status) && status != 429 => {
                Outcome::Missing
            }
            _ => Outcome::Failed,
        }
    }

    fn svg(&self, job: &Job, url: &str, group: Option<&str>) -> Outcome {
        let id = job.key.sheet;
        let cell = {
            let mut svgs = self.svgs.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(svgs.entry(id).or_default())
        };
        // Un seul fil charge le fichier, les autres attendent.
        let layer = cell.get_or_init(|| {
            let bytes = tmo_core::load_resource(&self.client, &self.store, url).ok()?;
            let svg = String::from_utf8(bytes).ok()?;
            SvgLayer::new(&svg, group, job.sheet.svg_rect).ok()
        });
        let Some(layer) = layer else {
            // Pour pouvoir réessayer.
            let mut svgs = self.svgs.lock().unwrap_or_else(PoisonError::into_inner);
            if svgs.get(&id).is_some_and(|c| Arc::ptr_eq(c, &cell)) {
                svgs.remove(&id);
            }
            return Outcome::Failed;
        };
        match layer.render(job.sheet.area(job.key), SVG_TILE) {
            Some(raster) => Outcome::Image(ColorImage::from_rgba_premultiplied(
                [raster.size; 2],
                &raster.rgba,
            )),
            None => Outcome::Missing,
        }
    }
}

/// Petite et floue : étirée sur la page, elle ne montre plus que ses formes et ses couleurs.
fn blur(image: &ColorImage) -> ColorImage {
    const WIDTH: u32 = 320;
    const MEAN: f32 = 62.0;
    let [width, height] = image.resolution().map(|n| n as u32);
    let bytes = image.pixels().iter().flat_map(|p| p.to_array()).collect();
    let Some(whole) = image::RgbaImage::from_raw(width, height, bytes) else {
        return image.clone();
    };
    let small = [WIDTH, (WIDTH * height / width.max(1)).max(1)];
    let small = image::imageops::thumbnail(&whole, small[0], small[1]);
    let mut soft = image::imageops::blur(&small, 4.0);
    // Un ciel clair rendrait le texte illisible : aucune image ne dépasse la même clarté moyenne.
    let light = |p: &image::Rgba<u8>| p.0[..3].iter().map(|c| f32::from(*c)).sum::<f32>() / 3.0;
    let mean = soft.pixels().map(light).sum::<f32>() / (soft.width() * soft.height()) as f32;
    let dim = (MEAN / mean.max(1.0)).min(1.0);
    for pixel in soft.pixels_mut() {
        for c in &mut pixel.0[..3] {
            *c = (f32::from(*c) * dim) as u8;
        }
    }
    let size = [soft.width() as usize, soft.height() as usize];
    ColorImage::from_rgba_premultiplied(size, &soft)
}

pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &image))
}

fn tile_url(template: &str, key: Key) -> String {
    template
        .replace("{z}", &key.z.to_string())
        .replace("{x}", &key.x.to_string())
        .replace("{y}", &key.y.to_string())
}

/// Nom de fichier sûr : ni séparateur, ni remontée de dossier.
/// Place des images sur le disque : au-delà, celles qui n'ont pas servi depuis longtemps s'en vont.
const MAX_DISK: u64 = 1024 * 1024 * 1024;

/// Date de dernier usage, à une semaine près : Windows ne la tient pas toujours à jour.
fn still_used(path: &Path) {
    const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);
    let date = std::fs::metadata(path).and_then(|m| m.modified());
    if date.is_ok_and(|date| date.elapsed().is_ok_and(|age| age > WEEK)) {
        let file = std::fs::File::options().append(true).open(path);
        let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
    }
}

/// Allège le cache des images au lancement, sans retenir l'interface.
pub fn clean(cache: &Path) {
    let tiles = cache.join("tiles");
    std::thread::spawn(move || trim(&tiles, MAX_DISK));
}

/// Ramène le dossier aux quatre cinquièmes de `most` s'il le dépasse.
fn trim(dir: &Path, most: u64) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    if total <= most {
        return;
    }
    files.sort();
    for (_, size, path) in files {
        if total <= most / 5 * 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

fn file_name(url: &str) -> String {
    let path = url.split("://").last().unwrap_or(url);
    path.chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' => c,
            _ => '-',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_images_leave_first() {
        let dir = tempfile::tempdir().unwrap();
        let day = |n: u64| SystemTime::now() - Duration::from_secs(n * 24 * 3600);
        let path = |name: &str| dir.path().join(name);
        for (name, age) in [("a", 30), ("b", 20), ("c", 10), ("d", 1)] {
            std::fs::write(path(name), [0; 100]).unwrap();
            let file = std::fs::File::options().append(true).open(path(name));
            file.unwrap().set_modified(day(age)).unwrap();
        }
        trim(dir.path(), 400);
        assert!(path("a").exists());
        // Affichée de nouveau : elle compte comme récente.
        still_used(&path("a"));
        trim(dir.path(), 399);
        let left = ["a", "b", "c", "d"].map(|name| path(name).exists());
        assert_eq!(left, [true, false, true, true]);
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
        Rect::from_corners(Point { x: x0, y: y0 }, Point { x: x1, y: y1 })
    }

    fn sheet() -> Sheet {
        Sheet {
            id: 1,
            source: Arc::new(Source::Remote("https://h/{z}/{x}/{y}.png".into())),
            tile_size: 256.0,
            min_zoom: 1,
            max_zoom: 6,
            rect: rect(-10.0, 0.0, 256.0, 200.0),
            svg_rect: rect(0.0, 0.0, 1.0, 1.0),
        }
    }

    #[test]
    fn covering_stays_inside_the_sheet() {
        let keys = sheet().covering(rect(-1000.0, -1000.0, 1000.0, 1000.0), 1);
        let cells: Vec<_> = keys.iter().map(|k| (k.x, k.y)).collect();
        assert_eq!(cells, [(-1, 0), (0, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]);
        assert!(
            sheet()
                .covering(rect(500.0, 0.0, 600.0, 10.0), 1)
                .is_empty()
        );
        let area = sheet().area(keys[2]);
        assert_eq!((area.min.x, area.max.x), (128.0, 256.0));
    }

    #[test]
    fn urls_and_file_names() {
        let key = Key {
            sheet: 1,
            z: 3,
            x: -1,
            y: 2,
        };
        let url = tile_url("https://h/../a/{z}/{x}/{y}.png", key);
        assert_eq!(url, "https://h/../a/3/-1/2.png");
        assert_eq!(file_name(&url), "h-..-a-3--1-2.png");
    }
}
