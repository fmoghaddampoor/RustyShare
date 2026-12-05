use crate::config::{HotkeyAction, HotkeySettings};
use crossbeam_channel::{Receiver, Sender};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Manages registration and reloading of global Windows hotkeys.
pub struct HotkeyManager {
    manager: GlobalHotKeyManager,
    registered: Vec<(HotKey, HotkeyAction)>,
    registered_workflows: Vec<(HotKey, String)>,
    id_to_action: HashMap<u32, HotkeyAction>,
    id_to_workflow: HashMap<u32, String>,
    statuses: HashMap<HotkeyAction, Result<(), String>>,
    workflow_statuses: HashMap<String, Result<(), String>>,
    event_tx: Sender<GlobalHotKeyEvent>,
    event_rx: Receiver<GlobalHotKeyEvent>,
    pending_workflows: Mutex<Vec<String>>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
}

impl HotkeyManager {
    /// Creates a `HotkeyManager` and registers all enabled bindings in `settings`.
    pub fn new(settings: &HotkeySettings) -> Result<Self, String> {
        Self::new_with_wake(settings, || {})
    }

    /// Creates a `HotkeyManager` that immediately wakes the hidden event loop on hotkey presses.
    pub fn new_with_wake(
        settings: &HotkeySettings,
        on_event: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|err| format!("Failed to initialize GlobalHotKeyManager: {err}"))?;
        let (event_tx, event_rx): (Sender<GlobalHotKeyEvent>, Receiver<GlobalHotKeyEvent>) =
            crossbeam_channel::unbounded();
        let on_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(on_event);
        let tx_bg = event_tx.clone();
        let notify_bg = Arc::clone(&on_wake);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            let should_wake = event.state == HotKeyState::Pressed;
            let _ = tx_bg.send(event);
            if should_wake {
                notify_bg();
            }
        }));
        let mut instance = Self {
            manager,
            registered: Vec::new(),
            registered_workflows: Vec::new(),
            id_to_action: HashMap::new(),
            id_to_workflow: HashMap::new(),
            statuses: HashMap::new(),
            workflow_statuses: HashMap::new(),
            event_tx,
            event_rx,
            pending_workflows: Mutex::new(Vec::new()),
            on_wake,
        };
        instance.reload(settings);
        Ok(instance)
    }

    /// Unregisters all previous hotkeys and registers the updated bindings + custom workflows.
    pub fn reload(&mut self, settings: &HotkeySettings) {
        if !self.registered.is_empty() || !self.registered_workflows.is_empty() {
            let mut old_keys: Vec<HotKey> = self.registered.iter().map(|(hk, _)| *hk).collect();
            old_keys.extend(self.registered_workflows.iter().map(|(hk, _)| *hk));
            let _ = self.manager.unregister_all(&old_keys);
            self.registered.clear();
            self.registered_workflows.clear();
            self.id_to_action.clear();
            self.id_to_workflow.clear();
        }
        self.statuses.clear();
        self.workflow_statuses.clear();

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
                        log::info!(
                            "Registered global hotkey {:?} -> {}",
                            action,
                            binding.display_string()
                        );
                    }
                    Err(err) => {
                        log::warn!(
                            "Failed to register global hotkey {:?} ({}): {}",
                            action,
                            binding.display_string(),
                            err
                        );
                        self.statuses
                            .insert(action, Err(format!("Conflict / OS rejected: {err}")));
                    }
                },
                Ok(None) => {
                    self.statuses
                        .insert(action, Err("Disabled".to_string()));
                }
                Err(err) => {
                    log::warn!(
                        "Invalid global hotkey {:?} ({}): {}",
                        action,
                        binding.display_string(),
                        err
                    );
                    self.statuses.insert(action, Err(err));
                }
            }
        }

        for wf in &settings.custom_workflows {
            if !wf.binding.enabled || wf.binding.key.trim().is_empty() {
                self.workflow_statuses
                    .insert(wf.id.clone(), Err("Disabled".to_string()));
                continue;
            }
            match wf.binding.to_global_hotkey() {
                Ok(Some(hk)) => match self.manager.register(hk) {
                    Ok(()) => {
                        self.id_to_workflow.insert(hk.id(), wf.id.clone());
                        self.registered_workflows.push((hk, wf.id.clone()));
                        self.workflow_statuses.insert(wf.id.clone(), Ok(()));
                        log::info!(
                            "Registered custom workflow '{}' -> {}",
                            wf.name,
                            wf.binding.display_string()
                        );
                    }
                    Err(err) => {
                        self.workflow_statuses
                            .insert(wf.id.clone(), Err(format!("Conflict / OS rejected: {err}")));
                    }
                },
                Ok(None) => {
                    self.workflow_statuses
                        .insert(wf.id.clone(), Err("Disabled".to_string()));
                }
                Err(err) => {
                    self.workflow_statuses.insert(wf.id.clone(), Err(err));
                }
            }
        }
    }

    /// Returns the registration status for `action`.
    pub fn status(&self, action: HotkeyAction) -> Option<&Result<(), String>> {
        self.statuses.get(&action)
    }

    /// Returns the registration status for a custom workflow `id`.
    pub fn workflow_status(&self, id: &str) -> Option<&Result<(), String>> {
        self.workflow_statuses.get(id)
    }

    /// Returns the registered `global_hotkey` numeric ID for `action`, if active.
    pub fn registered_id(&self, action: HotkeyAction) -> Option<u32> {
        self.registered
            .iter()
            .find(|(_, act)| *act == action)
            .map(|(hk, _)| hk.id())
    }

    /// Feeds a `GlobalHotKeyEvent` through the manager's event channel and wake callback (used for testing).
    pub fn dispatch_event(&self, event: GlobalHotKeyEvent) {
        let should_wake = event.state == HotKeyState::Pressed;
        let _ = self.event_tx.send(event);
        if should_wake {
            (self.on_wake)();
        }
    }

    /// Polls any triggered hotkey press events mapped to `HotkeyAction`.
    pub fn poll_triggered(&self) -> Vec<HotkeyAction> {
        let mut triggered = Vec::new();
        while let Ok(event) = self.event_rx.try_recv() {
            if event.state == HotKeyState::Pressed {
                if let Some(&action) = self.id_to_action.get(&event.id) {
                    if !triggered.contains(&action) {
                        triggered.push(action);
                    }
                } else if let Some(wf_id) = self.id_to_workflow.get(&event.id) {
                    if let Ok(mut guard) = self.pending_workflows.lock() {
                        if !guard.contains(wf_id) {
                            guard.push(wf_id.clone());
                        }
                    }
                }
            }
        }
        triggered
    }

    /// Polls any triggered custom workflow IDs queued since the last poll.
    pub fn poll_triggered_workflows(&self) -> Vec<String> {
        self.pending_workflows
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        if !self.registered.is_empty() || !self.registered_workflows.is_empty() {
            let mut keys: Vec<HotKey> = self.registered.iter().map(|(hk, _)| *hk).collect();
            keys.extend(self.registered_workflows.iter().map(|(hk, _)| *hk));
            let _ = self.manager.unregister_all(&keys);
        }
    }
}