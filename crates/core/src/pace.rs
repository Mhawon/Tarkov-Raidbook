//! Temps de trajet, en marche et en course, d'après la vitesse mesurée du personnage.
//!
//! Le jeu ne publie pas ses vitesses en mètres par seconde : elles se mesurent entre deux positions.
//! L'effet des compétences vient du wiki, la réserve d'énergie d'une copie publique des réglages du
//! jeu ; d'où des estimations, à annoncer comme telles.

use serde::{Deserialize, Serialize};

use crate::game::Pos;

/// Niveau élite d'une compétence.
pub const ELITE: u32 = 51;
/// Énergie des jambes, ce qu'une seconde de course en prend, et ce que la marche en rend.
const ENERGY: f64 = 115.0;
const DRAIN: f64 = 4.0;
const REST: f64 = 4.5;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pace {
    pub strength: u32,
    pub endurance: u32,
    /// En mètres par seconde, ramenées à une Force nulle.
    pub walk: Option<f64>,
    pub run: Option<f64>,
    /// Ce que les détours ajoutent à la ligne droite : 0,3 pour 30 %.
    pub detour: f32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            strength: 0,
            endurance: 0,
            walk: None,
            run: None,
            detour: 0.3,
        }
    }
}

/// Pourquoi une mesure ne vaut rien.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaceError {
    /// Trop près, ou trop vite fait : l'instant exact des captures compte trop.
    Short,
    /// En courant : l'énergie s'est épuisée en route.
    Long,
    /// Vitesse impossible : arrêt, détour ou changement de partie.
    Odd,
}

impl Pace {
    /// La Force accélère marche et course de 0,4 % par niveau, jusqu'à 20 %.
    fn boost(&self) -> f64 {
        1.0 + 0.004 * f64::from(self.strength.min(50))
    }

    /// Vitesses actuelles, en mètres par seconde.
    pub fn walk_speed(&self) -> Option<f64> {
        Some(self.walk? * self.boost())
    }

    pub fn run_speed(&self) -> Option<f64> {
        Some(self.run? * self.boost())
    }

    fn energy(&self) -> f64 {
        let more = if self.endurance >= ELITE {
            0.7
        } else {
            0.01 * f64::from(self.endurance)
        };
        ENERGY * (1.0 + more)
    }

    /// Secondes de course d'affilée, reposé et sans surcharge.
    pub fn sprint(&self) -> f64 {
        self.energy() / DRAIN
    }

    fn path(&self, meters: f64) -> f64 {
        meters * (1.0 + f64::from(self.detour.max(0.0)))
    }

    /// Secondes pour parcourir en marchant cette distance à vol d'oiseau.
    pub fn walking(&self, meters: f64) -> Option<f64> {
        Some(self.path(meters) / self.walk_speed()?)
    }

    /// La même chose en courant dès que possible : à bout, le joueur marche le temps de récupérer.
    pub fn running(&self, meters: f64) -> Option<f64> {
        let run = self.run_speed()?;
        let (path, sprint) = (self.path(meters), self.sprint());
        let first = run * sprint;
        if path <= first {
            return Some(path / run);
        }
        let walk = self.walk_speed()?;
        let rest = self.energy() / REST;
        let cycle = first + walk * rest;
        let whole = (path / cycle).floor();
        let left = path - whole * cycle;
        let last = if left <= first {
            left / run
        } else {
            sprint + (left - first) / walk
        };
        Some(whole * (sprint + rest) + last)
    }

    /// Retient la vitesse entre deux positions, prises à tant de secondes d'écart ; la renvoie.
    pub fn measure(
        &mut self,
        running: bool,
        from: &Pos,
        to: &Pos,
        seconds: f64,
    ) -> Result<f64, PaceError> {
        let meters = (from.x - to.x).hypot(from.z - to.z);
        let speed = meters / seconds;
        if !speed.is_finite() || seconds <= 0.0 {
            return Err(PaceError::Odd);
        }
        if meters < 20.0 || seconds < 4.0 {
            return Err(PaceError::Short);
        }
        if running && seconds > self.sprint() {
            return Err(PaceError::Long);
        }
        let slower = running && self.walk_speed().is_some_and(|walk| speed <= walk);
        if !(0.5..=10.0).contains(&speed) || slower {
            return Err(PaceError::Odd);
        }
        let base = Some(speed / self.boost());
        if running {
            self.run = base;
        } else {
            self.walk = base;
        }
        Ok(speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64) -> Pos {
        Pos { x, y: 0.0, z: 0.0 }
    }

    fn near(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-6)
    }

    #[test]
    fn skills_change_speed_and_sprint() {
        let mut pace = Pace {
            strength: 25,
            ..Pace::default()
        };
        assert_eq!(pace.measure(false, &at(0.0), &at(33.0), 10.0), Ok(3.3));
        assert!(near(pace.walk, 3.0));
        // Une Force montée depuis compte sans refaire la mesure.
        pace.strength = ELITE;
        assert!(near(pace.walk_speed(), 3.6));
        assert_eq!(pace.sprint(), 28.75);
        pace.endurance = 20;
        assert!((pace.sprint() - 34.5).abs() < 1e-9);
        pace.endurance = ELITE;
        assert!((pace.sprint() - 48.875).abs() < 1e-9);
    }

    #[test]
    fn a_long_run_needs_rest() {
        let pace = Pace {
            walk: Some(3.0),
            run: Some(5.0),
            detour: 0.0,
            ..Pace::default()
        };
        assert!(near(pace.walking(300.0), 100.0));
        assert!(near(pace.running(100.0), 20.0));
        // 28,75 s de course, 143,75 m, puis la marche.
        assert!(near(pace.running(173.75), 38.75));
        let rest = 115.0 / 4.5;
        let cycle = 143.75 + 3.0 * rest;
        assert!(near(pace.running(cycle + 50.0), 28.75 + rest + 10.0));
        // Sans la marche, seulement ce qui tient en une course.
        let alone = Pace { walk: None, ..pace };
        assert!(alone.running(100.0).is_some() && alone.running(200.0).is_none());
        let winding = Pace {
            detour: 0.5,
            ..pace
        };
        assert!(near(winding.walking(300.0), 150.0));
        assert_eq!(Pace::default().walking(10.0), None);
    }

    #[test]
    fn bad_measures_are_refused() {
        let mut pace = Pace {
            walk: Some(3.0),
            ..Pace::default()
        };
        let before = pace;
        let mut measure = |running, x, seconds| pace.measure(running, &at(0.0), &at(x), seconds);
        assert_eq!(measure(false, 10.0, 5.0), Err(PaceError::Short));
        assert_eq!(measure(false, 30.0, 3.0), Err(PaceError::Short));
        assert_eq!(measure(true, 200.0, 40.0), Err(PaceError::Long));
        assert_eq!(measure(false, 900.0, 10.0), Err(PaceError::Odd));
        assert_eq!(measure(false, 30.0, 100.0), Err(PaceError::Odd));
        assert_eq!(measure(false, 30.0, 0.0), Err(PaceError::Odd));
        // « En courant », moins vite qu'en marchant.
        assert_eq!(measure(true, 50.0, 20.0), Err(PaceError::Odd));
        assert_eq!(pace, before);
    }
}
