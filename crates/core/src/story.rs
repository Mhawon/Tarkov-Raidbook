//! Chapitres de l'histoire. Les données de tarkov.dev ne les ont pas : l'avancement vient de ce qui
//! est lu dans le jeu, et le guide de la page du chapitre sur le wiki.

use serde::{Deserialize, Serialize};

use crate::api::{Error, Fetcher};
use crate::article::{Block, Span, blocks, heading, locate, spans, without_comments};
use crate::cache::Store;
use crate::screen::same_name;
use crate::wiki::{API, WikiImage, addresses, encode, get, kept, slug, title};

/// Une page en demande rarement plus de cent.
const MAX_IMAGES: usize = 300;

/// Un chapitre ; `english` est aussi le titre de sa page sur le wiki, sauf exception.
#[derive(Debug, PartialEq, Eq)]
pub struct Chapter {
    pub id: &'static str,
    pub french: &'static str,
    pub english: &'static str,
    /// Début des noms de ses images sur le wiki.
    art: &'static str,
}

const fn chapter(id: &'static str, french: &'static str, english: &'static str) -> Chapter {
    Chapter {
        id,
        french,
        english,
        art: english,
    }
}

/// Le premier est donné au début du jeu, les autres se trouvent dans n'importe quel ordre. « Le
/// Ticket » mène aux fins.
pub static CHAPTERS: [Chapter; 10] = [
    chapter("tour", "Excursion", "Tour"),
    chapter("falling-skies", "Tombé du ciel", "Falling Skies"),
    chapter("batya", "Batya", "Batya"),
    chapter("unheard", "L'Unheard", "The Unheard"),
    chapter("blue-fire", "Flammes bleues", "Blue Fire"),
    chapter("already-here", "Ils sont déjà là", "They Are Already Here"),
    chapter("witness", "Témoin accidentel", "Accidental Witness"),
    Chapter {
        id: "labyrinth",
        french: "Le Labyrinthe",
        english: "The Labyrinth",
        art: "The Labyrinth Chapter",
    },
    chapter("boreas", "Boreas", "Boreas"),
    chapter("ticket", "Le Ticket", "The Ticket"),
];

impl Chapter {
    /// Page du wiki. « The Labyrinth » est d'abord une carte.
    pub fn page(&self) -> String {
        match self.id {
            "labyrinth" => format!("{} (story chapter)", self.english),
            _ => self.english.to_owned(),
        }
    }

    pub fn wiki(&self) -> String {
        let page = self.page().replace(' ', "_");
        format!("https://escapefromtarkov.fandom.com/wiki/{page}")
    }

    pub fn known(id: &str) -> Option<&'static Self> {
        CHAPTERS.iter().find(|c| c.id == id)
    }

    /// Chapitre nommé par cette ligne, dans l'une ou l'autre langue.
    pub fn named(line: &str) -> Option<&'static Self> {
        let is = |c: &&Self| same_name(c.french, line) || same_name(c.english, line);
        CHAPTERS.iter().find(is).or_else(|| Self::begun(line))
    }

    /// Seul chapitre dont le nom commence par ces mots : une illustration claire cache parfois la
    /// fin du titre.
    fn begun(line: &str) -> Option<&'static Self> {
        let line = line.trim().to_lowercase();
        if line.chars().count() < 5 {
            return None;
        }
        let begins = |name: &str| {
            let name = name.to_lowercase();
            name.strip_prefix(&line)
                .is_some_and(|end| end.starts_with(' '))
        };
        let mut found = CHAPTERS
            .iter()
            .filter(|c| begins(c.french) || begins(c.english));
        found.next().filter(|_| found.next().is_none())
    }
}

/// État d'une étape, d'après sa case dans le jeu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    #[default]
    Todo,
    Done,
    /// Tiret rouge : laissée de côté, ou devenue inutile.
    Skipped,
    /// Croix rouge.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoryStep {
    pub text: String,
    /// Phrase en petit sous l'étape.
    pub hint: String,
    pub state: StepState,
    /// Fait et demandé.
    pub count: Option<(u32, u32)>,
    /// Aucune valeur tant que le titre de la liste n'a pas été vu.
    pub optional: Option<bool>,
}

/// Chapitre commencé, tel que le jeu le montre.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChapterRecord {
    /// Nom écrit dans le jeu, utile quand le chapitre n'est pas connu.
    pub name: String,
    pub done: bool,
    /// Pendant une lecture : `done` a été reconnu à l'écran.
    #[serde(skip)]
    pub sure: bool,
    /// Dans l'ordre du jeu : la plus récente en premier.
    pub steps: Vec<StoryStep>,
}

impl StoryStep {
    /// La même étape, relue. Une étape terminée ne redevient pas à faire : c'est alors une autre,
    /// du même texte, comme « Attendre les informations de Prapor ».
    fn follows(&self, old: &Self) -> bool {
        let sides = self.optional.zip(old.optional);
        (old.state == StepState::Todo || self.state != StepState::Todo)
            && sides.is_none_or(|(a, b)| a == b)
            && same_name(&old.text, &self.text)
    }

    fn update(&mut self, seen: &Self) {
        self.state = seen.state;
        self.count = seen.count.or(self.count);
        self.optional = seen.optional.or(self.optional);
        if !seen.hint.is_empty() {
            self.hint.clone_from(&seen.hint);
        }
    }
}

impl ChapterRecord {
    /// Étapes principales terminées, et leur nombre. Celles laissées de côté ne comptent pas.
    pub fn progress(&self) -> (usize, usize) {
        let main = self.steps.iter().filter(|s| s.optional != Some(true));
        let count = |state| main.clone().filter(|s| s.state == state).count();
        let done = count(StepState::Done);
        (done, done + count(StepState::Todo))
    }

    /// Ajoute ce que montre l'écran : une partie de la liste, dans l'ordre. Ce qui était déjà
    /// connu et n'est pas visible reste.
    pub fn merge(&mut self, seen: &[StoryStep]) {
        let old = std::mem::take(&mut self.steps);
        let (tall, wide) = (old.len(), seen.len());
        // Alignement des deux listes, depuis la fin : le plus d'étapes communes, puis le moins de
        // trous. Ce qui dépasse à un bout n'en est pas un, c'est le défilement.
        const SAME: i32 = 1000;
        let same: Vec<bool> = old
            .iter()
            .flat_map(|o| seen.iter().map(|s| s.follows(o)))
            .collect();
        let mut best = vec![0_i32; (tall + 1) * (wide + 1)];
        let at = |i: usize, j: usize| i * (wide + 1) + j;
        // Intérêt de passer une ligne vue, ou une ligne connue.
        let pass_seen = |best: &[i32], i, j| best[at(i, j + 1)] - i32::from(i > 0 && i < tall);
        let pass_old = |best: &[i32], i, j| best[at(i + 1, j)] - i32::from(j > 0 && j < wide);
        for i in (0..tall).rev() {
            for j in (0..wide).rev() {
                let mut most = pass_seen(&best, i, j).max(pass_old(&best, i, j));
                if same[i * wide + j] {
                    most = most.max(best[at(i + 1, j + 1)] + SAME);
                }
                best[at(i, j)] = most;
            }
        }
        let (mut i, mut j) = (0, 0);
        // Étape, vue à l'instant, déjà connue.
        let mut all: Vec<(StoryStep, bool, bool)> = Vec::new();
        while i < tall || j < wide {
            let most = best[at(i, j)];
            if i < tall && j < wide && same[i * wide + j] && most == best[at(i + 1, j + 1)] + SAME {
                let mut step = old[i].clone();
                step.update(&seen[j]);
                all.push((step, true, true));
                (i, j) = (i + 1, j + 1);
            } else if j < wide && (i == tall || most == pass_seen(&best, i, j)) {
                all.push((seen[j].clone(), true, false));
                j += 1;
            } else {
                all.push((old[i].clone(), false, true));
                i += 1;
            }
        }
        // Terminée, une étape change de place : l'ancienne ligne est alors en trop.
        let moved: Vec<StoryStep> = all
            .iter()
            .filter(|(_, seen, known)| *seen && !known)
            .map(|(step, ..)| step.clone())
            .collect();
        for step in moved {
            let gone = |(old, seen, _): &(StoryStep, bool, bool)| !seen && step.follows(old);
            if let Some(at) = all.iter().position(gone) {
                all.remove(at);
            }
        }
        self.steps = all.into_iter().map(|(step, ..)| step).collect();
        // Titre de la liste hors de l'écran : comme l'étape d'au-dessus.
        let mut above = None;
        for step in &mut self.steps {
            step.optional = step.optional.or(above);
            above = step.optional;
        }
    }
}

/// Une partie du guide, sous son titre.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Part {
    /// Fin à laquelle elle mène, dans « Le Ticket » ; vide si elle est commune.
    pub ending: String,
    pub title: Vec<Span>,
    pub blocks: Vec<Block>,
}

/// Page d'un chapitre sur le wiki, en anglais.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StoryPage {
    /// Comment commencer le chapitre.
    pub start: Vec<Block>,
    pub steps: Vec<Block>,
    pub guide: Vec<Part>,
}

/// Lit la page du chapitre, gardée 30 jours en cache.
pub fn story_page(
    fetcher: &dyn Fetcher,
    store: &Store,
    chapter: &Chapter,
) -> Result<StoryPage, Error> {
    let page = chapter.page();
    kept(store, &format!("chapter-{}", slug(&page)), || {
        let read = |page: &str| -> Result<String, Error> {
            let page = encode(page);
            let url = format!("{API}&action=parse&prop=wikitext&redirects=1&page={page}");
            let answer = get(fetcher, &url)?;
            let text = answer["parse"]["wikitext"].as_str();
            Ok(text.unwrap_or_default().to_owned())
        };
        let mut text = read(&page)?;
        for (call, name) in included(&text) {
            let inside = read(&format!("Template:{name}"))?;
            let ending = name.rsplit_once(" Section ").map_or("", |(_, n)| n);
            let ending = ending.trim_end_matches(" Guide");
            text = text.replace(&call, &format!("=={ENDING}{ending}==\n{inside}"));
        }
        let mut page = parse(&text);
        let mut lists = vec![&mut page.start, &mut page.steps];
        lists.extend(page.guide.iter_mut().map(|part| &mut part.blocks));
        locate(fetcher, &mut lists, MAX_IMAGES)?;
        page.guide.retain(|part| !part.blocks.is_empty());
        Ok(page)
    })
}

/// Icône et bannière de chaque chapitre ; la légende est `Chapter::id`, suivi de `BANNER`.
pub fn story_art(fetcher: &dyn Fetcher, store: &Store) -> Result<Vec<WikiImage>, Error> {
    kept(store, "wiki-story", || {
        let files = CHAPTERS.iter().flat_map(|c| {
            [("Icon", ""), ("Banner", BANNER)].map(|(kind, end)| {
                let file = title(&format!("{} {kind}.png", c.art));
                (file, format!("{}{end}", c.id))
            })
        });
        addresses(fetcher, files.collect())
    })
}

/// Fin de la légende d'une bannière.
pub const BANNER: &str = ":banner";

/// Titre donné ici au guide d'une fin.
const ENDING: &str = "ending:";

/// Morceaux de guide rangés dans une autre page, comme les fins du « Ticket » : l'appel et son nom.
fn included(text: &str) -> Vec<(String, String)> {
    let calls = text.lines().map(str::trim);
    let names = calls.filter_map(|call| {
        let name = call.strip_prefix("{{")?.strip_suffix("}}")?;
        (name.contains(" Section ") && !name.contains(['|', '{']))
            .then(|| (call.to_owned(), name.to_owned()))
    });
    names.collect()
}

/// Tableaux d'objets en lignes de liste : quantité, objet, trouvé en partie, remarque.
fn tables_as_lists(text: &str) -> String {
    let mut out = String::new();
    // Titres des colonnes, puis cases de la ligne en cours.
    let mut table: Option<(Vec<String>, Vec<String>)> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("{|") {
            table = Some(Default::default());
            continue;
        }
        let Some((titles, cells)) = &mut table else {
            out.push_str(line);
            out.push('\n');
            continue;
        };
        if line.starts_with("|-") || line.starts_with("|}") {
            if !titles.is_empty() {
                out.push_str(&item_line(titles, cells));
            } else if cells.iter().any(|c| c == "Item name") {
                *titles = std::mem::take(cells);
            }
            cells.clear();
            if line.starts_with("|}") {
                table = None;
            }
        } else if let Some(cell) = line.strip_prefix(['|', '!']) {
            // « style="…" | contenu »
            let cell = match cell.split_once('|') {
                Some((style, cell)) if style.contains('=') && !style.contains("[[") => cell,
                _ => cell,
            };
            cells.push(cell.trim().to_owned());
        } else if let Some(cell) = cells.last_mut() {
            cell.push(' ');
            cell.push_str(line.trim_start_matches('*').trim());
        }
    }
    out
}

fn item_line(titles: &[String], cells: &[String]) -> String {
    let cell = |name: &str| {
        let at = titles.iter().position(|t| t.contains(name))?;
        cells.get(at).map(String::as_str).filter(|c| !c.is_empty())
    };
    let Some(item) = cell("Item name") else {
        return String::new();
    };
    let mut line = match cell("Amount") {
        Some(amount) => format!("* {amount}x {item}"),
        None => format!("* {item}"),
    };
    if cell("in raid").is_some_and(|c| c.contains("Yes")) {
        line.push_str(" ([[Found in raid]])");
    }
    if let Some(note) = cell("Notes") {
        line.push_str(" - ");
        line.push_str(note);
    }
    line + "\n"
}

fn parse(text: &str) -> StoryPage {
    let mut page = StoryPage::default();
    let text = tables_as_lists(&without_comments(text));
    let mut section = String::new();
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines().chain(["==fin=="]) {
        if let Some(name) = heading(line.trim(), 2) {
            let lines = std::mem::take(&mut lines);
            match section.as_str() {
                "requirements" => page.start = blocks(&lines),
                "objectives" => page.steps = blocks(&lines),
                "guide" | "chapter guide" | "terminal guide" | "rewards" => {
                    page.guide.extend(parts(&section, "", &lines));
                }
                name => {
                    if let Some(ending) = name.strip_prefix(ENDING) {
                        page.guide.extend(parts("guide", ending, &lines));
                    }
                }
            }
            section = name.to_lowercase();
        } else {
            lines.push(line);
        }
    }
    page
}

/// Coupe une section à ses titres de premier niveau.
fn parts(section: &str, ending: &str, lines: &[&str]) -> Vec<Part> {
    let mut all = Vec::new();
    let mut name = section[..1].to_uppercase() + &section[1..];
    let mut own: Vec<&str> = Vec::new();
    for line in lines.iter().copied().chain(["===fin==="]) {
        if let Some(next) = heading(line.trim(), 3) {
            let blocks = blocks(&std::mem::take(&mut own));
            if !blocks.is_empty() {
                let title = spans(&without_files(&name));
                all.push(Part {
                    ending: ending.to_owned(),
                    title,
                    blocks,
                });
            }
            name = next.to_owned();
        } else {
            own.push(line);
        }
    }
    all
}

/// Retire les images d'un titre, comme les icônes des fins.
fn without_files(text: &str) -> String {
    let mut parts = text.split("[[File:");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(part.split_once("]]").map_or("", |(_, after)| after));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use StepState::{Done, Skipped, Todo};

    fn step(text: &str, state: StepState) -> StoryStep {
        StoryStep {
            text: text.into(),
            state,
            ..StoryStep::default()
        }
    }

    fn texts(record: &ChapterRecord) -> Vec<&str> {
        record.steps.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn items_of_a_table() {
        let text = r#"{|class="wikitable"
! colspan="5" |Related Quest Items
|-
!Icon
!Item name
!Amount
!Requirement
!'''[[Found in raid|Find in raid]]'''
!Notes
|-
![[File:Toolsicon.png|link=Toolset]]
|[[Toolset]]
|2
|Handover item
!<font color="red">Yes</font>
|Can be crafted.
|-
![[File:dollarsicon.png|link=Dollars]]
| style="text-align: center;" |[[Dollars]]
|2,000
|Handover item
!<font color="green">No</font>
|Only if:
* Alone.
|}
Then go."#;
        assert_eq!(
            tables_as_lists(text).lines().collect::<Vec<_>>(),
            [
                "* 2x [[Toolset]] ([[Found in raid]]) - Can be crafted.",
                "* 2,000x [[Dollars]] - Only if: Alone.",
                "Then go.",
            ]
        );
    }

    #[test]
    fn a_title_cut_short() {
        let id = |line| Chapter::named(line).map(|c| c.id);
        assert_eq!(id("Flammes"), Some("blue-fire"));
        assert_eq!(id("They Are"), Some("already-here"));
        assert_eq!(id("Le"), None);
        assert_eq!(id("Flam"), None);
        assert_eq!(id("Annexes"), None);
    }

    #[test]
    fn names_a_chapter() {
        let id = |line| Chapter::named(line).map(|c| c.id);
        assert_eq!(id("Tombé du ciel"), Some("falling-skies"));
        assert_eq!(id("TOMBE DU CIEL"), Some("falling-skies"));
        assert_eq!(id("Tour"), Some("tour"));
        assert_eq!(id("The Labyrinth"), Some("labyrinth"));
        assert_eq!(id("Nouveau chapitre"), None);
    }

    #[test]
    fn scrolling_rebuilds_the_list() {
        let mut record = ChapterRecord::default();
        let wait = "Attendez les informations de Prapor";
        record.merge(&[step("Fouillez le labo", Todo), step(wait, Done)]);
        record.merge(&[
            step(wait, Done),
            step("Parlez à Skier", Done),
            step(wait, Done),
            step("Trouvez l'avion", Done),
        ]);
        let all = [
            "Fouillez le labo",
            wait,
            "Parlez à Skier",
            wait,
            "Trouvez l'avion",
        ];
        assert_eq!(texts(&record), all);
        // Relue en partie, avec une faute : rien ne change.
        record.merge(&[step("Parlez à Skler", Done), step(wait, Done)]);
        assert_eq!(texts(&record), all);
        // Une nouvelle étape du même texte arrive en tête, et la première change de place.
        record.merge(&[
            step(wait, Todo),
            step(wait, Done),
            step("Fouillez le labo", Done),
            step("Parlez à Skier", Done),
        ]);
        let all = [
            wait,
            wait,
            "Fouillez le labo",
            "Parlez à Skier",
            wait,
            "Trouvez l'avion",
        ];
        assert_eq!(texts(&record), all);
        assert_eq!(record.progress(), (5, 6));
    }

    #[test]
    fn options_do_not_count() {
        let mut record = ChapterRecord::default();
        let option = StoryStep {
            optional: Some(true),
            ..step("Trouvez la clé", Todo)
        };
        let main = StoryStep {
            optional: Some(false),
            ..step("Ouvrez la porte", Done)
        };
        record.merge(&[main, step("Entrez", Skipped), option]);
        record.merge(&[step("Trouvez la clé", Done), step("Cherchez encore", Todo)]);
        assert_eq!(record.steps[1].optional, Some(false));
        assert_eq!(record.steps[2].state, Done);
        assert_eq!(record.steps[3].optional, Some(true));
        assert_eq!(record.progress(), (1, 1));
    }

    #[test]
    fn reads_a_page() {
        let page = parse(
            "intro\n==Requirements==\nAsk [[Mechanic]].\n==Objectives==\n* Go\n** (''Optional'') Look\n\
             ===If yes [[File:Savior icon.png|74x74px|link=]]===\n* Stay\n==Guide==\n===Go===\nWalk.\n\
             {|class=\"x\"\n|-\n|5\n|}\n====Rewards====\n* 10\n===Empty===\n==See also==\nno",
        );
        assert_eq!(page.start.len(), 1);
        assert_eq!(page.steps.len(), 4);
        assert_eq!(page.guide.len(), 1);
        assert_eq!(page.guide[0].title[0].text, "Go");
        assert_eq!(page.guide[0].blocks.len(), 3);
    }
}
