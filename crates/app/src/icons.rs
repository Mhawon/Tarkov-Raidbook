//! Petites icônes des fiches de partie : qui a été éliminé, et ce que compte chaque nombre. Dessinées
//! au trait, comme celles des sorties (`exit_marks.rs`) et des types de quêtes (`goals.rs`).

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use tmo_core::{End, Rank, Side};

use crate::theme::{self, BLACK};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Casque.
    Pmc,
    /// Cagoule.
    Scav,
    /// Lunette de visée.
    Sniper,
    /// Couronne.
    Boss,
    /// Bouclier.
    Guard,
    /// Étoile.
    Group,
    Unknown,
    /// Viseur.
    Kills,
    /// Crâne.
    Skull,
    /// Cible.
    Target,
    /// Distance.
    Range,
    /// Traces de pas.
    Steps,
    /// Chevrons.
    Level,
    Clock,
    /// Drapeau.
    Raids,
    /// Porte et flèche.
    Exit,
    /// Deux flèches opposées.
    Transit,
    /// Croix.
    Health,
    /// Sac.
    Loot,
    /// Barres.
    Stats,
    /// Coche.
    Done,
}

impl Icon {
    pub fn of_rank(rank: Rank) -> Self {
        match rank {
            Rank::Pmc => Self::Pmc,
            Rank::Scav => Self::Scav,
            Rank::Boss => Self::Boss,
            Rank::Guard => Self::Guard,
            Rank::Special => Self::Group,
            Rank::Unknown => Self::Unknown,
        }
    }

    pub fn of_side(side: Side) -> Self {
        match side {
            Side::Pmc => Self::Pmc,
            Side::Scav => Self::Scav,
        }
    }

    pub fn of_end(end: Option<End>) -> Self {
        match end {
            Some(End::Survived | End::Left) => Self::Exit,
            Some(End::RunThrough) => Self::Steps,
            Some(End::Killed) => Self::Skull,
            Some(End::Transit) => Self::Transit,
            Some(End::Missing) | None => Self::Unknown,
        }
    }

    /// Tient dans un carré de `size` de côté. `back` est la couleur du fond, pour les creux.
    pub fn paint(self, painter: &Painter, middle: Pos2, size: f32, color: Color32, back: Color32) {
        // Dessinées dans un carré de 14.
        let unit = size / 14.0;
        let stroke = Stroke::new((1.5 * unit).max(1.1), color);
        let at = |(x, y): (f32, f32)| middle + Vec2::new(x, y) * unit;
        let points = |all: &[(f32, f32)]| all.iter().copied().map(at).collect::<Vec<_>>();
        let line = |all: &[(f32, f32)]| {
            painter.add(Shape::line(points(all), stroke));
        };
        // Convexe seulement : egui remplit mal les autres.
        let fill = |all: &[(f32, f32)], color| {
            painter.add(Shape::convex_polygon(points(all), color, Stroke::NONE));
        };
        let dot = |x: f32, y: f32, radius: f32, color| {
            painter.circle_filled(at((x, y)), radius * unit, color);
        };
        let circle = |x: f32, y: f32, radius: f32| {
            painter.circle_stroke(at((x, y)), radius * unit, stroke);
        };
        let block = |from, to, color| {
            painter.rect_filled(Rect::from_min_max(at(from), at(to)), 0.0, color);
        };
        match self {
            Self::Pmc => {
                let dome = [
                    (-6.0, 0.5),
                    (-5.6, -2.6),
                    (-3.6, -5.4),
                    (0.0, -6.6),
                    (3.6, -5.4),
                    (5.6, -2.6),
                    (6.0, 0.5),
                ];
                fill(&dome, color);
                block((-1.3, -4.6), (1.3, -1.8), back);
                // Écouteurs et jugulaire.
                block((-6.8, 0.2), (-4.2, 3.6), color);
                block((4.2, 0.2), (6.8, 3.6), color);
                line(&[(-5.0, 3.0), (-2.4, 6.2), (2.4, 6.2), (5.0, 3.0)]);
            }
            Self::Scav => {
                dot(0.0, -1.2, 5.6, color);
                fill(&[(-5.6, -1.2), (5.6, -1.2), (4.2, 7.0), (-4.2, 7.0)], color);
                // La fente des yeux.
                let slit = Rect::from_min_max(at((-4.0, -2.8)), at((4.0, 0.4)));
                painter.rect_filled(slit, 1.5 * unit, back);
                dot(-1.9, -1.2, 0.9, color);
                dot(1.9, -1.2, 0.9, color);
            }
            Self::Sniper => {
                circle(0.0, 0.0, 5.8);
                let thin = Stroke::new(stroke.width * 0.7, color);
                painter.line_segment([at((-5.8, 0.0)), at((5.8, 0.0))], thin);
                painter.line_segment([at((0.0, -5.8)), at((0.0, 5.8))], thin);
                dot(0.0, 0.0, 1.5, color);
            }
            Self::Boss => {
                fill(&[(-6.5, -4.0), (-1.0, 3.0), (-5.0, 3.0)], color);
                fill(&[(6.5, -4.0), (5.0, 3.0), (1.0, 3.0)], color);
                fill(&[(0.0, -6.0), (4.0, 3.0), (-4.0, 3.0)], color);
                block((-5.0, 2.8), (5.0, 6.0), color);
                for (x, y) in [(-6.3, -4.4), (0.0, -6.0), (6.3, -4.4)] {
                    dot(x, y, 1.1, color);
                }
            }
            Self::Guard => {
                let edge = [
                    (0.0, -6.8),
                    (5.6, -4.6),
                    (5.2, 1.6),
                    (3.0, 4.8),
                    (0.0, 6.9),
                    (-3.0, 4.8),
                    (-5.2, 1.6),
                    (-5.6, -4.6),
                ];
                fill(&edge, color);
                fill(&[(0.0, -4.4), (0.0, 4.2), (-3.2, 1.2), (-3.5, -3.1)], back);
            }
            Self::Group => {
                let point = |i: usize, far: f32| {
                    let angle = i as f32 * std::f32::consts::PI / 5.0;
                    (angle.sin() * far, -angle.cos() * far)
                };
                for i in (0..10).step_by(2) {
                    let (before, after) = (point(i + 9, 2.9), point(i + 1, 2.9));
                    fill(&[(0.0, 0.0), before, point(i, 7.0), after], color);
                }
            }
            Self::Unknown => {
                let font = theme::heavy(size);
                painter.text(middle, Align2::CENTER_CENTER, "?", font, color);
            }
            Self::Kills => {
                circle(0.0, 0.0, 4.4);
                for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    line(&[(x * 2.0, y * 2.0), (x * 7.0, y * 7.0)]);
                }
            }
            Self::Skull => {
                dot(0.0, -1.4, 5.4, color);
                block((-2.9, 2.5), (2.9, 6.4), color);
                dot(-2.2, -0.9, 1.6, back);
                dot(2.2, -0.9, 1.6, back);
                fill(&[(0.0, 1.1), (0.9, 2.7), (-0.9, 2.7)], back);
                for x in [-1.0, 1.0] {
                    block((x - 0.4, 4.4), (x + 0.4, 6.4), back);
                }
            }
            Self::Target => {
                circle(0.0, 0.0, 6.0);
                circle(0.0, 0.0, 3.2);
                dot(0.0, 0.0, 1.2, color);
            }
            Self::Range => {
                line(&[(-6.5, -4.5), (-6.5, 4.5)]);
                line(&[(6.5, -4.5), (6.5, 4.5)]);
                line(&[(-4.5, 0.0), (4.5, 0.0)]);
                line(&[(-2.0, -2.5), (-4.5, 0.0), (-2.0, 2.5)]);
                line(&[(2.0, -2.5), (4.5, 0.0), (2.0, 2.5)]);
            }
            Self::Steps => {
                for (x, y) in [(-3.2, 2.0), (3.2, -2.0)] {
                    let sole = Vec2::new(2.1, 3.0) * unit;
                    painter.add(Shape::ellipse_filled(at((x, y - 1.6)), sole, color));
                    dot(x, y + 3.6, 1.6, color);
                }
            }
            Self::Level => {
                for y in [-3.5, 0.5, 4.5] {
                    line(&[(-5.0, y + 1.5), (0.0, y - 2.5), (5.0, y + 1.5)]);
                }
            }
            Self::Clock => {
                circle(0.0, 0.0, 6.0);
                line(&[(0.0, -3.6), (0.0, 0.0), (2.8, 1.8)]);
            }
            Self::Raids => {
                line(&[(-4.5, -6.5), (-4.5, 6.8)]);
                fill(&[(-4.5, -6.5), (5.5, -3.2), (-4.5, 0.5)], color);
            }
            Self::Exit => {
                line(&[(-0.5, -6.0), (-6.0, -6.0), (-6.0, 6.0), (-0.5, 6.0)]);
                line(&[(-2.5, 0.0), (6.0, 0.0)]);
                line(&[(2.8, -3.4), (6.2, 0.0), (2.8, 3.4)]);
            }
            Self::Transit => {
                line(&[(-6.0, -2.6), (6.0, -2.6), (2.6, -6.0)]);
                line(&[(6.0, 2.6), (-6.0, 2.6), (-2.6, 6.0)]);
            }
            Self::Health => {
                block((-2.1, -6.0), (2.1, 6.0), color);
                block((-6.0, -2.1), (6.0, 2.1), color);
            }
            Self::Loot => {
                let bag = Rect::from_min_max(at((-6.0, -2.5)), at((6.0, 6.3)));
                painter.rect_stroke(bag, 1.0, stroke, StrokeKind::Middle);
                line(&[(-3.0, -2.5), (-3.0, -6.0), (3.0, -6.0), (3.0, -2.5)]);
                line(&[(-2.2, 1.4), (2.2, 1.4)]);
            }
            Self::Stats => {
                block((-6.0, 0.5), (-2.8, 6.0), color);
                block((-1.6, -6.0), (1.6, 6.0), color);
                block((2.8, -2.6), (6.0, 6.0), color);
            }
            Self::Done => {
                let edge = [(-6.0, -6.0), (6.0, -6.0), (6.0, 6.0), (-6.0, 6.0)];
                painter.add(Shape::closed_line(points(&edge), stroke));
                line(&[(-3.2, 0.2), (-0.8, 2.8), (3.5, -2.8)]);
            }
        }
    }

    /// Case d'inventaire bordée de `color`, l'icône au milieu.
    pub fn framed(self, painter: &Painter, rect: Rect, color: Color32) {
        painter.rect_filled(rect, 0.0, BLACK);
        let size = rect.width() * 0.62;
        self.paint(painter, rect.center(), size, color, BLACK);
        let edge = Stroke::new(1.5, color);
        painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
    }
}
