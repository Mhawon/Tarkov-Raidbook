//! Fiche d'une partie, commune au rapport et à l'historique, d'après les écrans de fin du jeu :
//! photo de la carte, plaque de l'issue, frise des éliminations, tableau et statistiques.

use eframe::egui::{
    self, Align2, Color32, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use tmo_core::{Dataset, End, Gang, Kill, Lang, Raid, Rank, Side, StatGroup};

use crate::dashboard::line;
use crate::icons::Icon;
use crate::overlay::wake;
use crate::raids::{end_color, end_name, grouped, maps};
use crate::state::Shared;
use crate::text::tr;
use crate::theme::{
    self, BLACK, BONE, BRIGHT, CYAN, EDGE, GOLD, GREEN, GROUND, MUTED, RED, VIOLET,
};
use crate::tiles::{Image, Tiles};

/// Photo de la carte, sur le wiki ; chargée à l'affichage, jamais embarquée.
/// Une seule taille partout : Fandom en refuse certaines, au hasard des images.
pub fn photo_url(map: &str) -> Option<String> {
    // Le nom peut porter une variante : « night-factory », « ground-zero-21 ».
    let path = match map {
        m if m.contains("factory") => "f/f1/Factory_Showcase_1.png",
        m if m.contains("ground-zero") => "b/bc/Ground_Zero_Showcase_1.png",
        m if m.contains("labyrinth") => "a/a3/The_Labyrinth_Showcase_1.png",
        m if m.contains("lab") => "5/5e/The_Lab_Showcase_1.png",
        "end-of-the-line" => "5/5c/End_of_Line_Showcase_1.jpg",
        "customs" => "6/67/Customs_Showcase_1.png",
        "icebreaker" => "1/10/Icebreaker_Showcase_1.png",
        "interchange" => "7/7d/Interchange_Showcase_1.png",
        "lighthouse" => "2/2e/Lighthouse_Showcase_1.png",
        "reserve" => "0/02/Reserve_Showcase_1.png",
        "shoreline" => "d/dc/Shoreline_Showcase_1.png",
        "streets-of-tarkov" => "c/c1/Streets_of_Tarkov_Showcase_1.png",
        "terminal" => "c/c0/Terminal_Showcase_1.jpg",
        "woods" => "4/46/Woods_Showcase_1.png",
        _ => return None,
    };
    Some(format!(
        "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/{path}/revision/latest/scale-to-width-down/1200"
    ))
}

/// Photo de la carte où la partie s'est finie.
pub fn photo_of(raid: &Raid) -> Option<String> {
    raid.maps.last().and_then(|map| photo_url(map))
}

/// Photo qui se fond dans la page. `look` donne la lumière et l'opacité en un point, de 0 à 1.
pub fn photo(
    painter: &egui::Painter,
    rect: Rect,
    tiles: &mut Tiles,
    raid: &Raid,
    look: impl Fn(Vec2) -> (f32, f32),
) {
    const COLUMNS: u32 = 8;
    const ROWS: u32 = 6;
    let Some(url) = photo_of(raid) else { return };
    let Image::Ready(texture, real) = tiles.image(&url) else {
        return;
    };
    let uv = theme::cover(real, rect.size());
    let mut mesh = Mesh::with_texture(texture);
    for y in 0..=ROWS {
        for x in 0..=COLUMNS {
            let part = Vec2::new(x as f32 / COLUMNS as f32, y as f32 / ROWS as f32);
            let (light, alpha) = look(part);
            let ink = (light * alpha * 255.0) as u8;
            let color = Color32::from_rgba_premultiplied(ink, ink, ink, (alpha * 255.0) as u8);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: rect.min + part * rect.size(),
                uv: uv.min + part * uv.size(),
                color,
            });
        }
    }
    for y in 0..ROWS {
        for x in 0..COLUMNS {
            let first = y * (COLUMNS + 1) + x;
            let below = first + COLUMNS + 1;
            mesh.add_triangle(first, first + 1, below);
            mesh.add_triangle(first + 1, below + 1, below);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// « 30:42 », comme le chronomètre du jeu.
fn clock(seconds: u64) -> String {
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// « 00:03:09 » en secondes.
fn seconds(time: &str) -> Option<u64> {
    let parts: Option<Vec<u64>> = time.split(':').map(|p| p.trim().parse().ok()).collect();
    match parts?[..] {
        [hours, minutes, seconds] => Some(hours * 3600 + minutes * 60 + seconds),
        _ => None,
    }
}

/// Texte réduit s'il ne tient pas, plutôt que coupé.
fn fit(painter: &egui::Painter, at: Pos2, text: &str, size: f32, color: Color32, room: f32) {
    let measure = |size| painter.layout_no_wrap(text.to_owned(), theme::heavy(size), color);
    let mut galley = measure(size);
    if galley.size().x > room {
        galley = measure((size * room / galley.size().x).max(12.0));
    }
    let at = Pos2::new(at.x, at.y + (size * 1.2 - galley.size().y) / 2.0);
    painter.galley(at, galley, color);
}

/// Une icône, un nombre et ce qu'il compte.
pub type Number<'a> = (Icon, String, &'a str, Color32);

/// Titre d'une partie de la fiche.
pub fn section(ui: &mut egui::Ui, icon: Icon, text: &str) {
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 20.0), Sense::hover());
        icon.paint(ui.painter(), rect.center(), 16.0, GOLD, GROUND);
        ui.label(theme::title(text, 17.0));
    });
    ui.add_space(2.0);
}

/// Grands nombres côte à côte, séparés par un filet.
pub fn numbers(ui: &mut egui::Ui, all: &[Number]) {
    const HEIGHT: f32 = 50.0;
    const GAP: f32 = 20.0;
    const ICON: f32 = 18.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
        for (i, (icon, value, name, color)) in all.iter().enumerate() {
            let painter = ui.painter();
            let small = egui::FontId::proportional(12.5);
            let value = painter.layout_no_wrap(value.clone(), theme::heavy(25.0), *color);
            let name = painter.layout_no_wrap((*name).to_owned(), small, MUTED);
            let width = (value.size().x + ICON + 8.0).max(name.size().x) + 2.0 * GAP;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
            let painter = ui.painter();
            // Le premier de chaque ligne s'aligne sur le bord de la page.
            let first = i == 0 || rect.left() < ui.max_rect().left() + 1.0;
            let left = rect.left() + if first { 0.0 } else { GAP };
            if !first {
                let y = rect.shrink2(Vec2::new(0.0, 7.0)).y_range();
                painter.vline(rect.left(), y, Stroke::new(1.0, EDGE));
            }
            let middle = Pos2::new(left + ICON / 2.0, rect.top() + value.size().y / 2.0);
            icon.paint(painter, middle, ICON, GOLD, GROUND);
            let at = Pos2::new(left + ICON + 8.0, rect.top());
            painter.galley(at, value, *color);
            painter.galley(Pos2::new(left, rect.top() + 32.0), name, MUTED);
        }
    });
}

/// Chiffres clés, parmi ceux que le jeu a affichés.
fn key_numbers(lang: Lang, raid: &Raid) -> Vec<Number<'static>> {
    let decimal = |text: String| match lang {
        Lang::Fr => text.replace('.', ","),
        Lang::En => text,
    };
    let mut all = Vec::new();
    if let Some(kills) = raid.kill_count() {
        all.push((
            Icon::Kills,
            kills.to_string(),
            tr(lang, "Éliminations", "Kills"),
        ));
    }
    if let Some(heads) = raid.stat("Tirs dans la tête") {
        all.push((
            Icon::Skull,
            heads.to_owned(),
            tr(lang, "Tirs dans la tête", "Headshots"),
        ));
    }
    let accuracy = raid.stat("Précision globale").map(str::parse::<f32>);
    if let Some(Ok(accuracy)) = accuracy {
        // Un point perdu à la lecture donnerait « 5200 % ».
        if accuracy <= 1.0 {
            let text = format!("{:.0}\u{a0}%", accuracy * 100.0);
            all.push((Icon::Target, text, tr(lang, "Précision", "Accuracy")));
        }
    }
    if let Some(Ok(far)) = raid
        .stat("Plus longue distance de tir")
        .map(str::parse::<f32>)
    {
        let name = tr(lang, "Tir le plus long", "Longest shot");
        all.push((Icon::Range, format!("{far:.0}\u{a0}m"), name));
    }
    if let Some(far) = raid.stat("Km parcourus") {
        let name = tr(lang, "Parcourus", "Traveled");
        all.push((Icon::Steps, decimal(format!("{far}\u{a0}km")), name));
    }
    if let Some(exp) = raid.exp {
        all.push((
            Icon::Level,
            grouped(exp),
            tr(lang, "Expérience", "Experience"),
        ));
    }
    let all = all.into_iter();
    all.map(|(icon, value, name)| (icon, value, name, BRIGHT))
        .collect()
}

/// Plaque de l'issue, éclairée comme dans le jeu. Renvoie la place prise.
fn plate(painter: &egui::Painter, at: Pos2, lang: Lang, end: Option<End>) -> Rect {
    const HEIGHT: f32 = 34.0;
    let color = end_color(end);
    let text = end.map_or(tr(lang, "Issue inconnue", "Unknown outcome"), |end| {
        end_name(lang, end)
    });
    let galley = painter.layout_no_wrap(text.to_owned(), theme::heavy(18.0), BLACK);
    let size = Vec2::new(HEIGHT + galley.size().x + 34.0, HEIGHT);
    let rect = Rect::from_min_size(at, size);
    if end.is_some() {
        // Halo, au-dessus et au-dessous.
        let glow = color.gamma_multiply(0.35);
        let above = Rect::from_min_max(rect.min - Vec2::new(0.0, 14.0), rect.right_top());
        let below = Rect::from_min_max(rect.left_bottom(), rect.max + Vec2::new(0.0, 14.0));
        theme::fade(painter, above, Color32::TRANSPARENT, glow);
        theme::fade(painter, below, glow, Color32::TRANSPARENT);
    }
    painter.rect_filled(rect, 0.0, color);
    let icon = Rect::from_min_size(rect.min, Vec2::splat(HEIGHT)).shrink(5.0);
    painter.rect_filled(icon, 0.0, BLACK);
    let middle = icon.center();
    let point = |x: f32, y: f32| middle + Vec2::new(x, y);
    let ink = Stroke::new(2.5, color);
    match end.map(End::survived) {
        Some(Some(true)) => {
            let tick = vec![point(-5.5, 0.5), point(-1.5, 4.5), point(6.0, -4.5)];
            painter.add(Shape::line(tick, ink));
        }
        Some(Some(false)) => {
            painter.line_segment([point(-5.0, -5.0), point(5.0, 5.0)], ink);
            painter.line_segment([point(5.0, -5.0), point(-5.0, 5.0)], ink);
        }
        _ => {
            let font = theme::heavy(17.0);
            painter.text(middle, Align2::CENTER_CENTER, "?", font, color);
        }
    }
    let at = Pos2::new(
        rect.left() + HEIGHT + 12.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, BLACK);
    rect
}

/// En-tête : la carte, l'issue, la durée et les chiffres clés, sur la photo de la carte.
/// `margin` est la marge du texte ; la photo, elle, va jusqu'aux bords.
pub fn hero(
    ui: &mut egui::Ui,
    lang: Lang,
    data: &Dataset,
    tiles: &mut Tiles,
    raid: &Raid,
    title: Option<&str>,
    margin: f32,
) -> Rect {
    let top = ui.cursor().min + Vec2::new(0.0, if title.is_some() { 24.0 } else { 14.0 });
    let left = top.x + margin;
    let room = ui.available_width() - 2.0 * margin;
    // Une photo plus haute que le texte : son bas se perd dans la page.
    let size = Vec2::new(
        ui.available_width(),
        if title.is_some() { 300.0 } else { 230.0 },
    );
    let area = Rect::from_min_size(ui.cursor().min, size);
    photo(ui.painter(), area, tiles, raid, |at| {
        // Sombre à gauche, sous le texte ; transparente en bas.
        let light = 0.26 + 0.5 * at.x;
        let alpha = ((1.0 - at.y) * 1.9).clamp(0.0, 1.0);
        (light, alpha)
    });
    let painter = ui.painter();
    let mut y = top.y;
    if let Some(title) = title {
        line(painter, Pos2::new(left, y), title, 14.5, BONE, room);
        y += 20.0;
    }
    let name = maps(data, raid);
    fit(
        painter,
        Pos2::new(left, y),
        &name,
        38.0,
        BRIGHT,
        room * 0.75,
    );
    y += 62.0;
    let plate = plate(painter, Pos2::new(left, y), lang, raid.end);
    let at = plate.right_center() + Vec2::new(20.0, 0.0);
    Icon::Clock.paint(painter, at + Vec2::new(8.0, 0.0), 17.0, BONE, BLACK);
    let at = at + Vec2::new(25.0, 0.0);
    let font = theme::heavy(22.0);
    let time = clock(raid.seconds);
    let time = painter.text(at, Align2::LEFT_CENTER, time, font, BRIGHT);
    // Le rapport a un choix à la place, dans le coin.
    if let Some(side) = raid.side.filter(|_| title.is_none()) {
        let at = Pos2::new(time.right() + 20.0, at.y);
        let middle = at + Vec2::new(7.0, 0.0);
        Icon::of_side(side).paint(painter, middle, 15.0, BONE, BLACK);
        let at = at + Vec2::new(21.0, 0.0);
        let side = match side {
            Side::Pmc => "PMC",
            Side::Scav => "Scav",
        };
        let font = egui::FontId::proportional(15.0);
        painter.text(at, Align2::LEFT_CENTER, side, font, BONE);
    }
    y += 34.0 + 24.0;
    ui.add_space(y - ui.cursor().min.y);
    let all = key_numbers(lang, raid);
    if !all.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.vertical(|ui| {
                ui.set_width(room);
                numbers(ui, &all);
            });
        });
    }
    area
}

/// Qui a été éliminé, avec ce que la carte de la partie permet d'en dire.
#[derive(Clone, Copy)]
struct Foe {
    rank: Rank,
    gang: Option<&'static Gang>,
}

/// Une couleur et un compte chacun, dans cet ordre.
const RANKS: [Rank; 6] = [
    Rank::Pmc,
    Rank::Scav,
    Rank::Boss,
    Rank::Guard,
    Rank::Special,
    Rank::Unknown,
];

impl Foe {
    fn all<'a>(data: &Dataset, raid: &'a Raid) -> Vec<(&'a Kill, Self)> {
        let maps = data.game.maps.iter();
        let maps: Vec<_> = maps
            .filter(|m| raid.maps.contains(&m.normalized_name))
            .collect();
        let kills = raid.kills.iter().flatten();
        let foe = |kill| {
            let (rank, gang) = tmo_core::victim(kill, &maps);
            (kill, Self { rank, gang })
        };
        kills.map(foe).collect()
    }

    fn icon(self, kill: &Kill) -> Icon {
        // Un Scav ordinaire, mais armé d'un fusil à lunette : le jeu l'écrit.
        let sniper = self.rank == Rank::Scav && kill.faction.to_lowercase().contains("sniper");
        if sniper {
            Icon::Sniper
        } else {
            Icon::of_rank(self.rank)
        }
    }

    /// « Garde de Reshala », sinon ce que le jeu a écrit.
    fn title(self, lang: Lang, kill: &Kill) -> String {
        let title = self.gang.and_then(|g| g.title(lang));
        title.unwrap_or_else(|| kill.faction.clone())
    }
}

fn rank_color(rank: Rank) -> Color32 {
    match rank {
        Rank::Pmc => GOLD,
        Rank::Scav => BONE,
        Rank::Boss => RED,
        Rank::Guard => VIOLET,
        Rank::Special => CYAN,
        Rank::Unknown => MUTED,
    }
}

/// Nom du compte dans la légende ; un seul groupe spécial y est nommé.
fn rank_name(lang: Lang, rank: Rank, foes: &[Foe]) -> String {
    let one = foes.len() == 1;
    let name = match rank {
        Rank::Pmc => "PMC",
        Rank::Scav if one => "Scav",
        Rank::Scav => "Scavs",
        Rank::Boss if one => "boss",
        Rank::Boss => tr(lang, "boss", "bosses"),
        Rank::Guard if one => tr(lang, "garde", "guard"),
        Rank::Guard => tr(lang, "gardes", "guards"),
        Rank::Special => {
            let mut titles = foes.iter().filter_map(|f| f.gang?.title(lang));
            let first = titles.next().unwrap_or_default();
            if titles.all(|t| t == first) {
                return first;
            }
            tr(lang, "autres groupes", "from other groups")
        }
        Rank::Unknown if one => tr(lang, "autre", "other"),
        Rank::Unknown => tr(lang, "autres", "others"),
    };
    name.to_owned()
}

fn victim(lang: Lang, kill: &Kill) -> &str {
    if kill.name.is_empty() {
        tr(lang, "Inconnu", "Unknown")
    } else {
        &kill.name
    }
}

/// Ligne survolée, dans la frise ou le tableau : l'autre la montre aussi.
fn pointed(ui: &egui::Ui, place: &str, raid: &Raid) -> Option<usize> {
    let id = egui::Id::unique(("raid-kill", place));
    let (at, index) = ui.data(|d| d.get_temp::<(u64, usize)>(id))?;
    (at == raid.at).then_some(index)
}

fn point(ui: &egui::Ui, place: &str, raid: &Raid, index: Option<usize>) {
    let id = egui::Id::unique(("raid-kill", place));
    let before = pointed(ui, place, raid);
    if before == index {
        return;
    }
    ui.data_mut(|d| match index {
        Some(index) => {
            d.insert_temp(id, (raid.at, index));
        }
        None => d.remove::<(u64, usize)>(id),
    });
    ui.ctx().request_repaint();
}

/// Visage du boss ou du groupe, sinon l'icône de sa sorte, dans une case à la couleur du rang.
fn face(
    painter: &egui::Painter,
    rect: Rect,
    data: &Dataset,
    tiles: &mut Tiles,
    kill: &Kill,
    foe: Foe,
) {
    let color = rank_color(foe.rank);
    let portrait = foe.gang.and_then(|g| g.portrait(&data.game.maps));
    let image = portrait.map(|url| tiles.image(url));
    let Some(Image::Ready(texture, _)) = image else {
        foe.icon(kill).framed(painter, rect, color);
        return;
    };
    painter.rect_filled(rect, 0.0, BLACK);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(texture, rect.shrink(1.0), uv, Color32::WHITE);
    let edge = Stroke::new(1.5, color);
    painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
    // Un garde porte le visage de son boss : le bouclier les distingue.
    if foe.rank == Rank::Guard {
        let side = (rect.width() * 0.46).max(11.0);
        let corner = Rect::from_min_size(rect.max - Vec2::splat(side), Vec2::splat(side));
        painter.rect_filled(corner, 0.0, BLACK);
        Icon::Guard.paint(painter, corner.center(), side * 0.8, color, BLACK);
    }
}

/// Étage et milieu de chaque case (milieu voulu et largeur, de gauche à droite) pour qu'aucune n'en
/// couvre une autre : au-dessus, puis décalée à droite au-delà de quatre étages. Un étage de plus
/// seulement si elle dépassait `right`.
fn floors(spots: &[(f32, f32)], right: f32) -> Vec<(usize, f32)> {
    const GAP: f32 = 3.0;
    const MOST: usize = 4;
    let mut ends: Vec<f32> = Vec::new();
    let place = |(middle, width): &(f32, f32)| {
        let half = width / 2.0;
        let free = ends.iter().position(|end| end + GAP <= middle - half);
        let first = ends.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1));
        let pushed = first.map(|(floor, end)| (floor, end + GAP + half));
        let pushed = pushed.filter(|(_, x)| ends.len() >= MOST && x + half <= right);
        let (floor, x) = match (free, pushed) {
            (Some(floor), _) => (floor, *middle),
            (None, Some(pushed)) => pushed,
            (None, None) => {
                ends.push(f32::MIN);
                (ends.len() - 1, *middle)
            }
        };
        ends[floor] = x + half;
        (floor, x)
    };
    spots.iter().map(place).collect()
}

/// Du début à la fin de la partie : qui a été éliminé, à sa minute, puis l'issue. Un clic sur un boss,
/// un garde ou un groupe ouvre sa fiche.
pub fn timeline(
    ui: &mut egui::Ui,
    shared: &Shared,
    lang: Lang,
    data: &Dataset,
    tiles: &mut Tiles,
    raid: &Raid,
) {
    const FACE: f32 = 26.0;
    const BOSS: f32 = 34.0;
    const GAP: f32 = 4.0;
    const BAR: f32 = 12.0;
    const END: f32 = 26.0;
    let kills = Foe::all(data, raid).into_iter().enumerate();
    let placed = kills.filter_map(|(i, (k, foe))| Some((i, k, seconds(&k.time)?, foe)));
    let mut placed: Vec<_> = placed.filter(|(_, _, at, _)| *at <= raid.seconds).collect();
    if placed.is_empty() || raid.seconds == 0 {
        return;
    }
    placed.sort_by_key(|(_, _, at, _)| *at);
    let (left, width) = (ui.cursor().left(), ui.available_width());
    // L'issue occupe le bout de la ligne.
    let (from, to) = (left + 3.0, left + width - END - 9.0);
    let x = |at: u64| egui::lerp(from..=to, at as f32 / raid.seconds as f32);
    let side = |foe: &Foe| if foe.rank == Rank::Boss { BOSS } else { FACE };
    let spots: Vec<_> = placed
        .iter()
        .map(|(_, _, at, foe)| {
            let half = side(foe) / 2.0;
            (x(*at).clamp(left + half, left + width - half), side(foe))
        })
        .collect();
    let floors = floors(&spots, left + width);
    // Un étage est aussi haut que sa plus grande case.
    let count = floors.iter().map(|(floor, _)| floor + 1).max().unwrap_or(1);
    let mut heights = vec![0.0_f32; count];
    for ((floor, _), (_, side)) in floors.iter().zip(&spots) {
        heights[*floor] = heights[*floor].max(side + GAP);
    }
    let above = heights.iter().sum::<f32>() + 10.0;
    let size = Vec2::new(width, above + BAR + 46.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let bar = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + above),
        Pos2::new(to + 3.0, rect.top() + above + BAR),
    );
    let faces: Vec<_> = (spots.iter().zip(&floors))
        .map(|((_, side), (floor, middle))| {
            let bottom = bar.top() - 7.0 - heights[..*floor].iter().sum::<f32>();
            let at = Pos2::new(*middle, bottom - side / 2.0);
            Rect::from_center_size(at, Vec2::splat(*side))
        })
        .collect();
    let pointer = response.hover_pos();
    let near = pointer.and_then(|pointer| {
        // La dernière dessinée est au-dessus.
        let on = faces.iter().rposition(|face| face.contains(pointer));
        let far = |at: u64| (x(at) - pointer.x).abs();
        let marks = placed.iter().enumerate();
        let marks =
            marks.filter(|(_, (_, _, at, _))| far(*at) < 8.0 && pointer.y > bar.top() - 7.0);
        let mark = marks.min_by(|a, b| far(a.1.2).total_cmp(&far(b.1.2)));
        on.or(mark.map(|(i, _)| i))
    });
    point(ui, "frise", raid, near.map(|i| placed[i].0));
    let other = pointed(ui, "tableau", raid);
    let lit = |i: usize| near == Some(i) || near.is_none() && other == Some(placed[i].0);

    let edge = Stroke::new(1.0, MUTED);
    painter.rect(bar, 0.0, BLACK, edge, StrokeKind::Inside);
    // Un repère toutes les cinq minutes, avec son heure s'il y a la place.
    let small = || egui::FontId::proportional(12.5);
    let minutes = raid.seconds / 60;
    let every = [5, 10, 15, 20].into_iter();
    let every = every
        .clone()
        .find(|step| x(step * 60) - x(0) >= 44.0)
        .unwrap_or(30);
    for minute in (5..=minutes).step_by(5) {
        let y = bar.bottom() - 5.0..=bar.bottom() - 1.0;
        painter.vline(x(minute * 60), y, Stroke::new(1.0, EDGE));
        let at = Pos2::new(x(minute * 60), bar.bottom() + 3.0);
        if minute % every == 0 && at.x < rect.right() - 78.0 {
            let font = egui::FontId::proportional(11.0);
            painter.text(at, Align2::CENTER_TOP, clock(minute * 60), font, MUTED);
        }
    }
    let at = Pos2::new(rect.right(), bar.center().y + END / 2.0 + 2.0);
    painter.text(at, Align2::RIGHT_TOP, clock(raid.seconds), small(), BONE);
    // Les fils d'abord : ils passent derrière les cases.
    for (i, (_, _, at, foe)) in placed.iter().enumerate() {
        let color = rank_color(foe.rank);
        let thread = if lit(i) {
            color
        } else {
            color.gamma_multiply(0.5)
        };
        let ends = [Pos2::new(x(*at), bar.top()), faces[i].center_bottom()];
        painter.line_segment(ends, Stroke::new(1.0, thread));
        let middle = Pos2::new(x(*at), bar.center().y);
        let mark = Vec2::new(if lit(i) { 5.0 } else { 3.0 }, BAR);
        painter.rect_filled(Rect::from_center_size(middle, mark), 0.0, color);
    }
    let shown = (0..placed.len()).filter(|i| !lit(*i));
    for i in shown.chain((0..placed.len()).filter(|i| lit(*i))) {
        let (_, kill, _, foe) = &placed[i];
        let rect = if lit(i) {
            faces[i].expand(3.0)
        } else {
            faces[i]
        };
        face(painter, rect, data, tiles, kill, *foe);
    }
    let place = Pos2::new(rect.right() - END / 2.0, bar.center().y);
    let place = Rect::from_center_size(place, Vec2::splat(END));
    let color = end_color(raid.end);
    painter.rect_filled(place, 0.0, color);
    Icon::of_end(raid.end).paint(painter, place.center(), 16.0, BLACK, color);

    let under = bar.bottom() + 24.0;
    let mut left = rect.left();
    for rank in RANKS {
        let foes = placed.iter().map(|(.., foe)| *foe);
        let foes: Vec<_> = foes.filter(|foe| foe.rank == rank).collect();
        let count = foes.len();
        if count == 0 {
            continue;
        }
        let middle = Pos2::new(left + 7.0, under + 8.0);
        Icon::of_rank(rank).paint(painter, middle, 14.0, rank_color(rank), BLACK);
        let at = Pos2::new(left + 20.0, under);
        let text = format!("{count} {}", rank_name(lang, rank, &foes));
        left = painter
            .text(at, Align2::LEFT_TOP, text, small(), BONE)
            .right()
            + 18.0;
    }
    if pointer.is_some_and(|pointer| place.contains(pointer)) {
        let end = raid.end.map(|end| end_name(lang, end));
        let end = end.unwrap_or(tr(lang, "Issue inconnue", "Unknown outcome"));
        response.on_hover_text_at_pointer(format!("{end}, {}", clock(raid.seconds)));
    } else if let Some((_, kill, at, foe)) = near.map(|i| &placed[i]) {
        let sheet = foe.gang.filter(|g| !g.foes.is_empty());
        let mut response = response.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(300.0);
            ui.label(theme::title(victim(lang, kill), 15.0));
            let about = [clock(*at), foe.title(lang, kill), kill.how.clone()];
            let about: Vec<_> = about.into_iter().filter(|t| !t.is_empty()).collect();
            ui.label(RichText::new(about.join(", ")).color(MUTED));
        });
        if let Some(gang) = sheet {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                shared.lock().open_foe(gang.foes);
                wake(ui.ctx());
            }
        }
    }
}

/// Ce que le jeu dit de l'élimination, sans « Tir dans la tête (…) » : l'icône le dit. Vrai pour un
/// tir à la tête.
fn means(how: &str) -> (bool, &str) {
    let (verb, rest) = how.split_once('(').unwrap_or((how, ""));
    let verb = verb.to_lowercase();
    let head = ["tête", "tete", "head"].iter().any(|w| verb.contains(w));
    let rest = rest.trim().trim_end_matches(')').trim();
    (head, if rest.is_empty() { how } else { rest })
}

/// Tableau des éliminations, comme celui du jeu. Un clic sur un boss, un garde ou un groupe ouvre sa
/// fiche.
pub fn kills(
    ui: &mut egui::Ui,
    shared: &Shared,
    data: &Dataset,
    tiles: &mut Tiles,
    lang: Lang,
    raid: &Raid,
) {
    const ROW: f32 = 30.0;
    let Some(kills) = raid.kills.as_ref().filter(|k| !k.is_empty()) else {
        return;
    };
    section(ui, Icon::Kills, tr(lang, "Éliminations", "Kills"));
    let count = raid.kill_count().unwrap_or(0);
    if count > kills.len() {
        let read = kills.len();
        let text = match lang {
            Lang::Fr => format!(
                "{read} lignes lues sur {count} : dérouler la liste dans le jeu pour les avoir toutes."
            ),
            Lang::En => {
                format!("{read} of {count} rows read: scroll the list in the game to get them all.")
            }
        };
        note(ui, &text);
    }
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let other = pointed(ui, "frise", raid);
    let mut under = None;
    for (i, (kill, foe)) in Foe::all(data, raid).into_iter().enumerate() {
        let size = Vec2::new(ui.available_width(), ROW);
        let sheet = foe.gang.filter(|g| !g.foes.is_empty());
        let sense = if sheet.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let painter = ui.painter();
        if response.hovered() {
            under = Some(i);
        }
        stripe(painter, rect, i, response.hovered() || other == Some(i));
        let ink_of_rank = rank_color(foe.rank);
        let bar = Rect::from_min_size(rect.min, Vec2::new(3.0, ROW));
        painter.rect_filled(bar, 0.0, ink_of_rank);
        let y = rect.center().y;
        let at = Pos2::new(rect.left() + 34.0, y);
        let number = if kill.number > 0 { kill.number } else { i + 1 };
        let font = theme::heavy(14.0);
        painter.text(at, Align2::RIGHT_CENTER, number, font, BONE);
        let time = seconds(&kill.time).map_or_else(|| kill.time.clone(), clock);
        let at = Pos2::new(rect.left() + 88.0, y);
        let font = egui::FontId::proportional(13.0);
        painter.text(at, Align2::RIGHT_CENTER, time, font, MUTED);
        let left = rect.left() + 104.0;
        let room = rect.right() - 10.0 - left;
        let (name, faction) = (room * 0.28, room * 0.335);
        let top = y - 9.0;
        let hidden = kill.name.is_empty();
        let color = if hidden { MUTED } else { BRIGHT };
        let text = victim(lang, kill);
        line(painter, Pos2::new(left, top), text, 14.0, color, name - 8.0);
        let mut at = Pos2::new(left + name, top + 0.5);
        const FACE: f32 = 24.0;
        let place = Pos2::new(at.x + FACE / 2.0, y);
        let place = Rect::from_center_size(place, Vec2::splat(FACE));
        face(painter, place, data, tiles, kill, foe);
        at.x += FACE + 8.0;
        let width = left + name + faction - 6.0 - at.x;
        let title = foe.title(lang, kill);
        line(painter, at, &title, 13.0, ink_of_rank, width);
        // La carte n'est répétée que si la partie en a traversé plusieurs.
        let place = if raid.maps.len() > 1 {
            kill.place.as_str()
        } else {
            ""
        };
        let (head, means) = means(&kill.how);
        let how = [means, place];
        let how: Vec<_> = how.into_iter().filter(|t| !t.is_empty()).collect();
        let (how, ink) = if how.is_empty() {
            let hidden = tr(
                lang,
                "Détails cachés par le jeu",
                "Details hidden by the game",
            );
            (hidden.to_owned(), theme::EDGE.gamma_multiply(1.6))
        } else {
            (how.join(", "), BONE)
        };
        // Le texte reste aligné d'une ligne à l'autre.
        const HEAD: f32 = 20.0;
        let at = Pos2::new(left + name + faction, y);
        if head {
            let middle = at + Vec2::new(HEAD / 2.0 - 3.0, 0.0);
            Icon::Skull.paint(painter, middle, 14.0, GOLD, BLACK);
        }
        let at = Pos2::new(at.x + HEAD, top + 0.5);
        line(painter, at, &how, 13.0, ink, room - name - faction - HEAD);
        let whole = [title.as_str(), kill.how.as_str()];
        let mut hint: Vec<_> = whole.into_iter().filter(|t| !t.is_empty()).collect();
        if sheet.is_some() {
            hint.push(tr(lang, "Ouvrir la fiche", "Open the sheet"));
        }
        if hint.is_empty() {
            continue;
        }
        let response = response.on_hover_text(hint.join("\n"));
        if let Some(gang) = sheet
            && response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            shared.lock().open_foe(gang.foes);
            wake(ui.ctx());
        }
    }
    point(ui, "tableau", raid, under);
}

/// Une ligne sur deux plus claire, pour suivre du regard.
fn stripe(painter: &egui::Painter, rect: Rect, i: usize, lit: bool) {
    let fill = match (lit, i % 2) {
        (true, _) => theme::RAISED,
        (_, 0) => Color32::from_black_alpha(120),
        _ => Color32::from_black_alpha(70),
    };
    painter.rect_filled(rect, 0.0, fill);
}

pub fn note(ui: &mut egui::Ui, text: &str) {
    let text = RichText::new(text).size(13.0).color(MUTED);
    ui.add(egui::Label::new(text).wrap());
}

/// Statistiques du jeu, en colonnes, un bandeau par groupe.
pub fn stats(ui: &mut egui::Ui, lang: Lang, raid: &Raid) {
    const GAP: f32 = 24.0;
    if raid.stats.is_empty() {
        return;
    }
    section(ui, Icon::Stats, tr(lang, "Statistiques", "Statistics"));
    ui.add_space(4.0);
    let width = ui.available_width();
    let most = raid.stats.len().min(3);
    let columns = ((width / 330.0) as usize).clamp(1, most);
    let side = (width - GAP * (columns - 1) as f32) / columns as f32;
    // Chaque groupe va dans la colonne la moins remplie.
    let mut sorted: Vec<(usize, Vec<&StatGroup>)> = vec![(0, Vec::new()); columns];
    for group in &raid.stats {
        if let Some((height, groups)) = sorted.iter_mut().min_by_key(|(height, _)| *height) {
            *height += group.stats.len() + 2;
            groups.push(group);
        }
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
        for (_, groups) in sorted {
            ui.vertical(|ui| {
                ui.set_width(side);
                for group in groups {
                    band(ui, &group.name);
                    for (i, (name, value)) in group.stats.iter().enumerate() {
                        stat(ui, i, name, value);
                    }
                    ui.add_space(16.0);
                }
            });
        }
    });
}

fn band(ui: &mut egui::Ui, name: &str) {
    let size = Vec2::new(ui.available_width(), 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, theme::CHOSEN);
    theme::fold(painter, rect, 7.0);
    // Titres du jeu, en français et en anglais.
    let icon = match name {
        "Combat" => Icon::Kills,
        "Fouille" | "Looting" => Icon::Loot,
        "Santé et condition physique" | "Health and physical condition" => Icon::Health,
        "Réputation" | "Standing" => Icon::Group,
        _ => Icon::Stats,
    };
    let middle = rect.left_center() + Vec2::new(17.0, 0.0);
    icon.paint(painter, middle, 14.0, GOLD, theme::CHOSEN);
    let at = rect.min + Vec2::new(32.0, 6.0);
    line(painter, at, name, 14.5, BRIGHT, rect.width() - 46.0);
}

fn stat(ui: &mut egui::Ui, i: usize, name: &str, value: &str) {
    let size = Vec2::new(ui.available_width(), 25.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    stripe(painter, rect, i, response.hovered());
    let at = rect.right_center() - Vec2::new(10.0, 0.0);
    let font = theme::heavy(14.0);
    let taken = painter.text(at, Align2::RIGHT_CENTER, value, font, BRIGHT);
    let at = rect.min + Vec2::new(10.0, 4.0);
    line(painter, at, name, 13.5, BONE, taken.left() - at.x - 10.0);
}

/// Rien n'a été lu : dire d'où viendrait le reste.
pub fn missing(ui: &mut egui::Ui, lang: Lang, raid: &Raid) {
    if raid.end.is_none() && raid.stats.is_empty() {
        let text = tr(
            lang,
            "Les écrans de fin affichés par le jeu complètent ce résumé : issue, éliminations et \
             statistiques.",
            "The end screens shown by the game complete this summary: outcome, kills and \
             statistics.",
        );
        note(ui, text);
    }
}

/// Ligne cochée dans le rapport.
pub fn ticked() -> Color32 {
    GREEN.gamma_multiply(0.16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(seconds("00:03:09"), Some(189));
        assert_eq!(seconds("00:0?:09"), None);
        assert_eq!(clock(189), "3:09");
        assert_eq!(clock(3725), "1:02:05");
    }

    #[test]
    fn close_kills_are_stacked() {
        // Deux d'affilée, une plus loin, puis trois au même moment.
        let spots = [10.0, 20.0, 60.0, 200.0, 201.0, 202.0].map(|x| (x, 26.0));
        let only = |right| floors(&spots, right).into_iter().map(|(floor, _)| floor);
        assert_eq!(only(900.0).collect::<Vec<_>>(), [0, 1, 0, 0, 1, 2]);
        // Cinq au même moment : la dernière glisse à droite, ou monte s'il n'y a plus de place.
        let spots = [(100.0, 26.0); 5];
        assert_eq!(floors(&spots, 900.0)[4], (0, 129.0));
        assert_eq!(floors(&spots, 120.0)[4], (4, 100.0));
        assert!(floors(&[], 900.0).is_empty());
    }

    #[test]
    fn means_of_a_kill() {
        let head = "Tir dans la tête (AK-12, 26m)";
        assert_eq!(means(head), (true, "AK-12, 26m"));
        assert_eq!(means("Headshot (AK-12, 26m)"), (true, "AK-12, 26m"));
        let body = "Tué (AK-12, tête, 9.2m)";
        assert_eq!(means(body), (false, "AK-12, tête, 9.2m"));
        assert_eq!(means("Tué"), (false, "Tué"));
        assert_eq!(means(""), (false, ""));
    }

    #[test]
    fn variants_share_the_photo() {
        assert_eq!(photo_url("night-factory"), photo_url("factory"));
        assert_ne!(photo_url("the-labyrinth"), photo_url("the-lab"));
        assert_eq!(photo_url("unknown"), None);
    }
}
