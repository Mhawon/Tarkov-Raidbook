//! Historique des prix du marché aux puces : `json.tarkov.dev/{mode}/prices/{id}`.
//!
//! Un relevé toutes les deux heures environ, avec l'offre la plus basse (`priceMin`) et le prix
//! moyen des offres (`price`). L'offre la plus haute n'est pas publiée : le maximum d'une
//! période est donc le plus haut prix moyen, ce qui écarte aussi les offres absurdes.

use serde::Deserialize;

use crate::api::{Error, Fetched, Fetcher, GameMode};

/// Périodes affichées, en heures.
const PERIODS: [u32; 3] = [24, 48, 72];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriceRange {
    pub hours: u32,
    /// Offre la plus basse relevée sur la période.
    pub min: u64,
    /// Prix moyen le plus haut relevé sur la période.
    pub max: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PricePoint {
    /// Millisecondes depuis 1970.
    timestamp: u64,
    price: Option<u64>,
    price_min: Option<u64>,
}

#[derive(Deserialize)]
struct Envelope {
    data: Vec<PricePoint>,
}

fn parse(bytes: &[u8]) -> Result<Vec<PricePoint>, Error> {
    serde_json::from_slice::<Envelope>(bytes)
        .map(|e| e.data)
        .map_err(|source| Error::Parse {
            what: "historique",
            source,
        })
}

/// Télécharge l'historique d'un objet. `id` vient du catalogue, mais il est vérifié
/// car il entre dans l'URL.
fn fetch(fetcher: &dyn Fetcher, mode: GameMode, id: &str) -> Result<Vec<PricePoint>, Error> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(Error::Status {
            status: 400,
            url: id.to_owned(),
        });
    }
    let url = format!("https://json.tarkov.dev/{}/prices/{id}", mode.as_str());
    match fetcher.fetch(&url, None)? {
        Fetched::Body { bytes, .. } => parse(&bytes),
        Fetched::NotModified => Ok(Vec::new()),
    }
}

/// Prix moyen des derniers jours : date en millisecondes et prix, du plus ancien au plus récent.
pub fn price_curve(
    fetcher: &dyn Fetcher,
    mode: GameMode,
    id: &str,
    days: u64,
) -> Result<Vec<(u64, u64)>, Error> {
    let since = crate::time::now().saturating_sub(days * 24 * 3_600_000);
    let points = fetch(fetcher, mode, id)?.into_iter();
    let mut curve: Vec<_> = points
        .filter(|p| p.timestamp >= since)
        .filter_map(|p| Some((p.timestamp, p.price.filter(|p| *p > 0)?)))
        .collect();
    curve.sort_unstable();
    Ok(curve)
}

/// Min et max du marché sur les dernières 24, 48 et 72 heures.
pub fn price_ranges(
    fetcher: &dyn Fetcher,
    mode: GameMode,
    id: &str,
    current: Option<u64>,
) -> Result<Vec<PriceRange>, Error> {
    let points = fetch(fetcher, mode, id)?;
    Ok(ranges(&points, crate::time::now(), current))
}

/// Min et max sur chacune des `PERIODS` précédant `now_ms`. Une période sans relevé est
/// absente : l'objet ne s'est pas échangé depuis, mieux vaut ne rien afficher.
///
/// `current` (offre la plus basse du catalogue) est souvent plus récent que le dernier relevé :
/// il est compté dans chaque période, pour que le prix affiché reste entre le min et le max.
fn ranges(points: &[PricePoint], now_ms: u64, current: Option<u64>) -> Vec<PriceRange> {
    PERIODS
        .iter()
        .filter_map(|&hours| {
            let since = now_ms.saturating_sub(u64::from(hours) * 3_600_000);
            let recent = points.iter().filter(|p| p.timestamp >= since);
            let min = recent
                .clone()
                .filter_map(|p| p.price_min.or(p.price))
                .filter(|&p| p > 0)
                .min()?;
            let max = recent.filter_map(|p| p.price).max().unwrap_or(min).max(min);
            let current = current.filter(|&c| c > 0);
            Some(PriceRange {
                hours,
                min: current.map_or(min, |c| c.min(min)),
                max: current.map_or(max, |c| c.max(max)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: u64 = 3_600_000;

    fn point(hours_ago: u64, min: u64, avg: u64) -> PricePoint {
        PricePoint {
            timestamp: 100 * H - hours_ago * H,
            price: Some(avg),
            price_min: Some(min),
        }
    }

    #[test]
    fn parses_real_format() {
        let json = br#"{"data":[{"priceMin":40000,"price":64540,"timestamp":1721347200000},
            {"price":82393,"timestamp":1721433600000,"offerCount":3}],"translations":{}}"#;
        let points = parse(json).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[1].price_min, None);
    }

    #[test]
    fn ranges_per_period() {
        let points = [
            point(80, 1, 999_999), // trop ancien
            point(60, 500, 900),
            point(30, 700, 1200),
            point(2, 800, 1000),
        ];
        let r = ranges(&points, 100 * H, None);
        assert_eq!(
            r,
            vec![
                PriceRange {
                    hours: 24,
                    min: 800,
                    max: 1000
                },
                PriceRange {
                    hours: 48,
                    min: 700,
                    max: 1200
                },
                PriceRange {
                    hours: 72,
                    min: 500,
                    max: 1200
                },
            ]
        );
    }

    #[test]
    fn no_recent_trade() {
        assert!(ranges(&[point(90, 5, 6)], 100 * H, Some(7)).is_empty());
        let partial = ranges(&[point(40, 5, 6)], 100 * H, None);
        assert_eq!(
            partial.iter().map(|r| r.hours).collect::<Vec<_>>(),
            [48, 72]
        );
    }

    #[test]
    fn current_price_is_included() {
        let points = [point(2, 800, 1000)];
        let r = ranges(&points, 100 * H, Some(1500));
        assert_eq!((r[0].min, r[0].max), (800, 1500));
        let r = ranges(&points, 100 * H, Some(600));
        assert_eq!((r[0].min, r[0].max), (600, 1000));
    }

    #[test]
    fn refuses_odd_ids() {
        struct Never;
        impl Fetcher for Never {
            fn fetch(&self, _: &str, _: Option<&str>) -> Result<Fetched, Error> {
                unreachable!()
            }
        }
        assert!(fetch(&Never, GameMode::Pve, "../items").is_err());
    }
}
