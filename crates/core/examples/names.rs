//! Mesure la recherche d'un objet par son nom sur tout le catalogue, avec des erreurs de lecture
//! simulées. `cargo run --release -p tmo-core --example names -- <cache>`

use std::time::Instant;

use tmo_core::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("dossier de cache manquant")?;
    for lang in [Lang::Fr, Lang::En] {
        let store = Store::new(&dir);
        let list = load_prices(&Client::default(), &store, GameMode::Regular, lang)?.items;
        let matcher = Matcher::new(list.iter().map(|i| i.name.as_str()));
        type Damage = fn(&str) -> String;
        let cases: [(&str, Damage); 4] = [
            ("exact", str::to_owned),
            ("dernier caractère perdu", |s| {
                let mut s = s.to_owned();
                s.pop();
                s
            }),
            ("une lettre fausse", |s| {
                let mut v: Vec<char> = s.chars().collect();
                let middle = v.len() / 2;
                if let Some(p) = (middle..v.len()).find(|&p| v[p].is_alphabetic()) {
                    v[p] = if v[p] == 'z' { 'w' } else { 'z' };
                }
                v.into_iter().collect()
            }),
            ("un chiffre faux", |s| {
                let mut v: Vec<char> = s.chars().collect();
                if let Some(d) = v.iter_mut().rev().find(|c| c.is_ascii_digit()) {
                    *d = if *d == '3' { '8' } else { '3' };
                }
                v.into_iter().collect()
            }),
        ];
        for (label, damage) in cases {
            let start = Instant::now();
            let (mut right, mut doubt, mut wrong, mut none, mut count) = (0, 0, 0, 0, 0);
            for item in list.iter().step_by(5) {
                count += 1;
                match matcher.find(&damage(&item.name)) {
                    Match::One(i) if list[i].name == item.name => right += 1,
                    Match::One(_) => wrong += 1,
                    Match::Several(_) => doubt += 1,
                    Match::None => none += 1,
                }
            }
            println!(
                "{} {label} : {count} objets, juste {right}, doute {doubt}, faux {wrong}, rien {none} \
                 ({:.2} ms par recherche)",
                lang.as_str(),
                start.elapsed().as_secs_f64() * 1e3 / f64::from(count)
            );
        }
    }
    Ok(())
}
