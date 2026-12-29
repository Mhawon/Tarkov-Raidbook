//! Page « Besoins » : tout ce que demandent les quêtes en cours et à venir, additionné.

use std::collections::HashMap;

use eframe::egui::{self, Frame, Margin, RichText, Sense, UiBuilder, Vec2};
use tmo_core::{Lang, NeedKind, Quest, Rules, Status, Wanted, gather, now, whole};

use crate::dashboard::{Dashboard, View, filter};
use crate::dossier::{grouped, section};
use crate::quest_card::search_field;
use crate::text::tr;
use crate::theme::{self, GOLD, MUTED};
use crate::widgets::{check, choice};

/// Quêtes comptées.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    Taken,
    /// Avec celles qui peuvent être prises.
    Next,
    /// Avec celles encore verrouillées.
    All,
}

impl Span {
    pub fn holds(self, status: Status) -> bool {
        match status {
            Status::Taken => true,
            Status::Available | Status::Unsure => self != Self::Taken,
            Status::Locked => self == Self::All,
            Status::Done | Status::Failed => false,
        }
    }
}

/// Sorte d'objets, dans l'ordre de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Key,
    Raid,
    Give,
    Place,
    Weapon,
}

impl Sort {
    const ALL: [Self; 5] = [Self::Key, Self::Raid, Self::Give, Self::Place, Self::Weapon];

    fn of(wanted: &Wanted) -> Self {
        match wanted.need.kind {
            NeedKind::Key => Self::Key,
            NeedKind::Find if wanted.need.raid => Self::Raid,
            NeedKind::Find => Self::Give,
            NeedKind::Item => Self::Place,
            NeedKind::Weapon => Self::Weapon,
        }
    }

    fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Key => tr(lang, "Clés", "Keys"),
            Self::Raid => tr(lang, "Trouvés en partie", "Found in raid"),
            Self::Give => tr(lang, "À remettre", "To hand in"),
            Self::Place => tr(lang, "À poser", "To place"),
            Self::Weapon => tr(lang, "Armes à utiliser", "Weapons to use"),
        }
    }
}

pub struct Needs {
    span: Span,
    sort: Option<Sort>,
    search: String,
    /// Sans ce qui est déjà réuni.
    missing: bool,
    /// Seulement les quêtes du conteneur Kappa.
    kappa: bool,
}

impl Default for Needs {
    fn default() -> Self {
        Self {
            span: Span::Next,
            sort: None,
            search: String::new(),
            missing: false,
            kappa: false,
        }
    }
}

/// Hauteur d'un objet de la page.
const CELL: f32 = 66.0;
const COLUMN: f32 = 330.0;

impl Dashboard {
    pub fn needs(&mut self, ui: &mut egui::Ui) {
        let (settings, data, profile, error) = {
            let state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.data_error.clone(),
            )
        };
        let lang = settings.lang;
        let Some(data) = data else {
            let text = tr(lang, "Chargement des quêtes…", "Loading quests…");
            ui.centered_and_justified(|ui| match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(text),
            });
            return;
        };
        let rules = Rules::new(&data.game.quests, &profile, now());
        let view = View {
            settings: &settings,
            data: &data,
            profile: &profile,
            rules: &rules,
        };
        let frame = Frame::new().inner_margin(Margin::symmetric(24, 16));
        frame.show(ui, |ui| self.needs_page(ui, &view));
    }

    fn needs_page(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let faction = view.profile.faction.as_deref();
        ui.label(theme::title(
            tr(lang, "Besoins des quêtes", "Quest needs"),
            22.0,
        ));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let options = [
                (Span::Taken, tr(lang, "En cours", "In progress")),
                (Span::Next, tr(lang, "+ disponibles", "+ available")),
                (Span::All, tr(lang, "+ toutes à venir", "+ all upcoming")),
            ];
            choice(ui, &mut self.needs.span, &options);
            ui.add_space(12.0);
            let text = tr(lang, "Seulement ce qui manque", "Missing only");
            check(ui, &mut self.needs.missing, text);
            ui.add_space(12.0);
            check(ui, &mut self.needs.kappa, "Kappa");
        });
        ui.add_space(6.0);

        let (span, kappa) = (self.needs.span, self.needs.kappa);
        let quests = view.data.game.quests.iter().filter(|q| q.suits(faction));
        let quests: Vec<(&Quest, Status)> = quests
            .map(|q| (q, view.rules.status(q)))
            .filter(|(q, status)| span.holds(*status) && (!kappa || q.kappa))
            .collect();
        let views = |now: bool| -> Vec<_> {
            let mine = quests.iter().filter(|(_, s)| !now || *s == Status::Taken);
            mine.map(|(q, _)| whole(q, view.rules)).collect()
        };
        let urgent = gather(&views(true), view.profile);
        let urgent: HashMap<_, _> = urgent.iter().map(|w| (w.key(), w.count)).collect();
        let mut all = gather(&views(false), view.profile);
        // Un ordre fixe : trier par ce qui manque ferait sauter la ligne pendant le réglage.
        all.sort_by_cached_key(|w| {
            let level = w.quests.iter().map(|q| q.level).min();
            let name = w.need.names.first().map(|n| n.to_lowercase());
            (!urgent.contains_key(&w.key()), level, name)
        });
        let ready = |w: &Wanted| view.profile.owned(&w.key()) >= w.count;
        let count = quests.len();
        let done = all.iter().filter(|w| ready(w)).count();
        let text = match lang {
            Lang::Fr => format!(
                "{count} quêtes comptées, {done} objets prêts sur {}. Les objets propres à une \
                 quête, à ramasser sur place, ne sont pas comptés.",
                all.len()
            ),
            Lang::En => format!(
                "{count} quests, {done} of {} items ready. Quest-only items, picked up on site, \
                 are not counted.",
                all.len()
            ),
        };
        ui.label(RichText::new(text).color(MUTED));
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 13.0;
            let width = 260.0;
            let hint = tr(
                lang,
                "Rechercher un objet ou une quête",
                "Search an item or a quest",
            );
            search_field(ui, &mut self.needs.search, hint, width);
            let everything = tr(lang, "Tout", "All");
            if filter(ui, everything, all.len(), self.needs.sort.is_none()).clicked() {
                self.needs.sort = None;
            }
            for sort in Sort::ALL {
                let count = all.iter().filter(|w| Sort::of(w) == sort).count();
                let on = self.needs.sort == Some(sort);
                if filter(ui, sort.name(lang), count, on).clicked() {
                    self.needs.sort = Some(sort);
                }
            }
        });

        let words = self.needs.search.trim().to_lowercase();
        let (sort, missing) = (self.needs.sort, self.needs.missing);
        all.retain(|w| {
            let named = |name: &String| name.to_lowercase().contains(&words);
            let asked = || w.quests.iter().any(|q| named(&q.name));
            (words.is_empty() || w.need.names.iter().any(named) || asked())
                && sort.is_none_or(|s| s == Sort::of(w))
                && !(missing && ready(w))
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                if all.is_empty() {
                    let text = if count == 0 && span == Span::Taken {
                        tr(lang, "Aucune quête en cours.", "No quest in progress.")
                    } else {
                        tr(lang, "Rien à réunir.", "Nothing to gather.")
                    };
                    ui.label(RichText::new(text).color(MUTED));
                }
                for sort in Sort::ALL {
                    let mine: Vec<_> = all.iter().filter(|w| Sort::of(w) == sort).collect();
                    if mine.is_empty() {
                        continue;
                    }
                    section(ui, &format!("{} ({})", sort.name(lang), mine.len()));
                    self.needs_grid(ui, view, &mine, &urgent);
                }
            });
    }

    fn needs_grid(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        all: &[&Wanted],
        urgent: &HashMap<String, u32>,
    ) {
        const GAP: f32 = 18.0;
        let width = ui.available_width() - 12.0;
        let columns = ((width + GAP) / (COLUMN + GAP)).floor().clamp(1.0, 4.0);
        let side = (width - GAP * (columns - 1.0)) / columns;
        for line in all.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for wanted in line {
                    let size = Vec2::new(side, CELL);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    // Hors de l'écran : ni dessin, ni icône à télécharger.
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let key = wanted.key();
                    let place = UiBuilder::new().max_rect(rect).id_salt(&key);
                    // Sinon la case hérite du centrage de la rangée.
                    let place = place.layout(egui::Layout::top_down(egui::Align::Min));
                    let mut cell = ui.new_child(place);
                    cell.spacing_mut().item_spacing.x = 8.0;
                    let about = purpose(view.settings.lang, wanted, urgent.get(&key).copied());
                    self.wanted_row(&mut cell, view, wanted, Some(&about));
                }
            });
        }
    }
}

/// Quêtes qui demandent l'objet, et la part de celles en cours.
fn purpose(lang: Lang, wanted: &Wanted, urgent: Option<u32>) -> String {
    let first = wanted.quests.first().map_or("", |q| &q.name);
    let mut text = match wanted.quests.len() {
        0 | 1 => first.to_owned(),
        n => match lang {
            Lang::Fr => format!("{n} quêtes, dont {first}"),
            Lang::En => format!("{n} quests, incl. {first}"),
        },
    };
    if let Some(count) = urgent {
        let now = match lang {
            Lang::Fr if count >= wanted.count => "En cours".to_owned(),
            Lang::Fr => format!("{} en cours", grouped(count.into())),
            Lang::En if count >= wanted.count => "In progress".to_owned(),
            Lang::En => format!("{} in progress", grouped(count.into())),
        };
        text = format!("{now} : {text}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_grow() {
        let count = |span: Span| {
            use Status::{Available, Done, Failed, Locked, Taken, Unsure};
            let all = [Available, Done, Failed, Locked, Taken, Unsure];
            all.into_iter().filter(|s| span.holds(*s)).count()
        };
        assert_eq!([Span::Taken, Span::Next, Span::All].map(count), [1, 3, 4]);
    }
}
