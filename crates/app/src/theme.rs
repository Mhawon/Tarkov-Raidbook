//! Apparence commune aux deux fenêtres, d'après les écrans du jeu : noir bleu-vert, texte couleur
//! os, police aux angles coupés, coin replié des touches et barre de chargement segmentée.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    Mesh, Pos2, Rect, RichText, Shape, Stroke, StrokeKind, TextStyle, Theme, Vec2, ecolor::Rgba,
};

use crate::quest_card::Mark;

/// Barre du bas et creux.
pub const BLACK: Color32 = Color32::from_rgb(3, 6, 7);
/// Fond des pages.
pub const GROUND: Color32 = Color32::from_rgb(10, 15, 16);
/// Colonnes et cadres posés sur le fond.
pub const PANEL: Color32 = Color32::from_rgb(15, 21, 22);
/// Ligne survolée ou bouton.
pub const RAISED: Color32 = Color32::from_rgb(26, 35, 37);
/// Ligne choisie.
pub const CHOSEN: Color32 = Color32::from_rgb(40, 52, 54);
pub const EDGE: Color32 = Color32::from_rgb(52, 64, 65);
/// Texte courant.
pub const BONE: Color32 = Color32::from_rgb(205, 203, 186);
/// Titres et valeurs importantes.
pub const BRIGHT: Color32 = Color32::from_rgb(243, 240, 224);
pub const MUTED: Color32 = Color32::from_rgb(139, 147, 142);
/// Liens et lieux : la couleur des pseudos dans le jeu.
pub const CYAN: Color32 = Color32::from_rgb(95, 196, 219);
pub const GOLD: Color32 = Color32::from_rgb(226, 182, 92);
pub const GREEN: Color32 = Color32::from_rgb(143, 190, 110);
pub const RED: Color32 = Color32::from_rgb(214, 98, 82);

/// Fond des cadres posés sur la carte.
pub fn glass() -> Color32 {
    Color32::from_rgba_unmultiplied(9, 14, 15, 228)
}

/// Cadre posé sur la carte.
pub fn glass_frame() -> Frame {
    Frame::new().fill(glass()).inner_margin(Margin::same(6))
}

/// Graisse des titres.
pub fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heavy".into()))
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(heavy(size)).color(BRIGHT)
}

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(Theme::Dark);
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (
            "medium",
            &include_bytes!("../../../assets/fonts/ChakraPetch-Medium.ttf")[..],
        ),
        (
            "semibold",
            &include_bytes!("../../../assets/fonts/ChakraPetch-SemiBold.ttf")[..],
        ),
        // La police d'egui n'a pas tous les symboles : extrait de DejaVu Sans, en repli.
        (
            "symbols",
            &include_bytes!("../../../assets/fonts/symbols.ttf")[..],
        ),
    ] {
        let data = Arc::new(FontData::from_static(bytes));
        fonts.font_data.insert(name.to_owned(), data);
    }
    let usual = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut heavy = usual.clone();
    usual.insert(0, "medium".to_owned());
    heavy.insert(0, "semibold".to_owned());
    fonts
        .families
        .insert(FontFamily::Name("heavy".into()), heavy);
    for family in fonts.families.values_mut() {
        family.push("symbols".to_owned());
    }
    ctx.set_fonts(fonts);
    ctx.style_mut_of(Theme::Dark, style);
}

fn style(style: &mut egui::Style) {
    style
        .text_styles
        .insert(TextStyle::Heading, self::heavy(20.0));
    style.spacing.button_padding = Vec2::new(10.0, 4.0);
    let visuals = &mut style.visuals;
    visuals.panel_fill = GROUND;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0, EDGE);
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.extreme_bg_color = BLACK;
    visuals.faint_bg_color = PANEL;
    visuals.hyperlink_color = CYAN;
    visuals.warn_fg_color = GOLD;
    visuals.error_fg_color = RED;
    visuals.selection.bg_fill = CHOSEN;
    visuals.selection.stroke = Stroke::new(1.0, BRIGHT);
    let widgets = &mut visuals.widgets;
    for (widget, fill, edge, text) in [
        (&mut widgets.noninteractive, PANEL, EDGE, BONE),
        (&mut widgets.inactive, RAISED, EDGE, BONE),
        (&mut widgets.hovered, CHOSEN, MUTED, BRIGHT),
        (&mut widgets.active, EDGE, BRIGHT, BRIGHT),
        (&mut widgets.open, CHOSEN, MUTED, BRIGHT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, edge);
        widget.fg_stroke = Stroke::new(1.0, text);
        widget.corner_radius = CornerRadius::ZERO;
        widget.expansion = 0.0;
    }
}

/// Coin replié, en bas à droite, comme sur les touches dessinées par le jeu : ce qui est choisi.
pub fn fold(painter: &egui::Painter, rect: Rect, size: f32) {
    let corner = rect.right_bottom();
    let points = vec![
        corner,
        corner - Vec2::new(size, 0.0),
        corner - Vec2::new(0.0, size),
    ];
    painter.add(Shape::convex_polygon(points, BONE, Stroke::NONE));
}

/// Barre de chargement du jeu : un segment par élément.
pub fn segments(painter: &egui::Painter, rect: Rect, parts: &[Mark]) {
    let edge = Stroke::new(1.0, MUTED);
    painter.rect(rect, 0.0, BLACK, edge, StrokeKind::Inside);
    let inside = rect.shrink(2.0);
    let width = inside.width() / parts.len().max(1) as f32;
    // Trop serrés, les segments se confondraient avec leurs séparations.
    let gap = if width > 5.0 { 1.0 } else { 0.0 };
    for (i, part) in parts.iter().enumerate() {
        let color = match part {
            Mark::Todo => RAISED,
            Mark::Waiting => GOLD,
            Mark::Done => BONE,
        };
        let left = inside.left() + width * i as f32;
        let min = Pos2::new(left, inside.top());
        let part = Rect::from_min_size(min, Vec2::new(width - gap, inside.height()));
        painter.rect_filled(part, 0.0, color);
    }
}

/// Dégradé vertical.
pub fn fade(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Lueur froide en haut de page, comme sur l'écran de chargement.
pub fn haze(painter: &egui::Painter, rect: Rect) {
    let area = Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height().min(260.0)));
    let glow = Color32::from(Rgba::from(CYAN) * 0.045 + Rgba::from(GROUND));
    fade(painter, area, glow, GROUND);
}

/// Partie d'une image qui remplit un cadre sans la déformer.
pub fn cover(image: Vec2, frame: Vec2) -> Rect {
    let scale = (frame.x / image.x).max(frame.y / image.y);
    let part = frame / (image * scale);
    Rect::from_center_size(Pos2::new(0.5, 0.5), part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_keeps_the_ratio() {
        let uv = cover(Vec2::new(200.0, 100.0), Vec2::new(50.0, 50.0));
        assert_eq!((uv.width(), uv.height()), (0.5, 1.0));
        let uv = cover(Vec2::new(100.0, 100.0), Vec2::new(300.0, 100.0));
        assert!((uv.height() - 1.0 / 3.0).abs() < 1e-6 && uv.width() == 1.0);
    }
}
