//! Extractions du joueur, retrouvées dans la liste que le jeu affiche en début de partie.
//!
//! Le texte lu à l'écran est approximatif et entouré d'autres choses (« EXFIL01 », minuteur) : il
//! est comparé aux seuls noms de la carte.

use std::time::Duration;

use crate::game::{GameMap, Kind, Marker};
use crate::raid::Side;

/// « EXFIL01 » et le minuteur, à peu près : au-delà, la ligne parle d'autre chose.
const MAX_AROUND: usize = 16;

/// Sans accents, espaces ni ponctuation ; les lettres que l'OCR prend pour des chiffres, et
/// l'inverse, sont confondues.
pub(crate) fn simplify(text: &str) -> Vec<char> {
    let mut out = Vec::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'i' | 'l' | 'ı' => '1',
            'ô' | 'ö' | 'o' => '0',
            'ù' | 'û' | 'ü' => 'u',
            'œ' => {
                out.push('0');
                'e'
            }
            c if c.is_ascii_alphanumeric() => c,
            _ => continue,
        };
        out.push(c);
    }
    out
}

/// Nombre de fautes entre `name` et la partie de `line` qui lui ressemble le plus.
pub(crate) fn mistakes(name: &[char], line: &[char]) -> usize {
    let mut row = vec![0; line.len() + 1];
    for (i, a) in name.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in line.iter().enumerate() {
            let replaced = diagonal + usize::from(a != b);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row.into_iter().min().unwrap_or(name.len())
}

/// Ressemblance entre un nom et une ligne ; 0 si ce n'est pas lui.
fn score(name: &str, line: &[char]) -> usize {
    let digits = name.chars().any(|c| c.is_ascii_digit());
    let name = simplify(name);
    if name.is_empty() || line.len() > name.len() + MAX_AROUND {
        return 0;
    }
    // « D-2 » : trop court pour être cherché n'importe où.
    if name.len() < 4 {
        let found = line.ends_with(&name) || line.starts_with(&name);
        return if found { name.len() } else { 0 };
    }
    // « ZB-1011 » et « ZB-1013 » ne diffèrent que d'un chiffre.
    let allowed = match name.len() {
        length if digits && length < 12 => 0,
        length => length / 6,
    };
    let mistakes = mistakes(&name, line);
    if mistakes > allowed {
        return 0;
    }
    name.len() - mistakes
}

fn best<'a>(
    markers: impl Iterator<Item = &'a Marker>,
    line: &[char],
) -> Option<(usize, &'a Marker)> {
    let scored = markers.map(|marker| {
        let scores = marker.names.iter().map(|name| score(name, line));
        (scores.max().unwrap_or(0), marker)
    });
    scored
        .filter(|(score, _)| *score > 0)
        .max_by_key(|(score, _)| *score)
}

/// Clés des extractions citées par ces lignes. PMC ou Scav : l'équipe qui explique le mieux
/// l'ensemble, car certains noms existent des deux côtés ; à égalité, celle du camp déjà connu.
pub fn listed_extracts(
    map: &GameMap,
    lines: &[String],
    known: Option<Side>,
) -> Vec<(Kind, String)> {
    let lines: Vec<_> = lines.iter().map(|line| simplify(line)).collect();
    // Un nom trop long peut passer à la ligne.
    let pairs = lines.windows(2).map(|pair| pair.concat());
    let all: Vec<_> = lines.iter().cloned().chain(pairs).collect();
    let team = |own: Kind| {
        // Les transits ne sont pas filtrés, mais leur nom ressemble parfois à celui d'une sortie.
        let kinds = [own, Kind::ExtractShared, Kind::Transit];
        let (mut total, mut found) = (0, Vec::new());
        for line in &all {
            let markers = map.markers.iter().filter(|m| kinds.contains(&m.kind));
            let Some((score, marker)) = best(markers, line) else {
                continue;
            };
            let key = (marker.kind, marker.key.clone());
            if marker.kind != Kind::Transit && !found.contains(&key) {
                total += score;
                found.push(key);
            }
        }
        (total, found)
    };
    let (pmc, scav) = (team(Kind::ExtractPmc), team(Kind::ExtractScav));
    let even = scav.0 == pmc.0 && known == Some(Side::Scav);
    if scav.0 > pmc.0 || even {
        scav.1
    } else {
        pmc.1
    }
}

/// Temps restant de la partie, écrit avec la liste. Une sortie peut avoir le sien, toujours plus
/// court : le plus long l'emporte.
pub fn raid_time(lines: &[String]) -> Option<Duration> {
    let clocks = lines.iter().flat_map(|line| {
        let parts = line.split(|c: char| !c.is_ascii_digit() && !matches!(c, ':' | '.'));
        parts.filter_map(clock)
    });
    clocks.max()
}

/// « 00:38:24 », avec ou sans fraction. L'OCR perd parfois un séparateur, ou en change.
fn clock(text: &str) -> Option<Duration> {
    /// Aucune partie n'est plus longue ; en dessous, c'est le compte à rebours du départ.
    const RANGE: std::ops::RangeInclusive<u64> = 60..=5400;
    if !text.contains([':', '.']) {
        return None;
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let short = text.trim_matches([':', '.']);
    let (hours, rest) = match digits.len() {
        6 | 9 => (digits.get(..2)?, digits.get(2..6)?),
        5 if digits.starts_with('0') => (digits.get(..1)?, digits.get(1..)?),
        // « 38:24 » : quatre chiffres se lisent partout, d'où la forme exacte.
        4 if short.len() == 5 && short.get(2..3) == Some(":") => ("0", digits.as_str()),
        _ => return None,
    };
    let number = |text: &str| text.parse::<u64>().ok();
    let (hours, minutes, seconds) = (number(hours)?, number(&rest[..2])?, number(&rest[2..])?);
    let total = hours * 3600 + minutes * 60 + seconds;
    (minutes < 60 && seconds < 60 && RANGE.contains(&total)).then(|| Duration::from_secs(total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Pos;

    #[test]
    fn the_time_left_is_read_among_other_texts() {
        let read = |lines: &[&str]| {
            let lines: Vec<_> = lines.iter().map(|l| (*l).to_owned()).collect();
            raid_time(&lines).map(|t| t.as_secs())
        };
        let left = Some(38 * 60 + 24);
        for line in [
            "00:38:24",
            "0:38:24",
            "9 00:38:24",
            "00.38:24",
            "00:3824",
            "00:38:24.512",
            "38:24",
        ] {
            assert_eq!(read(&[line]), left, "{line}");
        }
        // Le minuteur d'une sortie est plus court que celui de la partie.
        assert_eq!(read(&["EXFIL02 V-Ex 00:01:30", "00:38:24"]), left);
        for line in [
            "",
            "1.4.0.0.49581",
            "273.35",
            "102.03",
            "13.22",
            "00:00:09",
            "00:75:10",
            "003824",
            "é:é",
        ] {
            assert_eq!(read(&[line]), None, "{line}");
        }
    }

    fn map() -> GameMap {
        let marker = |kind, key: &str, names: &[&str]| Marker {
            kind,
            key: key.to_owned(),
            name: names[0].to_owned(),
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            pos: Pos::default(),
            bottom: 0.0,
            top: 0.0,
            spawn: None,
            outline: Vec::new(),
        };
        use Kind::{ExtractPmc as Pmc, ExtractScav as Scav, ExtractShared as Shared, Transit};
        GameMap {
            id: String::new(),
            name: String::new(),
            normalized_name: String::new(),
            name_id: None,
            scene_path: None,
            bosses: Vec::new(),
            containers: Vec::new(),
            markers: vec![
                marker(Pmc, "cross", &["Carrefour", "Crossroads"]),
                marker(Pmc, "1011", &["ZB-1011"]),
                marker(Pmc, "1013", &["ZB-1013"]),
                marker(Pmc, "ruaf", &["Barrage RUAF", "RUAF Roadblock"]),
                marker(Pmc, "gas", &["Ancienne station-service", "Old Gas Station"]),
                marker(
                    Pmc,
                    "path",
                    &["Sentier vers le phare", "Path to Lighthouse"],
                ),
                marker(Pmc, "d2", &["D-2"]),
                marker(Pmc, "road", &["Route vers les douanes", "Road to Customs"]),
                marker(Scav, "ruaf_s", &["Barrage RUAF", "RUAF Roadblock"]),
                marker(Scav, "light_s", &["Phare", "Lighthouse"]),
                marker(Scav, "port_s", &["Rails vers le port", "Railroad to Port"]),
                marker(Shared, "boiler", &["Sous-sol de la chaufferie (Co-Op)"]),
                marker(
                    Transit,
                    "t",
                    &["Transit vers les douanes", "Transit to Customs"],
                ),
            ],
        }
    }

    fn keys(lines: &[&str]) -> Vec<String> {
        let lines: Vec<_> = lines.iter().map(|l| (*l).to_owned()).collect();
        let found = listed_extracts(&map(), &lines, None);
        found.into_iter().map(|(_, key)| key).collect()
    }

    #[test]
    fn a_name_of_both_sides_follows_the_known_one() {
        let read = |line: &str, known| {
            let found = listed_extracts(&map(), &[line.to_owned()], known);
            found.into_iter().map(|(_, key)| key).collect::<Vec<_>>()
        };
        assert_eq!(read("Barrage RUAF", None), ["ruaf"]);
        assert_eq!(read("Barrage RUAF", Some(Side::Pmc)), ["ruaf"]);
        assert_eq!(read("Barrage RUAF", Some(Side::Scav)), ["ruaf_s"]);
        // Un nom propre à un camp l'emporte sur ce qui était supposé.
        assert_eq!(read("Carrefour", Some(Side::Scav)), ["cross"]);
    }

    #[test]
    fn pmc_list() {
        let lines = [
            "Trouvez un point d'extraction",
            "00:39:47",
            "EXFIL01 CARREFOUR",
            "EXFIL02 ZB-1O11 ??:??:??",
            "EXFIL03",
            "Barrage RUAF",
            "ANCIENNE STATlON-SERVlCE",
            "EXFIL05 Sentier vers le phare",
            "EXFIL06 D-2",
            "Transit vers les douanes",
        ];
        assert_eq!(keys(&lines), ["cross", "1011", "ruaf", "gas", "path", "d2"]);
        assert_eq!(keys(&["Sous-sol de la", "chaufferie (Co-op)"]), ["boiler"]);
        // Jeu en anglais, carte en français.
        assert_eq!(
            keys(&["EXFIL01 Crossroads", "Old Gas Station"]),
            ["cross", "gas"]
        );
    }

    #[test]
    fn scav_list_and_unrelated_text() {
        assert_eq!(
            keys(&["RUAF Roadblock", "Lighthouse", "Railroad to Port"]),
            ["ruaf_s", "light_s", "port_s"]
        );
        // Un chiffre douteux ne désigne aucune des deux.
        assert!(keys(&["ZB-1017"]).is_empty());
        let quest = "Objectif : trouver le chef scav près de l'ancienne station-service, au sud";
        assert!(keys(&[quest, "60 FPS", "Mhaw"]).is_empty());
    }
}
