//! Page du wiki d'un objet ou d'une clé : où le trouver, la porte, ce qu'il y a derrière.
//!
//! Le texte est en anglais. Il est gardé avec ses liens, pour que l'interface puisse y mettre les
//! noms du jeu dans sa langue.

use serde::{Deserialize, Serialize};

use crate::api::{Error, Fetcher};
use crate::cache::Store;
use crate::wiki::{API, WikiImage, addresses, encode, get, kept, page_of, slug, title};

/// Une page en demande rarement plus de vingt.
const MAX_IMAGES: usize = 100;
/// L'API n'accepte pas plus de titres à la fois.
const MAX_PAGES: usize = 50;

/// Morceau de phrase ; `link` est le titre de la page visée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    Heading(Vec<Span>),
    /// `depth` : 0 pour une phrase, 1 et plus dans une liste.
    Line {
        depth: u8,
        spans: Vec<Span>,
    },
    Images(Vec<WikiImage>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Article {
    /// Où trouver l'objet.
    pub found: Vec<Block>,
    pub door: Vec<Block>,
    pub inside: Vec<Block>,
    pub notes: Vec<Block>,
    pub quests: Vec<Block>,
}

/// Page `link`, gardée 30 jours en cache.
pub fn article(fetcher: &dyn Fetcher, store: &Store, link: &str) -> Result<Article, Error> {
    let Some(page) = page_of(link) else {
        return Ok(Article::default());
    };
    kept(store, &format!("article-{}", slug(&page)), || {
        let page = encode(&page);
        let url = format!("{API}&action=parse&prop=wikitext&redirects=1&page={page}");
        let answer = get(fetcher, &url)?;
        let mut article = parse(answer["parse"]["wikitext"].as_str().unwrap_or_default());
        article.locate(fetcher)?;
        Ok(article)
    })
}

/// Préfixe de la légende quand la photo montre l'intérieur et non la porte.
pub const INSIDE: &str = "inside:";

/// Photo de la porte de chaque clé d'une carte, à défaut de ce qu'il y a derrière. `keys` donne
/// l'identifiant et le nom anglais, qui est le titre de la page. La légende est l'identifiant,
/// précédé d'`INSIDE` pour l'intérieur. Même cache de 30 jours.
pub fn door_images(
    fetcher: &dyn Fetcher,
    store: &Store,
    map: &str,
    keys: &[(String, String)],
) -> Result<Vec<WikiImage>, Error> {
    kept(store, &format!("wiki-doors-{map}"), || {
        let mut files = Vec::new();
        for keys in keys.chunks(MAX_PAGES) {
            // Un titre de page ne peut pas contenir « # ».
            let titles: Vec<_> = keys
                .iter()
                .map(|(_, n)| title(&n.replace('#', "")))
                .collect();
            let wanted = encode(&titles.join("|"));
            let url = format!(
                "{API}&action=query&prop=revisions&rvprop=content&rvslots=main&redirects=1&titles={wanted}"
            );
            let query = &get(fetcher, &url)?["query"];
            for ((id, _), name) in keys.iter().zip(&titles) {
                let moved = query["redirects"].as_array().into_iter().flatten();
                let moved = moved.filter(|r| r["from"] == name.as_str());
                let name = moved
                    .filter_map(|r| r["to"].as_str())
                    .next()
                    .unwrap_or(name);
                let mut pages = query["pages"].as_array().into_iter().flatten();
                let page = pages.find(|p| p["title"] == name);
                let text =
                    page.and_then(|p| p["revisions"][0]["slots"]["main"]["content"].as_str());
                let Some((file, inside)) = text.and_then(door_shot) else {
                    continue;
                };
                let prefix = if inside { INSIDE } else { "" };
                files.push((file, format!("{prefix}{id}")));
            }
        }
        addresses(fetcher, files)
    })
}

/// Meilleure photo pour reconnaître la porte ; vrai si elle montre l'intérieur.
fn door_shot(text: &str) -> Option<(String, bool)> {
    let article = parse(text);
    let shot = |blocks: &[Block], inside: bool| {
        // La première galerie mène à la porte ; les suivantes sont d'autres chemins, ou d'autres
        // portes de la même clé.
        let galleries = blocks.iter().filter_map(|b| match b {
            Block::Images(images) => Some(images),
            _ => None,
        });
        let mut best: Option<(i32, &WikiImage)> = None;
        for (i, images) in galleries.enumerate() {
            for image in images {
                let score = shows_door(&image.caption) * 4 - i.min(3) as i32;
                // À égalité, la dernière : les galeries vont du plan à la porte.
                if best.is_none_or(|(most, _)| score >= most) {
                    best = Some((score, image));
                }
            }
        }
        best.map(|(_, image)| (image.url.clone(), inside))
    };
    shot(&article.door, false).or_else(|| shot(&article.inside, true))
}

/// 2 : la porte elle-même ; 0 : un plan ou un chemin.
fn shows_door(caption: &str) -> i32 {
    let caption = caption.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| caption.contains(w));
    if says(&["marked on", "on the map", "on map", "location"]) {
        0
    } else if says(&["hallway", "stair", "way to", "building", "outside", "outer"]) {
        1
    } else if says(&[
        "door", "lock", "safe", "intercom", "gate", "terminal", "register",
    ]) {
        3
    } else {
        2
    }
}

impl Article {
    fn locate(&mut self, fetcher: &dyn Fetcher) -> Result<(), Error> {
        let mut lists = [
            &mut self.found,
            &mut self.door,
            &mut self.inside,
            &mut self.notes,
            &mut self.quests,
        ];
        locate(fetcher, &mut lists, MAX_IMAGES)
    }
}

/// Remplace les noms de fichiers par leurs adresses ; ceux que le wiki n'a plus sont retirés.
pub(crate) fn locate(
    fetcher: &dyn Fetcher,
    lists: &mut [&mut Vec<Block>],
    most: usize,
) -> Result<(), Error> {
    let mut files: Vec<String> = Vec::new();
    for block in lists.iter().flat_map(|list| list.iter()) {
        if let Block::Images(images) = block {
            files.extend(images.iter().map(|i| i.url.clone()));
        }
    }
    files.sort();
    files.dedup();
    files.truncate(most);
    let found = addresses(fetcher, files.into_iter().map(|f| (f.clone(), f)).collect())?;
    for list in lists {
        for block in list.iter_mut() {
            if let Block::Images(images) = block {
                images.retain_mut(|image| {
                    let known = found.iter().find(|f| f.caption == image.url);
                    let Some(known) = known else { return false };
                    image.url.clone_from(&known.url);
                    image.preview.clone_from(&known.preview);
                    true
                });
            }
        }
        list.retain(|b| !matches!(b, Block::Images(images) if images.is_empty()));
    }
    Ok(())
}

/// Lit une page ; `url` contient d'abord le nom du fichier.
fn parse(text: &str) -> Article {
    let mut article = Article::default();
    let mut section: Option<&mut Vec<Block>> = None;
    let mut lines: Vec<&str> = Vec::new();
    let text = without_comments(text);
    for line in text.lines().chain(["==fin=="]) {
        let Some(name) = heading(line.trim(), 2) else {
            lines.push(line);
            continue;
        };
        let lines = std::mem::take(&mut lines);
        if let Some(list) = section {
            list.extend(blocks(&lines));
        }
        section = match name.to_lowercase().as_str() {
            "key location" | "key locations" | "location" | "locations" => Some(&mut article.found),
            "lock location" | "lock locations" => Some(&mut article.door),
            "behind the lock" | "behind the locks" => Some(&mut article.inside),
            "notes" => Some(&mut article.notes),
            "quests" | "usage" => Some(&mut article.quests),
            _ => None,
        };
    }
    article
}

/// Contenu d'une section, sans ses tableaux.
pub(crate) fn blocks(lines: &[&str]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut gallery = false;
    let mut table = false;
    for line in lines {
        let line = line.trim();
        if line.starts_with("{|") {
            table = true;
        }
        if table {
            table = !line.starts_with("|}");
            continue;
        }
        if let Some(name) = [5, 4, 3].iter().find_map(|level| heading(line, *level)) {
            let spans = spans(name);
            if !spans.is_empty() {
                blocks.push(Block::Heading(spans));
            }
            continue;
        }
        let mut line = line;
        if let Some((_, after)) = line.split_once("<gallery") {
            gallery = true;
            blocks.push(Block::Images(Vec::new()));
            line = after.split_once('>').map_or("", |(_, after)| after);
        }
        if gallery {
            let (inside, end) = match line.split_once("</gallery>") {
                Some((inside, _)) => (inside, true),
                None => (line, false),
            };
            if let (Some(image), Some(Block::Images(images))) = (picture(inside), blocks.last_mut())
            {
                images.push(image);
            }
            gallery = !end;
            continue;
        }
        let line = lone_pictures(line, &mut blocks);
        // Le menu commun à toutes les clés, les vidéos et les liens de langue.
        if line.starts_with("{{") || line.starts_with("[[Category:") || other_language(line) {
            continue;
        }
        let depth = line
            .chars()
            .take_while(|c| *c == '*' || *c == ':' || *c == '#')
            .count();
        let spans = spans(line[depth..].trim());
        let said: String = spans.iter().map(|s| s.text.as_str()).collect();
        let said = said.trim().trim_end_matches('.');
        if !matches!(said, "" | "None" | "N/A") {
            blocks.push(Block::Line {
                depth: depth.min(4) as u8,
                spans,
            });
        }
    }
    blocks.retain(|b| !matches!(b, Block::Images(images) if images.is_empty()));
    blocks
}

/// Lien vers la même page dans une autre langue, comme `[[fr:Clé]]`.
fn other_language(line: &str) -> bool {
    let link = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]"));
    let code = link.and_then(|l| l.split_once(':')).map(|(code, _)| code);
    let letters = |c: &str| c.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    code.is_some_and(|c| (2..=5).contains(&c.len()) && letters(c))
}

pub(crate) fn without_comments(text: &str) -> String {
    let mut parts = text.split("<!--");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(part.split_once("-->").map_or("", |(_, after)| after));
    }
    out
}

/// Titre de ce niveau exactement : `== Titre ==`.
pub(crate) fn heading(line: &str, level: usize) -> Option<&str> {
    let marks = "=".repeat(level);
    let name = line.strip_prefix(&marks)?.strip_suffix(&marks)?;
    (!name.starts_with('=') && !name.is_empty()).then(|| name.trim())
}

/// Ligne d'une galerie : `File:nom.png|légende`.
fn picture(line: &str) -> Option<WikiImage> {
    let (file, caption) = line.split_once('|').unwrap_or((line, ""));
    let file = file.trim();
    let file = title(file.strip_prefix("File:").or(file.strip_prefix("Image:"))?);
    if file.is_empty() {
        return None;
    }
    let caption: String = spans(caption.trim_start_matches('|'))
        .into_iter()
        .map(|s| s.text)
        .collect();
    Some(WikiImage {
        caption: caption.trim().to_owned(),
        url: file,
        preview: String::new(),
    })
}

/// Images hors d'une galerie, `[[File:nom.png|300x169px]]<br>légende` ; rend le reste de la ligne.
fn lone_pictures<'t>(line: &'t str, blocks: &mut Vec<Block>) -> &'t str {
    let Some(at) = line.find("[[File:") else {
        return line;
    };
    for part in line.split("[[File:").skip(1) {
        let Some((file, after)) = part.split_once("]]") else {
            continue;
        };
        let file = file.split('|').next().unwrap_or_default();
        let after = after.split("</div>").next().unwrap_or_default();
        let after = after.split_once("<br>").map_or("", |(_, caption)| caption);
        let Some(image) = picture(&format!("File:{file}|{after}")) else {
            continue;
        };
        match blocks.last_mut() {
            Some(Block::Images(images)) => images.push(image),
            _ => blocks.push(Block::Images(vec![image])),
        }
    }
    &line[..at]
}

/// Texte sans mise en forme, coupé à chaque lien.
pub(crate) fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['[', '<', '{']) {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let after = if let Some((inside, after)) = delimited(rest, "[[", "]]") {
            let (page, label) = inside.split_once('|').unwrap_or((inside, inside));
            let page = page.trim_start_matches(':');
            let label = if label.is_empty() { page } else { label };
            if !plain.is_empty() {
                out.push(Span {
                    text: std::mem::take(&mut plain),
                    link: None,
                });
            }
            out.push(Span {
                // Un lien a parfois sa propre mise en forme.
                text: spans(label).into_iter().map(|s| s.text).collect(),
                link: Some(title(page)),
            });
            after
        } else if let Some((tag, after)) = delimited(rest, "<", ">") {
            if tag.starts_with("br") {
                plain.push(' ');
            }
            after
        } else if let Some((_, after)) = delimited(rest, "{{", "}}") {
            after
        } else {
            plain.push_str(&rest[..1]);
            &rest[1..]
        };
        rest = after;
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Span {
            text: plain,
            link: None,
        });
    }
    for span in &mut out {
        let text = span.text.replace("'''", "").replace("''", "");
        let text = text.replace("&nbsp;", " ").replace("&amp;", "&");
        // Les espaces des bords séparent les morceaux.
        let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let edge = |on: bool| if on { " " } else { "" };
        let first = edge(text.starts_with(char::is_whitespace));
        let last = edge(!words.is_empty() && text.ends_with(char::is_whitespace));
        span.text = format!("{first}{words}{last}");
    }
    out.retain(|s| !s.text.is_empty());
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_owned();
    }
    if let Some(last) = out.last_mut() {
        last.text = last.text.trim_end().to_owned();
    }
    out.retain(|s| !s.text.is_empty());
    out
}

fn delimited<'t>(text: &'t str, open: &str, close: &str) -> Option<(&'t str, &'t str)> {
    text.strip_prefix(open)?.split_once(close)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::api::Fetched;
    use crate::wiki::IMAGES;

    const PAGE: &str = "{{Infobox key}}\nintro\n==Notes==\n* Only 5\n[[pt-br:Chave]]\n\n==Key Location==\n* In [[Jacket]]s\n\
        <!-- caché -->\n===[[Customs]]===\n** '''On''' the [[Loot#Valuables|desk]]<br>here\n\
        <div>[[File:Lone one.jpg|300x169px]]<br>The locker</div>\n\n\
        ==Lock Location==\nThe room on [[Reserve]].\n\
        <li style=\"x\"><gallery widths=\"300\">\nFile:map.png||Room location marked on map\nFile:door.png|The door\n\
        File:room.png|Hallway\n</gallery></li>\n\n==Behind the Lock==\nNone.\n\
        ==Trading==\n{|class=\"x\"\n![[File:no.png]] x1\n|}\n{{Navbox keys}}\n[[fr:Clé]]";

    fn span(text: &str, link: Option<&str>) -> Span {
        Span {
            text: text.into(),
            link: link.map(Into::into),
        }
    }

    #[test]
    fn sections_are_read() {
        let article = parse(PAGE);
        assert_eq!(article.notes.len(), 1);
        let [first, title, second, image] = &article.found[..] else {
            panic!("{:?}", article.found)
        };
        let jackets = vec![
            span("In ", None),
            span("Jacket", Some("Jacket")),
            span("s", None),
        ];
        assert_eq!(
            *first,
            Block::Line {
                depth: 1,
                spans: jackets
            }
        );
        assert_eq!(
            *title,
            Block::Heading(vec![span("Customs", Some("Customs"))])
        );
        let desk = vec![
            span("On the ", None),
            span("desk", Some("Loot#Valuables")),
            span(" here", None),
        ];
        assert_eq!(
            *second,
            Block::Line {
                depth: 2,
                spans: desk
            }
        );
        let Block::Images(images) = image else {
            panic!()
        };
        assert_eq!(
            (images[0].url.as_str(), images[0].caption.as_str()),
            ("Lone one.jpg", "The locker")
        );
        assert_eq!(article.door.len(), 2);
        assert!(article.inside.is_empty() && article.quests.is_empty());
    }

    #[test]
    fn best_shot_is_the_door() {
        assert_eq!(door_shot(PAGE), Some(("Door.png".into(), false)));
        let gallery = |captions: &[&str]| {
            let lines = captions.iter().enumerate();
            let lines: String = lines.map(|(i, c)| format!("File:{i}.png|{c}\n")).collect();
            format!("==Lock Location==\n<gallery>\n{lines}</gallery>")
        };
        let shot = |captions: &[&str]| door_shot(&gallery(captions)).unwrap().0;
        // La chambre, pas l'entrée de l'appartement.
        let names = [
            "Door to apartment 8",
            "Hallway with bedroom door marked",
            "Door to the bedroom",
        ];
        assert_eq!(shot(&names), "2.png");
        assert_eq!(shot(&["", "Building marked on map"]), "0.png");
        let inside = "==Behind the Lock==\n<gallery>\nFile:in.png|Inside\n</gallery>";
        assert_eq!(door_shot(inside), Some(("In.png".into(), true)));
        assert_eq!(door_shot("==Trivia==\nrien"), None);
    }

    struct Fake(Mutex<Vec<String>>);

    impl Fetcher for Fake {
        fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
            self.0.lock().unwrap().push(url.to_owned());
            let image = |name: &str| {
                let url = format!("{IMAGES}{name}");
                serde_json::json!({"title": format!("File:{name}"), "imageinfo": [{"url": url, "thumburl": url}]})
            };
            let page = |title: &str| serde_json::json!({"title": title, "revisions": [{"slots": {"main": {"content": PAGE}}}]});
            let body = if url.contains("prop=revisions") {
                serde_json::json!({"query": {
                    "redirects": [{"from": "Old key", "to": "New key"}],
                    "pages": [page("New key"), page("Object 11 key"), {"title": "Gone", "missing": true}]
                }})
            } else if url.contains("action=parse") {
                serde_json::json!({"parse": {"wikitext": PAGE}})
            } else {
                serde_json::json!({"query": {"pages": [image("Door.png"), image("Map.png")]}})
            };
            let bytes = body.to_string().into_bytes();
            Ok(Fetched::Body { bytes, etag: None })
        }
    }

    #[test]
    fn pages_are_cached_with_their_images() {
        let dir = tempfile::tempdir().unwrap();
        let (fake, store) = (Fake(Mutex::default()), Store::new(dir.path()));
        for _ in 0..2 {
            let article = article(&fake, &store, "https://x/wiki/RB-VO_marked_key").unwrap();
            // Le fichier disparu du wiki n'est pas montré.
            assert_eq!(article.found.len(), 3);
            let Block::Images(images) = &article.door[1] else {
                panic!()
            };
            assert_eq!(images.len(), 2);
            assert_eq!(images[1].preview, format!("{IMAGES}Door.png"));
        }
        assert_eq!(fake.0.lock().unwrap().len(), 2);
        let keys = [("a", "Old key"), ("b", "Object #11 key"), ("c", "Gone")];
        let keys = keys.map(|(id, name)| (id.to_owned(), name.to_owned()));
        let doors = door_images(&fake, &store, "customs", &keys).unwrap();
        let names: Vec<_> = doors.iter().map(|d| d.caption.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }
}
