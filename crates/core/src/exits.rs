//! Extractions et transits d'après la page de leur carte sur le wiki : photo, conditions, et si la
//! sortie est toujours ouverte. Aussi leurs noms courts.

use serde::{Deserialize, Serialize};

use crate::api::{Error, Fetcher};
use crate::cache::Store;
use crate::game::{Kind, Marker};
use crate::wiki::{API, WikiImage, addresses, encode, get, kept, title};

/// Une ligne du tableau des extractions ou des transits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExitPage {
    /// Nom anglais.
    pub name: String,
    pub transit: bool,
    pub photo: Option<WikiImage>,
    /// Toujours ouverte, pour un PMC puis pour un Scav ; `None` si le wiki ne le dit pas.
    pub always: [Option<bool>; 2],
    /// Une seule fois par partie.
    pub single_use: bool,
    /// Conditions, en anglais, une par ligne.
    pub needs: Vec<String>,
}

/// Sorties d'une carte, gardées 30 jours en cache. Vide si la carte n'a pas de page connue.
pub fn exit_pages(fetcher: &dyn Fetcher, store: &Store, map: &str) -> Result<Vec<ExitPage>, Error> {
    let Some(page) = page_name(map) else {
        return Ok(Vec::new());
    };
    kept(
        store,
        &format!("wiki-exits-{}", page.replace(' ', "-")),
        || {
            let wanted = encode(page);
            let url = format!("{API}&action=parse&prop=wikitext&redirects=1&page={wanted}");
            let answer = get(fetcher, &url)?;
            let mut exits = parse(answer["parse"]["wikitext"].as_str().unwrap_or_default());
            let files = exits
                .iter()
                .filter_map(|e| Some(e.photo.as_ref()?.url.clone()));
            let mut files: Vec<_> = files.map(|f| (f.clone(), f)).collect();
            files.sort();
            files.dedup();
            let found = addresses(fetcher, files)?;
            for exit in &mut exits {
                exit.photo = exit
                    .photo
                    .take()
                    .and_then(|photo| found.iter().find(|f| f.caption == photo.url).cloned());
            }
            Ok(exits)
        },
    )
}

/// Page d'une carte. Les variantes (nuit, haut niveau) partagent la même.
fn page_name(map: &str) -> Option<&'static str> {
    Some(match map {
        "customs" => "Customs",
        "factory" | "night-factory" => "Factory",
        "woods" => "Woods",
        "shoreline" => "Shoreline",
        "reserve" => "Reserve",
        "interchange" => "Interchange",
        "lighthouse" => "Lighthouse",
        "streets-of-tarkov" => "Streets of Tarkov",
        "ground-zero" | "ground-zero-21" => "Ground Zero",
        "the-lab" | "the-lab-dark" => "The Lab",
        "the-labyrinth" => "The Labyrinth",
        "terminal" => "Terminal",
        "icebreaker" => "Icebreaker",
        "end-of-the-line" => "End of the Line",
        _ => return None,
    })
}

/// Ligne du wiki qui décrit ce marqueur.
pub fn exit_page<'p>(pages: &'p [ExitPage], marker: &Marker) -> Option<&'p ExitPage> {
    let transit = marker.kind == Kind::Transit;
    let names: Vec<_> = marker.names.iter().map(|n| same(n)).collect();
    let mut pages = pages.iter().filter(|p| p.transit == transit);
    pages.find(|p| names.contains(&same(&p.name)))
}

/// Sortie dont ce marqueur est le double : les données donnent certains véhicules deux fois au même
/// endroit, « Dorms V-Ex » et « UN Dorms V-Ex ».
pub fn exit_twin<'m>(markers: &'m [Marker], marker: &Marker) -> Option<&'m Marker> {
    let doubled = |name: &String| name.starts_with("UN ") && name.contains("V-Ex");
    let own = same(marker.names.iter().find(|n| doubled(n))?);
    markers.iter().find(|other| {
        let near = (other.pos.x - marker.pos.x).hypot(other.pos.z - marker.pos.z) < 50.0;
        other.kind == marker.kind
            && near
            && !other.names.iter().any(doubled)
            && other.names.iter().any(|n| same(n) == own)
    })
}

/// Nom réduit à ses lettres, sans parenthèses. Les véhicules ont un double « UN … V-Ex ».
fn same(name: &str) -> String {
    let mut name = without_brackets(name).to_lowercase();
    if name.contains("v-ex")
        && let Some(rest) = name.strip_prefix("un ")
    {
        name = rest.to_owned();
    }
    name.retain(char::is_alphanumeric);
    name
}

fn without_brackets(name: &str) -> String {
    let mut depth = 0;
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth <= 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn parse(text: &str) -> Vec<ExitPage> {
    let mut exits = Vec::new();
    for section in text.split("\n==").skip(1) {
        // Une sous-section commence par « = » : elle n'a pas de tableau de sorties.
        let transit = section.starts_with("Transit");
        if !transit && !section.starts_with("Extraction") {
            continue;
        }
        for table in section.split("{|").skip(1) {
            let table = table.split("\n|}").next().unwrap_or_default();
            let mut rows = table.split("\n|-");
            let columns: Vec<_> = cells(rows.next().unwrap_or_default())
                .iter()
                .map(|c| c.to_lowercase())
                .collect();
            exits.extend(rows.filter_map(|row| exit(&columns, &cells(row), transit)));
        }
    }
    exits
}

/// Cellules d'une ligne de tableau : une par ligne qui commence par « ! » ou « | ».
fn cells(row: &str) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    for line in row.lines().skip(1) {
        if let Some(cell) = line.strip_prefix(['!', '|']) {
            // « style="…" | contenu »
            let style = cell
                .split_once('|')
                .filter(|(before, _)| before.contains("=\"") && !before.contains('['));
            cells.push(style.map_or(cell, |(_, cell)| cell).trim().to_owned());
        } else if let Some(cell) = cells.last_mut() {
            cell.push('\n');
            cell.push_str(line);
        }
    }
    cells
}

fn exit(columns: &[String], cells: &[String], transit: bool) -> Option<ExitPage> {
    let cell = |name: &str| {
        let i = columns.iter().position(|c| c == name)?;
        cells.get(i).map(String::as_str)
    };
    let name = lines(cell("name")?).into_iter().next()?;
    // « || » au début d'une ligne laisse une barre, et une icône son nom écrit deux fois.
    let needs = lines(cell("requirements").unwrap_or_default());
    let needs = needs.iter().map(|n| n.trim_start_matches('|').to_owned());
    let mut needs: Vec<_> = needs.collect();
    needs.dedup();
    let photo = cells.first().and_then(|c| {
        let (_, file) = c.split_once("[[File:")?;
        let file = file.split(['|', ']']).next()?;
        Some(WikiImage {
            caption: name.clone(),
            url: title(file),
            preview: String::new(),
        })
    });
    let open = |text: &str| match (text.contains('✔'), text.contains('✘')) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    };
    let always = cell("always available").unwrap_or_default();
    // « PMC: ✘<br/>Scav: ✔ »
    let side = |name: &str| {
        let own = always.split("<br").find(|part| part.contains(name));
        open(own.unwrap_or(always))
    };
    Some(ExitPage {
        always: [side("PMC:"), side("Scav:")],
        single_use: cell("single-use").and_then(open) == Some(true),
        needs,
        name,
        transit,
        photo,
    })
}

/// Lignes de texte d'une cellule. Une icône d'objet vaut son nom ; une photo ne vaut rien.
fn lines(cell: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let cell = cell.replace("<br />", "\n").replace("<br/>", "\n");
    for line in cell.replace("<br>", "\n").lines() {
        let mut text = String::new();
        let mut rest = line;
        while let Some(start) = rest.find(['[', '<', '\'']) {
            text.push_str(&rest[..start]);
            rest = &rest[start..];
            let link = rest.strip_prefix("[[").and_then(|r| r.split_once("]]"));
            let tag = rest.strip_prefix('<').and_then(|r| r.split_once('>'));
            if let Some((inside, after)) = link {
                text.push_str(&linked(inside));
                rest = after;
            } else if let Some((_, after)) = tag {
                rest = after;
            } else if let Some(after) = rest.strip_prefix("''") {
                // Gras et italique ; une troisième apostrophe suit parfois.
                rest = after.strip_prefix('\'').unwrap_or(after);
            } else {
                let first = rest.chars().next().map_or(1, char::len_utf8);
                text.push_str(&rest[..first]);
                rest = &rest[first..];
            }
        }
        text.push_str(rest);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // Icône puis nom du même objet.
        if !matches!(text.as_str(), "" | "-" | "+") && found.last() != Some(&text) {
            found.push(text);
        }
    }
    found
}

fn linked(inside: &str) -> String {
    let Some(file) = inside.strip_prefix("File:") else {
        return inside.rsplit('|').next().unwrap_or_default().to_owned();
    };
    let Some(page) = file.split('|').find_map(|part| part.strip_prefix("link=")) else {
        return String::new();
    };
    // « 5000 Roubles.png » dit combien, ce que la page ne dit pas.
    let file = file.split(['|', '.']).next().unwrap_or_default();
    if file.starts_with(|c: char| c.is_ascii_digit()) {
        file.trim_end_matches(" icon").to_owned()
    } else {
        page.to_owned()
    }
}

/// Longueur d'un nom court.
const SHORT: usize = 20;

/// Noms courts des sorties d'une carte, dans le même ordre. Deux sorties différentes gardent des
/// noms différents.
pub fn short_exits(names: &[&str]) -> Vec<String> {
    let mut short: Vec<_> = names.iter().map(|n| shortened(n)).collect();
    // De moins en moins court, tant que deux sorties se confondent.
    for longer in [
        |name: &str| ends(&core(name, false)),
        |name: &str| name.to_owned(),
    ] {
        let twin = |i: usize| {
            let mut others = names.iter().zip(&short);
            others.any(|(name, text)| *name != names[i] && *text == short[i])
        };
        let twins: Vec<_> = (0..names.len()).filter(|i| twin(*i)).collect();
        for i in twins {
            short[i] = longer(names[i]);
        }
    }
    short
}

/// Premier et dernier mot : « Porte hermétique du dépôt » devient « Porte dépôt ».
fn ends(text: &str) -> String {
    match (text.split_once(' '), text.rsplit_once(' ')) {
        (Some((first, _)), Some((_, last))) => format!("{first} {last}"),
        _ => text.to_owned(),
    }
}

/// L'essentiel d'un nom ; `cut` retire aussi son complément.
fn core(name: &str, cut: bool) -> String {
    let mut text = without_brackets(name)
        .trim_end_matches([' ', '?'])
        .to_owned();
    for start in [
        "Transit vers ",
        "Transiter vers ",
        "Sortie vers ",
        "Transit to ",
        "Exit to ",
    ] {
        let Some(place) = text.strip_prefix(start) else {
            continue;
        };
        let articles = ["les ", "le ", "la ", "l'", "the ", "The "];
        let bare = articles.iter().find_map(|a| place.strip_prefix(a));
        let mut place = bare.unwrap_or(place).chars();
        let first = place.next().map(|c| c.to_uppercase().to_string());
        return first.unwrap_or_default() + place.as_str();
    }
    for (long, short) in [
        ("Poste de contrôle", "Contrôle"),
        ("Point de contrôle", "Contrôle"),
        ("station-service", "station"),
    ] {
        text = text.replace(long, short);
    }
    if cut {
        let ends = [" de la ", " du ", " des ", " de l'"];
        let end = ends.iter().filter_map(|e| text.find(e)).min();
        text.truncate(end.unwrap_or(text.len()));
    }
    text
}

/// Sans ses petits mots s'il dépasse, puis sans son complément, puis coupé entre deux mots.
fn shortened(name: &str) -> String {
    let fits = |text: &str| text.chars().count() <= SHORT;
    let text = core(name, false);
    if fits(&text) {
        return text;
    }
    let small = [
        "vers", "sous", "de", "du", "des", "la", "le", "les", "to", "the", "of",
    ];
    let words = text.split(' ').filter(|w| !small.contains(w));
    let words = words.map(|w| w.strip_prefix("l'").unwrap_or(w));
    let text = words.collect::<Vec<_>>().join(" ");
    if fits(&text) {
        return text;
    }
    let cut = core(name, true);
    if fits(&cut) {
        return cut;
    }
    let kept: String = text.chars().take(SHORT - 1).collect();
    let words = kept.rsplit_once(' ').map_or(kept.as_str(), |(w, _)| w);
    format!("{words}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "intro\n==Extractions==\n{| class=\"wikitable\"\n!Extraction\n!Name\n!Faction\n!Always available\n!Single-Use\n!Requirements\n!Notes\n|-\n![[File:dorms_V-Ex.png|240px]]\n! style=\"text-align: left;\" |Dorms V-Ex\n|PMC\n|<font color=\"red\">✘</font>\n|<font color=\"green\">✔</font>\n|[[File:5000 Roubles.png|link=Roubles]] per player\n'''Maximum of 4 players'''\n|\n|-\n![[File:Old.png|240px]]\n! style=\"text-align: left;\" |Old Gas Station\n|All\n|PMC: <font color=\"red\">✘</font><br/>Scav: <font color=\"green\">✔</font>\n|<font color=\"red\">✘</font>\n|[[File:Switch.png|240px]]<br/>[[File:Note icon.png|link=Note]]\n[[Note]]<br/>No [[Backpacks|backpack]] equipped\n|\n|}\n\n==Transits==\n{|\n!Transit\n!Name\n!Always available\n|-\n!\n!Transit to Factory\n|<font color=\"green\">✔</font>\n|}\n==Maps==\n";

    #[test]
    fn tables() {
        let exits = parse(PAGE);
        assert_eq!(exits.len(), 3);
        assert_eq!(exits[0].name, "Dorms V-Ex");
        assert_eq!(exits[0].photo.as_ref().unwrap().url, "Dorms V-Ex.png");
        assert_eq!(exits[0].always, [Some(false); 2]);
        assert!(exits[0].single_use);
        assert_eq!(
            exits[0].needs,
            ["5000 Roubles per player", "Maximum of 4 players"]
        );
        assert_eq!(exits[1].always, [Some(false), Some(true)]);
        assert_eq!(exits[1].needs, ["Note", "No backpack equipped"]);
        assert!(exits[2].transit && exits[2].photo.is_none());
    }

    #[test]
    fn names_match() {
        assert_eq!(same("UN Dorms V-Ex"), same("Dorms V-Ex"));
        assert_eq!(same("Scav Camp (Co-Op)"), same("Scav camp"));
        assert_ne!(same("UN Checkpoint"), same("Checkpoint"));
    }

    #[test]
    fn short_names() {
        let names = [
            "Transit vers l'usine",
            "Véhicule des dortoirs",
            "Rails vers la base militaire",
            "Porte hermétique du bunker",
            "Porte hermétique du dépôt",
            "Ancienne station-service",
            "Poste de contrôle scav",
            "ZB-1011",
            "Préfabriqués de l'usine",
        ];
        let expected = [
            "Usine",
            "Véhicule dortoirs",
            "Rails base militaire",
            "Porte bunker",
            "Porte dépôt",
            "Ancienne station",
            "Contrôle scav",
            "ZB-1011",
            "Préfabriqués usine",
        ];
        assert_eq!(short_exits(&names), expected);
    }
}
