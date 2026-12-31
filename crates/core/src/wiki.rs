//! Images du wiki (Fandom), par son API publique : pages de quête et photos des caches.
//!
//! Seules les légendes et les adresses sont lues ici ; une image n'est téléchargée que si
//! l'utilisateur la regarde.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{Error, Fetched, Fetcher};
use crate::cache::{Store, now};
use crate::loot::cache_photos;

pub(crate) const API: &str =
    "https://escapefromtarkov.fandom.com/api.php?format=json&formatversion=2";
pub(crate) const IMAGES: &str = "https://static.wikia.nocookie.net/";
/// L'API n'accepte pas plus de titres à la fois.
const MAX_IMAGES: usize = 50;
const PREVIEW_WIDTH: u32 = 900;
const FRESH: u64 = 30 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiImage {
    /// Légende, ou nom du fichier pour une cache.
    pub caption: String,
    /// Pleine taille.
    pub url: String,
    /// Version réduite, pour l'infobulle.
    pub preview: String,
}

/// Images de la page `link`, gardées 30 jours en cache.
pub fn quest_images(
    fetcher: &dyn Fetcher,
    store: &Store,
    link: &str,
) -> Result<Vec<WikiImage>, Error> {
    let Some(page) = page_of(link) else {
        return Ok(Vec::new());
    };
    kept(store, &format!("wiki-{}", slug(&page)), || {
        download(fetcher, &page)
    })
}

/// Titre de la page d'une adresse du wiki.
pub(crate) fn page_of(link: &str) -> Option<String> {
    let (_, page) = link.split_once("/wiki/")?;
    Some(decode(page))
}

/// Titre utilisable comme nom de fichier.
pub(crate) fn slug(page: &str) -> String {
    let plain = |c: char| if c.is_alphanumeric() { c } else { '-' };
    page.chars().map(plain).collect()
}

/// Photos des caches d'une carte ; la légende est le nom du fichier. Même cache de 30 jours.
pub fn cache_images(
    fetcher: &dyn Fetcher,
    store: &Store,
    map: &str,
) -> Result<Vec<WikiImage>, Error> {
    let files = cache_photos(map).into_iter();
    let files: Vec<_> = files.map(|file| (title(&file), file)).collect();
    kept(store, &format!("wiki-caches-{map}"), || {
        addresses(fetcher, files)
    })
}

/// Fichiers du wiki choisis d'avance ; la légende est le nom donné ici. Même cache de 30 jours.
pub fn named_images(
    fetcher: &dyn Fetcher,
    store: &Store,
    name: &str,
    files: &[&str],
) -> Result<Vec<WikiImage>, Error> {
    let files = files.iter().map(|f| (title(f), (*f).to_owned())).collect();
    kept(store, &format!("wiki-{name}"), || addresses(fetcher, files))
}

pub(crate) fn kept<T: Clone + Serialize + DeserializeOwned>(
    store: &Store,
    resource: &str,
    download: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let cached = store.read(resource).and_then(|entry| {
        let images: T = serde_json::from_slice(&entry.body).ok()?;
        Some((images, entry.fetched_at))
    });
    if let Some((images, date)) = &cached
        && now().saturating_sub(*date) < FRESH
    {
        return Ok(images.clone());
    }
    match download() {
        Ok(images) => {
            if let Ok(body) = serde_json::to_vec(&images) {
                let _ = store.write(resource, &body, None);
            }
            Ok(images)
        }
        Err(error) => cached.map(|(images, _)| images).ok_or(error),
    }
}

fn download(fetcher: &dyn Fetcher, page: &str) -> Result<Vec<WikiImage>, Error> {
    let page = encode(page);
    let url = format!("{API}&action=parse&prop=wikitext&redirects=1&page={page}");
    let answer = get(fetcher, &url)?;
    let mut files = gallery(answer["parse"]["wikitext"].as_str().unwrap_or_default());
    files.truncate(MAX_IMAGES);
    addresses(fetcher, files)
}

/// Adresses de fichiers donnés avec leur légende ; ceux que le wiki n'a plus sont omis.
pub(crate) fn addresses(
    fetcher: &dyn Fetcher,
    files: Vec<(String, String)>,
) -> Result<Vec<WikiImage>, Error> {
    let mut images = Vec::new();
    for files in files.chunks(MAX_IMAGES) {
        images.extend(some_addresses(fetcher, files)?);
    }
    Ok(images)
}

fn some_addresses(
    fetcher: &dyn Fetcher,
    files: &[(String, String)],
) -> Result<Vec<WikiImage>, Error> {
    let titles: Vec<_> = files.iter().map(|(f, _)| format!("File:{f}")).collect();
    let titles = encode(&titles.join("|"));
    let url = format!(
        "{API}&action=query&prop=imageinfo&iiprop=url&iiurlwidth={PREVIEW_WIDTH}&titles={titles}"
    );
    let answer = get(fetcher, &url)?;
    let pages = answer["query"]["pages"].as_array();
    let address = |file: &str| {
        let title = format!("File:{file}");
        let page = pages?.iter().find(|p| p["title"] == title.as_str())?;
        let info = &page["imageinfo"][0];
        let url = info["url"].as_str()?;
        let preview = info["thumburl"].as_str().unwrap_or(url);
        let safe = url.starts_with(IMAGES) && preview.starts_with(IMAGES);
        safe.then(|| (url.to_owned(), preview.to_owned()))
    };
    let images = files.iter().filter_map(|(file, caption)| {
        let (url, preview) = address(file)?;
        Some(WikiImage {
            caption: caption.clone(),
            url,
            preview,
        })
    });
    Ok(images.collect())
}

pub(crate) fn get(fetcher: &dyn Fetcher, url: &str) -> Result<Value, Error> {
    let bytes = match fetcher.fetch(url, None)? {
        Fetched::Body { bytes, .. } => bytes,
        Fetched::NotModified => Vec::new(),
    };
    serde_json::from_slice(&bytes).map_err(|source| Error::Parse {
        what: "wiki",
        source,
    })
}

/// Fichiers et légendes des balises `<gallery>`, dans l'ordre de la page.
fn gallery(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for part in text.split("<gallery").skip(1) {
        let Some((_, body)) = part.split_once('>') else {
            continue;
        };
        let body = body.split("</gallery>").next().unwrap_or_default();
        for line in body.lines() {
            let (file, caption) = line.split_once('|').unwrap_or((line, ""));
            let file = file.trim();
            let file = file.strip_prefix("File:").or(file.strip_prefix("Image:"));
            let Some(file) = file.map(title).filter(|f| !f.is_empty()) else {
                continue;
            };
            let mut caption = plain(caption);
            if caption.is_empty() {
                let name = file
                    .rsplit_once('.')
                    .map_or(file.as_str(), |(name, _)| name);
                caption = name.to_owned();
            }
            found.push((file, caption));
        }
    }
    found
}

/// Forme que l'API donne aux titres : espaces, et majuscule au début.
pub(crate) fn title(name: &str) -> String {
    let name = name.replace('_', " ");
    let mut chars = name.trim().chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

/// Retire la mise en forme du wiki : `[[Page|texte]]`, `'''gras'''`, balises.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(['[', '<']) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let (open, close) = if rest.starts_with("[[") {
            (2, "]]")
        } else if rest.starts_with('<') {
            (1, ">")
        } else {
            (0, "")
        };
        match rest[open..].split_once(close) {
            Some((inside, after)) if open > 0 => {
                if open == 2 {
                    out.push_str(inside.rsplit('|').next().unwrap_or_default());
                } else {
                    out.push(' ');
                }
                rest = after;
            }
            _ => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("'''", "").replace("''", "");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let code = bytes.get(i + 1..i + 3).filter(|_| bytes[i] == b'%');
        let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    const PAGE: &str = "avant [[File:Icone.png]]\n<gallery widths=\"300\">\nFile:docs_0048.png|The ''folder'' in the [[Customs|cabin]]<br>here\n\nImage:Sans legende.PNG\n</gallery> fin";

    #[test]
    fn galleries() {
        let found = gallery(PAGE);
        let expected = [
            ("Docs 0048.png", "The folder in the cabin here"),
            ("Sans legende.PNG", "Sans legende"),
        ];
        let expected = expected.map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(found, expected);
        assert_eq!(plain("a [b] < c [[d"), "a [b] < c [[d");
    }

    #[test]
    fn percent_codes() {
        assert_eq!(decode("L%27%C3%A9t%C3%A9_100%"), "L'été_100%");
        assert_eq!(encode("L'é &+"), "L%27%C3%A9%20%26%2B");
    }

    struct Fake(Mutex<Vec<String>>);

    impl Fetcher for Fake {
        fn fetch(&self, url: &str, _: Option<&str>) -> Result<Fetched, Error> {
            self.0.lock().unwrap().push(url.to_owned());
            let body = if url.contains("action=parse") {
                serde_json::json!({"parse": {"wikitext": PAGE}})
            } else {
                serde_json::json!({"query": {"pages": [
                    {"title": "File:Sans legende.PNG", "missing": true},
                    {"title": "File:Docs 0048.png", "imageinfo": [{"url": format!("{IMAGES}a.png"), "thumburl": format!("{IMAGES}a-900.png")}]}
                ]}})
            };
            let bytes = body.to_string().into_bytes();
            Ok(Fetched::Body { bytes, etag: None })
        }
    }

    #[test]
    fn images_are_cached() {
        let dir = tempfile::tempdir().unwrap();
        let (fake, store) = (Fake(Mutex::default()), Store::new(dir.path()));
        for _ in 0..2 {
            let images = quest_images(&fake, &store, "https://x/wiki/Pets_Won%27t").unwrap();
            assert_eq!(images.len(), 1);
            assert_eq!(images[0].url, format!("{IMAGES}a.png"));
            assert_eq!(images[0].preview, format!("{IMAGES}a-900.png"));
        }
        let requests = fake.0.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].ends_with("&page=Pets_Won%27t"));
    }
}
