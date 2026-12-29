//! Raccourcis clavier globaux.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Afficher ou masquer la carte.
    Toggle,
    /// Laisser passer la souris, ou la reprendre.
    Lock,
    /// Cacher ou remontrer les prix.
    Prices,
}

#[cfg(windows)]
pub struct Hotkeys {
    manager: Option<global_hotkey::GlobalHotKeyManager>,
    current: Registered,
}

#[cfg(windows)]
type Registered = std::sync::Arc<std::sync::Mutex<Vec<(Action, global_hotkey::hotkey::HotKey)>>>;

#[cfg(windows)]
impl Hotkeys {
    /// À créer sur le fil de l'interface.
    pub fn new(on_press: impl Fn(Action) + Send + Sync + 'static) -> Self {
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
        let current = Registered::default();
        let registered = current.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() != HotKeyState::Pressed {
                return;
            }
            let action = lock(&registered)
                .iter()
                .find(|(_, key)| key.id() == event.id())
                .map(|(action, _)| *action);
            if let Some(action) = action {
                on_press(action);
            }
        }));
        Self {
            manager: GlobalHotKeyManager::new().ok(),
            current,
        }
    }

    /// Remplace un raccourci ; l'ancien reste actif en cas d'échec.
    pub fn set(&mut self, action: Action, name: &str) -> Result<(), String> {
        let manager = self.manager.as_ref().ok_or("raccourcis indisponibles")?;
        let next: global_hotkey::hotkey::HotKey = name
            .parse()
            .map_err(|_| format!("touche non prise en charge : {name}"))?;
        if let Some((owner, _)) = lock(&self.current).iter().find(|(_, key)| *key == next) {
            return if *owner == action {
                Ok(())
            } else {
                Err(format!("{name} est déjà utilisée"))
            };
        }
        manager
            .register(next)
            .map_err(|e| format!("{name} : {e}"))?;
        let mut current = lock(&self.current);
        if let Some(index) = current.iter().position(|(a, _)| *a == action) {
            let (_, old) = current.swap_remove(index);
            let _ = manager.unregister(old);
        }
        current.push((action, next));
        Ok(())
    }

    /// Rend la touche aux autres programmes.
    pub fn clear(&mut self, action: Action) {
        let mut current = lock(&self.current);
        if let Some(index) = current.iter().position(|(a, _)| *a == action) {
            let (_, old) = current.swap_remove(index);
            if let Some(manager) = &self.manager {
                let _ = manager.unregister(old);
            }
        }
    }
}

#[cfg(windows)]
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(not(windows))]
pub struct Hotkeys;

#[cfg(not(windows))]
impl Hotkeys {
    pub fn new(_: impl Fn(Action) + Send + Sync + 'static) -> Self {
        Self
    }

    pub fn set(&mut self, _: Action, _: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn clear(&mut self, _: Action) {}
}
