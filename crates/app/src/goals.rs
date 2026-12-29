//! Types de quêtes, d'après leurs étapes. Une quête a souvent plusieurs sortes d'étapes : elle est
//! alors dans chacun de ces types.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use tmo_core::{Lang, Quest};

use crate::text::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    Kill,
    Collect,
    Place,
    Explore,
    Build,
    Other,
}

impl Goal {
    pub const ALL: [Self; 6] = [
        Self::Kill,
        Self::Collect,
        Self::Place,
        Self::Explore,
        Self::Build,
        Self::Other,
    ];

    /// Type d'une étape, d'après son nom dans les données.
    fn of(kind: &str) -> Self {
        match kind {
            "shoot" => Self::Kill,
            "findItem" | "giveItem" | "findQuestItem" | "giveQuestItem" | "sellItem" => {
                Self::Collect
            }
            "plantItem" | "plantQuestItem" | "mark" => Self::Place,
            "visit" | "extract" | "useItem" => Self::Explore,
            "buildWeapon" => Self::Build,
            _ => Self::Other,
        }
    }

    /// « Autres » : seulement les quêtes qui n'ont aucun autre type.
    pub fn holds(self, quest: &Quest) -> bool {
        let mut kinds = quest.objectives.iter().map(|o| Self::of(&o.kind));
        match self {
            Self::Other => kinds.all(|kind| kind == Self::Other),
            _ => kinds.any(|kind| kind == self),
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Kill => tr(lang, "Éliminer", "Kill"),
            Self::Collect => tr(lang, "Récolter", "Collect"),
            Self::Place => tr(lang, "Poser", "Place"),
            Self::Explore => tr(lang, "Explorer", "Explore"),
            Self::Build => tr(lang, "Armes", "Guns"),
            Self::Other => tr(lang, "Autres", "Other"),
        }
    }

    pub fn hint(self, lang: Lang) -> &'static str {
        match self {
            Self::Kill => tr(lang, "Éliminer des cibles", "Kill targets"),
            Self::Collect => tr(
                lang,
                "Trouver, remettre ou vendre des objets",
                "Find, hand in or sell items",
            ),
            Self::Place => tr(
                lang,
                "Cacher un objet ou poser une balise",
                "Stash an item or place a marker",
            ),
            Self::Explore => tr(
                lang,
                "Repérer un lieu, y utiliser un objet ou s'en extraire",
                "Scout a place, use an item there or extract",
            ),
            Self::Build => tr(lang, "Assembler une arme", "Build a gun"),
            Self::Other => tr(
                lang,
                "Compétence, niveau, réputation…",
                "Skill, level, reputation…",
            ),
        }
    }

    /// Viseur, sac, objet posé, œil, clé plate ou points.
    pub fn paint(self, painter: &Painter, middle: Pos2, color: Color32) {
        let stroke = Stroke::new(1.5, color);
        let at = |x: f32, y: f32| middle + Vec2::new(x, y);
        let line = |points: &[(f32, f32)]| {
            let points = points.iter().map(|(x, y)| at(*x, *y)).collect();
            painter.add(Shape::line(points, stroke));
        };
        match self {
            Self::Kill => {
                painter.circle_stroke(middle, 4.2, stroke);
                for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    line(&[(x * 2.0, y * 2.0), (x * 7.0, y * 7.0)]);
                }
            }
            Self::Collect => {
                let bag = Rect::from_min_max(at(-6.0, -2.0), at(6.0, 6.0));
                painter.rect_stroke(bag, 1.0, stroke, StrokeKind::Middle);
                line(&[(-3.0, -2.0), (-3.0, -6.0), (3.0, -6.0), (3.0, -2.0)]);
                line(&[(-2.0, 1.5), (2.0, 1.5)]);
            }
            Self::Place => {
                line(&[(0.0, -7.0), (0.0, 1.5)]);
                line(&[(-3.2, -1.6), (0.0, 1.8), (3.2, -1.6)]);
                line(&[(-6.0, 1.5), (-6.0, 6.0), (6.0, 6.0), (6.0, 1.5)]);
            }
            Self::Explore => {
                line(&[
                    (-7.0, 0.0),
                    (-3.5, -3.6),
                    (0.0, -4.6),
                    (3.5, -3.6),
                    (7.0, 0.0),
                ]);
                line(&[(-7.0, 0.0), (-3.5, 3.6), (0.0, 4.6), (3.5, 3.6), (7.0, 0.0)]);
                painter.circle_filled(middle, 2.0, color);
            }
            Self::Build => {
                line(&[(-6.0, 6.0), (2.0, -2.0)]);
                line(&[(6.0, -3.5), (3.5, -1.0), (1.0, -3.5), (3.5, -6.0)]);
            }
            Self::Other => {
                for x in [-5.0, 0.0, 5.0] {
                    painter.circle_filled(at(x, 0.0), 1.5, color);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_kind_has_its_type() {
        for (kind, goal) in [
            ("shoot", Goal::Kill),
            ("giveQuestItem", Goal::Collect),
            ("mark", Goal::Place),
            ("plantItem", Goal::Place),
            ("extract", Goal::Explore),
            ("buildWeapon", Goal::Build),
            ("traderLevel", Goal::Other),
        ] {
            assert_eq!(Goal::of(kind), goal, "{kind}");
        }
    }
}
