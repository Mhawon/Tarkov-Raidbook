//! Page « Encyclopédie » : recherche dans le catalogue, et fiche d'un objet (porte d'une clé, endroits où
//! le trouver, quêtes et améliorations qui le demandent, prix, trocs).

use std::sync::Arc;

use eframe::egui::{self, Color32, Frame, Margin, RichText, Sense, Stroke, StrokeKind, Vec2};
use tmo_core::{
    Article, Block, Catalog, Drawer, GameMap, Group, Item, Lang, MapConfig, NeedKind, Part, Pos,
    Rules, Shelf, Span, Spot, Stack, Use, now,
};

use crate::compare::{Col, brief, offer, rank, specs_side};
use crate::dashboard::{Dashboard, LIST_WIDTH, ROW, View, line, row};
use crate::dossier::{
    Dot, MARGIN, SIDE, SLOT, TWO_COLUMNS, column, framed, grouped, link, portrait, section, slot,
};
use crate::overlay::{floor_of, wake};
use crate::quest_card::paint_image;
use crate::state::{Load, Page, Pin};
use crate::text::{CALIBERS, group_name, tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, CYAN, GOLD, MUTED};
use crate::widgets::cell;
use crate::wiki_text::{self, Word};

/// Trocs et fabrications montrés avant « Tout afficher ».
const FEW: usize = 6;

/// État de la page.
pub struct Browser {
    pub(crate) search: String,
    pub(crate) shelf: Shelf,
    /// Subdivision choisie ; `None` : toutes.
    pub(crate) drawer: Option<Drawer>,
    /// Colonne qui trie le tableau, et si le plus petit vient d'abord.
    pub(crate) sort: Option<(Col, bool)>,
    /// Seulement ce qui s'achète au niveau actuel.
    pub(crate) reach: bool,
    pub(crate) selected: Option<String>,
    /// Boss ouvert, partie du corps visée, et seulement les munitions en vente.
    pub(crate) foe: Option<String>,
    pub(crate) part: Part,
    pub(crate) affordable: bool,
    /// Munition dont la silhouette donne le nombre de tirs.
    pub(crate) round: Option<String>,
    /// Carte choisie pour la fiche ouverte.
    pub(crate) map: Option<String>,
    /// Longues listes dépliées.
    all: bool,
    /// Il y a de quoi déplier.
    long: bool,
    /// Résultats de la dernière recherche.
    found: Option<Found>,
    drawers: Option<Drawers>,
}

/// Subdivisions d'une catégorie, avec leur nombre d'objets.
type Drawers = (Arc<Catalog>, Shelf, Vec<(Drawer, usize)>);

struct Found {
    catalog: Arc<Catalog>,
    query: (String, Shelf, Option<Drawer>),
    items: Vec<usize>,
    /// Résultats hors de la catégorie, quand elle n'en a pas.
    elsewhere: usize,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            search: String::new(),
            // Un tableau, plutôt qu'une liste de 5 000 objets.
            shelf: Shelf::Ammo,
            drawer: None,
            sort: None,
            reach: false,
            foe: None,
            part: Part::Chest,
            affordable: true,
            round: None,
            selected: None,
            map: None,
            all: false,
            long: false,
            found: None,
            drawers: None,
        }
    }
}

impl Browser {
    fn open(&mut self, item: String) {
        if self.selected.as_ref() != Some(&item) {
            self.show(Some(item));
        }
    }

    /// Change de catégorie ; la recherche en cours est gardée.
    pub(crate) fn browse(&mut self, shelf: Shelf) {
        self.shelf = shelf;
        self.pull(None);
    }

    pub(crate) fn meet(&mut self, foe: String) {
        self.show(None);
        self.foe = Some(foe);
        self.round = None;
    }

    pub(crate) fn pull(&mut self, drawer: Option<Drawer>) {
        self.drawer = drawer;
        self.sort = None;
        self.show(None);
    }

    /// Subdivisions de la catégorie ouverte.
    pub(crate) fn drawers(&mut self, catalog: &Arc<Catalog>) -> Vec<(Drawer, usize)> {
        let known = self.drawers.as_ref();
        if known.is_none_or(|(of, shelf, _)| *shelf != self.shelf || !Arc::ptr_eq(of, catalog)) {
            let mut all = catalog.drawers(self.shelf);
            // Trop de choix : les catégories d'un ou deux objets restent dans « Tout ».
            if all.len() > 10 {
                all.retain(|(drawer, n)| *n > 2 || !matches!(drawer, Drawer::Category(_)));
            }
            // Les calibres gardent leur place, les autres vont du plus fourni au moins fourni.
            all.sort_by_key(|(drawer, _)| match drawer {
                Drawer::Caliber(id) => CALIBERS.iter().position(|(known, _)| known == id),
                Drawer::Grenade => Some(CALIBERS.len() + 1),
                Drawer::OtherAmmo => Some(CALIBERS.len() + 2),
                _ => None,
            });
            self.drawers = Some((Arc::clone(catalog), self.shelf, all));
        }
        let known = self.drawers.as_ref();
        known.map(|(.., all)| all.clone()).unwrap_or_default()
    }

    pub(crate) fn show(&mut self, item: Option<String>) {
        self.selected = item;
        self.map = None;
        self.all = false;
    }
}

/// Ce qu'un clic dans la fiche demande, une fois le dessin fini.
#[derive(Default)]
pub struct Go {
    pub item: Option<String>,
    pub quest: Option<String>,
}

impl Dashboard {
    pub fn items(&mut self, ui: &mut egui::Ui) {
        let (settings, data, profile, error, catalog, wanted) = {
            let mut state = self.shared.lock();
            (
                state.settings.clone(),
                state.data.clone(),
                state.profile().clone(),
                state.data_error.clone(),
                state.catalog.clone(),
                state.item.take(),
            )
        };
        let lang = settings.lang;
        if let Some(item) = wanted {
            self.items.open(item);
        }
        let loading = tr(lang, "Chargement des objets…", "Loading items…");
        let Some(data) = data else {
            ui.centered_and_justified(|ui| match error {
                Some(error) => ui.colored_label(GOLD, error),
                None => ui.label(loading),
            });
            return;
        };
        let load = || {
            let ctx = ui.ctx().clone();
            let done = move || wake(&ctx);
            self.shared.load_catalog(&data, self.cache.clone(), done);
        };
        let catalog = match catalog {
            Some(Load::Ready(catalog)) => catalog,
            Some(Load::Failed(error)) => {
                let retry = tr(lang, "Réessayer", "Retry");
                let mut again = false;
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.colored_label(GOLD, error);
                    again = ui.button(retry).clicked();
                });
                if again {
                    self.shared.lock().catalog = None;
                    ui.ctx().request_repaint();
                }
                return;
            }
            state => {
                if state.is_none() {
                    load();
                }
                ui.centered_and_justified(|ui| ui.label(loading));
                return;
            }
        };
        let rules = Rules::new(&data.game.quests, &profile, now());
        let view = View {
            settings: &settings,
            data: &data,
            profile: &profile,
            rules: &rules,
        };
        // Demandée depuis une partie ; elle attend que les fiches soient chargées.
        if let Some(ids) = self.shared.lock().foe.take() {
            self.items.browse(Shelf::Bosses);
            let known = |id: &&&str| catalog.foes.iter().any(|f| f.id == **id);
            if let Some(id) = ids.iter().find(known) {
                self.items.meet((*id).to_owned());
            }
        }
        self.scene(Page::Items, None);
        self.shelf_bar(ui, &view, &catalog);
        self.find(ui.ctx(), &catalog);
        let mut go = Go::default();
        if self.items.shelf == Shelf::Bosses {
            let frame = Frame::new()
                .fill(theme::veil())
                .inner_margin(Margin::same(14));
            egui::Panel::left("foes")
                .frame(frame)
                .default_size(270.0)
                .size_range(LIST_WIDTH)
                .show(ui, |ui| self.foe_list(ui, &catalog, lang));
            if self.items.selected.is_some() {
                self.sheet(ui, &view, &catalog, &mut go);
            } else {
                self.foe_sheet(ui, &view, &catalog, &mut go);
            }
        } else if self.comparing() {
            let found = self.items.found.take();
            let shown = found
                .as_ref()
                .map_or((&[][..], 0), |f| (&f.items, f.elsewhere));
            self.compare(ui, &view, &catalog, shown);
            self.items.found = found;
        } else {
            let frame = Frame::new()
                .fill(theme::veil())
                .inner_margin(Margin::same(14));
            egui::Panel::left("items")
                .frame(frame)
                .default_size(370.0)
                .size_range(LIST_WIDTH)
                .show(ui, |ui| self.shelves(ui, &catalog, lang));
            self.sheet(ui, &view, &catalog, &mut go);
        }
        if let Some(item) = go.item {
            self.items.open(item);
            ui.ctx().request_repaint();
        }
        if let Some(quest) = go.quest {
            self.selected = Some(quest);
            self.story = false;
            self.graph = None;
            self.shared.lock().page = Page::Quests;
            ui.ctx().request_repaint();
        }
    }

    /// Refait la recherche si la demande a changé.
    fn find(&mut self, ctx: &egui::Context, catalog: &Arc<Catalog>) {
        let page = &self.items;
        let query = (page.search.clone(), page.shelf, page.drawer.clone());
        if page.shelf == Shelf::Bosses {
            return;
        }
        let known = page.found.as_ref();
        if known.is_some_and(|f| f.query == query && Arc::ptr_eq(&f.catalog, catalog)) {
            return;
        }
        let mut items = catalog.search(&query.0, query.1);
        if let Some(drawer) = &query.2 {
            items.retain(|i| catalog.items[*i].drawer == *drawer);
        }
        rank(&mut items, catalog, query.1, query.2.as_ref());
        let mut elsewhere = 0;
        match (&items[..], query.0.is_empty()) {
            // Un seul résultat : sa fiche s'ouvre d'elle-même.
            ([only], false) => self.items.open(catalog.items[*only].id.clone()),
            ([], false) => elsewhere = catalog.search(&query.0, Shelf::All).len(),
            _ => {}
        }
        self.items.found = Some(Found {
            catalog: Arc::clone(catalog),
            query,
            items,
            elsewhere,
        });
        ctx.request_repaint();
    }

    /// La recherche n'a rien donné dans cette catégorie.
    fn no_result(&mut self, ui: &mut egui::Ui, elsewhere: usize, lang: Lang) {
        let text = tr(lang, "Aucun résultat.", "No result.");
        ui.label(RichText::new(text).color(MUTED));
        let text = match lang {
            Lang::Fr => format!("Chercher dans tous les objets ({elsewhere})"),
            Lang::En => format!("Search every item ({elsewhere})"),
        };
        if elsewhere > 0 && ui.button(text).clicked() {
            self.items.browse(Shelf::All);
            ui.ctx().request_repaint();
        }
    }

    /// Tableau vide : rien de tel dans la catégorie, ou rien en vente.
    pub(crate) fn empty_table(
        &mut self,
        ui: &mut egui::Ui,
        found: &[usize],
        elsewhere: usize,
        lang: Lang,
    ) {
        if found.is_empty() {
            self.no_result(ui, elsewhere, lang);
            return;
        }
        let text = tr(
            lang,
            "Rien n'est en vente au niveau actuel.",
            "Nothing is on sale at the current level.",
        );
        ui.label(RichText::new(text).color(MUTED));
    }

    /// Liste des objets trouvés.
    fn shelves(&mut self, ui: &mut egui::Ui, catalog: &Arc<Catalog>, lang: Lang) {
        if self.has_table() {
            let text = tr(lang, "Revenir au tableau", "Back to the table");
            if ui.button(text).clicked() {
                self.items.show(None);
                ui.ctx().request_repaint();
            }
            ui.add_space(4.0);
        }
        let found = self.items.found.take();
        let shown = found.as_ref().map_or(&[][..], |f| &f.items);
        if shown.is_empty() {
            let elsewhere = found.as_ref().map_or(0, |f| f.elsewhere);
            self.no_result(ui, elsewhere, lang);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            ROW,
            shown.len(),
            |ui, range| {
                for i in &shown[range] {
                    self.item_row(ui, catalog, &catalog.items[*i], lang);
                }
            },
        );
        self.items.found = found;
    }

    fn item_row(&mut self, ui: &mut egui::Ui, catalog: &Catalog, item: &Item, lang: Lang) {
        let selected = self.items.selected.as_ref() == Some(&item.id);
        let (rect, response) = row(ui, ROW, selected);
        let icon = egui::Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::splat(ROW - 12.0));
        self.item_icon(ui.painter(), icon, &item.id);
        let color = if selected { BRIGHT } else { BONE };
        let at = icon.right_top() + Vec2::new(10.0, 0.0);
        let width = rect.right() - 12.0 - at.x;
        line(ui.painter(), at, &item.name, 15.0, color, width);
        // Une clé se reconnaît à sa carte.
        let mut about = vec![item.short.clone()];
        let mut maps: Vec<_> = catalog.doors(&item.id).iter().map(|d| &d.map).collect();
        maps.dedup();
        let data = self.shared.lock().data.clone();
        let maps = maps.into_iter().filter_map(|name| {
            let mut all = data.iter().flat_map(|d| &d.game.maps);
            all.find(|m| m.normalized_name == *name)
                .map(|m| m.name.clone())
        });
        let mut maps: Vec<_> = maps.collect();
        maps.dedup();
        if maps.is_empty() {
            about.push(group_name(lang, item.group).to_owned());
        } else {
            maps.truncate(2);
            about.extend(maps);
        }
        if let Some(brief) = brief(item, lang) {
            about = vec![brief];
        }
        about.retain(|text| !text.is_empty());
        let under = icon.left_bottom() + Vec2::new(icon.width() + 10.0, -17.0);
        // Prix tiré d'une ou deux offres : en gris, il ne vaut pas les autres.
        let color = item.few_offers().map_or(BONE, |_| MUTED);
        // Sur la seconde ligne, pour laisser sa place au nom.
        let price = worth(item).map_or(0.0, |price| {
            let text = format!("{} ₽", grouped(price));
            let painter = ui.painter();
            let text = painter.layout_no_wrap(text, egui::FontId::proportional(12.5), color);
            let taken = text.size().x;
            let at = egui::Pos2::new(rect.right() - 12.0 - taken, under.y);
            painter.galley(at, text, color);
            taken + 10.0
        });
        line(
            ui.painter(),
            under,
            &about.join(", "),
            12.5,
            MUTED,
            width - price,
        );
        self.item_menu(&response, catalog, item, lang);
        if response.clicked() {
            self.items.open(item.id.clone());
        }
    }

    pub(crate) fn item_icon(&mut self, painter: &egui::Painter, rect: egui::Rect, id: &str) {
        slot(painter, rect);
        self.bare_icon(painter, rect, id);
    }

    pub(crate) fn bare_icon(&mut self, painter: &egui::Painter, rect: egui::Rect, id: &str) {
        let url = format!("https://assets.tarkov.dev/{id}-icon.webp");
        paint_image(painter, rect.shrink(2.0), &mut self.tiles, &url);
    }

    /// Fiche de l'objet choisi.
    fn sheet(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Catalog, go: &mut Go) {
        let lang = view.settings.lang;
        let selected = self.items.selected.clone();
        let Some(item) = selected.and_then(|id| catalog.item(&id)) else {
            let text = tr(
                lang,
                "Chercher une clé, une carte d'accès ou un objet pour savoir où le trouver et à \
                 quoi il sert.",
                "Search a key, a keycard or an item to see where to find it and what it is for.",
            );
            ui.centered_and_justified(|ui| ui.label(RichText::new(text).color(MUTED)));
            return;
        };
        let article = self.article(ui.ctx(), item);
        egui::ScrollArea::vertical()
            .id_salt(&item.id)
            .auto_shrink(false)
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::same(MARGIN as i8))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(1080.0));
                        self.item_head(ui, view, catalog, item);
                        let width = ui.available_width();
                        let page = article.as_ref();
                        if width >= TWO_COLUMNS {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                column(ui, width - SIDE - 28.0, |ui| {
                                    self.wiki_page(ui, lang, catalog, item, page, go);
                                });
                                ui.add_space(28.0);
                                column(ui, SIDE, |ui| {
                                    self.item_side(ui, view, catalog, item, page, go);
                                });
                            });
                        } else {
                            self.wiki_page(ui, lang, catalog, item, page, go);
                            self.item_side(ui, view, catalog, item, page, go);
                        }
                    });
            });
    }

    /// Page du wiki, demandée à la première ouverture ; `None` si l'objet n'en a pas.
    fn article(&self, ctx: &egui::Context, item: &Item) -> Option<Load<Article>> {
        let link = item.wiki.clone()?;
        if let Some(known) = self.shared.lock().articles.get(&item.id) {
            return Some(known.clone());
        }
        let (ctx, cache) = (ctx.clone(), self.cache.clone());
        self.shared
            .load_article(item.id.clone(), link, cache, move || wake(&ctx));
        Some(Load::Loading)
    }

    fn item_head(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Catalog, item: &Item) {
        let lang = view.settings.lang;
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
            let id = &item.id;
            portrait(ui.painter(), rect, |painter, rect| {
                let url = format!("https://assets.tarkov.dev/{id}-512.webp");
                paint_image(painter, rect.shrink(4.0), &mut self.tiles, &url);
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add(egui::Label::new(theme::title(&item.name, 26.0)).wrap());
                let mut facts = vec![group_name(lang, item.group).to_owned()];
                facts.extend(item.english.clone());
                if let Some(uses) = item.uses {
                    facts.push(match (lang, uses) {
                        (Lang::Fr, 1) => "1 utilisation".to_owned(),
                        (Lang::Fr, n) => format!("{n} utilisations"),
                        (Lang::En, 1) => "1 use".to_owned(),
                        (Lang::En, n) => format!("{n} uses"),
                    });
                }
                facts.retain(|f| !f.is_empty());
                ui.add(egui::Label::new(RichText::new(facts.join(", ")).color(MUTED)).wrap());
                main_prices(ui, view, catalog, item);
                ui.horizontal(|ui| {
                    let spots = pinned(catalog, item);
                    if let Some((map, ..)) = spots.first() {
                        let text = tr(lang, "Voir sur la carte", "Show on the map");
                        let map = self.items.map.clone().unwrap_or_else(|| map.clone());
                        if ui.button(text).clicked() {
                            self.pin(ui.ctx(), item, spots, &map);
                        }
                    }
                    let text = if view.settings.watches(&item.id) {
                        tr(lang, "Ne plus suivre", "Stop watching")
                    } else {
                        tr(lang, "Suivre le prix", "Watch the price")
                    };
                    if ui.button(text).clicked() {
                        self.shared.lock().settings.toggle_watched(&item.id);
                        ui.ctx().request_repaint();
                    }
                    if let Some(url) = &item.wiki
                        && ui.button("Wiki").clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                });
                if !item.about.is_empty() {
                    let about = RichText::new(&item.about).size(13.0).color(MUTED);
                    ui.add(egui::Label::new(about).wrap());
                }
            });
        });
    }

    /// Clic droit sur un objet, dans la liste ou dans un tableau.
    pub(crate) fn item_menu(
        &self,
        response: &egui::Response,
        catalog: &Catalog,
        item: &Item,
        lang: Lang,
    ) {
        response.context_menu(|ui| {
            ui.set_min_width(190.0);
            ui.label(RichText::new(&item.name).size(12.5).color(MUTED));
            let spots = pinned(catalog, item);
            if let Some((map, ..)) = spots.first() {
                let map = map.clone();
                let text = tr(lang, "Voir sur la carte", "Show on the map");
                if ui.button(text).clicked() {
                    self.pin(ui.ctx(), item, spots, &map);
                }
            }
            self.watch_entry(ui, lang, &item.id);
            if let Some(url) = &item.wiki
                && ui.button(tr(lang, "Page du wiki", "Wiki page")).clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        });
    }

    /// « Suivre le prix », dans un menu.
    pub(crate) fn watch_entry(&self, ui: &mut egui::Ui, lang: Lang, id: &str) {
        let on = self.shared.lock().settings.watches(id);
        let text = if on {
            tr(lang, "Ne plus suivre", "Stop watching")
        } else {
            tr(lang, "Suivre le prix", "Watch the price")
        };
        if ui.button(text).clicked() {
            self.shared.lock().settings.toggle_watched(id);
            wake(ui.ctx());
        }
    }

    fn pin(&self, ctx: &egui::Context, item: &Item, spots: Vec<(String, Pos, bool)>, map: &str) {
        let pin = Pin {
            item: item.id.clone(),
            name: item.short.clone(),
            spots,
        };
        self.shared.lock().pin(pin, map);
        wake(ctx);
    }

    /// Porte, contenu et endroits où trouver l'objet, d'après le wiki.
    fn wiki_page(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        item: &Item,
        page: Option<&Load<Article>>,
        go: &mut Go,
    ) {
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(14.0);
            ui.label(RichText::new(text).color(MUTED));
        };
        let page = match page {
            None => {
                let text = tr(
                    lang,
                    "Pas encore de page sur le wiki pour cet objet.",
                    "No wiki page for this item yet.",
                );
                return note(ui, text);
            }
            Some(Load::Loading) => {
                return note(ui, tr(lang, "Lecture du wiki…", "Reading the wiki…"));
            }
            Some(Load::Failed(_)) => {
                note(ui, tr(lang, "Wiki injoignable.", "Wiki unreachable."));
                if ui.button(tr(lang, "Réessayer", "Retry")).clicked() {
                    self.shared.lock().articles.remove(&item.id);
                    ui.ctx().request_repaint();
                }
                return;
            }
            Some(Load::Ready(page)) => page,
        };
        let sections = [
            (tr(lang, "La porte", "The door"), &page.door),
            (
                tr(lang, "Derrière la porte", "Behind the door"),
                &page.inside,
            ),
            (tr(lang, "Où la trouver", "Where to find it"), &page.found),
            (tr(lang, "À savoir", "Good to know"), &page.notes),
        ];
        let mut any = false;
        for (title, blocks) in sections {
            if blocks.is_empty() {
                continue;
            }
            any = true;
            // « La trouver » ne convient qu'à une clé ou à une carte.
            let key = matches!(item.group, Group::Key | Group::Card);
            let title = match lang {
                Lang::Fr if !key && title.starts_with("Où") => "Où le trouver",
                _ => title,
            };
            section(ui, title);
            self.blocks(ui, lang, catalog, blocks, go);
        }
        if any {
            ui.add_space(6.0);
            let source = tr(
                lang,
                "Textes et images du wiki, CC BY-NC-SA. Seuls les noms et les phrases courantes \
                 sont traduits.",
                "Text and images from the wiki, CC BY-NC-SA",
            );
            ui.label(RichText::new(source).size(11.0).color(MUTED));
        } else {
            let text = tr(
                lang,
                "Le wiki ne dit pas où trouver cet objet.",
                "The wiki does not say where to find this item.",
            );
            note(ui, text);
        }
    }

    pub(crate) fn blocks(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        blocks: &[Block],
        go: &mut Go,
    ) {
        for block in blocks {
            match block {
                Block::Heading(spans) => {
                    let text = wiki_text::line(lang, catalog, spans);
                    let text: String = text.into_iter().map(|w| w.text).collect();
                    ui.add_space(6.0);
                    ui.label(RichText::new(text).font(theme::heavy(14.5)).color(BRIGHT));
                }
                Block::Line { depth, spans } => {
                    let words = wiki_text::line(lang, catalog, spans);
                    wiki_line(ui, *depth, words, go);
                }
                Block::Images(images) => {
                    ui.add_space(4.0);
                    let shown = images.iter().cloned().map(|mut image| {
                        image.caption = wiki_text::caption(lang, &image.caption);
                        image
                    });
                    let shown = Arc::new(shown.collect());
                    self.thumbnails(ui, &shown, lang);
                }
            }
        }
    }

    /// Carte, usages et moyens d'obtenir l'objet.
    fn item_side(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        item: &Item,
        page: Option<&Load<Article>>,
        go: &mut Go,
    ) {
        let lang = view.settings.lang;
        self.items.long = false;
        specs_side(ui, item, lang);
        self.item_map(ui, view, catalog, item);

        // À quoi il sert.
        let uses = catalog.uses(&item.id);
        let upgrades = catalog.upgrades(&item.id);
        let story = match page {
            Some(Load::Ready(page)) => story(catalog, &page.quests, uses),
            _ => Vec::new(),
        };
        if !uses.is_empty() || !upgrades.is_empty() || !story.is_empty() {
            section(ui, tr(lang, "Sert à", "Used for"));
        }
        for used in uses.iter().take(self.few(uses.len())) {
            let Some(quest) = view.data.game.quest(&used.quest) else {
                continue;
            };
            link(ui, view, quest, &mut go.quest);
            let mut facts = Vec::new();
            facts.push(match used.kind {
                NeedKind::Key => tr(lang, "clé demandée", "key needed").to_owned(),
                NeedKind::Weapon => tr(lang, "arme à utiliser", "weapon to use").to_owned(),
                NeedKind::Item => format!("{} {}", tr(lang, "à poser :", "to place:"), used.count),
                NeedKind::Find => {
                    format!("{} {}", tr(lang, "à remettre :", "to hand in:"), used.count)
                }
            });
            if used.raid {
                facts.push(tr(lang, "trouvé en partie", "found in raid").to_owned());
            }
            if used.choices > 1 {
                facts.push(match lang {
                    Lang::Fr => format!("au choix parmi {}", used.choices),
                    Lang::En => format!("one of {}", used.choices),
                });
            }
            detail(ui, &facts.join(", "));
        }
        for upgrade in upgrades {
            let level = tr(lang, "niveau", "level");
            let text = format!("{}, {level} {}", upgrade.station, upgrade.level);
            ui.label(RichText::new(text).color(BONE));
            detail(
                ui,
                &format!("{} {}", tr(lang, "quantité :", "quantity:"), upgrade.count),
            );
        }
        for spans in story {
            wiki_line(ui, 0, wiki_text::line(lang, catalog, spans), go);
        }

        self.get(ui, view, catalog, item, go);
        if self.items.long {
            ui.add_space(8.0);
            let text = if self.items.all {
                tr(lang, "Réduire les listes", "Shorten the lists")
            } else {
                tr(lang, "Tout afficher", "Show everything")
            };
            if ui.button(text).clicked() {
                self.items.all = !self.items.all;
            }
        }
    }

    /// Prix, marchands, trocs, fabrications et récompenses.
    fn get(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Catalog, item: &Item, go: &mut Go) {
        let lang = view.settings.lang;
        let quest_name = |id: &Option<String>| {
            let quest = id.as_ref().and_then(|id| view.data.game.quest(id))?;
            let after = tr(lang, "après", "after");
            Some(format!("{after} « {} »", quest.name))
        };
        let from = |trader: &str, level: u32| {
            let text = tr(lang, "niveau", "level");
            format!("{}, {text} {level}", trader_name(lang, trader))
        };
        if item.group != Group::Quest {
            section(ui, tr(lang, "Prix", "Price"));
            match item.flea {
                Some(price) if !item.no_flea => {
                    let text = tr(
                        lang,
                        "au marché, moyenne sur 24 h",
                        "flea market, 24 h average",
                    );
                    price_line(ui, price, text);
                }
                _ => {
                    let text = if item.no_flea {
                        tr(lang, "Interdit au marché", "Banned from the flea market")
                    } else {
                        tr(lang, "Prix du marché inconnu", "Flea market price unknown")
                    };
                    ui.label(RichText::new(text).color(MUTED));
                }
            }
            for sale in &item.sales {
                let text = tr(lang, "en vente chez", "sold by");
                let mut text = format!("{text} {}", from(&sale.trader, sale.level));
                if let Some(quest) = quest_name(&sale.quest) {
                    text = format!("{text}, {quest}");
                }
                price_line(ui, sale.price, &text);
            }
            if let Some((trader, price)) = &item.sell {
                let text = tr(lang, "si vendu à", "if sold to");
                price_line(ui, *price, &format!("{text} {}", trader_name(lang, trader)));
            }
        }

        let rewards = catalog.rewards(&item.id);
        if !rewards.is_empty() {
            section(ui, tr(lang, "Donné par une quête", "Quest reward"));
            for id in rewards.iter().take(self.few(rewards.len())) {
                if let Some(quest) = view.data.game.quest(id) {
                    link(ui, view, quest, &mut go.quest);
                }
            }
        }

        let gets = |gives: &Stack| gives.id == item.id;
        let takes = |wants: &[Stack]| wants.iter().any(|s| s.id == item.id);
        let time = |seconds: u64| match (seconds / 3600, seconds % 3600 / 60) {
            (0, minutes) => format!("{minutes} min"),
            (hours, 0) => format!("{hours} h"),
            (hours, minutes) => format!("{hours} h {minutes:02}"),
        };
        for (title, craft, given) in [
            (
                tr(lang, "Troc pour l'obtenir", "Barters to get it"),
                false,
                true,
            ),
            (tr(lang, "Fabrication", "Crafting"), true, true),
            (
                tr(lang, "Accepté en troc", "Accepted in barters"),
                false,
                false,
            ),
            (tr(lang, "Sert à fabriquer", "Used to craft"), true, false),
        ] {
            let mut trades: Vec<(String, &Stack, &[Stack])> = Vec::new();
            if craft {
                for c in &catalog.crafts {
                    let level = tr(lang, "niveau", "level");
                    let place = format!("{}, {level} {}, {}", c.station, c.level, time(c.seconds));
                    trades.push((place, &c.gives, &c.wants));
                }
            } else {
                for b in &catalog.barters {
                    let mut place = from(&b.trader, b.level);
                    if let Some(quest) = quest_name(&b.quest) {
                        place = format!("{place}, {quest}");
                    }
                    trades.push((place, &b.gives, &b.wants));
                }
            }
            trades.retain(|(_, gives, wants)| if given { gets(gives) } else { takes(wants) });
            if trades.is_empty() {
                continue;
            }
            section(ui, title);
            let few = self.few(trades.len());
            for (place, gives, wants) in trades.into_iter().take(few) {
                ui.label(RichText::new(place).size(13.0).color(MUTED));
                self.trade(ui, gives, wants, lang, go);
            }
        }
    }

    /// Longueur montrée d'une liste.
    fn few(&mut self, all: usize) -> usize {
        self.items.long |= all > FEW;
        if self.items.all { all } else { FEW }
    }

    /// Objets donnés, flèche, objet reçu ; chacun ouvre sa fiche.
    fn trade(
        &mut self,
        ui: &mut egui::Ui,
        gives: &Stack,
        wants: &[Stack],
        lang: Lang,
        go: &mut Go,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for (i, stack) in wants.iter().chain([gives]).enumerate() {
                if i == wants.len() {
                    ui.label(RichText::new("→").color(MUTED));
                }
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(SLOT), Sense::click());
                self.item_icon(ui.painter(), rect, &stack.id);
                if stack.count > 1 {
                    let at = rect.right_bottom() - Vec2::new(3.0, 1.0);
                    let anchor = egui::Align2::RIGHT_BOTTOM;
                    let count = grouped(stack.count.into());
                    let font = theme::heavy(12.0);
                    ui.painter().text(at, anchor, count, font, BRIGHT);
                }
                if response.hovered() {
                    let edge = Stroke::new(1.0, BRIGHT);
                    ui.painter()
                        .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
                }
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let quantity = tr(lang, "Quantité", "Quantity");
                let hint = format!("{}\n{quantity} {}", stack.name, grouped(stack.count.into()));
                if response.on_hover_text(hint).clicked() {
                    go.item = Some(stack.id.clone());
                }
            }
        });
    }

    /// Aperçu de la carte : portes en doré, apparitions possibles en bleu.
    fn item_map(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Catalog, item: &Item) {
        let lang = view.settings.lang;
        let (doors, spawns) = (catalog.doors(&item.id), catalog.spawns(&item.id));
        let maps = maps_of(view, doors, spawns);
        let wanted = self.items.map.as_ref();
        let chosen = maps
            .iter()
            .find(|(m, _)| Some(&m.normalized_name) == wanted);
        let Some((map, config)) = chosen.or(maps.first()).copied() else {
            return;
        };
        section(ui, tr(lang, "Sur le terrain", "On the ground"));
        ui.horizontal_wrapped(|ui| {
            for (other, _) in &maps {
                if cell(ui, &other.name, other.id == map.id).clicked() {
                    self.items.map = Some(other.normalized_name.clone());
                }
            }
        });
        let here = |spots: &[Spot]| -> Vec<Pos> {
            let spots = spots.iter().filter(|s| s.map == map.normalized_name);
            spots.map(|s| s.pos).collect()
        };
        let (doors, spawns) = (here(doors), here(spawns));
        let at = |p: &Pos| config.project(p.x, p.z);
        // La porte d'abord : les apparitions peuvent être à l'autre bout de la carte.
        let main = if doors.is_empty() { &spawns } else { &doors };
        let least = if doors.is_empty() { 0.2 } else { 0.12 };
        let area = framed(main.iter().map(at), config.world_rect(), least);
        let first = main.first();
        let floor = first.and_then(|p| floor_of(config, p.x, p.z, p.y, p.y));
        let dot = |pos: &Pos, door: bool| Dot {
            at: at(pos),
            number: None,
            radius: if door { 8.0 } else { 5.0 },
            fill: if door { GOLD } else { CYAN },
            ink: theme::BLACK,
            over: door,
        };
        let dots = spawns.iter().map(|p| dot(p, false));
        let dots = dots.chain(doors.iter().map(|p| dot(p, true))).collect();
        let response = self.ground(ui, view, config, floor, area, dots);
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hint = tr(lang, "Montrer sur la grande carte", "Show on the big map");
        if response.on_hover_text(hint).clicked() {
            let spots = pinned(catalog, item);
            self.pin(ui.ctx(), item, spots, &map.normalized_name);
        }
        let legend = |ui: &mut egui::Ui, count: usize, color: Color32, one: &str, many: &str| {
            if count > 0 {
                let text = format!("{count} {}", if count > 1 { many } else { one });
                ui.label(RichText::new(text).size(13.0).color(color));
            }
        };
        ui.horizontal_wrapped(|ui| {
            let (one, many) = match lang {
                Lang::Fr => ("porte", "portes"),
                Lang::En => ("door", "doors"),
            };
            legend(ui, doors.len(), GOLD, one, many);
            let (one, many) = match (item.group, lang) {
                (Group::Quest, Lang::Fr) => ("emplacement", "emplacements possibles"),
                (Group::Quest, Lang::En) => ("location", "possible locations"),
                (_, Lang::Fr) => ("apparition possible", "apparitions possibles"),
                (_, Lang::En) => ("possible spawn", "possible spawns"),
            };
            legend(ui, spawns.len(), CYAN, one, many);
        });
        if let Some(credit) = config.credit() {
            let text = RichText::new(credit).size(11.0);
            ui.label(text.color(MUTED));
        }
    }
}

/// Endroits à épingler sur la grande carte, portes d'abord.
fn pinned(catalog: &Catalog, item: &Item) -> Vec<(String, Pos, bool)> {
    let spots = |spots: &[Spot], door: bool| -> Vec<_> {
        let spots = spots.iter().map(|s| (s.map.clone(), s.pos, door));
        spots.collect()
    };
    let mut all = spots(catalog.doors(&item.id), true);
    all.extend(spots(catalog.spawns(&item.id), false));
    all
}

/// Cartes où l'objet a un endroit connu : celles de ses portes, puis celles où il apparaît le plus.
/// Les variantes d'une carte (nuit, haut niveau) partagent un fond : l'ordinaire suffit.
fn maps_of<'v>(
    view: &'v View,
    doors: &[Spot],
    spawns: &[Spot],
) -> Vec<(&'v GameMap, &'v MapConfig)> {
    let count = |spots: &[Spot], map: &GameMap| {
        let here = spots.iter().filter(|s| s.map == map.normalized_name);
        here.count()
    };
    let mut maps: Vec<_> = view
        .data
        .game
        .maps
        .iter()
        .filter(|m| count(doors, m) + count(spawns, m) > 0)
        .filter_map(|m| Some((m, view.data.config(&m.normalized_name)?)))
        .collect();
    maps.sort_by_key(|(m, config)| m.normalized_name != config.key);
    let mut seen: Vec<&str> = Vec::new();
    maps.retain(|(_, config)| {
        let new = !seen.contains(&config.key.as_str());
        seen.push(&config.key);
        new
    });
    maps.sort_by_key(|(m, _)| std::cmp::Reverse((count(doors, m), count(spawns, m))));
    maps
}

/// Usages que seul le wiki connaît, comme les chapitres d'histoire.
fn story<'b>(catalog: &Catalog, blocks: &'b [Block], uses: &[Use]) -> Vec<&'b [Span]> {
    let lines = blocks.iter().filter_map(|block| match block {
        Block::Line { spans, .. } => Some(spans.as_slice()),
        _ => None,
    });
    let new = |spans: &&[Span]| {
        let links = spans.iter().filter_map(|s| s.link.as_deref());
        let mut quests = links.filter_map(|page| catalog.page_quest(page)).peekable();
        quests.peek().is_none() || quests.any(|id| uses.iter().all(|u| u.quest != id))
    };
    lines.filter(new).collect()
}

/// Ligne du wiki, avec ses liens vers les fiches et les quêtes.
fn wiki_line(ui: &mut egui::Ui, depth: u8, words: Vec<Word>, go: &mut Go) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if depth > 0 {
            ui.add_space(f32::from(depth - 1) * 16.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 16.0), Sense::hover());
            let at = rect.left_center() + Vec2::new(4.0, 1.0);
            ui.painter().circle_filled(at, 2.0, MUTED);
        }
        for word in words {
            if word.item.is_none() && word.quest.is_none() {
                ui.label(RichText::new(word.text).color(BONE));
                continue;
            }
            let text = RichText::new(word.text).color(CYAN);
            let label = ui.add(egui::Label::new(text).sense(Sense::click()));
            if label
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                go.item = word.item;
                go.quest = word.quest;
            }
        }
    });
}

/// Précision sous un nom.
fn detail(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let text = RichText::new(text).size(12.5).color(MUTED);
        ui.add(egui::Label::new(text).wrap());
    });
}

/// Valeur d'un objet en un nombre : au marché, sinon chez le marchand qui en donne le plus.
fn worth(item: &Item) -> Option<u64> {
    let flea = item.flea.filter(|_| !item.no_flea);
    flea.or(item.sell.as_ref().map(|(_, price)| *price))
}

/// Les prix qui comptent, sous le nom de l'objet ; le détail est dans la colonne de droite.
fn main_prices(ui: &mut egui::Ui, view: &View, catalog: &Catalog, item: &Item) {
    if item.group == Group::Quest {
        return;
    }
    let lang = view.settings.lang;
    match item.flea.filter(|_| !item.no_flea) {
        Some(price) => {
            price_line(ui, price, tr(lang, "au marché", "on the flea market"));
            let few = match item.few_offers() {
                None => None,
                Some(0) => Some(tr(lang, "aucune offre en ce moment", "no offer right now")),
                Some(1) => Some(tr(lang, "une seule offre", "a single offer")),
                Some(_) => Some(tr(lang, "deux offres seulement", "only two offers")),
            };
            if let Some(few) = few {
                let unsure = tr(lang, "Prix peu sûr", "Unreliable price");
                let text = format!("{unsure} : {few}");
                ui.label(RichText::new(text).size(13.0).color(GOLD));
            }
        }
        None => {
            let text = if item.no_flea {
                tr(lang, "Interdit au marché", "Banned from the flea market")
            } else {
                tr(lang, "Prix du marché inconnu", "Flea market price unknown")
            };
            ui.label(RichText::new(text).size(13.0).color(MUTED));
        }
    }
    if let Some((trader, price)) = &item.sell {
        let text = tr(lang, "si vendu à", "if sold to");
        price_line(ui, *price, &format!("{text} {}", trader_name(lang, trader)));
    }
    if let Some(offer) = offer(view, catalog, item)
        && let Some((trader, level)) = offer.trader
    {
        let (text, rank) = (
            tr(lang, "à l'achat chez", "to buy from"),
            tr(lang, "niveau", "level"),
        );
        let text = format!("{text} {}, {rank} {level}", trader_name(lang, trader));
        price_line(ui, offer.price, &text);
    }
}

fn price_line(ui: &mut egui::Ui, price: u64, about: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let price = RichText::new(format!("{} ₽", grouped(price)));
        ui.label(price.font(theme::heavy(15.0)).color(BRIGHT));
        ui.label(RichText::new(about).size(13.0).color(MUTED));
    });
}
