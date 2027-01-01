#![cfg_attr(windows, windows_subsystem = "windows")]

mod bundle;
mod chain;
mod compare;
mod cultists;
mod dashboard;
mod diary;
mod dossier;
mod endings;
mod engine;
mod exit_marks;
mod exits;
mod foes;
mod goals;
mod hideout;
mod hideout_scan;
mod hotkey;
mod icons;
mod items;
mod journal;
mod market;
mod needs;
mod notices;
mod overlay;
mod patch_notes;
mod platform;
mod position;
mod price_window;
mod prices;
mod profile_panel;
mod quest_card;
mod quest_hud;
mod raid_sheet;
mod raids;
mod reading;
mod report;
mod scan_hud;
mod scenery;
mod settings;
mod settings_page;
mod setup;
mod setup_check;
mod state;
mod store;
mod story;
mod strip;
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
    for _ in 0..if updated { 300 } else { 1 } {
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
    diary::open(&dir);
    update::clean();
    tiles::clean(&dir.join("cache"));

    let settings = Settings::load(&dir);
    let options = eframe::NativeOptions {
        viewport: window::viewport(&settings),
        ..Default::default()
    };
    let folder = dir.clone();
    let result = eframe::run_native(
        "Tarkov Raidbook",
        options,
        Box::new(move |cc| {
            if let Some(gl) = &cc.gl {
                use eframe::glow::{self, HasContext};
                // SAFETY: le contexte est actif pendant la création de l'application.
                let names = unsafe {
                    [glow::RENDERER, glow::VERSION].map(|name| gl.get_parameter_string(name))
                };
                diary::note(&format!("Carte graphique : {}", names.join(", ")));
            }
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
            let endings = shared.clone();
            std::thread::spawn(move || {
                endings::run(&endings, || {
                    overlay::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let (hideout, cache) = (shared.clone(), dir.join("cache"));
            std::thread::spawn(move || {
                hideout_scan::run(&hideout, cache, || {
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
                    scan_hud::wake(&ctx);
                });
            });
            let ctx = cc.egui_ctx.clone();
            let (prices, cache) = (shared.clone(), dir.join("cache"));
            std::thread::spawn(move || {
                prices::run(&prices, &cache, || {
                    overlay::wake(&ctx);
                    price_window::wake(&ctx);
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
    );
    // Sans console, l'échec serait muet.
    if let Err(error) = &result {
        diary::fail(&format!("interface : {error}"));
        let _ = std::fs::write(folder.join("error.txt"), format!("{error}\n"));
    }
    result
}
