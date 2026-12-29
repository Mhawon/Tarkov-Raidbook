//! Ce qui bouge au marché, d'après les prix de tous les objets (`prices.rs`).

use crate::prices::Price;

/// Au-delà, c'est presque toujours une erreur de relevé ou une offre isolée.
const WILD: f32 = 5.0;
/// Un relevé plus vieux ne dit plus rien du marché.
const FRESH: u64 = 48 * 3_600_000;
/// Offre la plus basse, par rapport à la moyenne, à partir de laquelle c'est une occasion.
const BARGAIN: f32 = 0.7;

/// Sans ces seuils, les classements ne montrent que des objets à une seule offre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Floor {
    pub offers: u32,
    pub price: u64,
}

fn solid(items: &[Price], floor: Floor, now: u64) -> impl Iterator<Item = &Price> {
    items.iter().filter(move |item| {
        let fresh = item.scanned.is_some_and(|at| at + FRESH >= now);
        // Une arme montée se vend rarement avec toutes ses pièces : son prix ne veut rien dire.
        let sold = !item.no_flea && !item.preset && item.offers >= floor.offers;
        fresh && sold && item.average.is_some_and(|p| p >= floor.price)
    })
}

/// Plus fortes hausses, puis plus fortes baisses, sur 48 heures.
pub fn trends(items: &[Price], floor: Floor, now: u64) -> [Vec<&Price>; 2] {
    let change = |item: &Price| item.change.unwrap_or(0.0);
    let sane = |item: &&Price| {
        let ratio = 1.0 + change(item) / 100.0;
        (1.0 / WILD..=WILD).contains(&ratio)
    };
    let (mut up, mut down): (Vec<_>, Vec<_>) = solid(items, floor, now)
        .filter(sane)
        .filter(|item| change(item) != 0.0)
        .partition(|item| change(item) > 0.0);
    up.sort_by(|a, b| change(b).total_cmp(&change(a)));
    down.sort_by(|a, b| change(a).total_cmp(&change(b)));
    [up, down]
}

/// Ce qu'un marchand paie de plus que l'offre la plus basse.
pub fn margin(item: &Price) -> Option<u64> {
    let paid = item.payout.as_ref()?.rubles;
    paid.checked_sub(item.low?).filter(|gain| *gain > 0)
}

/// Objets à racheter au marché pour un marchand, du plus rentable au moins rentable.
pub fn resales(items: &[Price], floor: Floor, now: u64) -> Vec<&Price> {
    let all = solid(items, floor, now);
    let mut found: Vec<_> = all.filter(|item| margin(item).is_some()).collect();
    found.sort_by_key(|item| std::cmp::Reverse(margin(item)));
    found
}

/// Écart entre l'offre la plus basse et la moyenne, en part de celle-ci (négatif : moins cher).
pub fn gap(item: &Price) -> Option<f32> {
    let average = item.average.filter(|p| *p > 0)?;
    Some(item.low? as f32 / average as f32 - 1.0)
}

/// Objets dont une offre est bien en dessous de la moyenne, du plus gros écart au plus petit.
pub fn bargains(items: &[Price], floor: Floor, now: u64) -> Vec<&Price> {
    let deep = |item: &&Price| gap(item).is_some_and(|gap| gap <= BARGAIN - 1.0);
    let mut found: Vec<_> = solid(items, floor, now).filter(deep).collect();
    found.sort_by(|a, b| gap(a).unwrap_or(0.0).total_cmp(&gap(b).unwrap_or(0.0)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::Payout;

    const NOW: u64 = 1_000 * 3_600_000;
    const FLOOR: Floor = Floor {
        offers: 10,
        price: 10_000,
    };

    fn item(id: &str, low: u64, average: u64, change: f32) -> Price {
        Price {
            id: id.into(),
            name: id.into(),
            slug: id.into(),
            low: Some(low),
            average: Some(average),
            no_flea: false,
            preset: false,
            payout: None,
            slots: 1,
            change: Some(change),
            offers: 20,
            scanned: Some(NOW),
        }
    }

    fn ids(items: &[&Price]) -> Vec<String> {
        items.iter().map(|i| i.id.clone()).collect()
    }

    #[test]
    fn trends_leave_out_what_means_nothing() {
        let mut items = vec![
            item("up", 20_000, 20_000, 40.0),
            item("top", 20_000, 20_000, 90.0),
            item("down", 20_000, 20_000, -30.0),
            item("flat", 20_000, 20_000, 0.0),
            item("wild", 20_000, 20_000, 6_800.0),
            item("fallen", 20_000, 20_000, -98.0),
            item("cheap", 900, 900, 50.0),
        ];
        let mut rare = item("rare", 20_000, 20_000, 60.0);
        rare.offers = 1;
        let mut old = item("old", 20_000, 20_000, 60.0);
        old.scanned = Some(NOW - FRESH - 1);
        let mut gun = item("gun", 20_000, 20_000, 60.0);
        gun.preset = true;
        items.extend([rare, old, gun]);
        let [up, down] = trends(&items, FLOOR, NOW);
        assert_eq!(ids(&up), ["top", "up"]);
        assert_eq!(ids(&down), ["down"]);
    }

    #[test]
    fn deals() {
        let sold = |mut item: Price, rubles| {
            item.payout = Some(Payout {
                trader: "t".into(),
                price: rubles,
                currency: "RUB".into(),
                rubles,
            });
            item
        };
        let items = [
            sold(item("small", 20_000, 21_000, 0.0), 21_000),
            sold(item("big", 20_000, 21_000, 0.0), 30_000),
            sold(item("loss", 20_000, 21_000, 0.0), 20_000),
            item("half", 10_000, 20_000, 0.0),
            item("third", 14_000, 20_000, 0.0),
        ];
        assert_eq!(ids(&resales(&items, FLOOR, NOW)), ["big", "small"]);
        assert_eq!(ids(&bargains(&items, FLOOR, NOW)), ["half", "third"]);
    }
}
