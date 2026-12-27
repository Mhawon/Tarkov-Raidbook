#![cfg_attr(windows, windows_subsystem = "windows")]

mod chain;
mod dashboard;
mod dossier;
mod engine;
mod exit_marks;
mod exits;
mod hotkey;
mod items;
mod journal;
mod needs;
mod notices;
mod overlay;
mod platform;
mod position;
mod profile_panel;
mod quest_card;
mod reading;
mod report;
mod settings;
mod settings_page;
mod setup;
mod setup_check;
mod state;
mod store;
mod text;
mod theme;
mod tiles;
mod top_bar;
mod traders;
mod tree;
mod update;
mod widgets;
mod wiki_text;
mod window;

use std::sync::mpsc;

use engine::Engine;
use settings::Settings;
use state::{Profiles, Shared};
use tmo_core::GameMode;

/// Prend le verrou. Juste après une mise à jour, laisse à l'ancienne version le temps de finir.
fn alone(lock: &std::fs::File) -> bool {
    let updated = std::env::args().any(|a| a == update::UPDATED);
    for _ in 0..if updated { 100 } else { 1 } {
        if !matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    false
}

fn main() -> eframe::Result {
    let dir = settings::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Une seule instance : le verrou est libéré à la fermeture, même après un plantage.
    let lock = std::fs::File::create(dir.join("instance.lock"));
    if let Ok(file) = &lock
        && !alone(file)
    {
        return Ok(());
    }
    update::clean();

    let settings = Settings::load(&dir);
    let options = eframe::NativeOptions {
        viewport: window::viewport(&settings),
        ..Default::default()
    };
    eframe::run_native(
        "Tarkov Raidbook",
        options,
        Box::new(move |cc| {
            let (sender, receiver) = mpsc::channel();
            let (pvp, first) = store::load(&dir, GameMode::Regular);
            let (pve, second) = store::load(&dir, GameMode::Pve);
            let shared = Shared::new(settings, Profiles::new(pvp, pve), dir.clone(), sender);
            shared.lock().profile_notice = first.or(second);
            let engine = Engine::new(shared.clone(), dir.join("cache"));
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                engine.run(receiver, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let journal = shared.clone();
            std::thread::spawn(move || {
                journal::run(&journal, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let position = shared.clone();
            std::thread::spawn(move || {
                position::run(&position, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let exits = shared.clone();
            std::thread::spawn(move || {
                exits::run(&exits, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let notices = shared.clone();
            std::thread::spawn(move || {
                notices::run(&notices, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let traders = shared.clone();
            std::thread::spawn(move || {
                traders::run(&traders, || {
                    overlay::wake(&ctx);
                    reading::wake_hud(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let update = shared.clone();
            std::thread::spawn(move || {
                update::run(&update, || {
                    overlay::wake(&ctx);
                });
            });
            Ok(Box::new(window::App::new(&cc.egui_ctx, shared, dir)))
        }),
    )
}
