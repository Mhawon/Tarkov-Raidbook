//! Tiroir de l'arbre, pour accomplir la quête, et récompenses dessinées dans l'arbre.

use eframe::egui::{self, Align2, Color32, Frame, Margin, RichText, Sense, Vec2};
use tmo_core::{Gains, Lang, NeedKind, Quest, Stack, Status, Tree, Wanted, gains, gather, whole};

use crate::dashboard::{Dashboard, View, line, signed};
use crate::dossier::{SLOT, grouped, marks, names, section, slot};
use crate::overlay::wake;
use crate::quest_card::{Mark, need_icon, paint_mark, paint_trader, quest_state};
use crate::text::{tr, trader_name};
use crate::theme::{self, BLACK, BONE, BRIGHT, CYAN, GOLD, GREEN, MUTED, RED};
use crate::tiles::Tiles;
use crate::widgets::{check, choice, roman, stepper};

const WIDTH: f32 = 380.0;

impl Dashboard {
    /// Tiroir de droite : seulement de quoi accomplir la quête. Le reste se lit dans l'arbre.
    pub(crate) fn chain(&mut self, ui: &mut egui::Ui, view: &View) {
        let lang = view.settings.lang;
        let quests = &view.data.game.quests;
        let Some(graph) = &self.graph else { return };
        let Some(quest) = view.data.game.quest(&graph.quest) else {
            return;
        };
        let mut whole_line = graph.whole_line;
        let tree = Tree::new(quests, &quest.id, view.profile.faction.as_deref());
        let frame = Frame::new()
            .fill(theme::veil())
            .inner_margin(Margin::same(16));
        let panel = egui::Panel::right("chain").frame(frame).resizable(false);
        panel.exact_size(WIDTH).show(ui, |ui| {
            let area = egui::ScrollArea::vertical().id_salt(("chain", &quest.id));
            area.auto_shrink(false).show(ui, |ui| {
                self.current(ui, view, quest);
                section(ui, tr(lang, "À réunir", "To gather"));
                if tree.nodes.len() > 1 {
                    let options = [
                        (false, tr(lang, "Jusqu'à cette quête", "Up to this quest")),
                        (true, tr(lang, "Toute la ligne", "Whole line")),
                    ];
                    choice(ui, &mut whole_line, &options);
                    ui.add_space(4.0);
                }
                let nodes = tree.nodes.iter();
                let mut nodes: Vec<_> = nodes.filter(|n| whole_line || n.column <= 0).collect();
                nodes.sort_by(|a, b| a.column.cmp(&b.column).then(a.row.total_cmp(&b.row)));
                let views: Vec<_> = nodes.iter().map(|n| whole(n.quest, view.rules)).collect();
                self.wanted(ui, view, &gather(&views, view.profile));
            });
        });
        if let Some(graph) = &mut self.graph {
            graph.whole_line = whole_line;
        }
    }

    /// Avancement, actions et objectifs de la quête au centre.
    fn current(&mut self, ui: &mut egui::Ui, view: &View, quest: &Quest) {
        let lang = view.settings.lang;
        let shown = whole(quest, view.rules);
        let marks = marks(view, &shown);
        let done = marks.iter().filter(|m| **m == Mark::Done).count();
        let (state, color) = quest_state(view.settings, &shown);
        ui.horizontal(|ui| {
            ui.label(theme::title(state, 18.0).color(color));
            let count = match lang {
                Lang::Fr => format!("{done} objectifs faits sur {}", marks.len()),
                Lang::En => format!("{done} of {} objectives done", marks.len()),
            };
            ui.label(RichText::new(count).color(MUTED));
        });
        let size = Vec2::new(ui.available_width(), 12.0);
        let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
        theme::segments(ui.painter(), bar, &marks);
        ui.add_space(4.0);
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| self.card(&ctx, view).quest_buttons(ui, &shown));
        self.objectives(ui, view, &shown, None);
    }

    /// Total de la ligne de quêtes, au pied de l'arbre : obtenu, puis en tout.
    pub(crate) fn totals(&mut self, ui: &mut egui::Ui, view: &View, tree: &Tree) {
        let lang = view.settings.lang;
        let mine = |done: bool| {
            let kept = tree
                .nodes
                .iter()
                .filter(move |n| match view.rules.status(n.quest) {
                    Status::Failed => false,
                    status => (status == Status::Done) == done,
                });
            kept.map(|n| n.quest.clone()).collect::<Vec<Quest>>()
        };
        let (done, left) = (mine(true), mine(false));
        let count = (done.len(), done.len() + left.len());
        let (done, left) = (gains(&done), gains(&left));
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            ui.label(theme::title(
                tr(lang, "Total de la ligne", "Line totals"),
                15.0,
            ));
        });
        ui.add_space(8.0);
        let quests = tr(lang, "quêtes", "quests");
        total(
            ui,
            "",
            &count.0.to_string(),
            &format!("{} {quests}", count.1),
            None,
        );
        let all = grouped(done.experience + left.experience);
        total(
            ui,
            "",
            &grouped(done.experience),
            &format!("{all} XP"),
            None,
        );
        let money = |gains: &Gains, id: &str| {
            let mine = gains.items.iter().filter(|i| i.id == id);
            mine.map(|i| u64::from(i.count)).sum::<u64>()
        };
        let mut kinds: Vec<&Stack> = Vec::new();
        for item in done.items.iter().chain(&left.items) {
            if item.is_money() && kinds.iter().all(|k| k.id != item.id) {
                kinds.push(item);
            }
        }
        for kind in kinds {
            let now = money(&done, &kind.id);
            let all = grouped(now + money(&left, &kind.id));
            let texture = self.tiles.icon(&kind.id);
            let paint = |painter: &egui::Painter, rect| paint_texture(painter, rect, texture);
            total(ui, &kind.name, &grouped(now), &all, Some(&mut { paint }));
        }
        let mut traders: Vec<&str> = Vec::new();
        for (trader, _) in done.standing.iter().chain(&left.standing) {
            if !traders.contains(trader) {
                traders.push(trader);
            }
        }
        for trader in traders {
            let of = |gains: &Gains| {
                let mine = gains.standing.iter().filter(|(t, _)| *t == trader);
                mine.map(|(_, amount)| amount).sum::<f64>()
            };
            let now = of(&done);
            let all = signed(lang, now + of(&left));
            let name = tr(lang, "Réputation :", "Reputation:");
            let name = format!("{name} {}", trader_name(lang, trader));
            let tiles = &mut self.tiles;
            let mut paint =
                |painter: &egui::Painter, rect| paint_trader(painter, rect, tiles, trader);
            total(ui, &name, &signed(lang, now), &all, Some(&mut paint));
        }
    }

    /// Objets à réunir, avec le compte de ceux que le joueur a déjà.
    fn wanted(&mut self, ui: &mut egui::Ui, view: &View, all: &[Wanted]) {
        let lang = view.settings.lang;
        if all.is_empty() {
            let text = tr(lang, "Rien à réunir.", "Nothing to gather.");
            ui.label(RichText::new(text).color(MUTED));
            return;
        }
        let owned = |w: &Wanted| view.profile.owned(&w.key());
        let ready = all.iter().filter(|w| owned(w) >= w.count).count();
        let text = match lang {
            Lang::Fr => format!("Prêts : {ready} sur {}", all.len()),
            Lang::En => format!("Ready: {ready} of {}", all.len()),
        };
        ui.label(RichText::new(text).color(MUTED));
        // Dans un ordre fixe : trier par ce qui manque ferait sauter la ligne pendant le réglage.
        for wanted in all {
            self.wanted_row(ui, view, wanted, None);
        }
    }

    /// Objet, compte de ceux que le joueur a, et une précision s'il le faut. Un clic sur l'icône
    /// ouvre sa fiche.
    pub(crate) fn wanted_row(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        wanted: &Wanted,
        more: Option<&str>,
    ) {
        let lang = view.settings.lang;
        let owned = view.profile.owned(&wanted.key());
        let need = wanted.need;
        let ready = owned >= wanted.count;
        let mut count = owned;
        ui.horizontal(|ui| {
            let (rect, icon) = ui.allocate_exact_size(Vec2::splat(SLOT), Sense::click());
            need_icon(ui.painter(), rect, &mut self.tiles, need, 1);
            if ready {
                let at = egui::Rect::from_min_size(rect.min, Vec2::splat(16.0));
                paint_mark(
                    ui.painter(),
                    at.translate(Vec2::splat(-3.0)),
                    Mark::Done,
                    GREEN,
                );
            }
            let quests: Vec<_> = wanted.quests.iter().map(|q| q.name.as_str()).collect();
            let label = tr(lang, "Pour :", "For:");
            let hint = format!(
                "{}\n\n{label} {}",
                names(&need.names, lang),
                quests.join(", ")
            );
            let icon = icon.on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(id) = need.ids.first()
                && icon.on_hover_text(&hint).clicked()
            {
                self.shared.lock().open_item(id);
                ui.ctx().request_repaint();
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut name = need.names.first().cloned().unwrap_or_default();
                if need.names.len() > 1 {
                    let more = tr(lang, "ou équivalent", "or equivalent");
                    name.push_str(&format!(" ({more})"));
                }
                let name = RichText::new(name).color(if ready { MUTED } else { BONE });
                let name = egui::Label::new(name).truncate();
                ui.add(name.show_tooltip_when_elided(false))
                    .on_hover_text(&hint);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if wanted.count == 1 {
                        let mut have = ready;
                        if check(ui, &mut have, "").changed() {
                            count = u32::from(have);
                        }
                    } else {
                        if let Some(new) = stepper(ui, owned, 0..=99_999_999) {
                            count = new;
                        }
                        let text = format!("/ {}", grouped(wanted.count.into()));
                        let color = if ready { GREEN } else { BRIGHT };
                        ui.label(RichText::new(text).color(color));
                    }
                    let about = match need.kind {
                        NeedKind::Key => tr(lang, "clé", "key"),
                        NeedKind::Weapon => tr(lang, "à utiliser", "to use"),
                        NeedKind::Item => tr(lang, "à poser", "to place"),
                        NeedKind::Find if need.raid => {
                            tr(lang, "trouvé en partie", "found in raid")
                        }
                        NeedKind::Find => tr(lang, "à remettre", "to hand over"),
                    };
                    let about = RichText::new(about).size(12.5).color(MUTED);
                    ui.add(egui::Label::new(about).truncate());
                });
                if let Some(more) = more {
                    let more = RichText::new(more).size(12.5).color(MUTED);
                    let more = egui::Label::new(more).truncate();
                    ui.add(more.show_tooltip_when_elided(false))
                        .on_hover_text(&hint);
                }
            });
        });
        if count != owned {
            let mut state = self.shared.lock();
            let profile = state.profiles.edit(view.settings.mode);
            profile.set_owned(&wanted.key(), count);
            wake(ui.ctx());
        }
    }
}

fn paint_texture(painter: &egui::Painter, rect: egui::Rect, texture: Option<egui::TextureId>) {
    if let Some(texture) = texture {
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
        painter.image(texture, rect, uv, Color32::WHITE);
    }
}

type Paint<'a> = &'a mut dyn FnMut(&egui::Painter, egui::Rect);

/// Petite case, puis « obtenu / total » ; le nom s'affiche au survol.
fn total(ui: &mut egui::Ui, name: &str, now: &str, all: &str, paint: Option<Paint>) {
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.set_min_height(28.0);
        if let Some(paint) = paint {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            slot(ui.painter(), rect);
            paint(ui.painter(), rect.shrink(1.0));
        }
        ui.label(RichText::new(format!("{now} /")).color(MUTED));
        ui.label(theme::title(all, 15.0));
    });
    if !name.is_empty() {
        row.response.on_hover_text(name);
    }
    ui.add_space(12.0);
}

/// Récompenses d'une quête, au bas de sa carte : expérience et réputation, puis des icônes.
pub fn reward_strip(
    painter: &egui::Painter,
    area: egui::Rect,
    tiles: &mut Tiles,
    quest: &Quest,
    lang: Lang,
    zoom: f32,
    dim: bool,
) {
    let size = 12.5 * zoom;
    let ink = |color: Color32| if dim { MUTED } else { color };
    let mut x = area.left();
    let write = |x: f32, text: String, color: Color32| {
        let galley = painter.layout_no_wrap(text, theme::heavy(size), ink(color));
        let width = galley.size().x;
        painter.galley(egui::Pos2::new(x, area.top()), galley, color);
        x + width + 9.0 * zoom
    };
    if quest.reward.experience > 0 {
        x = write(
            x,
            format!("{} XP", grouped(quest.reward.experience.into())),
            CYAN,
        );
    }
    if let Some((_, amount)) = quest.standing.iter().find(|(t, _)| *t == quest.trader) {
        let color = if *amount < 0.0 { RED } else { GREEN };
        write(x, signed(lang, *amount), color);
    }
    let side = 26.0 * zoom;
    let top = area.bottom() - side;
    let tint = if dim {
        Color32::from_white_alpha(110)
    } else {
        Color32::WHITE
    };
    let mut x = area.left();
    let cells = quest.reward.items.iter().map(|i| (i, true));
    let cells: Vec<_> = cells
        .chain(quest.reward.offers.iter().map(|o| (&o.item, false)))
        .collect();
    for (i, (item, received)) in cells.iter().enumerate() {
        let rest = cells.len() - i;
        // De la place pour « +3 » tant que ce n'est pas la dernière.
        let room = if rest > 1 { side * 0.8 } else { 0.0 };
        let money = item.is_money().then(|| {
            painter.layout_no_wrap(grouped(item.count.into()), theme::heavy(size), ink(BONE))
        });
        let width = side + money.as_ref().map_or(0.0, |g| g.size().x + 5.0 * zoom);
        if x + width + room > area.right() {
            let at = egui::Pos2::new(x, top + side / 2.0);
            let text = format!("+{rest}");
            painter.text(at, Align2::LEFT_CENTER, text, theme::heavy(size), ink(BONE));
            break;
        }
        let rect = egui::Rect::from_min_size(egui::Pos2::new(x, top), Vec2::splat(side));
        // Une offre débloquée s'achète : cadre doré.
        let edge = if *received {
            theme::EDGE
        } else {
            GOLD.gamma_multiply(0.6)
        };
        let edge = egui::Stroke::new(1.0, edge);
        painter.rect(rect, 0.0, BLACK, edge, egui::StrokeKind::Inside);
        if let Some(texture) = tiles.icon(&item.id) {
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));
            painter.image(texture, rect.shrink(1.0), uv, tint);
        }
        if let Some(galley) = money {
            let at = egui::Pos2::new(
                rect.right() + 5.0 * zoom,
                rect.center().y - galley.size().y / 2.0,
            );
            painter.galley(at, galley, BONE);
        } else if *received && item.count > 1 {
            let at = rect.right_bottom() - Vec2::new(1.0, 0.0);
            let text = item.count.to_string();
            let font = theme::heavy(10.5 * zoom);
            painter.text(
                at + Vec2::splat(1.0),
                Align2::RIGHT_BOTTOM,
                &text,
                font.clone(),
                BLACK,
            );
            painter.text(at, Align2::RIGHT_BOTTOM, text, font, ink(BRIGHT));
        }
        x += width + 4.0 * zoom;
    }
}

/// Récompenses en toutes lettres, avec leurs icônes, pour l'infobulle.
pub fn reward_hint(ui: &mut egui::Ui, tiles: &mut Tiles, quest: &Quest, lang: Lang) {
    const MAX: usize = 9;
    let items = quest.reward.items.iter().map(|i| {
        let text = if i.is_money() {
            format!("{} {}", grouped(i.count.into()), i.name)
        } else {
            format!("{} × {}", i.count, i.name)
        };
        (i, text)
    });
    let offers = quest.reward.offers.iter().map(|o| {
        let trader = trader_name(lang, &o.trader);
        let level = roman(o.level);
        (&o.item, format!("{} ({trader} {level})", o.item.name))
    });
    let all: Vec<_> = items.chain(offers).collect();
    for (item, text) in all.iter().take(MAX) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let icon = egui::Rect::from_min_size(rect.min, Vec2::splat(28.0));
        slot(ui.painter(), icon);
        paint_texture(ui.painter(), icon.shrink(1.0), tiles.icon(&item.id));
        let at = icon.right_top() + Vec2::new(8.0, 5.0);
        line(ui.painter(), at, text, 13.0, BONE, width - 38.0);
    }
    if all.len() > MAX {
        let more = format!("+ {}", all.len() - MAX);
        ui.label(RichText::new(more).color(MUTED));
    }
}
