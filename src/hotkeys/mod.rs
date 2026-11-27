use crate::config::{HotkeyAction, HotkeySettings};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;

/// Manages registration and reloading of global Windows hotkeys.
pub struct HotkeyManager {
    manager: GlobalHotKeyManager,
    registered: Vec<(HotKey, HotkeyAction)>,
    id_to_action: HashMap<u32, HotkeyAction>,
    statuses: HashMap<HotkeyAction, Result<(), String>>,
}

impl HotkeyManager {
    /// Creates a `HotkeyManager` and registers all enabled bindings in `settings`.
    pub fn new(settings: &HotkeySettings) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|err| format!("Failed to initialize GlobalHotKeyManager: {err}"))?;
        let mut instance = Self {
            manager,
            registered: Vec::new(),
            id_to_action: HashMap::new(),
            statuses: HashMap::new(),
        };
        instance.reload(settings);
        Ok(instance)
    }

    /// Unregisters all previous hotkeys and registers the updated bindings.
    pub fn reload(&mut self, settings: &HotkeySettings) {
        if !self.registered.is_empty() {
            let old_keys: Vec<HotKey> = self.registered.iter().map(|(hk, _)| *hk).collect();
            let _ = self.manager.unregister_all(&old_keys);
            self.registered.clear();
            self.id_to_action.clear();
        }
        self.statuses.clear();

        for &action in HotkeyAction::all() {
            let binding = settings.get(action);
            if !binding.enabled || binding.key.trim().is_empty() {
                self.statuses
                    .insert(action, Err("Disabled".to_string()));
                continue;
            }
            match binding.to_global_hotkey() {
                Ok(Some(hk)) => match self.manager.register(hk) {
                    Ok(()) => {
                        self.id_to_action.insert(hk.id(), action);
                        self.registered.push((hk, action));
                        self.statuses.insert(action, Ok(()));
                    }
                    Err(err) => {
                        self.statuses
                            .insert(action, Err(format!("Conflict / OS rejected: {err}")));
                    }
                },
                Ok(None) => {
                    self.statuses
                        .insert(action, Err("Disabled".to_string()));
                }
                Err(err) => {
                    self.statuses.insert(action, Err(err));
                }
            }
        }
    }

    /// Returns the registration status for `action`.
    pub fn status(&self, action: HotkeyAction) -> Option<&Result<(), String>> {
        self.statuses.get(&action)
    }

    /// Polls any triggered hotkey press events mapped to `HotkeyAction`.
    pub fn poll_triggered(&self) -> Vec<HotkeyAction> {
        let mut triggered = Vec::new();
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state == HotKeyState::Pressed {
                if let Some(&action) = self.id_to_action.get(&event.id) {
                    triggered.push(action);
                }
            }
        }
        triggered
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        if !self.registered.is_empty() {
            let keys: Vec<HotKey> = self.registered.iter().map(|(hk, _)| *hk).collect();
            let _ = self.manager.unregister_all(&keys);
        }
    }
}