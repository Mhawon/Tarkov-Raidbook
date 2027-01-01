//! Application : tableau de bord, page des réglages, raccourcis et fenêtre de la carte.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, ViewportCommand};
use tmo_core::GameMode;

use crate::dashboard::{Dashboard, TITLE};
use crate::hotkey::{Action, Hotkeys};
use crate::overlay::{self, Overlay, wake};
use crate::patch_notes::PatchNotes;
use crate::platform;
use crate::price_window::PriceWindow;
use crate::profile_panel;
use crate::quest_hud::{self, QuestHud};
use crate::scan_hud::{self, ScanHud};
use crate::settings::{DASHBOARD_SIZE, DEFAULT_POSITION, Settings};
use crate::settings_page::Tab;
use crate::setup::Setup;
use crate::state::{Page, Profiles, Shared};
use crate::store;
use crate::text::tr;
use crate::theme;
use crate::top_bar;

/// Le tableau de bord, fenêtre ordinaire.
pub fn viewport(settings: &Settings) -> egui::ViewportBuilder {
    let window = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(settings.dashboard_size)
        .with_min_inner_size([900.0, 520.0])
        // La barre du haut est la nôtre (`top_bar.rs`).
        .with_decorations(false)
        // Exigé ici pour que la carte puisse l'être ; le tableau de bord peint tout son fond.
        .with_transparent(true);
    match settings.dashboard_position {
        Some(position) => window.with_position(position),
        None => window,
    }
}

pub struct App {
    pub(crate) shared: Shared,
    pub(crate) dir: PathBuf,
    pub(crate) overlay: Overlay,
    pub(crate) dashboard: Dashboard,
    /// Fenêtre de la carte, telle qu'à son ouverture : la suivre ensuite la ferait sauter.
    pub(crate) map: Option<egui::ViewportBuilder>,
    /// Petit panneau de la lecture des marchands, tel qu'à son ouverture.
    hud: Option<egui::ViewportBuilder>,
    scan_hud: ScanHud,
    /// Fenêtre de prix, telle qu'à son ouverture. Cachée quand il n'y a rien à montrer.
    prices: Option<egui::ViewportBuilder>,
    price_window: PriceWindow,
    /// La touche des prix n'est prise que si l'option est active.
    price_key: bool,
    pub(crate) hotkeys: Hotkeys,
    pub(crate) hotkey_error: Option<String>,
    pub(crate) listening: Option<Action>,
    /// Token en cours de saisie, appliqué à la validation.
    pub(crate) draft: String,
    pub(crate) draft_mode: GameMode,
    pub(crate) saved: Settings,
    pub(crate) saved_profiles: Profiles,
    /// Onglet ouvert dans les réglages.
    pub(crate) tab: Tab,
    setup: Setup,
    pub(crate) patch_notes: PatchNotes,
    quest_hud: QuestHud,
    /// Fenêtre du résumé des quêtes, tant qu'il est à l'écran.
    news: Option<egui::ViewportBuilder>,
    /// Lancé depuis un dossier réseau.
    pub(crate) network: bool,
    /// Vérifier que la fenêtre est sur un écran.
    pub(crate) check_screen: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, shared: Shared, dir: PathBuf) -> Self {
        theme::install(ctx);
        let (pressed, repaint) = (shared.clone(), ctx.clone());
        let mut hotkeys = Hotkeys::new(move |action| {
            pressed.lock().actions.push_back(action);
            wake(&repaint);
        });
        let (settings, saved_profiles) = {
            let state = shared.lock();
            (state.settings.clone(), state.profiles.clone())
        };
        let patch_notes = PatchNotes::new(&shared);
        let results = [
            hotkeys.set(Action::Toggle, &settings.hotkey_toggle),
            hotkeys.set(Action::Lock, &settings.hotkey_lock),
        ];
        let overlay = Overlay::new(shared.clone(), dir.join("cache"), ctx.clone());
        let dashboard = Dashboard::new(shared.clone(), dir.join("cache"), ctx.clone());
        let price_window = PriceWindow::new(shared.clone(), dir.join("cache"));
        let quest_hud = QuestHud::new(shared.clone(), dir.join("cache"));
        let scan_hud = ScanHud::new(shared.clone(), dir.join("cache"));
        Self {
            shared,
            overlay,
            dashboard,
            map: None,
            hud: None,
            scan_hud,
            prices: None,
            price_window,
            price_key: false,
            dir,
            hotkeys,
            hotkey_error: results.into_iter().find_map(Result::err),
            listening: None,
            draft: settings.token().to_owned(),
            draft_mode: settings.mode,
            saved: settings,
            saved_profiles,
            tab: Tab::default(),
            setup: Setup::default(),
            patch_notes,
            quest_hud,
            news: None,
            network: std::env::current_exe().is_ok_and(|exe| platform::on_network(&exe)),
            check_screen: true,
        }
    }

    fn save(&mut self) {
        let (settings, profiles) = {
            let state = self.shared.lock();
            (state.settings.clone(), state.profiles.clone())
        };
        // Avant les réglages : ils contiennent la liste d'attente, vidée une fois au profil.
        for mode in [GameMode::Regular, GameMode::Pve] {
            let profile = profiles.get(mode);
            if Arc::ptr_eq(profile, self.saved_profiles.get(mode)) {
                continue;
            }
            match store::save(&self.dir, mode, profile) {
                Ok(()) => self.saved_profiles.set(mode, profile.clone()),
                Err(error) => {
                    let text = tr(
                        settings.lang,
                        "Profil non enregistré :",
                        "Profile not saved:",
                    );
                    self.shared.lock().profile_notice = Some(format!("{text} {error}"));
                    return;
                }
            }
        }
        // En cas d'échec, nouvel essai à la prochaine image.
        if settings != self.saved && settings.save(&self.dir).is_ok() {
            self.saved = settings;
        }
    }

    /// Applique les raccourcis. Tourne même quand la fenêtre est masquée.
    fn apply_actions(&mut self, ctx: &egui::Context) {
        let mut state = self.shared.lock();
        while let Some(action) = state.actions.pop_front() {
            match action {
                Action::Toggle => state.visible = !state.visible,
                Action::Lock if state.visible => state.settings.locked = !state.settings.locked,
                // Masquée : la touche la fait revenir, prête à l'emploi.
                Action::Lock => {
                    state.visible = true;
                    state.settings.locked = false;
                }
                Action::Prices => {
                    state.prices.hidden = !state.prices.hidden;
                    continue;
                }
            }
            // Verrouiller ne doit pas reprendre le clavier au jeu.
            let locking = matches!(action, Action::Lock) && state.settings.locked;
            state.activate = state.visible && !locking && !state.settings.passthrough();
            wake(ctx);
        }
        if self.map.is_some() != state.visible {
            self.map = state.visible.then(|| {
                let settings = &state.settings;
                overlay::viewport(settings.position, settings.size, settings.always_on_top)
            });
            if state.visible {
                self.overlay.opening(ctx);
            }
            // Réduit, le tableau de bord ne serait plus dessiné, et la fenêtre jamais créée.
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        let wanted = state.settings.prices && !state.setting_up();
        if self.prices.is_some() != wanted {
            self.prices = wanted.then(|| self.price_window.open());
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        if wanted && state.prices.card.is_some() {
            self.price_window
                .reveal(ctx, &state.settings, &state.prices);
        }
        let on = state.settings.prices;
        if std::mem::replace(&mut self.price_key, on) != on {
            state.prices.hidden = false;
            if on {
                let key = &state.settings.hotkey_prices;
                // Sans effacer l'erreur d'une autre touche.
                if let Err(error) = self.hotkeys.set(Action::Prices, key) {
                    self.hotkey_error = Some(error);
                }
            } else {
                self.hotkeys.clear(Action::Prices);
                self.listening.take_if(|action| *action == Action::Prices);
            }
        }
        // Le panneau de lecture prend la même place.
        let reading = state.session.as_ref().is_some_and(|s| s.running);
        let news = quest_hud::window(&state, ctx.pixels_per_point()).filter(|_| !reading);
        if self.news != news {
            self.news = news;
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        // Seulement quand le jeu est devant.
        let session = state.session.as_ref().filter(|s| s.running);
        let area = session.and_then(|s| s.area);
        if self.hud.is_some() != area.is_some() {
            self.hud = area.map(|area| scan_hud::window(area, ctx.pixels_per_point()));
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
    }

    fn listen(&mut self, ctx: &egui::Context) {
        if self.listening.is_none() {
            return;
        }
        let pressed = ctx.input_mut(|i| {
            let key = i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key, pressed: true, ..
                } => Some(*key),
                _ => None,
            });
            // Sinon la carte réagirait aussi à cette touche.
            i.events
                .retain(|event| !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_)));
            key
        });
        let Some(key) = pressed else { return };
        let Some(action) = self.listening.take() else {
            return;
        };
        if key == egui::Key::Escape {
            return;
        }
        let name = key.name().to_uppercase();
        self.hotkey_error = self.hotkeys.set(action, &name).err();
        if self.hotkey_error.is_none() {
            let settings = &mut self.shared.lock().settings;
            match action {
                Action::Toggle => settings.hotkey_toggle = name,
                Action::Lock => settings.hotkey_lock = name,
                Action::Prices => settings.hotkey_prices = name,
            }
        }
    }
}

impl App {
    /// Retient la place du tableau de bord, et le ramène s'il est hors des écrans.
    fn keep_place(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.check_screen) && !platform::on_screen(TITLE) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(DEFAULT_POSITION.into()));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(DASHBOARD_SIZE.into()));
            return;
        }
        let window = ctx.input(|i| i.viewport().clone());
        let usual = window.minimized != Some(true) && window.maximized != Some(true);
        // Une fenêtre réduite est annoncée très loin de l'écran.
        if let (true, Some(outer), Some(inner)) = (usual, window.outer_rect, window.inner_rect)
            && outer.min.x > -30_000.0
            && inner.width() >= 100.0
        {
            let settings = &mut self.shared.lock().settings;
            settings.dashboard_position = Some([outer.min.x, outer.min.y]);
            settings.dashboard_size = [inner.width(), inner.height()];
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.apply_actions(ctx);
        if std::mem::take(&mut self.shared.lock().quit) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        // Ici et non dans `ui`, qui ne tourne pas toujours quand la fenêtre est masquée.
        self.save();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(map) = self.map.clone() {
            self.overlay.show(&ctx, map);
        }
        if let Some(hud) = self.hud.clone() {
            self.scan_hud.show(&ctx, hud);
        }
        if let Some(news) = self.news.clone() {
            self.quest_hud.show(&ctx, news);
        }
        if let Some(window) = self.prices.clone() {
            self.price_window.show(&ctx, window);
        }
        {
            let mut state = self.shared.lock();
            if std::mem::take(&mut state.raise) {
                if ctx.input(|i| i.viewport().minimized == Some(true)) {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                } else {
                    platform::activate(TITLE);
                }
            }
        }
        self.listen(&ctx);
        // Plus grand que sur la carte, où la place manque.
        let styles = &mut ui.style_mut().text_styles;
        for (style, size) in [
            (egui::TextStyle::Small, 12.5),
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
        ] {
            styles.insert(style, egui::FontId::proportional(size));
        }
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::GROUND);
        self.dashboard.top_bar(ui);
        let (page, setup) = {
            let mut state = self.shared.lock();
            if std::mem::take(&mut state.show_update) {
                state.page = Page::Settings;
                self.tab = Tab::Application;
            }
            (
                state.page,
                state.setting_up() && state.page != Page::Settings,
            )
        };
        if !self.shared.lock().setting_up() {
            self.setup.close();
        }
        // Les réglages restent accessibles, et le premier réglage de l'outil passe avant.
        let notes = self.patch_notes.is_open() && !setup && page != Page::Settings;
        if !setup && !notes {
            self.dashboard.navigation(ui);
        }
        self.dashboard.notices(ui);
        // Sous les barres et les colonnes, qui se dessinent ensuite.
        self.dashboard.paint_scene(ui, page);
        if setup {
            self.setup.show(ui, &self.shared, &mut self.dashboard.tiles);
        } else if notes {
            self.patch_notes.show(ui, &self.shared);
        } else if page == Page::Quests {
            self.dashboard.quests(ui);
        } else if page == Page::Items {
            self.dashboard.items(ui);
        } else if page == Page::Needs {
            self.dashboard.needs(ui);
        } else if page == Page::Market {
            self.dashboard.market(ui);
        } else if page == Page::Hideout {
            self.dashboard.hideout(ui);
        } else if page == Page::Cultists {
            self.dashboard.cultists(ui);
        } else {
            let frame = egui::Frame::new().inner_margin(egui::Margin::same(28));
            frame.show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(page as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let most = if page == Page::Settings {
                            860.0
                        } else {
                            1320.0
                        };
                        ui.set_max_width(ui.available_width().min(most));
                        match page {
                            Page::Settings => self.settings(ui),
                            _ => profile_panel::show(ui, &self.shared, &mut self.dashboard.tiles),
                        }
                    });
            });
        }
        self.dashboard.remember();
        top_bar::borders(ui);
        if page != Page::Settings {
            self.listening = None;
        }
        let lang = self.shared.lock().settings.lang;
        self.dashboard.viewer(&ctx, lang);
        self.dashboard.load_images(ui.painter());
        self.keep_place(&ctx);
        // Un clic peut changer ce qui a déjà été dessiné, comme la page affichée.
        if ctx.input(|i| i.pointer.any_released()) {
            ctx.request_repaint();
        }
        ctx.request_repaint_after(Duration::from_secs(10));
    }

    /// Fond transparent : chaque fenêtre peint le sien.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save();
    }
}
