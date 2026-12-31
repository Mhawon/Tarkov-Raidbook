//! Résumé des quêtes prises, rendues ou échouées hors partie, par-dessus le jeu, dès que ses journaux
//! les annoncent. Il ne demande rien, laisse passer la souris et s'efface seul.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, ViewportBuilder, ViewportId,
};
use tmo_core::{
    Dataset, GameMode, Lang, Profile, Quest, QuestEvent, QuestState, Rules, Status, now, to_carry,
};

use crate::dashboard::{line, short, signed};
use crate::platform;
use crate::quest_card::{Mark, paint_mark, paint_trader};
use crate::state::{Shared, State};
use crate::strip::family;
use crate::text::{tr, trader_name};
use crate::theme::{self, BONE, BRIGHT, EDGE, GOLD, GREEN, MUTED, RED};
use crate::tiles::Tiles;

const TITLE: &str = "Tarkov Raidbook - quêtes";
const WIDTH: f32 = 400.0;
/// Le temps de lire, compté depuis la dernière quête.
const SHOWN: Duration = Duration::from_secs(12);
const FADE: f32 = 0.6;
/// Le jeu n'est plus devant : le résumé l'attend, mais pas indéfiniment.
const WAIT: Duration = Duration::from_secs(60);
/// Un événement plus ancien est relu au lancement, il n'apprend rien au joueur.
const FRESH: u64 = 120_000;
/// Quêtes montrées, et combien le sont avec leur détail.
const MOST: usize = 4;
const DETAILED: usize = 2;
/// Étapes montrées par quête.
const STEPS: usize = 4;

const HEAD: f32 = 52.0;
const LINE: f32 = 20.0;
const GAP: f32 = 2.0;
const MORE: f32 = 24.0;

/// Quêtes annoncées par les journaux et pas encore montrées assez longtemps.
#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub mode: GameMode,
    /// La plus récente en premier.
    pub quests: Vec<(String, QuestState)>,
    /// Fenêtre du jeu ; aucune tant qu'il n'est pas devant.
    pub area: Option<[i32; 4]>,
    until: Instant,
}

impl News {
    /// Ajoute les événements récents à ce qui est déjà montré.
    pub fn add(old: Option<Self>, mode: GameMode, events: &[QuestEvent]) -> Option<Self> {
        let recent = |e: &&QuestEvent| platform::local_to_utc(e.at) + FRESH > now();
        let fresh: Vec<_> = events.iter().filter(recent).collect();
        let old = old.filter(|n| n.mode == mode);
        if fresh.is_empty() {
            return old;
        }
        let (mut quests, area) = old.map_or((Vec::new(), None), |n| (n.quests, n.area));
        for event in fresh {
            quests.retain(|(id, _)| *id != event.id);
            quests.insert(0, (event.id.clone(), event.state));
        }
        let time = if area.is_some() { SHOWN } else { WAIT };
        Some(Self {
            mode,
            quests,
            area,
            until: Instant::now() + time,
        })
    }

    /// Le jeu est devant : le temps de lecture commence. Vrai si le résumé vient d'apparaître.
    pub fn place(&mut self, area: Option<[i32; 4]>) -> bool {
        if self.area.is_some() || area.is_none() {
            return false;
        }
        self.area = area;
        self.until = Instant::now() + SHOWN;
        true
    }

    pub fn over(&self) -> bool {
        Instant::now() >= self.until
    }
}

fn id() -> ViewportId {
    ViewportId::from_hash_of("quest-news")
}

/// Fenêtre du résumé, s'il y a quelque chose à montrer. En bas à droite, au-dessus des notifications
/// du jeu, et juste à la taille du contenu : Windows entoure la fenêtre d'une ombre, qui trahirait
/// une zone vide.
pub fn window(state: &State, pixels_per_point: f32) -> Option<ViewportBuilder> {
    let news = state.news.as_ref().filter(|n| !n.over())?;
    let (area, data) = (news.area?, state.data.as_ref()?);
    let sheets = sheets(news, data, state.profile(), state.settings.lang);
    let size = Vec2::new(WIDTH, height(&sheets)?);
    let [left, top, width, height] = area.map(|v| v as f32);
    let scale = (height / 1440.0).min(width / 2560.0);
    let right = left + width / 2.0 + 1250.0 * scale;
    let bottom = top + height - 250.0 * scale;
    let at = egui::pos2(right, bottom) / pixels_per_point - size;
    let window = ViewportBuilder::default()
        .with_title(TITLE)
        .with_position(at)
        .with_inner_size(size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true);
    Some(window)
}

/// Hauteur de l'ensemble ; rien à montrer si aucune quête n'est connue.
fn height(sheets: &[Sheet]) -> Option<f32> {
    let shown = &sheets[..sheets.len().min(MOST)];
    let total: f32 = shown.iter().map(|s| s.height() + GAP).sum();
    // Sous la dernière, l'espace ne sert que s'il y a encore une ligne.
    let end = if sheets.len() > MOST { MORE } else { -GAP };
    (!shown.is_empty()).then_some(total + end)
}

#[derive(Clone)]
pub struct QuestHud {
    shared: Shared,
    cache: PathBuf,
    /// Portraits, chargés au premier affichage.
    tiles: Arc<Mutex<Option<Tiles>>>,
}

impl QuestHud {
    pub fn new(shared: Shared, cache: PathBuf) -> Self {
        Self {
            shared,
            cache,
            tiles: Arc::default(),
        }
    }

    pub fn show(&self, ctx: &egui::Context, window: ViewportBuilder) {
        let this = self.clone();
        ctx.show_viewport_deferred(id(), window, move |ui, _| {
            if ui.ctx().cumulative_frame_nr() < 5 {
                platform::no_frame(TITLE);
            }
            this.ui(ui);
        });
        // Une quête de plus, arrivée entre-temps.
        ctx.request_repaint_of(id());
    }

    fn ui(&self, ui: &mut egui::Ui) {
        let (lang, news, data, profile) = {
            let state = self.shared.lock();
            (
                state.settings.lang,
                state.news.clone(),
                state.data.clone(),
                state.profile().clone(),
            )
        };
        let ctx = ui.ctx().clone();
        let (Some(news), Some(data)) = (news.filter(|n| !n.over()), data) else {
            // C'est la fenêtre principale qui ferme celle-ci.
            ctx.request_repaint_of(ViewportId::ROOT);
            return;
        };
        let left = news.until.saturating_duration_since(Instant::now());
        let strength = (left.as_secs_f32() / FADE).min(1.0);
        let fade = Duration::from_secs_f32(FADE);
        ctx.request_repaint_after(if left > fade {
            left - fade
        } else {
            Duration::from_millis(30)
        });
        ui.set_opacity(strength);
        let mut tiles = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        let tiles = tiles.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Tiles::new(self.cache.clone(), move || ctx.request_repaint_of(id()))
        });
        paint(ui, tiles, &sheets(&news, &data, &profile, lang), lang);
        // Récupère les portraits arrivés, et demande les autres.
        tiles.draw(ui.painter(), &[], Default::default(), 1.0, 1.0, |_| {
            Pos2::ZERO
        });
    }
}

/// Une ligne sous le nom d'une quête.
#[derive(Debug, PartialEq)]
struct Row {
    text: String,
    /// Étape à faire, ou simple information.
    step: bool,
}

struct Sheet<'a> {
    quest: &'a Quest,
    state: QuestState,
    rows: Vec<Row>,
}

impl Sheet<'_> {
    fn height(&self) -> f32 {
        let under = if self.rows.is_empty() { 0.0 } else { 6.0 };
        HEAD + self.rows.len() as f32 * LINE + under
    }
}

fn sheets<'a>(news: &News, data: &'a Dataset, profile: &Profile, lang: Lang) -> Vec<Sheet<'a>> {
    let detailed = news.quests.len() <= DETAILED;
    let known = news.quests.iter().filter_map(|(id, state)| {
        let quest = data.game.quests.iter().find(|q| q.id == *id)?;
        let rows = match state {
            _ if !detailed => Vec::new(),
            QuestState::Taken => to_do(quest, data, profile, lang),
            QuestState::Done => gained(quest, data, profile, lang),
            QuestState::Failed => Vec::new(),
        };
        let state = *state;
        Some(Sheet { quest, state, rows })
    });
    known.collect()
}

fn information(text: String) -> Row {
    Row { text, step: false }
}

/// Étapes d'une quête prise, avec leur carte, et ce qu'il faut emmener.
fn to_do(quest: &Quest, data: &Dataset, profile: &Profile, lang: Lang) -> Vec<Row> {
    let done = |id: &str| profile.objectives.get(id).is_some_and(|o| o.complete);
    let steps = quest.objectives.iter();
    let steps: Vec<_> = steps.filter(|o| !o.optional && !done(&o.id)).collect();
    let mut rows = Vec::new();
    for step in steps.iter().take(STEPS) {
        // Les variantes d'une carte n'en font qu'une.
        let mut families = Vec::new();
        for map in data.game.maps.iter().filter(|m| step.maps.contains(&m.id)) {
            let key = family(&map.normalized_name);
            if !families.iter().any(|(known, _)| *known == key) {
                families.push((key, map.name.as_str()));
            }
        }
        let text = match families[..] {
            [(_, name)] => format!("{name}\u{a0}: {}", step.text),
            _ => step.text.clone(),
        };
        rows.push(Row { text, step: true });
    }
    match (steps.len().saturating_sub(STEPS), lang) {
        (0, _) => {}
        (1, Lang::Fr) => rows.push(information("et 1 autre étape".to_owned())),
        (1, Lang::En) => rows.push(information("and 1 more step".to_owned())),
        (n, Lang::Fr) => rows.push(information(format!("et {n} autres étapes"))),
        (n, Lang::En) => rows.push(information(format!("and {n} more steps"))),
    }
    let carried = to_carry(steps.iter().map(|o| (quest, *o, 0)));
    let names = carried.iter().filter_map(|c| {
        let name = c.need.names.first()?;
        Some(match c.count {
            0 | 1 => name.clone(),
            n => format!("{n} × {name}"),
        })
    });
    let names: Vec<_> = names.collect();
    if !names.is_empty() {
        let title = tr(lang, "À emmener", "To bring");
        rows.push(information(format!("{title}\u{a0}: {}", names.join(", "))));
    }
    rows
}

/// Ce qu'une quête rendue a rapporté, et celles qu'elle ouvre.
fn gained(quest: &Quest, data: &Dataset, profile: &Profile, lang: Lang) -> Vec<Row> {
    let mut gains = Vec::new();
    for money in quest.reward.items.iter().filter(|i| i.is_money()) {
        let sign = match money.id.as_str() {
            "5696686a4bdc2da3298b456a" => "$",
            "569668774bdc2da2298b4568" => "€",
            _ => "₽",
        };
        gains.push(format!("{}\u{a0}{sign}", short(lang, money.count)));
    }
    if quest.reward.experience > 0 {
        gains.push(format!("{}\u{a0}XP", short(lang, quest.reward.experience)));
    }
    for (trader, amount) in &quest.standing {
        gains.push(format!(
            "{} {}",
            trader_name(lang, trader),
            signed(lang, *amount)
        ));
    }
    let mut rows = Vec::new();
    if !gains.is_empty() {
        rows.push(information(gains.join(", ")));
    }
    let rules = Rules::new(&data.game.quests, profile, now());
    let next = data.game.quests.iter().filter(|q| {
        q.requires.iter().any(|r| r.task == quest.id)
            && q.suits(profile.faction.as_deref())
            && rules.status(q) == Status::Available
    });
    let next: Vec<_> = next.map(|q| q.name.as_str()).collect();
    if !next.is_empty() {
        let title = tr(lang, "À prendre", "Now available");
        rows.push(information(format!("{title}\u{a0}: {}", next.join(", "))));
    }
    rows
}

fn paint(ui: &egui::Ui, tiles: &mut Tiles, sheets: &[Sheet], lang: Lang) {
    let shown = &sheets[..sheets.len().min(MOST)];
    let hidden = sheets.len() - shown.len();
    let full = ui.max_rect();
    let mut top = full.top();
    let painter = ui.painter();
    // Aucun vide entre les quêtes : l'ombre de la fenêtre s'y verrait.
    painter.rect_filled(full, 0.0, theme::BLACK);
    for sheet in shown {
        let size = Vec2::new(full.width(), sheet.height());
        let rect = Rect::from_min_size(Pos2::new(full.left(), top), size);
        paint_sheet(painter, tiles, sheet, rect, lang);
        top = rect.bottom() + GAP;
    }
    if hidden > 0 {
        let text = match (hidden, lang) {
            (1, Lang::Fr) => "et 1 autre quête".to_owned(),
            (n, Lang::Fr) => format!("et {n} autres quêtes"),
            (1, Lang::En) => "and 1 more quest".to_owned(),
            (n, Lang::En) => format!("and {n} more quests"),
        };
        let size = Vec2::new(full.width(), MORE);
        let rect = Rect::from_min_size(Pos2::new(full.left(), top), size);
        painter.rect_filled(rect, 0.0, theme::GROUND);
        let at = rect.min + Vec2::new(12.0, 3.0);
        line(painter, at, &text, 12.5, MUTED, rect.width() - 24.0);
    }
}

fn paint_sheet(painter: &egui::Painter, tiles: &mut Tiles, sheet: &Sheet, rect: Rect, lang: Lang) {
    const MARGIN: f32 = 12.0;
    let (label, color) = match sheet.state {
        QuestState::Taken => (tr(lang, "Quête prise", "Quest taken"), GOLD),
        QuestState::Done => (tr(lang, "Quête terminée", "Quest completed"), GREEN),
        QuestState::Failed => (tr(lang, "Quête échouée", "Quest failed"), RED),
    };
    painter.rect_filled(rect, 0.0, theme::GROUND);
    let glow = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEAD));
    theme::fade(
        painter,
        glow,
        color.gamma_multiply(0.14),
        Color32::TRANSPARENT,
    );
    let edge = Stroke::new(1.0, EDGE);
    painter.rect_stroke(rect, 0.0, edge, StrokeKind::Inside);
    let side = rect.with_max_x(rect.left() + 3.0);
    painter.rect_filled(side, 0.0, color);
    let corner = rect.min + Vec2::new(MARGIN, 8.0);
    let icon = Rect::from_min_size(corner, Vec2::splat(36.0));
    painter.rect_filled(icon, 0.0, theme::BLACK);
    paint_trader(painter, icon, tiles, &sheet.quest.trader);

    let left = icon.right() + 10.0;
    let right = rect.right() - MARGIN;
    let at = Pos2::new(right, rect.top() + 18.0);
    let state = painter.text(at, Align2::RIGHT_CENTER, label, theme::heavy(12.5), color);
    let at = Pos2::new(left, rect.top() + 8.0);
    let room = state.left() - 10.0 - left;
    line(painter, at, &sheet.quest.name, 16.0, BRIGHT, room);
    let at = Pos2::new(left, rect.top() + 29.0);
    let trader = trader_name(lang, &sheet.quest.trader);
    line(painter, at, trader, 12.5, MUTED, right - left);

    let mut top = rect.top() + HEAD;
    for row in &sheet.rows {
        let mut left = rect.left() + MARGIN;
        let ink = if row.step {
            let corner = Pos2::new(left, top + 2.0);
            let mark = Rect::from_min_size(corner, Vec2::splat(12.0));
            paint_mark(painter, mark, Mark::Todo, MUTED);
            left = mark.right() + 8.0;
            BONE
        } else {
            MUTED
        };
        let at = Pos2::new(left, top);
        line(painter, at, &row.text, 13.0, ink, right - left);
        top += LINE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODE: GameMode = GameMode::Pve;

    fn event(id: &str, state: QuestState, at: u64) -> QuestEvent {
        let id = id.to_owned();
        QuestEvent { id, state, at }
    }

    #[test]
    fn only_recent_events_are_news() {
        let old = event("vieille", QuestState::Done, now() - FRESH - 60_000);
        assert_eq!(News::add(None, MODE, std::slice::from_ref(&old)), None);
        let first = event("a", QuestState::Taken, now());
        let mut news = News::add(None, MODE, &[old, first]).unwrap();
        assert_eq!(news.quests, [("a".to_owned(), QuestState::Taken)]);
        // Montré seulement quand le jeu est devant, et placé une seule fois.
        assert!(!news.place(None) && news.area.is_none());
        assert!(news.place(Some([0, 0, 1920, 1080])));
        assert!(!news.place(Some([5, 5, 1920, 1080])));
        // La même quête n'a qu'une ligne, avec son dernier état.
        let more = [
            event("b", QuestState::Taken, now()),
            event("a", QuestState::Done, now()),
        ];
        let news = News::add(Some(news), MODE, &more).unwrap();
        let expected = [("a", QuestState::Done), ("b", QuestState::Taken)];
        assert_eq!(news.quests, expected.map(|(id, s)| (id.to_owned(), s)));
        assert_eq!(news.area, Some([0, 0, 1920, 1080]));
        // Changer de mode de jeu repart de rien.
        assert_eq!(News::add(Some(news), GameMode::Regular, &[]), None);
    }

    #[test]
    fn a_summary_says_what_to_do_then_what_was_gained() {
        let maps = br#"{"data":{"maps":[{"id":"m","name":"Bois","normalizedName":"woods"}]}}"#;
        let tasks = br#"{"data":{"tasks":[
            {"id":"a","name":"a","trader":"t","experience":1500,"objectives":[
                {"id":"a1","description":"Trouver le camp","type":"visit","maps":["m"]},
                {"id":"a2","description":"Revenir","type":"visit","maps":[]}],
             "finishRewards":{"items":[{"item":"5449016a4bdc2d6f028b456f","count":45000}]}},
            {"id":"b","name":"Suite","trader":"t","objectives":[],
             "taskRequirements":[{"task":"a","status":["complete"]}]}]}}"#;
        let texts = tmo_core::Texts::new(vec![br#"{"data":{}}"#]).unwrap();
        let data = Dataset {
            configs: Vec::new(),
            game: tmo_core::GameData::parse(maps, tasks, &texts).unwrap(),
            mode: MODE,
            stale: false,
        };
        let mut profile = Profile::default();
        let mut rows = |state| {
            profile.set_quest("a", Some(state), 1);
            let news = News::add(None, MODE, &[event("a", state, now())]).unwrap();
            let sheets = sheets(&news, &data, &profile, Lang::Fr);
            let rows = sheets.into_iter().flat_map(|s| s.rows);
            rows.map(|r| r.text.replace('\u{a0}', " "))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(QuestState::Taken),
            ["Bois : Trouver le camp", "Revenir"]
        );
        assert_eq!(
            rows(QuestState::Done),
            ["45k ₽, 2k XP", "À prendre : Suite"]
        );
    }
}
