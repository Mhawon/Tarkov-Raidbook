//! Page « Encyclopédie » : catégories en haut, et tableaux pour comparer munitions, protections et
//! grenades.

use std::cmp::Ordering;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use tmo_core::{
    Ammo, Armor, Blast, Catalog, Cover, Drawer, Grenade, Item, Lang, Shelf, Specs, Status,
    penetration_chance,
};

use crate::dashboard::{Dashboard, View, line, row};
use crate::dossier::{grouped, section};
use crate::quest_card::{paint_image, paint_trader, search_field};
use crate::text::{drawer_name, material_name, shelf_about, shelf_name, tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, RED};
use crate::widgets::{cell, check, look, roman};

/// Catégories, et l'objet du jeu qui sert d'image à chacune.
const SHELVES: [(Shelf, &str); 14] = [
    (Shelf::All, "59e35cbb86f7741778269d83"),
    (Shelf::Keys, "5d80c62a86f7744036212b3f"),
    (Shelf::Ammo, "59e690b686f7746c9f75e848"),
    // Portrait de Killa.
    (Shelf::Bosses, ""),
    (Shelf::Quests, "590a3efd86f77437d351a25b"),
    (Shelf::Weapons, "5447a9cd4bdc2dbd208b4567"),
    (Shelf::Mods, "5c07dd120db834001c39092d"),
    (Shelf::Armor, "64afc71497cf3a403c01ff38"),
    (Shelf::Gear, "59e763f286f7742ee57895da"),
    (Shelf::Meds, "544fb45d4bdc2dee738b4568"),
    (Shelf::Food, "57347da92459774491567cf5"),
    (Shelf::Barter, "57347ca924597744596b4e71"),
    (Shelf::Hideout, "5d40407c86f774318526545a"),
    (Shelf::Collector, "5bc9c377d4351e3bac12251b"),
];
const LINE: f32 = 40.0;
/// Largeur que le nom garde toujours : les colonnes secondaires s'effacent d'abord.
const NAME: f32 = 230.0;
const CLASS: f32 = 38.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Name,
    Price,
    Damage,
    Penetration,
    /// Chance de percer cette classe.
    Pierces(u32),
    ArmorDamage,
    Fragmentation,
    Speed,
    Recoil,
    Accuracy,
    Class,
    Soft,
    Durability,
    Effective,
    Material,
    Blunt,
    Move,
    Turn,
    Ergonomics,
    Blast,
    Fuse,
    Range,
    Fragments,
    Contusion,
}

/// Tableau montré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Ammo,
    Armor,
    Grenade,
}

impl Table {
    fn of(shelf: Shelf, drawer: Option<&Drawer>) -> Option<Self> {
        match (shelf, drawer) {
            (Shelf::Ammo, Some(Drawer::Grenade)) => Some(Self::Grenade),
            (Shelf::Ammo, Some(Drawer::OtherAmmo)) => None,
            (Shelf::Ammo, _) => Some(Self::Ammo),
            (Shelf::Armor, _) => Some(Self::Armor),
            _ => None,
        }
    }

    fn holds(self, item: &Item) -> bool {
        matches!(
            (self, &item.specs),
            (Self::Ammo, Some(Specs::Ammo(_)))
                | (Self::Armor, Some(Specs::Armor(_)))
                | (Self::Grenade, Some(Specs::Grenade(_)))
        )
    }

    /// Dans l'ordre affiché ; les dernières de la seconde liste s'effacent les premières.
    fn columns(self) -> (Vec<Col>, &'static [Col]) {
        match self {
            Self::Ammo => {
                let mut all = vec![Col::Damage, Col::Penetration];
                all.extend((1..=6).map(Col::Pierces));
                all.extend([Col::ArmorDamage, Col::Fragmentation, Col::Speed]);
                all.extend([Col::Recoil, Col::Accuracy]);
                let extra = &[
                    Col::ArmorDamage,
                    Col::Fragmentation,
                    Col::Recoil,
                    Col::Speed,
                    Col::Accuracy,
                ];
                (all, extra)
            }
            Self::Armor => (
                vec![
                    Col::Class,
                    Col::Soft,
                    Col::Durability,
                    Col::Effective,
                    Col::Material,
                    Col::Blunt,
                    Col::Move,
                    Col::Turn,
                    Col::Ergonomics,
                ],
                &[
                    Col::Durability,
                    Col::Blunt,
                    Col::Material,
                    Col::Move,
                    Col::Ergonomics,
                    Col::Turn,
                ],
            ),
            Self::Grenade => (
                vec![
                    Col::Blast,
                    Col::Fuse,
                    Col::Fragments,
                    Col::Range,
                    Col::Contusion,
                ],
                &[Col::Contusion],
            ),
        }
    }

    fn first_sort(self) -> Col {
        match self {
            Self::Ammo => Col::Penetration,
            Self::Armor => Col::Class,
            Self::Grenade => Col::Fragments,
        }
    }
}

impl Col {
    fn width(self) -> f32 {
        match self {
            Self::Name => NAME,
            Self::Price => 150.0,
            Self::Pierces(_) => CLASS,
            Self::Material => 92.0,
            Self::Blast => 110.0,
            Self::Damage | Self::Durability | Self::Effective | Self::Range => 78.0,
            _ => 70.0,
        }
    }

    fn short(self, lang: Lang) -> &'static str {
        match self {
            Self::Name => tr(lang, "Nom", "Name"),
            Self::Price => tr(lang, "Achat", "Buy"),
            Self::Damage => tr(lang, "Dégâts", "Damage"),
            Self::Penetration => tr(lang, "Pénétr.", "Penetr."),
            Self::Pierces(class) => ["1", "2", "3", "4", "5", "6"][class as usize - 1],
            Self::ArmorDamage => tr(lang, "Usure", "Wear"),
            Self::Fragmentation => "Fragm.",
            Self::Speed => tr(lang, "Vitesse", "Speed"),
            Self::Recoil => tr(lang, "Recul", "Recoil"),
            Self::Accuracy => tr(lang, "Précision", "Accuracy"),
            Self::Class => tr(lang, "Classe", "Class"),
            Self::Soft => tr(lang, "Souple", "Soft"),
            Self::Durability => tr(lang, "Durabilité", "Durability"),
            Self::Effective => tr(lang, "Résistance", "Resistance"),
            Self::Material => tr(lang, "Matériau", "Material"),
            Self::Blunt => tr(lang, "Choc", "Blunt"),
            Self::Move => tr(lang, "Vitesse", "Speed"),
            Self::Turn => "Rotation",
            Self::Ergonomics => "Ergo.",
            Self::Blast => tr(lang, "Effet", "Effect"),
            Self::Fuse => tr(lang, "Mèche", "Fuse"),
            Self::Range => tr(lang, "Portée", "Range"),
            Self::Fragments => tr(lang, "Éclats", "Shards"),
            Self::Contusion => "Contusion",
        }
    }

    /// Nom complet, pour la fiche et au survol.
    fn long(self, lang: Lang) -> &'static str {
        match self {
            Self::Price => tr(
                lang,
                "Prix d'achat le plus bas au niveau actuel ; en gris, pas encore accessible",
                "Lowest price at the current level; in grey, not available yet",
            ),
            Self::Damage => tr(
                lang,
                "Dégâts sans protection",
                "Damage without any protection",
            ),
            Self::Penetration => tr(lang, "Pénétration", "Penetration"),
            Self::Pierces(_) => tr(
                lang,
                "Chance de percer cette classe au premier tir, protection neuve (estimation)",
                "Chance to pierce this class on the first shot, brand new armor (estimate)",
            ),
            Self::ArmorDamage => tr(lang, "Usure de la protection", "Damage to the armor"),
            Self::Fragmentation => tr(lang, "Chance de fragmentation", "Fragmentation chance"),
            Self::Speed => tr(lang, "Vitesse du projectile", "Bullet speed"),
            Self::Recoil => tr(lang, "Effet sur le recul", "Effect on recoil"),
            Self::Accuracy => tr(lang, "Effet sur la précision", "Effect on accuracy"),
            Self::Class => tr(
                lang,
                "Classe, avec les plaques d'origine",
                "Class, with the default plates",
            ),
            Self::Soft => tr(
                lang,
                "Classe là où il n'y a pas de plaque",
                "Class where there is no plate",
            ),
            Self::Durability => tr(
                lang,
                "Durabilité, plaques d'origine comprises",
                "Durability, default plates included",
            ),
            Self::Effective => tr(
                lang,
                "Durabilité rapportée au matériau : plus il s'abîme vite, moins elle vaut",
                "Durability for its material: the faster it wears out, the lower",
            ),
            Self::Blunt => tr(
                lang,
                "Dégâts subis même sans être percée",
                "Damage taken even when not pierced",
            ),
            Self::Move => tr(
                lang,
                "Effet sur la vitesse de déplacement",
                "Effect on movement speed",
            ),
            Self::Turn => tr(
                lang,
                "Effet sur la vitesse de rotation",
                "Effect on turning speed",
            ),
            Self::Ergonomics => tr(lang, "Effet sur l'ergonomie", "Effect on ergonomics"),
            Self::Fuse => tr(lang, "Durée de la mèche", "Fuse time"),
            Self::Range => tr(lang, "Portée de l'explosion", "Explosion range"),
            Self::Fragments => tr(lang, "Nombre d'éclats", "Number of fragments"),
            Self::Contusion => tr(lang, "Portée de la contusion", "Contusion range"),
            _ => self.short(lang),
        }
    }

    /// Le plus petit d'abord au premier clic.
    fn rising(self) -> bool {
        matches!(
            self,
            Self::Name | Self::Price | Self::Blunt | Self::Fuse | Self::Recoil | Self::Material
        )
    }

    /// Pour trier ; `None` va toujours à la fin.
    fn value(self, item: &Item) -> Option<f32> {
        match item.specs.as_ref()? {
            Specs::Ammo(ammo) => self.ammo(ammo),
            Specs::Armor(armor) => self.armor(armor),
            Specs::Grenade(grenade) => self.grenade(grenade),
        }
    }

    fn ammo(self, ammo: &Ammo) -> Option<f32> {
        Some(match self {
            Self::Damage => ammo.total() as f32,
            Self::Penetration => ammo.penetration as f32,
            Self::Pierces(class) => penetration_chance(ammo.penetration, class),
            Self::ArmorDamage => ammo.armor_damage as f32,
            Self::Fragmentation => ammo.fragmentation,
            Self::Speed => ammo.speed as f32,
            Self::Recoil => ammo.recoil,
            Self::Accuracy => ammo.accuracy,
            _ => return None,
        })
    }

    fn armor(self, armor: &Armor) -> Option<f32> {
        Some(match self {
            Self::Class => armor.class as f32,
            Self::Soft => armor.soft? as f32,
            Self::Durability => armor.durability as f32,
            Self::Effective => armor.effective? as f32,
            Self::Blunt => armor.blunt,
            Self::Move => armor.speed,
            Self::Turn => armor.turn,
            Self::Ergonomics => armor.ergonomics,
            _ => return None,
        })
    }

    fn grenade(self, grenade: &Grenade) -> Option<f32> {
        Some(match self {
            Self::Fuse => grenade.fuse,
            Self::Range => Some(grenade.range.1).filter(|r| *r > 0.0)?,
            Self::Fragments => Some(grenade.fragments as f32).filter(|n| *n > 0.0)?,
            Self::Contusion => Some(grenade.contusion).filter(|n| *n > 0.0)?,
            _ => return None,
        })
    }

    fn text(self, item: &Item, lang: Lang) -> Option<String> {
        match (self, item.specs.as_ref()?) {
            (Self::Damage, Specs::Ammo(a)) if a.pellets > 1 => {
                return Some(format!("{} × {}", a.pellets, a.damage));
            }
            (Self::Material, Specs::Armor(a)) => {
                return a.material.as_deref().map(|m| material_name(lang, m).into());
            }
            (Self::Blast, Specs::Grenade(g)) => {
                let name = match g.blast {
                    Blast::Frag => "Fragmentation",
                    Blast::Impact => tr(lang, "À l'impact", "On impact"),
                    Blast::Flash => tr(lang, "Aveuglante", "Flash"),
                    Blast::Smoke => tr(lang, "Fumigène", "Smoke"),
                };
                return Some(name.into());
            }
            (Self::Range, Specs::Grenade(g)) if g.range.1 > 0.0 => {
                return Some(format!("{} - {} m", g.range.0, g.range.1));
            }
            _ => {}
        }
        let value = self.value(item)?;
        let decimal = |text: String| match lang {
            Lang::Fr => text.replace('.', ","),
            Lang::En => text,
        };
        Some(match self {
            Self::Pierces(_) => format!("{:.0}", value * 100.0),
            Self::Fragmentation | Self::Blunt => format!("{:.0} %", value * 100.0),
            Self::Recoil | Self::Accuracy | Self::Move | Self::Turn | Self::Ergonomics => {
                let percent = value * 100.0;
                if percent.abs() < 0.05 {
                    return None;
                }
                let sign = if percent > 0.0 { "+" } else { "−" };
                let text = format!("{:.1}", percent.abs());
                decimal(format!("{sign}{} %", text.trim_end_matches(".0")))
            }
            Self::Speed => format!("{value:.0} m/s"),
            Self::Fuse => decimal(format!("{value} s")),
            Self::Contusion => decimal(format!("{value} m")),
            _ => format!("{value:.0}"),
        })
    }

    /// Un effet favorable en vert, défavorable en rouge.
    fn ink(self, item: &Item) -> Color32 {
        let good = match self {
            Self::Recoil => -1.0,
            Self::Accuracy | Self::Move | Self::Turn | Self::Ergonomics => 1.0,
            _ => return BONE,
        };
        match self.value(item).map(|v| v * good) {
            Some(v) if v > 0.0 => GREEN,
            Some(v) if v < 0.0 => RED,
            _ => BONE,
        }
    }
}

/// Meilleure façon d'acheter un objet.
pub struct Offer<'i> {
    pub price: u64,
    /// Marchand et niveau demandé ; le marché sinon.
    pub trader: Option<(&'i str, u32)>,
    /// Accessible au joueur maintenant.
    pub open: bool,
}

pub fn offer<'i>(view: &View, catalog: &Catalog, item: &'i Item) -> Option<Offer<'i>> {
    let done = |quest: &Option<String>| {
        quest.as_ref().is_none_or(|id| {
            let quest = view.data.game.quest(id);
            quest.is_some_and(|q| view.rules.status(q) == Status::Done)
        })
    };
    let sales = item.sales.iter().map(|sale| Offer {
        price: sale.price,
        trader: Some((sale.trader.as_str(), sale.level)),
        open: view.profile.trader(&sale.trader).level >= sale.level && done(&sale.quest),
    });
    let flea = item.flea.filter(|_| !item.no_flea).map(|price| Offer {
        price,
        trader: None,
        open: view.profile.level >= catalog.flea_level,
    });
    sales.chain(flea).min_by_key(|o| (!o.open, o.price))
}

/// Ligne du tableau.
struct Entry<'i> {
    item: &'i Item,
    offer: Option<Offer<'i>>,
}

impl Entry<'_> {
    fn open(&self) -> bool {
        self.offer.as_ref().is_some_and(|o| o.open)
    }

    fn compare(&self, other: &Self, col: Col, rising: bool) -> Ordering {
        let turn = |order: Ordering| if rising { order } else { order.reverse() };
        match col {
            // Déjà par ordre alphabétique : l'indice suffit, mais le nom est plus sûr.
            Col::Name => turn(self.item.name.cmp(&other.item.name)),
            Col::Material | Col::Blast => {
                let text = |e: &Self| col.text(e.item, Lang::Fr);
                last(text(self), text(other), |a, b| turn(a.cmp(b)))
            }
            Col::Price => {
                let price = |e: &Self| e.offer.as_ref().map(|o| (!o.open, o.price));
                last(price(self), price(other), |a, b| {
                    // Ce qui n'est pas accessible reste après, dans les deux sens.
                    a.0.cmp(&b.0).then(turn(a.1.cmp(&b.1)))
                })
            }
            col => last(col.value(self.item), col.value(other.item), |a, b| {
                turn(a.total_cmp(b))
            }),
        }
    }
}

/// Ce qui n'a pas de valeur va à la fin.
fn last<T>(a: Option<T>, b: Option<T>, order: impl Fn(&T, &T) -> Ordering) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => order(&a, &b),
        (a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// Liste à côté d'une fiche : ce que montre le tableau, dans son ordre de départ.
pub fn rank(items: &mut Vec<usize>, catalog: &Catalog, shelf: Shelf, drawer: Option<&Drawer>) {
    let Some(table) = Table::of(shelf, drawer) else {
        return;
    };
    let col = table.first_sort();
    items.retain(|i| table.holds(&catalog.items[*i]));
    let value = |i: &usize| col.value(&catalog.items[*i]);
    items.sort_by(|a, b| last(value(a), value(b), |a, b| b.total_cmp(a)));
}

impl Dashboard {
    /// Catégories sur toute la largeur, puis recherche et subdivisions.
    pub(crate) fn shelf_bar(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Arc<Catalog>) {
        let frame = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::symmetric(14, 10));
        egui::Panel::top("shelves").frame(frame).show(ui, |ui| {
            self.shelf_tiles(ui, view.settings.lang);
            ui.add_space(4.0);
            self.shelf_tools(ui, view.settings.lang, catalog);
        });
    }

    fn shelf_tiles(&mut self, ui: &mut egui::Ui, lang: Lang) {
        const GAP: f32 = 6.0;
        const PICTURE: f32 = 50.0;
        let count = SHELVES.len() as f32;
        let width = ((ui.available_width() + GAP) / count - GAP)
            .floor()
            .max(76.0);
        egui::ScrollArea::horizontal()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (shelf, picture) in SHELVES {
                        let size = Vec2::new(width, PICTURE + 26.0);
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let on = self.items.shelf == shelf;
                        let (fill, edge, ink) = look(on, response.hovered(), true);
                        let edge = Stroke::new(1.0, edge);
                        let painter = ui.painter();
                        painter.rect(rect, 0.0, fill, edge, StrokeKind::Inside);
                        let middle = rect.center_top() + Vec2::new(0.0, 4.0 + PICTURE / 2.0);
                        let at = Rect::from_center_size(middle, Vec2::splat(PICTURE - 4.0));
                        if picture.is_empty() {
                            let url = "https://assets.tarkov.dev/killa-portrait.png";
                            paint_image(painter, at, &mut self.tiles, url);
                        } else {
                            self.bare_icon(painter, at, picture);
                        }
                        if !on && !response.hovered() {
                            painter.rect_filled(at, 0.0, Color32::from_black_alpha(35));
                        }
                        let name = shelf_name(lang, shelf);
                        let at = rect.center_bottom() - Vec2::new(0.0, 4.0);
                        let font = FontId::proportional(13.0);
                        painter.text(at, Align2::CENTER_BOTTOM, name, font, ink);
                        if on {
                            theme::fold(painter, rect, 9.0);
                        }
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if response.on_hover_text(shelf_about(lang, shelf)).clicked() {
                            self.items.browse(shelf);
                        }
                    }
                });
            });
    }

    fn shelf_tools(&mut self, ui: &mut egui::Ui, lang: Lang, catalog: &Arc<Catalog>) {
        let drawers = self.items.drawers(catalog);
        ui.horizontal(|ui| {
            let hint = tr(
                lang,
                "Rechercher, en français ou en anglais",
                "Search an item",
            );
            search_field(ui, &mut self.items.search, hint, 320.0);
            if Table::of(self.items.shelf, self.items.drawer.as_ref()).is_some() {
                ui.add_space(10.0);
                let text = tr(
                    lang,
                    "En vente au niveau actuel",
                    "On sale at the current level",
                );
                check(ui, &mut self.items.reach, text).on_hover_text(tr(
                    lang,
                    "Chez les marchands d'après leur niveau, ou au marché",
                    "From the traders at their current level, or on the flea market",
                ));
            }
        });
        if drawers.len() < 2 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            let mut chosen = None;
            if cell(ui, tr(lang, "Tout", "All"), self.items.drawer.is_none()).clicked() {
                chosen = Some(None);
            }
            for (drawer, count) in &drawers {
                let on = self.items.drawer.as_ref() == Some(drawer);
                let name = drawer_name(lang, drawer, catalog);
                if cell(ui, &name, on)
                    .on_hover_text(count.to_string())
                    .clicked()
                {
                    chosen = Some(Some(drawer.clone()));
                }
            }
            if let Some(drawer) = chosen {
                self.items.pull(drawer);
            }
        });
    }

    /// Y a-t-il un tableau à montrer à la place de la liste ?
    pub(crate) fn comparing(&self) -> bool {
        self.items.selected.is_none() && self.has_table()
    }

    pub(crate) fn has_table(&self) -> bool {
        Table::of(self.items.shelf, self.items.drawer.as_ref()).is_some()
    }

    pub(crate) fn compare(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        (found, elsewhere): (&[usize], usize),
    ) {
        let lang = view.settings.lang;
        let Some(table) = Table::of(self.items.shelf, self.items.drawer.as_ref()) else {
            return;
        };
        let items = found.iter().map(|i| &catalog.items[*i]);
        let mut entries: Vec<_> = items
            .filter(|item| table.holds(item))
            .map(|item| Entry {
                item,
                offer: offer(view, catalog, item),
            })
            .collect();
        let mut opened = None;
        Frame::new().inner_margin(Margin::same(14)).show(ui, |ui| {
            if table == Table::Ammo && !entries.is_empty() {
                self.picks(ui, &entries, lang, &mut opened);
            }
            if self.items.reach {
                entries.retain(Entry::open);
            }
            let first = table.first_sort();
            entries.sort_by(|a, b| {
                let second = if first == Col::Class {
                    Col::Effective
                } else {
                    Col::Damage
                };
                let order = a.compare(b, first, false);
                order.then_with(|| a.compare(b, second, false))
            });
            let (all, extra) = table.columns();
            let (sort, rising) = self
                .items
                .sort
                .filter(|(col, _)| *col == Col::Name || *col == Col::Price || all.contains(col))
                .unwrap_or((first, false));
            if (sort, rising) != (first, false) {
                entries.sort_by(|a, b| a.compare(b, sort, rising));
            }

            // Les colonnes secondaires s'effacent si la fenêtre est étroite.
            let mut shown = all;
            shown.push(Col::Price);
            let room = ui.available_width() - 14.0;
            for col in extra.iter().rev() {
                let used: f32 = shown.iter().map(|c| c.width()).sum();
                if used + NAME <= room {
                    break;
                }
                shown.retain(|c| c != col);
            }
            // Une colonne vide n'apprend rien.
            shown.retain(|c| {
                *c == Col::Price || entries.is_empty() || {
                    entries.iter().any(|e| c.text(e.item, lang).is_some())
                }
            });
            let used: f32 = shown.iter().map(|c| c.width()).sum();
            let name = (room - used).max(120.0);
            self.table_head(ui, &shown, name, (sort, rising), lang);
            if entries.is_empty() {
                ui.add_space(10.0);
                self.empty_table(ui, found, elsewhere, lang);
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let area = egui::ScrollArea::vertical().auto_shrink(false);
            area.show_rows(ui, LINE, entries.len(), |ui, range| {
                for entry in &entries[range] {
                    if self.table_row(ui, catalog, entry, &shown, name, lang) {
                        opened = Some(entry.item.id.clone());
                    }
                }
            });
        });
        if let Some(item) = opened {
            self.items.show(Some(item));
            ui.ctx().request_repaint();
        }
    }

    /// Les trois réponses utiles, sans lire le tableau.
    fn picks(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[Entry],
        lang: Lang,
        opened: &mut Option<String>,
    ) {
        const HEIGHT: f32 = 66.0;
        const GAP: f32 = 8.0;
        let best = |col: Col, open: bool| {
            let all = entries.iter().filter(|e| !open || e.open());
            all.min_by(|a, b| {
                let order = a.compare(b, col, false);
                order.then_with(|| a.compare(b, Col::Damage, false))
            })
        };
        let pierce = |ammo: &Ammo| {
            let class = ammo.beats();
            let power = tr(lang, "pénétration", "penetration");
            let text = match (lang, class) {
                (Lang::Fr, 0) => "ne perce aucune classe".to_owned(),
                (Lang::En, 0) => "pierces no class".to_owned(),
                (Lang::Fr, n) => format!("perce jusqu'à la classe {n}"),
                (Lang::En, n) => format!("pierces up to class {n}"),
            };
            format!("{text}, {power} {}", ammo.penetration)
        };
        let picks = [
            (
                tr(lang, "Perce le mieux", "Best against armor"),
                best(Col::Penetration, false),
            ),
            (
                tr(lang, "Blesse le plus sans protection", "Best without armor"),
                best(Col::Damage, false),
            ),
            (
                tr(
                    lang,
                    "Perce le mieux, en vente au niveau actuel",
                    "Best against armor, on sale now",
                ),
                best(Col::Penetration, true),
            ),
        ];
        let width = ((ui.available_width() - 2.0 * GAP) / 3.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (i, (title, entry)) in picks.into_iter().enumerate() {
                let sense = if entry.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), sense);
                let hot = entry.is_some() && response.hovered();
                let fill = if hot { theme::RAISED } else { theme::PANEL };
                let edge = Stroke::new(1.0, EDGE);
                ui.painter().rect(rect, 0.0, fill, edge, StrokeKind::Inside);
                let icon = Rect::from_min_size(rect.min + Vec2::splat(9.0), Vec2::splat(48.0));
                let at = icon.right_top() + Vec2::new(10.0, -2.0);
                let room = rect.right() - 8.0 - at.x;
                line(ui.painter(), at, title, 12.5, MUTED, room);
                let second = at + Vec2::new(0.0, 17.0);
                let third = at + Vec2::new(0.0, 36.0);
                let Some(entry) = entry else {
                    let text = tr(lang, "Aucune pour l'instant", "None yet");
                    line(ui.painter(), second, text, 15.0, BONE, room);
                    continue;
                };
                self.item_icon(ui.painter(), icon, &entry.item.id);
                line(ui.painter(), second, &entry.item.name, 15.0, BRIGHT, room);
                if let Some(Specs::Ammo(ammo)) = &entry.item.specs {
                    let text = match (i, &entry.offer) {
                        (1, _) => {
                            let damage = tr(lang, "dégâts", "damage");
                            let all = Col::Damage.text(entry.item, lang).unwrap_or_default();
                            format!("{damage} {all}, {}", pierce(ammo))
                        }
                        (2, Some(offer)) => {
                            let place = match offer.trader {
                                Some((id, _)) => trader_name(lang, id),
                                None => tr(lang, "marché", "flea market"),
                            };
                            format!("{} ₽ ({place}), {}", grouped(offer.price), pierce(ammo))
                        }
                        _ => pierce(ammo),
                    };
                    line(ui.painter(), third, &text, 12.5, BONE, room);
                }
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *opened = Some(entry.item.id.clone());
                }
            }
        });
        ui.add_space(8.0);
    }

    fn table_head(
        &mut self,
        ui: &mut egui::Ui,
        cols: &[Col],
        name: f32,
        (sort, rising): (Col, bool),
        lang: Lang,
    ) {
        let size = Vec2::new(ui.available_width(), 38.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut x = rect.left();
        let mut classes: Option<Rect> = None;
        for col in std::iter::once(&Col::Name).chain(cols) {
            let width = if *col == Col::Name { name } else { col.width() };
            let at = Rect::from_min_max(
                egui::pos2(x, rect.top() + 16.0),
                egui::pos2(x + width, rect.bottom()),
            );
            x += width;
            if matches!(col, Col::Pierces(_)) {
                classes = Some(classes.map_or(at, |r| r.union(at)));
            }
            let id = ui
                .scope_id()
                .with((*col == Col::Name, col.width() as u32, x as i32));
            let response = ui.interact(at, id, Sense::click());
            let on = sort == *col;
            let ink = if on || response.hovered() {
                BRIGHT
            } else {
                MUTED
            };
            let (place, align) = match col {
                Col::Name => (at.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER),
                Col::Price => (
                    at.right_center() - Vec2::new(6.0, 0.0),
                    Align2::RIGHT_CENTER,
                ),
                _ => (at.center(), Align2::CENTER_CENTER),
            };
            let font = FontId::proportional(13.0);
            let painter = ui.painter();
            let text = painter.text(place, align, col.short(lang), font, ink);
            if on {
                // Trait du côté du plus grand : dessus en décroissant, dessous en croissant.
                let y = if rising {
                    text.bottom() + 1.0
                } else {
                    text.top() - 1.0
                };
                painter.hline(text.x_range(), y, Stroke::new(2.0, BONE));
            }
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.on_hover_text(col.long(lang)).clicked() {
                let rising = if on { !rising } else { col.rising() };
                self.items.sort = Some((*col, rising));
            }
        }
        if let Some(classes) = classes {
            let at = egui::pos2(classes.center().x, rect.top() + 8.0);
            let text = tr(lang, "Perce la classe, en %", "Pierces class, in %");
            let font = FontId::proportional(12.0);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, text, font, MUTED);
        }
        let edge = Stroke::new(1.0, EDGE);
        ui.painter().hline(rect.x_range(), rect.bottom(), edge);
    }

    /// Ligne d'un objet ; vrai s'il est cliqué.
    fn table_row(
        &mut self,
        ui: &mut egui::Ui,
        catalog: &Catalog,
        entry: &Entry,
        cols: &[Col],
        name: f32,
        lang: Lang,
    ) -> bool {
        let item = entry.item;
        let (rect, response) = row(ui, LINE, false);
        let icon = Rect::from_min_size(rect.min + Vec2::splat(3.0), Vec2::splat(LINE - 6.0));
        self.item_icon(ui.painter(), icon, &item.id);
        let at = icon.right_top() + Vec2::new(10.0, 8.0);
        let room = rect.left() + name - 6.0 - at.x;
        line(ui.painter(), at, &item.name, 14.5, BRIGHT, room);
        let mut x = rect.left() + name;
        for col in cols {
            let at = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(col.width(), LINE));
            x += col.width();
            let painter = ui.painter();
            if let (Col::Pierces(class), Some(Specs::Ammo(ammo))) = (col, &item.specs) {
                let at = at.shrink2(Vec2::new(1.0, 5.0));
                chance(
                    painter,
                    at,
                    penetration_chance(ammo.penetration, *class),
                    13.5,
                );
            } else if *col == Col::Price {
                self.price_cell(painter, at, entry.offer.as_ref(), lang);
            } else if let Some(text) = col.text(item, lang) {
                let strong = matches!(col, Col::Damage | Col::Penetration | Col::Class);
                let font = if strong {
                    theme::heavy(14.5)
                } else {
                    FontId::proportional(13.5)
                };
                let ink = if strong { BRIGHT } else { col.ink(item) };
                painter.text(at.center(), Align2::CENTER_CENTER, text, font, ink);
            }
        }
        self.item_menu(&response, catalog, item, lang);
        response.clicked()
    }

    /// Portrait du marchand, niveau demandé et prix.
    fn price_cell(&mut self, painter: &egui::Painter, at: Rect, offer: Option<&Offer>, lang: Lang) {
        let right = at.right_center() - Vec2::new(6.0, 0.0);
        let Some(offer) = offer else {
            let text = tr(lang, "pas en vente", "not sold");
            let font = FontId::proportional(12.5);
            painter.text(right, Align2::RIGHT_CENTER, text, font, MUTED);
            return;
        };
        let ink = if offer.open { BRIGHT } else { MUTED };
        let price = format!("{} ₽", grouped(offer.price));
        let price = painter.text(right, Align2::RIGHT_CENTER, price, theme::heavy(13.5), ink);
        let middle = egui::pos2(price.left() - 8.0, at.center().y);
        let Some((trader, level)) = offer.trader else {
            let text = tr(lang, "marché", "flea");
            let font = FontId::proportional(12.5);
            painter.text(middle, Align2::RIGHT_CENTER, text, font, MUTED);
            return;
        };
        let level = roman(level);
        let level = painter.text(middle, Align2::RIGHT_CENTER, level, theme::heavy(13.0), ink);
        let size = Vec2::splat(24.0);
        let face = Rect::from_center_size(egui::pos2(level.left() - 17.0, middle.y), size);
        paint_trader(painter, face, &mut self.tiles, trader);
        if !offer.open {
            painter.rect_filled(face, 0.0, Color32::from_black_alpha(130));
        }
    }
}

/// Case colorée d'une chance de percer.
fn chance(painter: &egui::Painter, rect: Rect, chance: f32, size: f32) {
    let ink = match chance {
        c if c >= 0.8 => GREEN,
        c if c >= 0.25 => GOLD,
        c if c >= 0.005 => RED,
        _ => EDGE,
    };
    let fill = if ink == EDGE {
        theme::PANEL
    } else {
        ink.gamma_multiply(0.22)
    };
    painter.rect_filled(rect, 0.0, fill);
    let text = format!("{:.0}", chance * 100.0);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::heavy(size),
        ink,
    );
}

/// Caractéristiques, dans la fiche d'un objet.
pub fn specs_side(ui: &mut egui::Ui, item: &Item, lang: Lang) {
    let Some(specs) = &item.specs else { return };
    let (table, title) = match specs {
        Specs::Ammo(_) => (Table::Ammo, tr(lang, "Balistique", "Ballistics")),
        Specs::Armor(_) => (Table::Armor, "Protection"),
        Specs::Grenade(_) => (Table::Grenade, "Explosion"),
    };
    section(ui, title);
    if let Specs::Ammo(ammo) = specs {
        let text = tr(
            lang,
            "Chance de percer au premier tir, en %, selon la classe de la protection :",
            "Chance to pierce on the first shot, in %, by armor class:",
        );
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(MUTED)).wrap());
        let size = Vec2::new(ui.available_width(), 46.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let width = rect.width() / 6.0;
        for class in 1..=6u32 {
            let left = rect.left() + width * (class - 1) as f32;
            let at = Rect::from_min_size(egui::pos2(left, rect.top()), Vec2::new(width, 46.0));
            let font = FontId::proportional(12.0);
            let top = at.center_top() + Vec2::new(0.0, 8.0);
            ui.painter()
                .text(top, Align2::CENTER_CENTER, class, font, MUTED);
            let at = at.with_min_y(at.top() + 17.0).shrink2(Vec2::new(1.0, 0.0));
            chance(
                ui.painter(),
                at,
                penetration_chance(ammo.penetration, class),
                15.0,
            );
        }
        let text = tr(
            lang,
            "Estimation pour une protection neuve : le jeu ne publie pas sa formule.",
            "Estimate for a brand new armor: the game does not publish its formula.",
        );
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(MUTED)).wrap());
        ui.add_space(4.0);
    }
    for col in table.columns().0 {
        if matches!(col, Col::Pierces(_)) {
            continue;
        }
        let Some(text) = col.text(item, lang) else {
            continue;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let value = RichText::new(text)
                .font(theme::heavy(14.5))
                .color(col.ink(item));
            ui.label(value);
            ui.label(RichText::new(col.long(lang)).size(13.0).color(MUTED));
        });
    }
}

/// L'essentiel en quelques mots, pour la liste.
pub fn brief(item: &Item, lang: Lang) -> Option<String> {
    Some(match item.specs.as_ref()? {
        Specs::Ammo(a) => {
            let damage = Col::Damage.text(item, lang)?;
            let (one, two) = match lang {
                Lang::Fr => ("Pénétration", "dégâts"),
                Lang::En => ("Penetration", "damage"),
            };
            format!("{one} {}, {two} {damage}", a.penetration)
        }
        Specs::Armor(a) => {
            let class = tr(lang, "Classe", "Class");
            let what = drawer_cover(lang, a.cover);
            format!("{class} {}, {what}", a.class)
        }
        Specs::Grenade(_) => {
            let fuse = Col::Fuse.text(item, lang)?;
            format!("{}, {fuse}", Col::Blast.text(item, lang)?)
        }
    })
}

fn drawer_cover(lang: Lang, cover: Cover) -> &'static str {
    match cover {
        Cover::Vest => tr(lang, "gilet pare-balles", "body armor"),
        Cover::Carrier => tr(lang, "porte-plaques", "plate carrier"),
        Cover::Plate => tr(lang, "plaque", "plate"),
        Cover::Helmet => tr(lang, "casque", "helmet"),
        Cover::Attachment => tr(lang, "pièce de casque", "helmet part"),
        Cover::Face => tr(lang, "masque ou lunettes", "mask or glasses"),
    }
}
