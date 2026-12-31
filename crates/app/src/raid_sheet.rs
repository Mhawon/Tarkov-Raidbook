//! Fiche d'une partie, commune au rapport et à l'historique, d'après les écrans de fin du jeu :
//! photo de la carte, plaque de l'issue, frise des éliminations, tableau et statistiques.

use eframe::egui::{
    self, Align2, Color32, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use tmo_core::{Dataset, End, Gang, Kill, Lang, Raid, Rank, Side, StatGroup};

use crate::dashboard::line;
use crate::dossier::{portrait, section};
use crate::overlay::wake;
use crate::raids::{end_color, end_name, grouped, maps};
use crate::state::Shared;
use crate::text::tr;
use crate::theme::{self, BLACK, BONE, BRIGHT, CYAN, EDGE, GOLD, GREEN, MUTED, RED, VIOLET};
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

/// Un nombre et ce qu'il compte.
pub type Number<'a> = (String, &'a str, Color32);

/// Grands nombres côte à côte, séparés par un filet.
pub fn numbers(ui: &mut egui::Ui, all: &[Number]) {
    const HEIGHT: f32 = 50.0;
    const GAP: f32 = 22.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 8.0);
        for (i, (value, name, color)) in all.iter().enumerate() {
            let painter = ui.painter();
            let small = egui::FontId::proportional(12.5);
            let value = painter.layout_no_wrap(value.clone(), theme::heavy(25.0), *color);
            let name = painter.layout_no_wrap((*name).to_owned(), small, MUTED);
            let width = value.size().x.max(name.size().x) + 2.0 * GAP;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::hover());
            let painter = ui.painter();
            // Le premier s'aligne sur le bord de la page.
            let left = rect.left() + if i == 0 { 0.0 } else { GAP };
            if i > 0 {
                let y = rect.shrink2(Vec2::new(0.0, 7.0)).y_range();
                painter.vline(rect.left(), y, Stroke::new(1.0, EDGE));
            }
            painter.galley(Pos2::new(left, rect.top()), value, *color);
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
        all.push((kills.to_string(), tr(lang, "Éliminations", "Kills")));
    }
    if let Some(heads) = raid.stat("Tirs dans la tête") {
        all.push((heads.to_owned(), tr(lang, "Tirs dans la tête", "Headshots")));
    }
    let accuracy = raid.stat("Précision globale").map(str::parse::<f32>);
    if let Some(Ok(accuracy)) = accuracy {
        // Un point perdu à la lecture donnerait « 5200 % ».
        if accuracy <= 1.0 {
            let text = format!("{:.0}\u{a0}%", accuracy * 100.0);
            all.push((text, tr(lang, "Précision", "Accuracy")));
        }
    }
    if let Some(Ok(far)) = raid
        .stat("Plus longue distance de tir")
        .map(str::parse::<f32>)
    {
        let name = tr(lang, "Tir le plus long", "Longest shot");
        all.push((format!("{far:.0}\u{a0}m"), name));
    }
    if let Some(far) = raid.stat("Km parcourus") {
        let name = tr(lang, "Parcourus", "Traveled");
        all.push((decimal(format!("{far}\u{a0}km")), name));
    }
    if let Some(exp) = raid.exp {
        all.push((grouped(exp), tr(lang, "Expérience", "Experience")));
    }
    let all = all.into_iter();
    all.map(|(value, name)| (value, name, BRIGHT)).collect()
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
    let font = theme::heavy(22.0);
    let time = clock(raid.seconds);
    let time = painter.text(at, Align2::LEFT_CENTER, time, font, BRIGHT);
    let side = match raid.side {
        Some(Side::Pmc) => "PMC",
        Some(Side::Scav) => "Scav",
        None => "",
    };
    // Le rapport a un choix à la place, dans le coin.
    if title.is_none() {
        let at = Pos2::new(time.right() + 16.0, at.y);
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

/// Du début à la fin de la partie : un trait par élimination, à sa minute.
pub fn timeline(ui: &mut egui::Ui, lang: Lang, data: &Dataset, raid: &Raid) {
    let kills = Foe::all(data, raid).into_iter();
    let placed = kills.filter_map(|(k, foe)| Some((k, seconds(&k.time)?, foe)));
    let placed: Vec<_> = placed.filter(|(_, at, _)| *at <= raid.seconds).collect();
    if placed.is_empty() || raid.seconds == 0 {
        return;
    }
    let size = Vec2::new(ui.available_width(), 58.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let bar = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 14.0),
        Pos2::new(rect.right(), rect.top() + 26.0),
    );
    let edge = Stroke::new(1.0, MUTED);
    painter.rect(bar, 0.0, BLACK, edge, StrokeKind::Inside);
    let x = |at: u64| {
        let part = at as f32 / raid.seconds as f32;
        egui::lerp(bar.left() + 3.0..=bar.right() - 3.0, part)
    };
    // Un repère toutes les cinq minutes, pour situer.
    for minute in (5..raid.seconds / 60 + 1).step_by(5) {
        let y = bar.bottom() - 5.0..=bar.bottom() - 1.0;
        painter.vline(x(minute * 60), y, Stroke::new(1.0, EDGE));
    }
    let pointer = response.hover_pos();
    let near = pointer.and_then(|pointer| {
        let far = |at: u64| (x(at) - pointer.x).abs();
        let all = placed.iter().filter(|(_, at, _)| far(*at) < 8.0);
        all.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
    });
    for (kill, at, foe) in &placed {
        let lit = near.is_some_and(|(k, ..)| std::ptr::eq(*k, *kill));
        let (width, up) = if lit { (5.0, 10.0) } else { (3.0, 6.0) };
        let middle = Pos2::new(x(*at), bar.center().y - up / 2.0);
        let mark = Rect::from_center_size(middle, Vec2::new(width, bar.height() + up));
        painter.rect_filled(mark, 0.0, rank_color(foe.rank));
    }
    let small = || egui::FontId::proportional(12.5);
    let under = bar.bottom() + 7.0;
    let mut left = rect.left();
    for rank in RANKS {
        let foes = placed.iter().map(|(.., foe)| *foe);
        let foes: Vec<_> = foes.filter(|foe| foe.rank == rank).collect();
        let count = foes.len();
        if count == 0 {
            continue;
        }
        let square = Rect::from_min_size(Pos2::new(left, under + 4.0), Vec2::splat(8.0));
        painter.rect_filled(square, 0.0, rank_color(rank));
        let at = Pos2::new(left + 14.0, under);
        let text = format!("{count} {}", rank_name(lang, rank, &foes));
        left = painter
            .text(at, Align2::LEFT_TOP, text, small(), MUTED)
            .right()
            + 18.0;
    }
    let at = Pos2::new(rect.right(), under);
    painter.text(at, Align2::RIGHT_TOP, clock(raid.seconds), small(), MUTED);
    if let Some((kill, at, foe)) = near {
        response.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(300.0);
            ui.label(theme::title(victim(lang, kill), 15.0));
            let about = [clock(*at), foe.title(lang, kill), kill.how.clone()];
            let about: Vec<_> = about.into_iter().filter(|t| !t.is_empty()).collect();
            ui.label(RichText::new(about.join(", ")).color(MUTED));
        });
    }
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
    section(ui, tr(lang, "Éliminations", "Kills"));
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
        stripe(painter, rect, i, response.hovered());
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
        if let Some(url) = foe.gang.and_then(|g| g.portrait(&data.game.maps)) {
            const FACE: f32 = 24.0;
            let place = Pos2::new(at.x + FACE / 2.0, y);
            let place = Rect::from_center_size(place, Vec2::splat(FACE));
            portrait(painter, place, |painter, rect| {
                if let Image::Ready(texture, _) = tiles.image(url) {
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                    painter.image(texture, rect, uv, Color32::WHITE);
                }
            });
            at.x += FACE + 7.0;
        }
        let width = left + name + faction - 6.0 - at.x;
        let title = foe.title(lang, kill);
        line(painter, at, &title, 13.0, ink_of_rank, width);
        // La carte n'est répétée que si la partie en a traversé plusieurs.
        let place = if raid.maps.len() > 1 {
            kill.place.as_str()
        } else {
            ""
        };
        let how = [kill.how.as_str(), place];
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
        let at = Pos2::new(left + name + faction, top + 0.5);
        line(painter, at, &how, 13.0, ink, room - name - faction);
        if let Some(gang) = sheet {
            let hint = tr(lang, "Ouvrir la fiche", "Open the sheet");
            let hint = if title.is_empty() || gang.rank == Rank::Boss {
                hint.to_owned()
            } else {
                format!("{title}\n{hint}")
            };
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.on_hover_text(hint).clicked() {
                shared.lock().open_foe(gang.foes);
                wake(ui.ctx());
            }
        }
    }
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
    section(ui, tr(lang, "Statistiques", "Statistics"));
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
    let at = rect.min + Vec2::new(10.0, 6.0);
    line(painter, at, name, 14.5, BRIGHT, rect.width() - 24.0);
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
    fn variants_share_the_photo() {
        assert_eq!(photo_url("night-factory"), photo_url("factory"));
        assert_ne!(photo_url("the-labyrinth"), photo_url("the-lab"));
        assert_eq!(photo_url("unknown"), None);
    }
}
