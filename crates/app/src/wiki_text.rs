//! Phrases du wiki dans la langue de l'outil : noms du jeu à la place des liens, et traduction des
//! tournures qui reviennent d'une page à l'autre. Une phrase dont un seul morceau est inconnu reste
//! en anglais, plutôt qu'un mélange des deux.

use tmo_core::{Catalog, Lang, Span};

/// Morceau à afficher, avec la fiche ou la quête qu'il ouvre.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub item: Option<String>,
    pub quest: Option<String>,
}

pub fn line(lang: Lang, catalog: &Catalog, spans: &[Span]) -> Vec<Word> {
    let french = lang == Lang::Fr;
    let whole = french.then(|| translated(spans)).flatten();
    let mut plural = false;
    let mut words = Vec::new();
    for (i, span) in spans.iter().enumerate() {
        let Some(page) = &span.link else {
            let mut text = whole
                .as_ref()
                .map_or(&span.text, |texts| &texts[i])
                .as_str();
            // Le « s » de « [[Jacket]]s » n'a plus de sens après un nom traduit.
            if std::mem::take(&mut plural) {
                let end = |rest: &str| !rest.starts_with(char::is_alphanumeric);
                text = text.strip_prefix('s').filter(|r| end(r)).unwrap_or(text);
            }
            words.push(Word {
                text: text.to_owned(),
                item: None,
                quest: None,
            });
            continue;
        };
        let name = french.then(|| local(catalog, page, &span.text)).flatten();
        plural = name.is_some();
        let quest = catalog.page_quest(page).map(str::to_owned);
        let item = catalog.page_item(page).filter(|_| quest.is_none());
        words.push(Word {
            text: name.unwrap_or_else(|| span.text.clone()),
            item: item.map(|i| i.id.clone()),
            quest,
        });
    }
    words.retain(|w| !w.text.is_empty());
    words
}

/// Nom français d'une page. Un texte choisi par le wiki (« marked room », « LEDX ») est gardé.
fn local(catalog: &Catalog, page: &str, shown: &str) -> Option<String> {
    if let Some(name) = common(page) {
        return Some(name.to_owned());
    }
    if let Some(size) = page.strip_prefix("Weapon box ") {
        return Some(format!("Caisse d'armes {size}"));
    }
    let own = shown == page;
    own.then(|| catalog.title(page).map(str::to_owned))
        .flatten()
}

/// Pages du wiki qui ne décrivent pas un élément du jeu.
fn common(page: &str) -> Option<&'static str> {
    Some(match page {
        "Loot#Valuables" => "objets de valeur",
        "Loot#Electronics" => "électronique",
        "Loot#Medical supplies" => "fournitures médicales",
        "Loot#Others" => "divers",
        "Loot#Building materials" => "matériaux",
        "Loot#Tools" => "outils",
        "Loot#Household goods" => "produits ménagers",
        "Loot#Flammable materials" => "produits inflammables",
        "Loot#Energy elements" => "piles et batteries",
        "Loot#Info items" | "Loot#Information" => "renseignements",
        "Medical" => "soins",
        "Medical#Injectors and stimulants" => "injecteurs",
        "Provisions" => "provisions",
        "Currency" => "argent",
        "Weapon mods" => "pièces d'armes",
        "Weapons" => "armes",
        "Ammunition" => "munitions",
        "Containers" => "conteneurs",
        "Keys & Intel" => "clés et renseignements",
        "Keycards" | "Category:Keycards" => "cartes d'accès",
        "Keys" | "Category:Keys" => "clés",
        "Category:Ammo packs" => "boîtes de munitions",
        "Sport bag" | "Sports bag" => "Sac de sport",
        "Dead Scav" => "Cadavre de Scav",
        "Found in raid" => "trouvé en partie",
        _ => return None,
    })
}

/// Tous les morceaux hors liens, traduits ; `None` si l'un d'eux ne l'est pas.
fn translated(spans: &[Span]) -> Option<Vec<String>> {
    // « In [[Jacket]]s » : rien d'autre qu'un lieu.
    let alone = matches!(spans, [_, link] | [_, link, _] if link.link.is_some())
        && spans.get(2).is_none_or(|s| s.text.trim() == "s");
    let one = |(i, span): (usize, &Span)| {
        if span.link.is_some() {
            return Some(String::new());
        }
        let known = match span.text.as_str() {
            "In " if alone && i == 0 => Some("Dans : "),
            "On " if alone && i == 0 => Some("Sur : "),
            text => phrase(text),
        };
        known.map(str::to_owned).or_else(|| neutral(&span.text))
    };
    spans.iter().enumerate().map(one).collect()
}

/// Ponctuation, quantités : rien à traduire.
fn neutral(text: &str) -> Option<String> {
    let mut words = text.split(|c: char| !c.is_alphabetic());
    let same = words.all(|w| matches!(w, "" | "s" | "x"));
    same.then(|| text.to_owned())
}

fn phrase(text: &str) -> Option<&'static str> {
    Some(match text {
        "Pockets and bags of " => "Poches et sacs : ",
        "Loose loot" => "Butin libre",
        "Loose loot (" => "Butin libre (",
        "Loose loot (multiple very rare " => "Butin libre (très rare : ",
        "Possible " => "Peut-être : ",
        "Possible modified " => "Peut-être, modifiée : ",
        "Modified " => "Modifiée : ",
        "One " => "1x ",
        "Two " => "2x ",
        " spawn" | " spawns" | " Spawn" => " (apparition)",
        " spawn location" | " spawn locations" => " (apparition possible)",
        " lock location" => " (sa porte)",
        "1x Weapon locker" => "1x armoire à armes",
        "1× Weapon Rack" => "1× râtelier d'armes",
        "1x weapon spawn " => "1x arme : ",
        " and " => " et ",
        " or " => " ou ",
        "Only 5 can be held in a raid inventory at the same time" => {
            "Pas plus de 5 sur soi en partie"
        }
        "Only 2 can be held in a raid inventory at the same time" => {
            "Pas plus de 2 sur soi en partie"
        }
        "Cannot be listed for sale on the flea market."
        | "Cannot be listed for sale on the flea market" => "Interdit au marché",
        "Cannot be listed for sale on the flea market, be sold to traders or destroyed." => {
            "Ne peut être ni vendu, ni détruit"
        }
        "Cannot be taken out of a raid" => "Ne peut pas sortir de la partie",
        "Cannot be discarded." => "Ne peut pas être jeté",
        "Cannot be put inside " => "Ne va pas dans : ",
        "The room is always open." => "La pièce est toujours ouverte.",
        "Connected to room " | "Connected to rooms " => "Reliée à : ",
        " through the balcony." | " through the balcony" | " through the balconies." => {
            " par le balcon"
        }
        "This key does currently not open any lock."
        | "This key does not currently open any lock." => "Cette clé n'ouvre rien pour l'instant.",
        "This keycard does not open any lock." => "Cette carte n'ouvre rien.",
        "This is a required location for the quest "
        | "This is a required location for the quests " => "Lieu demandé par : ",
        "This is a possible location for the quest " => "Lieu possible pour : ",
        "This is an optional quest location for " => "Lieu facultatif pour : ",
        "This is a required location for the story chapter " => {
            "Lieu demandé par le chapitre d'histoire "
        }
        "This is a possible location for the story chapter " => {
            "Lieu possible pour le chapitre d'histoire "
        }
        "Used in the story chapter " => "Sert au chapitre d'histoire ",
        "Used in the quest " | "Used in the quests " => "Sert à : ",
        " when you don't have any of the other marked keys" => " sans les autres clés marquées",
        " when you don't have a " => " sans : ",
        " if the player sided with " => " du côté de ",
        " if the player sided with Mr. Kerman." => " du côté de M. Kerman.",
        "1 needs to be obtained for the quest " => "Il en faut 1 pour : ",
        "1 needs to be found " => "Il en faut 1 ",
        "2 need to be found " => "Il en faut 2 ",
        " for the quest " | " for the quests " => " pour : ",
        _ => return None,
    })
}

/// Légende d'une photo.
pub fn caption(lang: Lang, text: &str) -> String {
    let french = match text {
        _ if lang != Lang::Fr => None,
        "The door" => Some("La porte"),
        "The locked door" | "Locked door" | "The unlockable door" => Some("La porte verrouillée"),
        "The grate door" => Some("La grille"),
        "The safe" => Some("Le coffre"),
        "The intercom" => Some("L'interphone"),
        "The building" => Some("Le bâtiment"),
        "The house" => Some("La maison"),
        "Door to the room" => Some("Porte de la pièce"),
        "Door to the office" => Some("Porte du bureau"),
        "Door to the bedroom" => Some("Porte de la chambre"),
        "Door to the living room" => Some("Porte du salon"),
        "Door to the hideout" => Some("Porte de la cachette"),
        "Door to the extraction" => Some("Porte de l'extraction"),
        "Inside the room" | "Inside" => Some("L'intérieur"),
        "Northern entrance" => Some("Entrée nord"),
        "Location marked on map" | "Location on the map" => Some("Emplacement sur la carte"),
        "Room location marked on map" => Some("Emplacement de la pièce sur la carte"),
        "Building marked on map"
        | "Building location marked on map"
        | "Building marked on the map" => Some("Bâtiment sur la carte"),
        "House marked on map" => Some("Maison sur la carte"),
        "Cabin marked on map" => Some("Cabane sur la carte"),
        "Intercom location marked on map" => Some("Interphone sur la carte"),
        _ => None,
    };
    french.unwrap_or(text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(spans: &[(&str, Option<&str>)]) -> String {
        let spans: Vec<_> = spans
            .iter()
            .map(|(text, link)| Span {
                text: (*text).to_owned(),
                link: link.map(str::to_owned),
            })
            .collect();
        let words = line(Lang::Fr, &Catalog::default(), &spans);
        words.into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn common_lines_are_french() {
        let bag = ("Sport bag", Some("Sport bag"));
        assert_eq!(
            said(&[("In ", None), bag, ("s", None)]),
            "Dans : Sac de sport"
        );
        let line = [
            ("Loose loot (multiple very rare ", None),
            ("Valuables", Some("Loot#Valuables")),
            (", ", None),
            ("Weapons", Some("Weapons")),
            (")", None),
        ];
        assert_eq!(
            said(&line),
            "Butin libre (très rare : objets de valeur, armes)"
        );
        assert_eq!(said(&[("1x ", None), ("Safe", Some("Safe"))]), "1x Safe");
    }

    #[test]
    fn unknown_sentences_stay_whole() {
        let line = [("On ", None), ("the desk", None), (" near ", None)];
        assert_eq!(said(&line), "On the desk near ");
        // Le nom choisi par le wiki est gardé.
        let line = [
            ("In the \"", None),
            ("marked room", Some("RB-BK marked key")),
            ("\"", None),
        ];
        assert_eq!(said(&line), "In the \"marked room\"");
    }

    #[test]
    fn captions() {
        assert_eq!(caption(Lang::Fr, "The door"), "La porte");
        assert_eq!(caption(Lang::En, "The door"), "The door");
        assert_eq!(caption(Lang::Fr, "Upstairs"), "Upstairs");
    }
}
