//! Marche à suivre pour ouvrir une carte, quand tarkov.dev n'a pas encore ses quêtes. Textes
//! écrits d'après le wiki ; les noms de quêtes sont ceux du jeu en anglais.

use eframe::egui::{self, Align2, Frame, Margin, Pos2, RichText, Sense, Vec2};
use tmo_core::{Dataset, Lang};

use crate::dashboard::{Dashboard, View, line, row};
use crate::dossier::{MARGIN, portrait, section};
use crate::overlay::wake;
use crate::quest_card::paint_trader;
use crate::strip::{Pick, map_name};
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, GOLD, MUTED};
use crate::widgets::cell;

const JAEGER: &str = "5c0647fdd443bc2504c2d371";
/// Ce que `Dashboard::selected` contient quand la fiche est ouverte : aucune quête n'a ce nom.
const ID: &str = "access:end-of-the-line";
const MAP: &str = "end-of-the-line";

type Text = (&'static str, &'static str);

struct Step {
    /// Étapes de même rang : dans n'importe quel ordre.
    rank: &'static str,
    /// Suite du nom « The Guiding Hand - … ».
    name: &'static str,
    maps: &'static [&'static str],
    tasks: &'static [Text],
    opens: Option<Text>,
    /// La page du wiki a des photos.
    photos: bool,
}

const STEPS: [Step; 7] = [
    Step {
        rank: "1",
        name: "Failed Retreat",
        maps: &["reserve"],
        tasks: &[
            (
                "Jaeger au niveau de fidélité 2",
                "Jaeger at loyalty level 2",
            ),
            (
                "Inspecter la zone du transit vers Bois",
                "Investigate the Woods transit area",
            ),
            (
                "Inspecter les deux baraquements des gardes",
                "Investigate both guard barracks",
            ),
        ],
        opens: None,
        photos: true,
    },
    Step {
        rank: "2",
        name: "Trails",
        maps: &["lighthouse", "woods", "customs"],
        tasks: &[
            (
                "Phare : prendre la note sur le corps, au transit vers Littoral",
                "Lighthouse: take the note on the body, at the transit to Shoreline",
            ),
            (
                "Bois : prendre la note sur le corps, au transit vers Phare",
                "Woods: take the note on the body, at the transit to Lighthouse",
            ),
            (
                "Douanes : prendre la note sur le corps, au transit vers Réserve",
                "Customs: take the note on the body, at the transit to Reserve",
            ),
        ],
        opens: Some((
            "« In Beast's Skin », qui demande les trois épreuves 3a, 3b et 3c",
            "\"In Beast's Skin\", which asks for the three trials 3a, 3b and 3c",
        )),
        photos: true,
    },
    Step {
        rank: "3a",
        name: "The Mark",
        maps: &["lighthouse", "reserve", "shoreline"],
        tasks: &[
            (
                "Prévoir trois couteaux « Killer's knife »",
                "Bring three Killer's knives",
            ),
            (
                "Phare : en cacher un aux sacs de sable, près de la sortie Mountain Pass",
                "Lighthouse: stash one at the sandbags near the Mountain Pass exit",
            ),
            (
                "Réserve : en cacher un au bac à sable rouge, près de la sortie Cliff Descent",
                "Reserve: stash one at the red sand container near the Cliff Descent exit",
            ),
            (
                "Littoral : en cacher un à l'épicéa, près de la sortie Climber's Trail",
                "Shoreline: stash one at the spruce tree next to the Climber's Trail exit",
            ),
        ],
        opens: None,
        photos: true,
    },
    Step {
        rank: "3b",
        name: "Blind Ones",
        maps: &["woods", "lighthouse", "reserve"],
        tasks: &[(
            "Éliminer 2 PMC sans mourir, sur Bois, Phare ou Réserve",
            "Eliminate 2 PMCs without dying, on Woods, Lighthouse or Reserve",
        )],
        opens: None,
        photos: false,
    },
    Step {
        rank: "3c",
        name: "Master of The Dark",
        maps: &["woods", "interchange", "lighthouse", "customs"],
        tasks: &[(
            "Entre 22 h et 6 h, éliminer 3 cibles quelconques sur chacune des quatre cartes",
            "Between 22:00 and 06:00, eliminate any 3 targets on each of the four maps",
        )],
        opens: None,
        photos: false,
    },
    Step {
        rank: "4",
        name: "In Beast's Skin",
        maps: &[],
        tasks: &[(
            "Se termine quand les trois épreuves sont faites",
            "Completes once the three trials are done",
        )],
        opens: Some((
            "les transits de Bois vers End of the Line ; un seul membre du groupe suffit",
            "the transits from Woods to End of the Line; one group member is enough",
        )),
        photos: false,
    },
    Step {
        rank: "5",
        name: "Invitation",
        maps: &["woods", MAP],
        tasks: &[
            (
                "Entrer par un des transits de Bois : le bunker ou la montagne",
                "Enter through one of the Woods transits: the bunker or the mountain",
            ),
            (
                "Dernier message de Boris : sur une palette, dans la petite pièce sous la salle \
                 de contrôle de la gare",
                "Boris's last message: on a pallet, in the small room under the train station \
                 control room",
            ),
            (
                "Rapport Rostekhnadzor : dans la salle de contrôle, sous une table renversée",
                "Rostekhnadzor report: in the control room, under a flipped table",
            ),
            (
                "Données de TerraGroup : dans la salle de contrôle, sur des tiroirs",
                "TerraGroup data: in the control room, on top of drawers",
            ),
            (
                "Sortir vivant avec les trois, puis remettre le rapport et les données",
                "Extract alive with all three, then hand over the report and the data",
            ),
        ],
        opens: Some((
            "End of the Line dans le choix des cartes ; chaque entrée directe consomme une carte \
             « Tunnel map »",
            "End of the Line in the location selection; each direct entry uses up a Tunnel map",
        )),
        photos: true,
    },
];

const AFTER: Text = (
    "Price of Scientific Discovery (Prapor), Risk Management (Peacekeeper), Suspicious Med History \
     (Thérapeute), Junction Station et Strategic Reserve - Reconnaissance.",
    "Price of Scientific Discovery (Prapor), Risk Management (Peacekeeper), Suspicious Med History \
     (Therapist), Junction Station and Strategic Reserve - Reconnaissance.",
);

fn link(name: &str) -> String {
    let page = format!("The Guiding Hand - {name}").replace(' ', "_");
    format!("https://escapefromtarkov.fandom.com/wiki/{page}")
}

/// Ces quêtes sont-elles à montrer pour cette carte ? Plus dès que les données les ont : elles
/// sont alors dans la liste, avec leur suivi.
fn needed(data: &Dataset, map: &str) -> bool {
    let known = |q: &tmo_core::Quest| {
        let wiki = q.wiki.as_deref();
        wiki.is_some_and(|w| w.contains("The_Guiding_Hand"))
    };
    map == MAP && !data.game.quests.iter().any(known)
}

/// Fiche à ouvrir en choisissant cette carte.
pub fn guide(data: &Dataset, map: &str) -> Option<String> {
    needed(data, map).then(|| ID.to_owned())
}

impl Dashboard {
    /// Carte dont la marche à suivre est ouverte.
    pub(crate) fn access_shown(&self, data: &Dataset) -> Option<&'static str> {
        (self.selected.as_deref() == Some(ID) && needed(data, MAP)).then_some(MAP)
    }

    /// Ligne en tête de la liste d'une carte.
    pub(crate) fn access_row(&mut self, ui: &mut egui::Ui, view: &View) {
        let Pick::Map(key) = &self.pick else { return };
        if !needed(view.data, key) {
            return;
        }
        let chosen = self.selected.as_deref() == Some(ID);
        let (rect, response) = row(ui, 34.0, chosen);
        let text = tr(
            view.settings.lang,
            "Débloquer cette carte",
            "Unlock this map",
        );
        let at = Pos2::new(rect.left() + 10.0, rect.center().y - 9.0);
        line(ui.painter(), at, text, 15.0, GOLD, rect.width() - 20.0);
        if response.clicked() {
            self.selected = Some(ID.to_owned());
        }
        ui.add_space(4.0);
    }

    pub(crate) fn access(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let pick = |text: &Text| tr(lang, text.0, text.1);
        let area = egui::ScrollArea::vertical().id_salt(ID);
        area.auto_shrink(false).show(ui, |ui| {
            let frame = Frame::new().inner_margin(Margin::same(MARGIN as i8));
            frame.show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1080.0));
                let name = map_name(view.data, MAP);
                let title = match lang {
                    Lang::Fr => format!("Débloquer {name}"),
                    Lang::En => format!("Unlock {name}"),
                };
                ui.add(egui::Label::new(theme::title(title, 28.0)).wrap());
                let text = tr(
                    lang,
                    "Ligne de quêtes « The Guiding Hand », chez Jaeger. Tarkov.dev ne la publie \
                     pas encore : pas de suivi ni de points sur la carte pour l'instant.",
                    "\"The Guiding Hand\" quest line, from Jaeger. Tarkov.dev does not publish it \
                     yet: no tracking or map markers for now.",
                );
                ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
                for step in &STEPS {
                    self.access_step(ui, view, step);
                }
                section(ui, tr(lang, "Ensuite", "Next"));
                ui.add(egui::Label::new(RichText::new(pick(&AFTER)).color(BONE)).wrap());
                ui.add_space(10.0);
                let source = tr(lang, "D'après le wiki", "From the wiki");
                ui.hyperlink_to(source, link("Invitation"));
            });
        });
    }

    fn access_step(&mut self, ui: &mut egui::Ui, view: &View, step: &Step) {
        let lang = view.settings.lang;
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            let side = Vec2::splat(38.0);
            let (rect, _) = ui.allocate_exact_size(side, Sense::hover());
            ui.painter().rect_filled(rect, 0.0, theme::CHOSEN);
            theme::fold(ui.painter(), rect, 9.0);
            let (middle, font) = (Align2::CENTER_CENTER, theme::heavy(18.0));
            ui.painter()
                .text(rect.center(), middle, step.rank, font, BRIGHT);
            let (rect, _) = ui.allocate_exact_size(side, Sense::hover());
            portrait(ui.painter(), rect, |painter, rect| {
                paint_trader(painter, rect, &mut self.tiles, JAEGER);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(egui::Label::new(theme::title(step.name, 19.0)).truncate());
                ui.label(RichText::new(trader_name(lang, JAEGER)).color(MUTED));
            });
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for map in step.maps {
                let hint = tr(lang, "Ouvrir la carte", "Open the map");
                let name = map_name(view.data, map);
                if cell(ui, name, false).on_hover_text(hint).clicked() {
                    let mut state = self.shared.lock();
                    state.settings.map = (*map).to_owned();
                    state.open_map(None);
                    drop(state);
                    wake(ui.ctx());
                }
            }
        });
        for task in step.tasks {
            let text = format!("• {}", tr(lang, task.0, task.1));
            ui.add(egui::Label::new(RichText::new(text).color(BONE)).wrap());
        }
        if let Some(opens) = &step.opens {
            let text = tr(lang, opens.0, opens.1);
            let text = format!("{} {text}.", tr(lang, "Ouvre :", "Unlocks:"));
            ui.add(egui::Label::new(RichText::new(text).color(GOLD)).wrap());
        }
        if step.photos {
            let key = format!("{ID}:{}", step.rank);
            self.gallery(ui, lang, &key, &link(step.name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_whole() {
        for step in &STEPS {
            assert!(!step.tasks.is_empty(), "{}", step.name);
            assert!(!link(step.name).contains(' '));
        }
        let ranks = STEPS.map(|s| s.rank);
        assert_eq!(ranks, ["1", "2", "3a", "3b", "3c", "4", "5"]);
        assert_eq!(trader_name(Lang::Fr, JAEGER), "Jaeger");
    }
}
