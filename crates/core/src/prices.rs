//! Prix de tous les objets, sans le reste du catalogue (`items.rs`) : ce que montre la fenêtre de
//! prix par-dessus le jeu.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::api::{Error, Fetcher, GameMode, Lang};
use crate::cache::Store;
use crate::dataset::{fetch, join};
use crate::time::log_time;

/// Ce qu'un marchand donne d'un objet.
#[derive(Debug, Clone, PartialEq)]
pub struct Payout {
    /// Identifiant du marchand.
    pub trader: String,
    pub price: u64,
    pub currency: String,
    pub rubles: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    pub id: String,
    pub name: String,
    /// Nom unique en anglais, pour distinguer les homonymes.
    pub slug: String,
    /// Marché : offre la plus basse, et moyenne sur 24 heures.
    pub low: Option<u64>,
    pub average: Option<u64>,
    /// Interdit sur le marché.
    pub no_flea: bool,
    /// Le marchand qui en donne le plus.
    pub payout: Option<Payout>,
    pub slots: u64,
    /// Arme montée ou équipement complet.
    pub preset: bool,
    /// Variation du prix moyen sur 48 heures, en pour cent.
    pub change: Option<f32>,
    /// Offres au dernier relevé.
    pub offers: u32,
    /// Date de ce relevé, en millisecondes.
    pub scanned: Option<u64>,
}

impl Price {
    pub fn flea(&self) -> Option<u64> {
        self.low.or(self.average)
    }

    /// Meilleur prix connu, hors commission du marché, par case d'inventaire.
    pub fn per_slot(&self) -> Option<u64> {
        let trader = self.payout.as_ref().map(|p| p.rubles);
        self.flea().max(trader).map(|p| p / self.slots.max(1))
    }
}

#[derive(Debug)]
pub struct PriceList {
    pub items: Vec<Price>,
    /// Prix du dernier passage : tarkov.dev n'a pas répondu.
    pub stale: bool,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct RawItems<'a> {
    #[serde(borrow)]
    items: HashMap<String, &'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    id: String,
    name: String,
    normalized_name: String,
    #[serde(default)]
    types: Vec<String>,
    last_low_price: Option<u64>,
    avg24h_price: Option<u64>,
    width: Option<u64>,
    height: Option<u64>,
    sell_to_trader: Option<Vec<RawSale>>,
    #[serde(rename = "changeLast48hPercent")]
    change: Option<f32>,
    last_offer_count: Option<u32>,
    last_scan: Option<String>,
}

#[derive(Deserialize)]
struct RawSale {
    trader: String,
    price: u64,
    #[serde(rename = "priceRUB")]
    rubles: u64,
    currency: String,
}

fn parse(items: &[u8], names: &[u8]) -> Result<Vec<Price>, Error> {
    let error = |what| move |source| Error::Parse { what, source };
    let raw: Envelope<RawItems> = serde_json::from_slice(items).map_err(error("prix"))?;
    let names: Envelope<HashMap<String, String>> =
        serde_json::from_slice(names).map_err(error("noms"))?;
    // Un par un : un objet au format inattendu ne doit pas bloquer les autres.
    let items = raw.data.items.into_values();
    let mut items: Vec<_> = items
        .filter_map(|json| serde_json::from_str::<RawItem>(json.get()).ok())
        .map(|item| price(item, &names.data))
        .collect();
    items.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(items)
}

fn price(raw: RawItem, names: &HashMap<String, String>) -> Price {
    let no_flea = raw.types.iter().any(|t| t == "noFlea");
    let known = |price: Option<u64>| price.filter(|p| *p > 0 && !no_flea);
    let name = names.get(&raw.name).filter(|n| !n.trim().is_empty());
    let sales = raw.sell_to_trader.unwrap_or_default().into_iter();
    let payouts = sales.map(|s| Payout {
        trader: s.trader,
        price: s.price,
        currency: s.currency,
        rubles: s.rubles,
    });
    Price {
        name: name.unwrap_or(&raw.normalized_name).clone(),
        slug: raw.normalized_name,
        low: known(raw.last_low_price),
        average: known(raw.avg24h_price),
        no_flea,
        // Comparés en roubles : certains paient en dollars ou en euros.
        preset: raw.types.iter().any(|t| t == "preset"),
        change: raw.change,
        offers: raw.last_offer_count.unwrap_or(0),
        // « 2026-12-27T11:48:11.000Z », en temps universel.
        scanned: raw
            .last_scan
            .and_then(|at| log_time(&at.replace('T', " ").replace('Z', ""))),
        payout: payouts.max_by_key(|p| p.rubles),
        slots: raw.width.unwrap_or(1).max(1) * raw.height.unwrap_or(1).max(1),
        id: raw.id,
    }
}

pub fn load_prices(
    fetcher: &dyn Fetcher,
    store: &Store,
    mode: GameMode,
    lang: Lang,
) -> Result<PriceList, Error> {
    let mode = mode.as_str();
    let paths = [
        format!("{mode}/items"),
        format!("{mode}/items_{}", lang.as_str()),
    ];
    let [items, names] = std::thread::scope(|scope| {
        paths
            .each_ref()
            .map(|path| {
                scope.spawn(move || {
                    let url = format!("https://json.tarkov.dev/{path}");
                    fetch(fetcher, store, path, &url)
                })
            })
            .map(join)
    });
    let (items, names) = (items?, names?);
    let list = PriceList {
        items: parse(&items.body, &names.body)?,
        stale: items.stale,
    };
    items.keep(store);
    names.keep(store);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_of_an_item() {
        let items = br#"{"data":{"items":{
            "a":{"id":"a","name":"a Name","normalizedName":"slug","width":2,"height":1,
                "lastLowPrice":null,"avg24hPrice":4000,"changeLast48hPercent":-1.5,
                "lastOfferCount":3,"lastScan":"2025-01-01T11:00:00.123Z","sellToTrader":[
                {"trader":"p","price":54,"priceRUB":6622,"currency":"USD"},
                {"trader":"t","price":5000,"priceRUB":5000,"currency":"RUB"}]},
            "b":{"id":42},
            "c":{"id":"c","name":"c Name","normalizedName":"other","types":["noFlea"],
                "lastLowPrice":9}}}}"#;
        let found = parse(items, br#"{"data":{"c Name":"Bandana"}}"#).unwrap();
        assert_eq!(found.len(), 2);
        let (a, c) = (&found[0], &found[1]);
        assert_eq!((a.name.as_str(), a.flea()), ("slug", Some(4000)));
        assert_eq!(a.payout.as_ref().unwrap().trader, "p");
        assert_eq!(a.per_slot(), Some(3311));
        assert_eq!((a.change, a.offers), (Some(-1.5), 3));
        assert_eq!(a.scanned, Some(1_735_729_200_123));
        assert_eq!((c.name.as_str(), c.flea()), ("Bandana", None));
        assert!(c.no_flea && c.per_slot().is_none());
    }
}
