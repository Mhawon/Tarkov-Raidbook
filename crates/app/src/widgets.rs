//! Commandes communes aux deux fenêtres : cases, choix, réglettes et touches, dans le style des
//! écrans du jeu. Aucune page ne doit utiliser à la place celles d'egui.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, Color32, FontId, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextStyle, Vec2,
};

use crate::theme::{self, BLACK, BONE, BRIGHT, CHOSEN, EDGE, MUTED, RAISED};

/// Hauteur commune, plus basse sur la carte où les textes sont plus petits.
fn height(ui: &egui::Ui) -> f32 {
    (ui.text_style_height(&TextStyle::Button) + 9.0).round()
}

fn font(ui: &egui::Ui) -> FontId {
    TextStyle::Button.resolve(ui.style())
}

fn hand(response: Response) -> Response {
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fond, bord et texte selon l'état.
pub fn look(on: bool, hovered: bool, enabled: bool) -> (Color32, Color32, Color32) {
    match (on, hovered) {
        _ if !enabled => (BLACK, RAISED, EDGE),
        (true, _) => (CHOSEN, MUTED, BRIGHT),
        (false, true) => (RAISED, MUTED, BRIGHT),
        (false, false) => (BLACK, EDGE, MUTED),
    }
}

/// Case à cocher du jeu : carré noir, coche claire. Le texte est cliquable aussi.
pub fn check(ui: &mut egui::Ui, on: &mut bool, text: &str) -> Response {
    let side = (height(ui) - 6.0).min(20.0);
    let gap = if text.is_empty() { 0.0 } else { 8.0 };
    let room = (ui.available_width() - side - gap).max(20.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font(ui), Color32::PLACEHOLDER, room);
    let size = Vec2::new(side + gap + galley.size().x, galley.size().y.max(side));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let place = Rect::from_min_size(rect.min, Vec2::splat(side));
    paint_check(ui.painter(), place, *on, response.hovered());
    let color = if *on || response.hovered() {
        BRIGHT
    } else {
        BONE
    };
    let first = galley.rows.first().map_or(side, |row| row.height());
    let at = rect.min + Vec2::new(side + gap, ((side - first) / 2.0).max(0.0));
    ui.painter().galley(at, galley, color);
    hand(response)
}

pub fn paint_check(painter: &egui::Painter, rect: Rect, on: bool, hovered: bool) {
    let edge = if hovered { BRIGHT } else { MUTED };
    painter.rect(rect, 0.0, BLACK, Stroke::new(1.0, edge), StrokeKind::Inside);
    if on {
        let at = |x: f32, y: f32| rect.center() + Vec2::new(x, y) * rect.width();
        let tick = vec![at(-0.25, 0.0), at(-0.06, 0.2), at(0.27, -0.2)];
        painter.add(Shape::line(tick, Stroke::new(2.2, BRIGHT)));
    }
}

/// Une seule valeur parmi quelques-unes, en cases jointes ; le coin replié marque la choisie.
pub fn choice<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let before = value.clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = -1.0;
        for i in order(ui, options.len()) {
            let (option, text) = &options[i];
            if cell(ui, text, value == option).clicked() {
                *value = option.clone();
            }
        }
    });
    *value != before
}

/// Dans une ligne remplie depuis la droite, le dernier élément se pose en premier.
fn order(ui: &egui::Ui, count: usize) -> Vec<usize> {
    if ui.layout().prefer_right_to_left() {
        (0..count).rev().collect()
    } else {
        (0..count).collect()
    }
}

/// Case d'un choix.
pub fn cell(ui: &mut egui::Ui, text: &str, on: bool) -> Response {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text.to_owned(), font(ui), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 22.0, height(ui));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, edge, color) = look(on, response.hovered(), ui.is_enabled());
    let painter = ui.painter();
    painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    if on {
        theme::fold(painter, rect, 7.0);
    }
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    hand(response)
}

fn field_width(ui: &egui::Ui, most: u32) -> f32 {
    let digits = most.min(9_999_999).to_string().len().max(2);
    // Le champ d'egui n'est jamais plus étroit.
    let least = ui.spacing().interact_size.x;
    (digits as f32 * 8.0 + 16.0).min(78.0).max(least)
}

/// Place que prendra `stepper`.
pub fn stepper_size(ui: &egui::Ui, most: u32) -> Vec2 {
    let height = height(ui);
    Vec2::new(field_width(ui, most) + height * 2.0 - 2.0, height)
}

/// « − valeur + », d'un seul bloc. La valeur se saisit aussi au clavier.
pub fn stepper(ui: &mut egui::Ui, value: u32, range: RangeInclusive<u32>) -> Option<u32> {
    let mut new = value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = -1.0;
        let height = height(ui);
        let width = field_width(ui, *range.end());
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = BLACK;
        widgets.hovered.weak_bg_fill = BLACK;
        for part in order(ui, 3) {
            if part == 1 {
                let field = egui::DragValue::new(&mut new)
                    .range(range.clone())
                    .speed(0.1);
                ui.add_sized(Vec2::new(width, height), field);
                continue;
            }
            let more = part == 2;
            let end = if more { range.end() } else { range.start() };
            if step(ui, height, more, value != *end).clicked() {
                new = if more {
                    value.saturating_add(1)
                } else {
                    value.saturating_sub(1)
                };
            }
        }
    });
    let new = new.clamp(*range.start(), *range.end());
    (new != value).then_some(new)
}

fn step(ui: &mut egui::Ui, height: f32, more: bool, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(height), sense);
    let live = enabled && ui.is_enabled();
    let hovered = response.hovered() && live;
    let (fill, edge, color) = match (live, hovered) {
        (false, _) => (BLACK, EDGE, EDGE),
        (_, true) => (CHOSEN, MUTED, BRIGHT),
        _ => (RAISED, EDGE, BONE),
    };
    let painter = ui.painter();
    painter.rect(rect, 0.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let stroke = Stroke::new(1.6, color);
    let (x, y) = (rect.center().x, rect.center().y);
    painter.hline(x - 4.5..=x + 4.5, y, stroke);
    if more {
        painter.vline(x, y - 4.5..=y + 4.5, stroke);
    }
    if live { hand(response) } else { response }
}

/// Réglette graduée, avec sa valeur à droite.
pub fn slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    width: f32,
    show: impl Fn(f32) -> String,
) -> Response {
    ui.horizontal(|ui| {
        let size = Vec2::new(width, height(ui));
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let (start, end) = (*range.start(), *range.end());
        if let Some(pointer) = response.interact_pointer_pos() {
            let share = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            // Par centièmes : la valeur affichée est la vraie.
            *value = ((start + share * (end - start)) * 100.0).round() / 100.0;
            response.mark_changed();
        }
        let share = ((*value - start) / (end - start)).clamp(0.0, 1.0);
        let live = response.hovered() || response.dragged();
        let painter = ui.painter();
        let bar = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 8.0));
        let edge = Stroke::new(1.0, if live { MUTED } else { EDGE });
        painter.rect(bar, 0.0, BLACK, edge, StrokeKind::Inside);
        let x = bar.left() + bar.width() * share;
        let full = bar.shrink(2.0).with_max_x(x.max(bar.left() + 2.0));
        painter.rect_filled(full, 0.0, MUTED);
        let handle = Rect::from_center_size(Pos2::new(x, bar.center().y), Vec2::new(6.0, 16.0));
        painter.rect_filled(handle, 0.0, if live { BRIGHT } else { BONE });
        ui.label(RichText::new(show(*value)).color(BRIGHT));
        hand(response)
    })
    .inner
}

/// Touche dessinée comme dans les écrans d'aide du jeu.
pub fn key(ui: &mut egui::Ui, text: &str, listening: bool, sense: Sense) -> Response {
    let color = if listening { theme::GOLD } else { BRIGHT };
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text.to_owned(), theme::heavy(14.0), color);
    let size = Vec2::new((galley.size().x + 22.0).max(34.0), 32.0);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if response.hovered() && sense.senses_click() {
        CHOSEN
    } else {
        BLACK
    };
    let painter = ui.painter();
    painter.rect(rect, 3.0, fill, Stroke::new(1.5, color), StrokeKind::Inside);
    theme::fold(painter, rect.shrink(2.0), 8.0);
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    if sense.senses_click() {
        hand(response)
    } else {
        response
    }
}

/// Action principale d'une page : la seule à être claire.
pub fn primary(text: &str) -> egui::Button<'static> {
    let text = RichText::new(text).font(theme::heavy(14.0)).color(BLACK);
    egui::Button::new(text).fill(BONE)
}

/// Cadenas fermé : aucune de nos polices n'a ce symbole.
pub fn paint_padlock(painter: &egui::Painter, middle: Pos2, color: Color32) {
    let body = Rect::from_center_size(middle + Vec2::new(0.0, 2.5), Vec2::new(9.0, 7.0));
    let handle = [
        body.left_top() + Vec2::new(2.0, 0.0),
        middle + Vec2::new(-2.5, -4.0),
        middle + Vec2::new(-1.0, -5.5),
        middle + Vec2::new(1.0, -5.5),
        middle + Vec2::new(2.5, -4.0),
        body.right_top() + Vec2::new(-2.0, 0.0),
    ];
    painter.add(Shape::line(handle.to_vec(), Stroke::new(1.5, color)));
    painter.rect_filled(body, 1.0, color);
}

/// Petite croix qui ferme ou retire.
pub fn cross(ui: &mut egui::Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let color = if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, CHOSEN);
        BRIGHT
    } else {
        MUTED
    };
    for side in [-1.0, 1.0] {
        let end = Vec2::new(4.0, 4.0 * side);
        let line = [rect.center() - end, rect.center() + end];
        ui.painter().line_segment(line, Stroke::new(1.6, color));
    }
    hand(response)
}

/// « < », à gauche d'un titre : revenir à ce qui était affiché avant.
pub fn back(ui: &mut egui::Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let (fill, color) = if response.hovered() {
        (CHOSEN, BRIGHT)
    } else {
        (BLACK, BONE)
    };
    let edge = Stroke::new(1.0, EDGE);
    ui.painter().rect(rect, 0.0, fill, edge, StrokeKind::Inside);
    let points = [(2.5, -5.0), (-2.5, 0.0), (2.5, 5.0)];
    let points = points.map(|(x, y)| rect.center() + Vec2::new(x, y));
    let line = Shape::line(points.to_vec(), Stroke::new(1.8, color));
    ui.painter().add(line);
    hand(response)
}

/// Image dans un disque bordé, avec un fond si elle n'est pas encore là.
pub fn disc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    texture: Option<egui::TextureId>,
    edge: Stroke,
    tint: Color32,
) {
    painter.circle_filled(
        center,
        radius,
        BLACK.gamma_multiply(tint.a() as f32 / 255.0),
    );
    if let Some(texture) = texture {
        const SIDES: u32 = 40;
        let mut mesh = egui::Mesh::with_texture(texture);
        let mut add = |offset: Vec2| {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: center + offset * radius,
                uv: Pos2::new(0.5, 0.5) + offset * 0.5,
                color: tint,
            });
        };
        add(Vec2::ZERO);
        for i in 0..SIDES {
            add(Vec2::angled(
                i as f32 / SIDES as f32 * std::f32::consts::TAU,
            ));
        }
        for i in 0..SIDES {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SIDES);
        }
        painter.add(Shape::mesh(mesh));
    }
    painter.circle_stroke(center, radius, edge);
}

/// Petite étiquette pleine, centrée sur un point.
pub fn tag(painter: &egui::Painter, at: Pos2, text: &str, size: f32, fill: Color32, ink: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::heavy(size), ink);
    let rect = Rect::from_center_size(at, galley.size() + Vec2::new(7.0, 0.0));
    painter.rect_filled(rect, 0.0, fill);
    painter.galley(rect.min + Vec2::new(3.5, 0.0), galley, ink);
}

/// Niveau d'un marchand, en chiffres romains comme dans le jeu.
pub fn roman(level: u32) -> &'static str {
    ["", "I", "II", "III", "IV", "V"][level.min(5) as usize]
}
