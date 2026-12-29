//! Encyclopédie, catégorie « Boss » : santé et protection de chaque partie du corps, balles
//! conseillées, équipement et lieux d'apparition.

use eframe::egui::{
    self, Align2, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use tmo_core::{Ammo, Catalog, Foe, GameMap, Item, Lang, Part, Pos, Shield, Slot, Specs, shots};

use crate::compare::offer;
use crate::dashboard::{Dashboard, ROW, View, line, row};
use crate::dossier::{Dot, MARGIN, SLOT, TWO_COLUMNS, column, framed, grouped, portrait, section};
use crate::items::Go;
use crate::overlay::{chance_text, floor_of, wake};
use crate::quest_card::paint_image;
use crate::state::Page;
use crate::text::tr;
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, RED};
use crate::tiles::Image;
use crate::widgets::{cell, check};

/// Balles conseillées pour une partie du corps.
const ROUNDS: usize = 9;
/// Silhouette, étiquettes et total de vie, à leur plus grande taille.
const BODY: Vec2 = Vec2::new(570.0, 640.0);
const LABEL: Vec2 = Vec2::new(124.0, 64.0);
/// Hauteur de la silhouette, et son décalage : le corps est à droite de l'image, l'arme à gauche.
const HEIGHT: f32 = 570.0;
const SHIFT: f32 = 34.0;
/// Place minimale de la liste des balles à côté.
const LIST: f32 = 300.0;
/// Vert des barres de santé du jeu.
const HEALTH: Color32 = Color32::from_rgb(18, 96, 24);

/// Balle proposée, et tirs pour tuer dans la partie visée.
struct Round<'a> {
    item: &'a Item,
    ammo: &'a Ammo,
    price: Option<u64>,
    shots: u32,
}

/// Partie du corps, et tirs pour tuer avec la balle choisie.
struct Aim {
    part: Part,
    health: u32,
    shield: Option<Shield>,
    shots: Option<u32>,
}

fn tally(lang: Lang, shots: u32) -> String {
    match (lang, shots) {
        (Lang::Fr, 1) => "1 tir".to_owned(),
        (Lang::Fr, n) => format!("{n} tirs"),
        (Lang::En, 1) => "1 shot".to_owned(),
        (Lang::En, n) => format!("{n} shots"),
    }
}

fn shots_ink(shots: u32) -> Color32 {
    match shots {
        0..=2 => GREEN,
        3..=8 => GOLD,
        _ => RED,
    }
}

const PARTS: [Part; 8] = [
    Part::Head,
    Part::Face,
    Part::Chest,
    Part::Stomach,
    Part::LeftArm,
    Part::RightArm,
    Part::LeftLeg,
    Part::RightLeg,
];

/// Le jeu coupe certains noms en deux lignes.
fn flat(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn part_name(lang: Lang, part: Part) -> &'static str {
    match part {
        Part::Head => tr(lang, "Crâne", "Skull"),
        Part::Face => tr(lang, "Visage", "Face"),
        Part::Chest => tr(lang, "Torse", "Chest"),
        Part::Stomach => tr(lang, "Ventre", "Stomach"),
        Part::LeftArm => tr(lang, "Bras gauche", "Left arm"),
        Part::RightArm => tr(lang, "Bras droit", "Right arm"),
        Part::LeftLeg => tr(lang, "Jambe gauche", "Left leg"),
        Part::RightLeg => tr(lang, "Jambe droite", "Right leg"),
    }
}

/// Du vert, facile à percer, au rouge.
fn shield_ink(shield: Option<Shield>) -> Color32 {
    match shield.map_or(0, |s| s.class) {
        0 => MUTED,
        1 | 2 => GREEN,
        3 | 4 => GOLD,
        _ => RED,
    }
}

impl Dashboard {
    /// Liste des boss, à gauche.
    pub(crate) fn foe_list(&mut self, ui: &mut egui::Ui, catalog: &Catalog, lang: Lang) {
        let query = self.items.search.trim().to_lowercase();
        let found: Vec<&Foe> = catalog
            .foes
            .iter()
            .filter(|foe| {
                let english = foe.english.as_deref().unwrap_or_default().to_lowercase();
                foe.name.to_lowercase().contains(&query) || english.contains(&query)
            })
            .collect();
        if self.items.foe.is_none() {
            self.items.foe = catalog.foes.first().map(|f| f.id.clone());
        }
        if found.is_empty() {
            let text = tr(lang, "Aucun résultat.", "No result.");
            ui.label(RichText::new(text).color(MUTED));
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let area = egui::ScrollArea::vertical().auto_shrink(false);
        area.show_rows(ui, ROW, found.len(), |ui, range| {
            for foe in &found[range] {
                let on = self.items.foe.as_ref() == Some(&foe.id) && self.items.selected.is_none();
                let (rect, response) = row(ui, ROW, on);
                let icon =
                    Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::splat(ROW - 12.0));
                self.foe_face(ui.painter(), icon, foe);
                let at = icon.right_top() + Vec2::new(10.0, 0.0);
                let width = rect.right() - 12.0 - at.x;
                let ink = if on { BRIGHT } else { BONE };
                line(ui.painter(), at, &flat(&foe.name), 15.0, ink, width);
                let health = tr(lang, "PV", "HP");
                let mut about = format!("{} {health}", foe.total());
                if let Some(leader) = foe.leaders.first() {
                    let with = tr(lang, "avec", "with");
                    about = format!("{about}, {with} {}", flat(leader));
                }
                let under = icon.left_bottom() + Vec2::new(icon.width() + 10.0, -17.0);
                line(ui.painter(), under, &about, 12.5, MUTED, width);
                if response.clicked() {
                    self.items.meet(foe.id.clone());
                }
            }
        });
    }

    fn foe_face(&mut self, painter: &egui::Painter, rect: Rect, foe: &Foe) {
        let edge = Stroke::new(1.0, EDGE);
        painter.rect(rect, 0.0, theme::BLACK, edge, StrokeKind::Inside);
        if let Some(url) = &foe.portrait {
            paint_image(painter, rect.shrink(1.0), &mut self.tiles, url);
        }
    }

    /// Fiche du boss choisi.
    pub(crate) fn foe_sheet(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        go: &mut Go,
    ) {
        let chosen = self.items.foe.clone();
        let Some(foe) = catalog.foes.iter().find(|f| Some(&f.id) == chosen.as_ref()) else {
            return;
        };
        self.scene(Page::Items, foe.poster.as_ref());
        let area = egui::ScrollArea::vertical().id_salt(&foe.id);
        area.auto_shrink(false).show(ui, |ui| {
            let frame = Frame::new().inner_margin(Margin::same(MARGIN as i8));
            frame.show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1080.0));
                self.foe_head(ui, view, catalog, foe);
                self.foe_body(ui, view, catalog, foe, go);
                let width = ui.available_width();
                if width >= TWO_COLUMNS {
                    let half = (width - 28.0) / 2.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        column(ui, half, |ui| self.foe_maps(ui, view, foe));
                        ui.add_space(28.0);
                        column(ui, half, |ui| self.foe_gear(ui, view, catalog, foe, go));
                    });
                } else {
                    self.foe_maps(ui, view, foe);
                    self.foe_gear(ui, view, catalog, foe, go);
                }
            });
        });
    }

    fn foe_head(&mut self, ui: &mut egui::Ui, view: &View, catalog: &Catalog, foe: &Foe) {
        let lang = view.settings.lang;
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
            portrait(ui.painter(), rect, |painter, rect| {
                if let Some(url) = &foe.portrait {
                    paint_image(painter, rect, &mut self.tiles, url);
                }
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(theme::title(flat(&foe.name), 26.0));
                for (title, names) in [
                    (tr(lang, "Accompagné de", "Comes with"), &foe.guards),
                    (tr(lang, "Accompagne", "Escorts"), &foe.leaders),
                ] {
                    let known = |name: &String| catalog.foes.iter().find(|f| f.name == *name);
                    let known: Vec<_> = names.iter().filter_map(known).collect();
                    if known.is_empty() {
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(title).color(MUTED));
                        for other in known {
                            if cell(ui, &flat(&other.name), false).clicked() {
                                self.items.meet(other.id.clone());
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                }
                if let Some(english) = foe.english.as_ref().or(Some(&foe.name)).filter(|_| {
                    // Les gardes n'ont pas de page à leur nom.
                    foe.leaders.is_empty()
                }) && ui.button("Wiki").clicked()
                {
                    let page = flat(english).replace(' ', "_");
                    let url = format!("https://escapefromtarkov.fandom.com/wiki/{page}");
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            });
        });
    }

    /// Silhouette à gauche, avec le nombre de tirs pour tuer ; à droite, les balles.
    fn foe_body(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        foe: &Foe,
        go: &mut Go,
    ) {
        let lang = view.settings.lang;
        section(ui, tr(lang, "Où tirer", "Where to shoot"));
        let rounds = self.rounds(view, catalog, foe);
        // Sans choix, ou s'il n'est plus proposé : la meilleure.
        let chosen = self.items.round.as_ref();
        let chosen = rounds.iter().find(|r| Some(&r.item.id) == chosen);
        let chosen = chosen.or(rounds.first());
        let shots = |part| {
            let ammo = chosen?.ammo;
            Some(shots(foe.to_kill(part), ammo, foe.shield(catalog, part)))
        };
        let parts = PARTS.map(|part| Aim {
            part,
            health: foe.health(part),
            shield: foe.shield(catalog, part),
            shots: shots(part),
        });
        let width = ui.available_width();
        if width >= BODY.x + 24.0 + LIST {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                column(ui, BODY.x, |ui| self.figure(ui, foe.total(), &parts, lang));
                ui.add_space(24.0);
                column(ui, width - BODY.x - 24.0, |ui| {
                    self.round_list(ui, foe, &parts, (&rounds, chosen), lang, go);
                });
            });
        } else {
            self.figure(ui, foe.total(), &parts, lang);
            self.round_list(ui, foe, &parts, (&rounds, chosen), lang, go);
        }
    }

    /// La meilleure balle de chaque calibre contre la partie visée : le choix dépend de l'arme.
    fn rounds<'a>(&self, view: &View, catalog: &'a Catalog, foe: &Foe) -> Vec<Round<'a>> {
        let part = self.items.part;
        let (needed, shield) = (foe.to_kill(part), foe.shield(catalog, part));
        let mut rounds = Vec::new();
        for item in &catalog.items {
            let Some(Specs::Ammo(ammo)) = &item.specs else {
                continue;
            };
            let offer = offer(view, catalog, item).filter(|o| o.open);
            if self.items.affordable && offer.is_none() {
                continue;
            }
            rounds.push(Round {
                item,
                ammo,
                price: offer.map(|o| o.price),
                shots: shots(needed, ammo, shield),
            });
        }
        // À nombre égal de tirs, celle qui perce le mieux : la protection compte moins.
        rounds.sort_by_key(|r| {
            let power = (r.ammo.penetration, r.ammo.total());
            (r.shots, std::cmp::Reverse(power))
        });
        let mut calibers = Vec::new();
        rounds.retain(|r| {
            let new = !calibers.contains(&&r.ammo.caliber);
            calibers.push(&r.ammo.caliber);
            new
        });
        rounds.truncate(ROUNDS);
        rounds
    }

    fn round_list(
        &mut self,
        ui: &mut egui::Ui,
        foe: &Foe,
        parts: &[Aim; 8],
        (rounds, chosen): (&[Round], Option<&Round>),
        lang: Lang,
        go: &mut Go,
    ) {
        let part = self.items.part;
        let title = match lang {
            Lang::Fr => format!("Viser : {}", part_name(lang, part).to_lowercase()),
            Lang::En => format!("Aim: {}", part_name(lang, part).to_lowercase()),
        };
        ui.label(RichText::new(title).font(theme::heavy(17.0)).color(BRIGHT));
        let about = match (part.spread(), lang) {
            (None, Lang::Fr) => "Tue dès que sa santé tombe à zéro.".to_owned(),
            (None, Lang::En) => "Kills as soon as its health reaches zero.".to_owned(),
            (Some(spread), Lang::Fr) => format!(
                "Ne tue pas à zéro : les dégâts en trop passent au reste du corps, × {}.",
                spread.to_string().replace('.', ",")
            ),
            (Some(spread), Lang::En) => {
                format!(
                    "Not deadly at zero: extra damage goes to the rest of the body, × {spread}."
                )
            }
        };
        ui.add(egui::Label::new(RichText::new(about).size(12.5).color(MUTED)).wrap());
        let text = tr(
            lang,
            "En vente au niveau actuel",
            "On sale at the current level",
        );
        check(ui, &mut self.items.affordable, text);
        ui.add_space(6.0);
        if rounds.is_empty() {
            let text = tr(
                lang,
                "Aucune munition n'est en vente au niveau actuel.",
                "No ammo is on sale at the current level.",
            );
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
            return;
        }

        let (head, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
        let font = FontId::proportional(12.5);
        let left = tr(
            lang,
            "Meilleure balle par calibre",
            "Best round per caliber",
        );
        let right = tr(lang, "Pour tuer", "To kill");
        let painter = ui.painter();
        painter.text(
            head.left_center(),
            Align2::LEFT_CENTER,
            left,
            font.clone(),
            MUTED,
        );
        let end = head.right_center() - Vec2::new(8.0, 0.0);
        painter.text(end, Align2::RIGHT_CENTER, right, font, MUTED);
        ui.spacing_mut().item_spacing.y = 2.0;
        for round in rounds {
            let on = chosen.is_some_and(|c| c.item.id == round.item.id);
            let (rect, response) = row(ui, 36.0, on);
            let icon = Rect::from_min_size(rect.min + Vec2::splat(4.0), Vec2::splat(28.0));
            self.item_icon(ui.painter(), icon, &round.item.id);
            let end = rect.right_center() - Vec2::new(12.0, 0.0);
            let (font, ink) = (theme::heavy(17.0), shots_ink(round.shots));
            let count = ui
                .painter()
                .text(end, Align2::RIGHT_CENTER, round.shots, font, ink);
            let at = Pos2::new(icon.right() + 9.0, rect.center().y - 9.0);
            let width = count.left() - 8.0 - at.x;
            let ink = if on { BRIGHT } else { BONE };
            line(ui.painter(), at, &round.item.name, 14.0, ink, width);
            let (power, damage) = (round.ammo.penetration, round.ammo.total());
            let mut hint = match lang {
                Lang::Fr => format!("{}\nPénétration {power}, dégâts {damage}", round.item.name),
                Lang::En => format!("{}\nPenetration {power}, damage {damage}", round.item.name),
            };
            if let Some(price) = round.price {
                hint = format!("{hint}\n{} ₽", grouped(price));
            }
            if response.on_hover_text(hint).clicked() {
                self.items.round = Some(round.item.id.clone());
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        // Le crâne et le visage se valent souvent : le premier suffit.
        let best = parts.iter().filter(|a| a.shots.is_some());
        if let Some(best) = best.min_by_key(|a| a.shots)
            && let Some(shots) = best.shots
        {
            let part = part_name(lang, best.part).to_lowercase();
            let text = match lang {
                Lang::Fr => format!(
                    "Avec la balle choisie, le plus rapide : {part}, {}.",
                    tally(lang, shots)
                ),
                Lang::En => format!(
                    "Fastest with the chosen round: {part}, {}.",
                    tally(lang, shots)
                ),
            };
            ui.add(egui::Label::new(RichText::new(text).color(BONE)).wrap());
        }
        if ui
            .button(tr(lang, "Fiche de la balle", "Round details"))
            .clicked()
        {
            go.item = chosen.map(|c| c.item.id.clone());
        }
        let mut text = tr(
            lang,
            "Estimation, sans compter l'usure de la protection.",
            "Estimate, ignoring armor wear.",
        )
        .to_owned();
        if chosen.is_some_and(|c| c.ammo.pellets > 1) {
            text.push(' ');
            text.push_str(tr(
                lang,
                "Tous les plombs sont supposés toucher.",
                "Every pellet is assumed to hit.",
            ));
        }
        if foe.gear.is_empty() {
            text.push(' ');
            text.push_str(tr(lang, "Tenue inconnue.", "Unknown outfit."));
        }
        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(MUTED)).wrap());
    }

    /// Silhouette du jeu, la partie visée en rouge. Un clic en vise une autre.
    fn figure(&mut self, ui: &mut egui::Ui, total: u32, parts: &[Aim; 8], lang: Lang) {
        let scale = (ui.available_width() / BODY.x).min(1.0);
        let (rect, _) = ui.allocate_exact_size(BODY * scale, Sense::hover());
        let size = Vec2::new(HEIGHT * 414.0 / 612.0, HEIGHT) * scale;
        let image = Rect::from_min_size(rect.min + Vec2::new(SHIFT * scale, 0.0), size);
        let chosen = self.items.part;
        let painter = ui.painter_at(rect);
        let mut missing = false;
        for (urls, uv) in layers(chosen) {
            let mut lost = 0;
            for url in &urls {
                match self.tiles.image(url) {
                    Image::Ready(texture, _) => {
                        let at = Rect::from_min_max(
                            image.min + uv.min.to_vec2() * size,
                            image.min + uv.max.to_vec2() * size,
                        );
                        painter.image(texture, at, uv, Color32::WHITE);
                        break;
                    }
                    Image::Missing => lost += 1,
                    Image::Loading => {}
                }
            }
            missing |= lost == urls.len();
        }
        for aim in parts {
            let (zone, label) = places(aim.part);
            let zone = Rect::from_min_max(
                image.min + zone.min.to_vec2() * size,
                image.min + zone.max.to_vec2() * size,
            );
            let label = Rect::from_min_size(rect.min + label * scale, LABEL * scale);
            let id = ui.scope_id().with(aim.part);
            let body = ui.interact(zone.intersect(rect), id, Sense::click());
            let card = ui.interact(label, id.with("label"), Sense::click());
            let on = aim.part == chosen;
            let hot = body.hovered() || card.hovered();
            // De l'étiquette à la partie.
            let side = if label.center().x < zone.center().x {
                label.right()
            } else {
                label.left()
            };
            let ink = if on || hot { BRIGHT } else { MUTED };
            let from = Pos2::new(side, label.center().y);
            ui.painter()
                .line_segment([from, zone.center()], Stroke::new(1.0, ink));
            ui.painter().circle_filled(zone.center(), 2.5, ink);
            tag(ui.painter(), label, aim, (on, hot), scale, lang);
            for response in [body, card] {
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    self.items.part = aim.part;
                    ui.ctx().request_repaint();
                }
            }
        }
        let feet = Pos2::new(image.left() + 0.69 * size.x, image.bottom() + 36.0 * scale);
        life(ui.painter(), feet, total, 38.0 * scale);
        let credit = if missing {
            tr(
                lang,
                "Le wiki ne donne pas la silhouette.",
                "The wiki refuses the body image.",
            )
        } else {
            tr(
                lang,
                "Image : wiki Escape from Tarkov",
                "Image: Escape from Tarkov Wiki",
            )
        };
        ui.label(RichText::new(credit).size(11.0).color(MUTED));
    }

    fn foe_gear(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        catalog: &Catalog,
        foe: &Foe,
        go: &mut Go,
    ) {
        let lang = view.settings.lang;
        section(ui, tr(lang, "Équipement", "Equipment"));
        for (slots, title) in [
            (&[Slot::Weapon][..], tr(lang, "Armes", "Weapons")),
            (&[Slot::Pistol], tr(lang, "Arme de poing", "Sidearm")),
            (&[Slot::Ammo], tr(lang, "Munitions tirées", "Ammo used")),
            (
                &[Slot::Head, Slot::Face, Slot::Armor, Slot::Plate],
                tr(lang, "Tenue", "Outfit"),
            ),
            (&[Slot::Backpack], tr(lang, "Sac", "Backpack")),
        ] {
            let worn = foe.gear.iter().filter(|w| slots.contains(&w.slot));
            let worn: Vec<_> = worn
                .filter_map(|w| Some((w, catalog.item(&w.item)?)))
                .collect();
            if worn.is_empty() {
                continue;
            }
            ui.label(RichText::new(title).size(13.0).color(MUTED));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                for (worn, item) in worn {
                    let size = Vec2::splat(SLOT);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    self.item_icon(ui.painter(), rect, &item.id);
                    let mut hint = item.name.clone();
                    // Un chargeur mélange parfois les balles : leur part ne dit rien.
                    if worn.slot != Slot::Ammo {
                        let share = format!("{:.0} %", worn.share * 100.0);
                        hint = format!(
                            "{hint}\n{}",
                            match lang {
                                Lang::Fr => format!("Dans {share} des tenues connues"),
                                Lang::En => format!("In {share} of the known outfits"),
                            }
                        );
                        if worn.share < 0.995 {
                            let at = rect.right_bottom() - Vec2::new(3.0, 1.0);
                            let font = theme::heavy(11.0);
                            let galley = ui.painter().layout_no_wrap(share, font, BRIGHT);
                            let back = Rect::from_min_max(at - galley.size(), at).expand(1.0);
                            ui.painter().rect_filled(back, 0.0, theme::glass());
                            ui.painter().galley(at - galley.size(), galley, BRIGHT);
                        }
                    }
                    if response.hovered() {
                        let edge = Stroke::new(1.0, BRIGHT);
                        ui.painter()
                            .rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
                    }
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.on_hover_text(hint).clicked() {
                        go.item = Some(item.id.clone());
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    /// Cartes où il vient, avec sa chance, et ses lieux connus sur la carte choisie.
    fn foe_maps(&mut self, ui: &mut egui::Ui, view: &View, foe: &Foe) {
        let lang = view.settings.lang;
        section(ui, tr(lang, "Apparitions", "Spawns"));
        // Un garde vient avec son boss.
        let leader = foe.leaders.first().unwrap_or(&foe.name);
        let own = |map: &GameMap| map.bosses.iter().any(|b| b.name == foe.name);
        let maps = &view.data.game.maps;
        let name = if maps.iter().any(own) {
            &foe.name
        } else {
            leader
        };
        let mut maps: Vec<_> = maps
            .iter()
            .filter_map(|map| Some((map, map.bosses.iter().find(|b| b.name == *name)?)))
            .collect();
        maps.dedup_by(|(a, _), (b, _)| a.name == b.name);
        let best = |chances: &[f64]| chances.first().copied().unwrap_or(0.0);
        maps.sort_by(|(_, a), (_, b)| best(&b.night).total_cmp(&best(&a.night)));
        if maps.is_empty() {
            let text = tr(
                lang,
                "Sur aucune carte en ce moment, ou seulement pendant un événement.",
                "On no map right now, or only during an event.",
            );
            ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
            return;
        }
        let wanted = self.items.map.clone();
        let chosen = maps
            .iter()
            .position(|(map, _)| Some(&map.normalized_name) == wanted.as_ref())
            .unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for (i, (map, boss)) in maps.iter().enumerate() {
                let chance = chance_text(&boss.night).unwrap_or_default();
                let cell = cell(ui, &format!("{}  {chance}", map.name), i == chosen);
                let mut hint = tr(lang, "Chance qu'il vienne", "Chance to spawn").to_owned();
                if boss.day.is_empty() {
                    let night = tr(lang, "seulement la nuit", "only at night");
                    hint = format!("{hint}, {night}");
                } else if boss.day != boss.night
                    && let Some(day) = chance_text(&boss.day)
                {
                    let (one, two) = match lang {
                        Lang::Fr => ("jour", "nuit"),
                        Lang::En => ("day", "night"),
                    };
                    hint = format!("{hint}\n{one} : {day}, {two} : {chance}");
                }
                if cell.on_hover_text(hint).clicked() {
                    self.items.map = Some(map.normalized_name.clone());
                }
            }
        });
        let map = maps[chosen].0;
        let Some(config) = view.data.config(&map.normalized_name) else {
            return;
        };
        let zones = map.markers.iter().filter(|m| m.key == *name);
        let spawns = zones.filter_map(|m| m.spawn.as_ref());
        let spots: Vec<Pos> = spawns.flat_map(|s| s.spots.iter().copied()).collect();
        let Some(first) = spots.first() else {
            let text = tr(
                lang,
                "Lieu d'apparition inconnu sur cette carte.",
                "Unknown spawn location on this map.",
            );
            ui.label(RichText::new(text).size(13.0).color(MUTED));
            return;
        };
        let at = |p: &Pos| config.project(p.x, p.z);
        let area = framed(spots.iter().map(at), config.world_rect(), 0.2);
        let floor = floor_of(config, first.x, first.z, first.y, first.y);
        let dots = spots.iter().map(|p| Dot {
            at: at(p),
            number: None,
            radius: 5.0,
            fill: RED,
            ink: theme::BLACK,
            over: false,
        });
        let response = self.ground(ui, view, config, floor, area, dots.collect());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hint = tr(lang, "Montrer sur la grande carte", "Show on the big map");
        if response.on_hover_text(hint).clicked() {
            let mut state = self.shared.lock();
            if !state.settings.bosses.contains(name) {
                state.settings.bosses.push(name.clone());
            }
            state.show_pin = Some(map.normalized_name.clone());
            state.visible = true;
            drop(state);
            wake(ui.ctx());
        }
        if let Some(author) = &config.author {
            let text = RichText::new(format!("© {author} / tarkov.dev")).size(11.0);
            ui.label(text.color(MUTED));
        }
    }
}

/// Images du wiki à assembler : aucune ne montre le corps sans partie en rouge, ni la tête sans le
/// torse, ni une seule jambe. Les morceaux ne se recouvrent pas, car elles sont translucides. Pour
/// chacun, la première image arrivée sert.
fn layers(part: Part) -> Vec<(Vec<&'static str>, Rect)> {
    const LEFT_ARM: &str = "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/9/90/Char_Left_Arm.png/revision/latest";
    const RIGHT_ARM: &str = "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/8/85/Char_right_arm.png/revision/latest";
    const CHEST: &str = "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/f/fb/Char_head_chest.png/revision/latest";
    const STOMACH: &str = "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/3/3a/Char_stomach.png/revision/latest";
    const LEGS: &str = "https://static.wikia.nocookie.net/escapefromtarkov_gamepedia/images/d/d3/Char_legs.png/revision/latest";
    // Entre les deux bras, entre la tête et le torse, sous le torse.
    const MIDDLE: f32 = 0.69;
    const NECK: f32 = 0.145;
    const WAIST: f32 = 0.42;
    let area =
        |x: [f32; 2], y: [f32; 2]| Rect::from_min_max(Pos2::new(x[0], y[0]), Pos2::new(x[1], y[1]));
    // Le corps sans rouge : chaque bras vient de l'image où c'est l'autre qui est touché.
    let plain = |y: [f32; 2]| {
        [
            (vec![LEFT_ARM, STOMACH, RIGHT_ARM], area([0.0, MIDDLE], y)),
            (vec![RIGHT_ARM, STOMACH, LEFT_ARM], area([MIDDLE, 1.0], y)),
        ]
    };
    let whole = [0.0, 1.0];
    let mut all = Vec::new();
    match part {
        Part::Head | Part::Face => {
            all.push((vec![CHEST, STOMACH, LEFT_ARM], area(whole, [0.0, NECK])));
            all.extend(plain([NECK, 1.0]));
        }
        Part::Chest => {
            all.extend(plain([0.0, NECK]));
            all.push((vec![CHEST, STOMACH, LEFT_ARM], area(whole, [NECK, 1.0])));
        }
        Part::Stomach => all.push((vec![STOMACH, LEFT_ARM, RIGHT_ARM], area(whole, whole))),
        Part::LeftArm => all.push((vec![LEFT_ARM, RIGHT_ARM, STOMACH], area(whole, whole))),
        Part::RightArm => all.push((vec![RIGHT_ARM, LEFT_ARM, STOMACH], area(whole, whole))),
        Part::RightLeg | Part::LeftLeg => {
            all.extend(plain([0.0, WAIST]));
            let [left, right] = plain([WAIST, 1.0]);
            if part == Part::RightLeg {
                all.extend([(vec![LEGS, LEFT_ARM], left.1), right]);
            } else {
                all.extend([left, (vec![LEGS, RIGHT_ARM], right.1)]);
            }
        }
    }
    all
}

/// Zone de l'image, en fractions, et coin de l'étiquette. Sa gauche est à droite de l'image.
fn places(part: Part) -> (Rect, Vec2) {
    let zone =
        |x: [f32; 2], y: [f32; 2]| Rect::from_min_max(Pos2::new(x[0], y[0]), Pos2::new(x[1], y[1]));
    match part {
        Part::Head => (zone([0.6, 0.78], [0.0, 0.07]), Vec2::new(0.0, 4.0)),
        Part::Face => (zone([0.6, 0.78], [0.07, 0.145]), Vec2::new(446.0, 4.0)),
        Part::Chest => (zone([0.53, 0.82], [0.145, 0.32]), Vec2::new(0.0, 88.0)),
        Part::Stomach => (zone([0.53, 0.82], [0.32, 0.46]), Vec2::new(446.0, 300.0)),
        Part::RightArm => (zone([0.3, 0.53], [0.17, 0.5]), Vec2::new(0.0, 172.0)),
        Part::LeftArm => (zone([0.82, 1.0], [0.17, 0.54]), Vec2::new(446.0, 172.0)),
        Part::RightLeg => (zone([0.44, 0.69], [0.46, 1.0]), Vec2::new(0.0, 430.0)),
        Part::LeftLeg => (zone([0.69, 0.92], [0.46, 1.0]), Vec2::new(446.0, 430.0)),
    }
}

/// Total de vie, dessiné comme sous la silhouette du jeu : astérisque, chiffres au trait, zéro barré.
fn life(painter: &egui::Painter, center: Pos2, total: u32, height: f32) {
    const STAR: Color32 = Color32::from_rgb(181, 227, 30);
    const NOW: Color32 = Color32::from_rgb(154, 211, 35);
    const MOST: Color32 = Color32::from_rgb(150, 154, 155);
    let text = total.to_string();
    let (small, gap) = (height * 0.52, height * 0.45);
    let left = advance(&text, height);
    let width = height * 0.9 + gap + left + advance(&text, small) + small * 0.7;
    let start = center.x - width / 2.0;
    let star = Pos2::new(start + height * 0.45, center.y);
    for turn in 0..3 {
        let angle = std::f32::consts::FRAC_PI_2 + turn as f32 * std::f32::consts::FRAC_PI_3;
        let arm = Vec2::angled(angle) * height * 0.45;
        let stroke = Stroke::new(height * 0.24, STAR);
        painter.line_segment([star - arm, star + arm], stroke);
    }
    let bottom = center.y + height / 2.0;
    let at = Pos2::new(start + height * 0.9 + gap, bottom);
    digits(painter, at, height, &text, Stroke::new(height * 0.1, NOW));
    let at = Pos2::new(at.x + left, bottom);
    let stroke = Stroke::new(height * 0.05, MOST);
    let top = Pos2::new(at.x + small * 0.6, bottom - small);
    painter.line_segment([Pos2::new(at.x, bottom + small * 0.05), top], stroke);
    let at = Pos2::new(at.x + small * 0.7, bottom);
    digits(painter, at, small, &text, stroke);
}

/// Largeur d'un chiffre et de l'espace qui le suit, pour une hauteur de 1.
const DIGIT: [f32; 2] = [0.66, 0.2];

fn advance(text: &str, height: f32) -> f32 {
    text.len() as f32 * (DIGIT[0] + DIGIT[1]) * height
}

/// `at` : en bas à gauche du premier chiffre.
fn digits(painter: &egui::Painter, at: Pos2, height: f32, text: &str, stroke: Stroke) {
    for (i, digit) in text.chars().enumerate() {
        let left = at.x + i as f32 * (DIGIT[0] + DIGIT[1]) * height;
        for path in strokes(digit) {
            let point = |&[x, y]: &[f32; 2]| {
                Pos2::new(left + x * DIGIT[0] * height, at.y - (1.0 - y) * height)
            };
            let path: Vec<Pos2> = path.iter().map(point).collect();
            // Des bouts ronds, sinon les angles et les extrémités sont entaillés.
            for end in &path {
                painter.circle_filled(*end, stroke.width / 2.0, stroke.color);
            }
            painter.add(egui::Shape::line(path, stroke));
        }
    }
}

/// Tracé d'un chiffre dans un carré de 1, y vers le bas : angles coupés, comme dans le jeu.
fn strokes(digit: char) -> &'static [&'static [[f32; 2]]] {
    const RING: &[[f32; 2]] = &[
        [0.2, 0.0],
        [0.8, 0.0],
        [1.0, 0.13],
        [1.0, 0.87],
        [0.8, 1.0],
        [0.2, 1.0],
        [0.0, 0.87],
        [0.0, 0.13],
        [0.2, 0.0],
    ];
    match digit {
        '0' => &[RING, &[[0.12, 0.92], [0.88, 0.08]]],
        '1' => &[
            &[[0.15, 0.2], [0.5, 0.0], [0.5, 1.0]],
            &[[0.1, 1.0], [0.9, 1.0]],
        ],
        '2' => &[&[
            [0.0, 0.0],
            [0.8, 0.0],
            [1.0, 0.13],
            [1.0, 0.37],
            [0.8, 0.5],
            [0.2, 0.5],
            [0.0, 0.63],
            [0.0, 1.0],
            [1.0, 1.0],
        ]],
        '3' => &[
            &[
                [0.0, 0.0],
                [0.8, 0.0],
                [1.0, 0.13],
                [1.0, 0.37],
                [0.8, 0.5],
                [0.25, 0.5],
            ],
            &[[0.8, 0.5], [1.0, 0.63], [1.0, 0.87], [0.8, 1.0], [0.0, 1.0]],
        ],
        '4' => &[&[[0.78, 1.0], [0.78, 0.0], [0.0, 0.74], [1.0, 0.74]]],
        '5' => &[&[
            [1.0, 0.0],
            [0.0, 0.0],
            [0.0, 0.45],
            [0.8, 0.45],
            [1.0, 0.58],
            [1.0, 0.87],
            [0.8, 1.0],
            [0.0, 1.0],
        ]],
        '6' => &[&[
            [0.95, 0.0],
            [0.2, 0.0],
            [0.0, 0.13],
            [0.0, 0.87],
            [0.2, 1.0],
            [0.8, 1.0],
            [1.0, 0.87],
            [1.0, 0.6],
            [0.8, 0.47],
            [0.0, 0.47],
        ]],
        '7' => &[&[[0.0, 0.0], [1.0, 0.0], [0.35, 1.0]]],
        '8' => &[RING, &[[0.0, 0.5], [1.0, 0.5]]],
        '9' => &[&[
            [0.05, 1.0],
            [0.8, 1.0],
            [1.0, 0.87],
            [1.0, 0.13],
            [0.8, 0.0],
            [0.2, 0.0],
            [0.0, 0.13],
            [0.0, 0.4],
            [0.2, 0.53],
            [1.0, 0.53],
        ]],
        _ => &[],
    }
}

/// Étiquette d'une partie, comme dans le jeu : nom, santé, puis protection et tirs pour tuer.
fn tag(
    painter: &egui::Painter,
    rect: Rect,
    aim: &Aim,
    (on, hot): (bool, bool),
    scale: f32,
    lang: Lang,
) {
    painter.rect_filled(rect, 0.0, theme::BLACK.gamma_multiply(0.82));
    let edge = match (on, hot) {
        (true, _) => Stroke::new(1.5, BRIGHT),
        (_, true) => Stroke::new(1.0, BONE),
        _ => Stroke::new(1.0, EDGE),
    };
    let left = rect.left() + 7.0 * scale;
    let right = rect.right() - 7.0 * scale;
    let font = FontId::proportional(14.0 * scale);
    let ink = if on { BRIGHT } else { BONE };
    let at = Pos2::new(left, rect.top() + 11.0 * scale);
    painter.text(
        at,
        Align2::LEFT_CENTER,
        part_name(lang, aim.part),
        font.clone(),
        ink,
    );
    let bar = Rect::from_min_max(
        Pos2::new(left, rect.top() + 21.0 * scale),
        Pos2::new(right, rect.top() + 40.0 * scale),
    );
    painter.rect_filled(bar, 0.0, HEALTH);
    let health = format!("{} {}", aim.health, tr(lang, "PV", "HP"));
    let number = theme::heavy(14.0 * scale);
    painter.text(bar.center(), Align2::CENTER_CENTER, health, number, BRIGHT);
    let low = rect.bottom() - 12.0 * scale;
    let class = match aim.shield {
        Some(shield) => format!("cl. {}", shield.class),
        None => tr(lang, "nu", "bare").to_owned(),
    };
    let ink = shield_ink(aim.shield);
    painter.text(Pos2::new(left, low), Align2::LEFT_CENTER, class, font, ink);
    if let Some(shots) = aim.shots {
        let (text, font) = (tally(lang, shots), theme::heavy(15.0 * scale));
        let at = Pos2::new(right, low);
        painter.text(at, Align2::RIGHT_CENTER, text, font, shots_ink(shots));
    }
    painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
}
