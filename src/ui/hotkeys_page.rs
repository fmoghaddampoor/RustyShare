//! GPUI Hotkeys page: live key recording, enable/disable, task overrides, and custom workflows.

use crate::app::{HotkeyCapture, RustyShareCore};
use crate::config::{
    CustomWorkflow, HotkeyAction, HotkeyBinding, HotkeySettings, HotkeyTaskOverride,
    WorkflowActionKind,
};
use crate::ui::dashboard::{card_section, page_header, setting_row, DashboardView};
use crate::ui::theme::{rgba_u8, AppPalette};
use crate::ui::widgets::{
    accent_button, body, chip_button, muted, status_badge, stepper, styled_button, toggle_switch,
};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, FontWeight};

#[derive(Clone)]
enum OverrideTarget {
    Action(HotkeyAction),
    Workflow(String),
}

impl DashboardView {
    #[allow(dead_code)]
    fn update_override(
        &self,
        target: &OverrideTarget,
        palette: &AppPalette,
        cx: &mut Context<Self>,
        mutate: impl FnOnce(&mut HotkeyTaskOverride) + 'static,
    ) {
        let core = self.core.clone();
        let target = target.clone();
        let _ = palette;
        let _ = cx;
        core.update(cx, |core, cx| {
            match &target {
                OverrideTarget::Action(action) => {
                    let ov = core.settings.hotkeys.get_mut(*action).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                    mutate(ov);
                }
                OverrideTarget::Workflow(id) => {
                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                        mutate(&mut wf.task_override);
                    }
                }
            }
            core.persist_settings();
            cx.notify();
        });
    }

    fn render_override_panel(
        &self,
        target: OverrideTarget,
        palette: &AppPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ov: HotkeyTaskOverride = {
            let c = self.core.read(cx);
            match &target {
                OverrideTarget::Action(a) => c
                    .settings
                    .hotkeys
                    .get(*a)
                    .task_override
                    .clone()
                    .unwrap_or_default(),
                OverrideTarget::Workflow(id) => c
                    .settings
                    .hotkeys
                    .custom_workflows
                    .iter()
                    .find(|w| &w.id == id)
                    .map(|w| w.task_override.clone())
                    .unwrap_or_default(),
            }
        };
        let enabled = ov.enabled;

        let t_enable = target.clone();
        let t_copied = target.clone();
        let t_saved = target.clone();
        let t_editor = target.clone();
        let t_upload = target.clone();
        let t_copyurl = target.clone();

        let toggle_row = |label: &'static str, hint: &'static str, checked: bool, on_click: Box<dyn Fn(&mut gpui::Window, &mut gpui::App) + 'static>| {
            setting_row(
                label,
                hint,
                palette,
                toggle_switch(
                    gpui::SharedString::from(format!("hk-ov-{label}")),
                    checked,
                    palette,
                )
                .on_click(move |_, window, cx| on_click(window, cx)),
            )
        };

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(10.0))
            .rounded_md()
            .bg(palette.subtle_bg())
            .border_1()
            .border_color(palette.card_border)
            .child(muted(
                "Task override lets this hotkey use its own capture actions instead of the global After Capture settings.",
                palette,
            ))
            .child(setting_row(
                "Enable task override",
                "Apply the options below when this hotkey fires",
                palette,
                toggle_switch("hk-ov-enabled", enabled, palette).on_click({
                    let view_core = self.core.clone();
                    let t = t_enable.clone();
                    move |_, _, cx| {
                        view_core.update(cx, |core, cx| {
                            match &t {
                                OverrideTarget::Action(action) => {
                                    let ov = core
                                        .settings
                                        .hotkeys
                                        .get_mut(*action)
                                        .task_override
                                        .get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.enabled = !ov.enabled;
                                }
                                OverrideTarget::Workflow(id) => {
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.enabled = !wf.task_override.enabled;
                                    }
                                }
                            }
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .child(toggle_row(
                "Copy image to clipboard",
                "Override the global copy-image action",
                ov.copy_image_to_clipboard.unwrap_or(self.core.read(cx).settings.after_capture.copy_image_to_clipboard),
                Box::new({
                    let view_core = self.core.clone();
                    let t = t_copied.clone();
                    move |_, cx| {
                        view_core.update(cx, |core, cx| {
                            let next = match &t {
                                OverrideTarget::Action(a) => {
                                    let cur = core.settings.hotkeys.get(*a).task_override.as_ref().and_then(|o| o.copy_image_to_clipboard).unwrap_or(core.settings.after_capture.copy_image_to_clipboard);
                                    let ov = core.settings.hotkeys.get_mut(*a).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.copy_image_to_clipboard = Some(!cur);
                                    ov.enabled = true;
                                    !cur
                                }
                                OverrideTarget::Workflow(id) => {
                                    let cur = core.settings.hotkeys.custom_workflows.iter().find(|w| &w.id == id).and_then(|w| w.task_override.copy_image_to_clipboard).unwrap_or(core.settings.after_capture.copy_image_to_clipboard);
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.copy_image_to_clipboard = Some(!cur);
                                        wf.task_override.enabled = true;
                                    }
                                    !cur
                                }
                            };
                            let _ = next;
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .child(toggle_row(
                "Save image to file",
                "Override the global save-to-file action",
                ov.save_image_to_file.unwrap_or(self.core.read(cx).settings.after_capture.save_image_to_file),
                Box::new({
                    let view_core = self.core.clone();
                    let t = t_saved.clone();
                    move |_, cx| {
                        view_core.update(cx, |core, cx| {
                            match &t {
                                OverrideTarget::Action(a) => {
                                    let cur = core.settings.hotkeys.get(*a).task_override.as_ref().and_then(|o| o.save_image_to_file).unwrap_or(core.settings.after_capture.save_image_to_file);
                                    let ov = core.settings.hotkeys.get_mut(*a).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.save_image_to_file = Some(!cur);
                                    ov.enabled = true;
                                }
                                OverrideTarget::Workflow(id) => {
                                    let cur = core.settings.hotkeys.custom_workflows.iter().find(|w| &w.id == id).and_then(|w| w.task_override.save_image_to_file).unwrap_or(core.settings.after_capture.save_image_to_file);
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.save_image_to_file = Some(!cur);
                                        wf.task_override.enabled = true;
                                    }
                                }
                            }
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .child(toggle_row(
                "Open in editor",
                "Open the capture directly in the annotation editor",
                ov.open_in_editor.unwrap_or(self.core.read(cx).settings.after_capture.open_in_editor),
                Box::new({
                    let view_core = self.core.clone();
                    let t = t_editor.clone();
                    move |_, cx| {
                        view_core.update(cx, |core, cx| {
                            match &t {
                                OverrideTarget::Action(a) => {
                                    let cur = core.settings.hotkeys.get(*a).task_override.as_ref().and_then(|o| o.open_in_editor).unwrap_or(core.settings.after_capture.open_in_editor);
                                    let ov = core.settings.hotkeys.get_mut(*a).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.open_in_editor = Some(!cur);
                                    ov.enabled = true;
                                }
                                OverrideTarget::Workflow(id) => {
                                    let cur = core.settings.hotkeys.custom_workflows.iter().find(|w| &w.id == id).and_then(|w| w.task_override.open_in_editor).unwrap_or(core.settings.after_capture.open_in_editor);
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.open_in_editor = Some(!cur);
                                        wf.task_override.enabled = true;
                                    }
                                }
                            }
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .child(toggle_row(
                "Auto upload",
                "Upload captures taken with this hotkey",
                ov.auto_upload.unwrap_or(self.core.read(cx).settings.after_capture.auto_upload),
                Box::new({
                    let view_core = self.core.clone();
                    let t = t_upload.clone();
                    move |_, cx| {
                        view_core.update(cx, |core, cx| {
                            match &t {
                                OverrideTarget::Action(a) => {
                                    let cur = core.settings.hotkeys.get(*a).task_override.as_ref().and_then(|o| o.auto_upload).unwrap_or(core.settings.after_capture.auto_upload);
                                    let ov = core.settings.hotkeys.get_mut(*a).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.auto_upload = Some(!cur);
                                    ov.enabled = true;
                                }
                                OverrideTarget::Workflow(id) => {
                                    let cur = core.settings.hotkeys.custom_workflows.iter().find(|w| &w.id == id).and_then(|w| w.task_override.auto_upload).unwrap_or(core.settings.after_capture.auto_upload);
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.auto_upload = Some(!cur);
                                        wf.task_override.enabled = true;
                                    }
                                }
                            }
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .child(toggle_row(
                "Copy uploaded URL",
                "Copy the uploaded link after a successful upload",
                ov.copy_uploaded_url.unwrap_or(self.core.read(cx).settings.after_capture.auto_copy_uploaded_url),
                Box::new({
                    let view_core = self.core.clone();
                    let t = t_copyurl.clone();
                    move |_, cx| {
                        view_core.update(cx, |core, cx| {
                            match &t {
                                OverrideTarget::Action(a) => {
                                    let cur = core.settings.hotkeys.get(*a).task_override.as_ref().and_then(|o| o.copy_uploaded_url).unwrap_or(core.settings.after_capture.auto_copy_uploaded_url);
                                    let ov = core.settings.hotkeys.get_mut(*a).task_override.get_or_insert_with(HotkeyTaskOverride::default);
                                    ov.copy_uploaded_url = Some(!cur);
                                    ov.enabled = true;
                                }
                                OverrideTarget::Workflow(id) => {
                                    let cur = core.settings.hotkeys.custom_workflows.iter().find(|w| &w.id == id).and_then(|w| w.task_override.copy_uploaded_url).unwrap_or(core.settings.after_capture.auto_copy_uploaded_url);
                                    if let Some(wf) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| &w.id == id) {
                                        wf.task_override.copy_uploaded_url = Some(!cur);
                                        wf.task_override.enabled = true;
                                    }
                                }
                            }
                            core.persist_settings();
                            cx.notify();
                        });
                    }
                }),
            ))
            .into_any_element()
    }

    pub(crate) fn render_hotkeys_page(
        &mut self,
        palette: &AppPalette,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let root_focus_action = self.root_focus.clone();
        let root_focus_workflow = self.root_focus.clone();
        let _ = window;
        let (capturing, hotkey_ok, workflows, conflicts) = {
            let c = self.core.read(cx);
            let mut seen: Vec<String> = Vec::new();
            let mut conflicts: Vec<String> = Vec::new();
            for action in HotkeyAction::all() {
                let b = c.settings.hotkeys.get(*action);
                if b.enabled && !b.key.trim().is_empty() {
                    let disp = b.display_string();
                    if seen.contains(&disp) {
                        conflicts.push(disp);
                    } else {
                        seen.push(disp);
                    }
                }
            }
            (c.hotkey_capture.clone(), c.hotkey_mgr.is_some(), c.settings.hotkeys.custom_workflows.clone(), conflicts)
        };

        let mut content = div()
            .id("hotkeys-scroll")
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(page_header(
                "Global Hotkeys",
                "Record shortcuts, enable or disable actions, and attach per-hotkey task overrides.",
                palette,
                div().flex().items_center().gap(px(6.0)).child(if hotkey_ok {
                    status_badge("Hotkey manager active", rgba_u8(48, 164, 108, 36), palette.success)
                } else {
                    status_badge("Hotkey manager unavailable", rgba_u8(229, 72, 77, 36), palette.danger)
                }),
            ));

        if let Some(cap) = &capturing {
            let label = match cap {
                HotkeyCapture::Action(a) => format!("Recording shortcut for: {}", a.label()),
                HotkeyCapture::Workflow(id) => format!(
                    "Recording shortcut for workflow: {}",
                    workflows
                        .iter()
                        .find(|w| &w.id == id)
                        .map(|w| w.name.clone())
                        .unwrap_or_else(|| id.clone())
                ),
            };
            let core_cancel = self.core.clone();
            content = content.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded_lg()
                    .bg(palette.accent_soft())
                    .border_1()
                    .border_color(palette.accent)
                    .child(body(format!("{label} — press any key combination now, or Esc to cancel."), palette))
                    .child(styled_button("hk-capture-cancel", "Cancel", palette).on_click(move |_, _, cx| {
                        core_cancel.update(cx, |core, cx| {
                            core.hotkey_capture = None;
                            cx.notify();
                        });
                    })),
            );
        }
        if !conflicts.is_empty() {
            content = content.child(
                div()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded_md()
                    .bg(rgba_u8(245, 166, 35, 30))
                    .border_1()
                    .border_color(palette.warning)
                    .child(body(format!("Duplicate shortcut detected: {}", conflicts.join(", ")), palette)),
            );
        }

        // ---- Built-in actions ----
        let defaults = HotkeySettings::default();
        let mut action_rows = div().flex().flex_col().gap(px(4.0));
        for action in HotkeyAction::all() {
            let action = *action;
            let root_focus_for_action = root_focus_action.clone();
            let binding = self.core.read(cx).settings.hotkeys.get(action).clone();
            let is_recording = matches!(&capturing, Some(HotkeyCapture::Action(a)) if *a == action);
            let core_record = self.core.clone();
            let core_toggle = self.core.clone();
            let core_reset = self.core.clone();
            let default_binding = defaults.get(action).clone();
            let ov_open = self.hotkey_override_open == Some(action);
            let has_override = binding.task_override.as_ref().is_some_and(|o| o.enabled);

            let mut row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded_md()
                .bg(if is_recording { palette.accent_soft() } else { palette.subtle_bg() })
                .border_1()
                .border_color(if is_recording { palette.accent } else { palette.card_border })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.text_primary)
                                .child(action.label()),
                        )
                        .child(muted(action.description(), palette)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .when(has_override, |d| {
                            d.child(status_badge("Override", palette.accent_soft(), palette.accent))
                        })
                        .child(
                            status_badge(
                                if is_recording { "Press keys...".to_string() } else { binding.display_string() },
                                if binding.enabled && !binding.key.trim().is_empty() {
                                    palette.accent_soft()
                                } else {
                                    rgba_u8(128, 128, 128, 30)
                                },
                                if binding.enabled && !binding.key.trim().is_empty() {
                                    palette.accent
                                } else {
                                    palette.text_secondary
                                },
                            ),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("hk-rec-{action:?}")),
                                "Record",
                                palette,
                                is_recording,
                            )
                            .on_click(move |_, window, cx| {
                                core_record.update(cx, |core, cx| {
                                    core.hotkey_capture = Some(HotkeyCapture::Action(action));
                                    core.set_status(format!("Press a key combination for {}", action.label()));
                                    cx.notify();
                                });
                                let _ = window;
                            }),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("hk-toggle-{action:?}")),
                                if binding.enabled { "Disable" } else { "Enable" },
                                palette,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                core_toggle.update(cx, |core, cx| {
                                    let b = core.settings.hotkeys.get_mut(action);
                                    b.enabled = !b.enabled;
                                    core.reload_hotkeys();
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("hk-reset-{action:?}")),
                                "Reset",
                                palette,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                let d = default_binding.clone();
                                core_reset.update(cx, |core, cx| {
                                    *core.settings.hotkeys.get_mut(action) = d.clone();
                                    core.reload_hotkeys();
                                    core.persist_settings();
                                    core.set_status(format!("Reset {} to {}", action.label(), d.display_string()));
                                    cx.notify();
                                });
                            }),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("hk-ov-{action:?}")),
                                "Override...",
                                palette,
                                ov_open,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.hotkey_override_open = if this.hotkey_override_open == Some(action) {
                                    None
                                } else {
                                    Some(action)
                                };
                                cx.notify();
                            })),
                        ),
                );

            if ov_open {
                let panel = self.render_override_panel(OverrideTarget::Action(action), palette, cx);
                action_rows = action_rows.child(row).child(panel);
            } else {
                action_rows = action_rows.child(row);
            }
        }
        content = content.child(
            card_section(
                "Built-in Actions",
                Some("Click Record, then press the new key combination. Changes apply immediately.".into()),
                palette,
            )
            .child(action_rows),
        );

        // ---- Custom workflows ----
        let core_add = self.core.clone();
        let mut wf_rows = div().flex().flex_col().gap(px(6.0));
        if workflows.is_empty() {
            wf_rows = wf_rows.child(muted(
                "No custom workflows yet. Add one to bind a hotkey to any capture, recording, upload, or tool action.",
                palette,
            ));
        }
        for wf in &workflows {
            let wf_id = wf.id.clone();
            let root_focus_for_wf = root_focus_workflow.clone();
            let is_recording = matches!(&capturing, Some(HotkeyCapture::Workflow(id)) if id == &wf_id);
            let action_idx = WorkflowActionKind::all()
                .iter()
                .position(|a| *a == wf.action)
                .unwrap_or(0);
            let ov_open = self.workflow_override_open.as_deref() == Some(wf_id.as_str());
            let has_override = wf.task_override.enabled;

            let core_name = self.core.clone();
            let core_action = self.core.clone();
            let core_record = self.core.clone();
            let core_toggle = self.core.clone();
            let core_delete = self.core.clone();
            let core_rx_dec = self.core.clone();
            let core_rx_inc = self.core.clone();
            let core_ry_dec = self.core.clone();
            let core_ry_inc = self.core.clone();
            let core_rw_dec = self.core.clone();
            let core_rw_inc = self.core.clone();
            let core_rh_dec = self.core.clone();
            let core_rh_inc = self.core.clone();
            let id_action = wf_id.clone();
            let id_record = wf_id.clone();
            let id_toggle = wf_id.clone();
            let id_delete = wf_id.clone();

            let mut row = div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0))
                .rounded_md()
                .bg(if is_recording { palette.accent_soft() } else { palette.subtle_bg() })
                .border_1()
                .border_color(if is_recording { palette.accent } else { palette.card_border })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(div().w(px(170.0)).child(self.editable_field(
                            gpui::SharedString::from(format!("wf-name-{wf_id}")),
                            &format!("wf.{wf_id}.name"),
                            &wf.name,
                            &wf.name,
                            "Workflow name",
                            false,
                            palette,
                            cx,
                        )))
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("wf-action-{wf_id}")),
                                wf.action.label(),
                                palette,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                let id = id_action.clone();
                                core_action.update(cx, |core, cx| {
                                    if let Some(w) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| w.id == id) {
                                        let all = WorkflowActionKind::all();
                                        let idx = all.iter().position(|a| *a == w.action).unwrap_or(0);
                                        w.action = all[(idx + 1) % all.len()];
                                    }
                                    core.reload_hotkeys();
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }),
                        )
                        .child(status_badge(
                            if is_recording { "Press keys...".to_string() } else { wf.binding.display_string() },
                            if wf.binding.enabled && !wf.binding.key.trim().is_empty() {
                                palette.accent_soft()
                            } else {
                                rgba_u8(128, 128, 128, 30)
                            },
                            if wf.binding.enabled && !wf.binding.key.trim().is_empty() {
                                palette.accent
                            } else {
                                palette.text_secondary
                            },
                        ))
                        .when(has_override, |d| {
                            d.child(status_badge("Override", palette.accent_soft(), palette.accent))
                        })
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("wf-rec-{wf_id}")),
                                "Record",
                                palette,
                                is_recording,
                            )
                            .on_click(move |_, window, cx| {
                                let id = id_record.clone();
                                core_record.update(cx, |core, cx| {
                                    core.hotkey_capture = Some(HotkeyCapture::Workflow(id));
                                    core.set_status("Press a key combination for the workflow");
                                    cx.notify();
                                });
                                window.focus(&root_focus_for_wf, cx);
                            }),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("wf-toggle-{wf_id}")),
                                if wf.binding.enabled { "Disable" } else { "Enable" },
                                palette,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                let id = id_toggle.clone();
                                core_toggle.update(cx, |core, cx| {
                                    if let Some(w) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| w.id == id) {
                                        w.binding.enabled = !w.binding.enabled;
                                    }
                                    core.reload_hotkeys();
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("wf-ov-{wf_id}")),
                                "Override...",
                                palette,
                                ov_open,
                            )
                            .on_click(cx.listener({
                                let id = wf_id.clone();
                                move |this, _, _, cx| {
                                    this.workflow_override_open = if this.workflow_override_open.as_deref() == Some(id.as_str()) {
                                        None
                                    } else {
                                        Some(id.clone())
                                    };
                                    cx.notify();
                                }
                            })),
                        )
                        .child(
                            chip_button(
                                gpui::SharedString::from(format!("wf-del-{wf_id}")),
                                "Delete",
                                palette,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                let id = id_delete.clone();
                                core_delete.update(cx, |core, cx| {
                                    core.settings.hotkeys.custom_workflows.retain(|w| w.id != id);
                                    core.reload_hotkeys();
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }),
                        ),
                );

            // Region row (used by Custom Region actions).
            let region = wf.region;
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(muted("Custom region", palette))
                    .child(workflow_region_stepper(&self.core, "wf-rx", "X", region.x as i64, wf_id.clone(), 0, palette))
                    .child(workflow_region_stepper(&self.core, "wf-ry", "Y", region.y as i64, wf_id.clone(), 1, palette))
                    .child(workflow_region_stepper(&self.core, "wf-rw", "W", region.width as i64, wf_id.clone(), 2, palette))
                    .child(workflow_region_stepper(&self.core, "wf-rh", "H", region.height as i64, wf_id.clone(), 3, palette)),
            );
            let _ = (action_idx, core_name);
            if ov_open {
                let panel = self.render_override_panel(OverrideTarget::Workflow(wf_id.clone()), palette, cx);
                row = row.child(panel);
            }
            wf_rows = wf_rows.child(row);
        }

        content = content.child(
            card_section(
                "Custom Workflows",
                Some("Bind dedicated hotkeys to capture, recording, upload, or tool actions with their own region and overrides.".into()),
                palette,
            )
            .child(wf_rows)
            .child(
                div().flex().items_center().gap(px(8.0)).child(
                    accent_button("wf-add", "+ Add Workflow", palette).on_click(move |_, _, cx| {
                        core_add.update(cx, |core, cx| {
                            let mut wf = CustomWorkflow::default();
                            wf.name = format!("Workflow {}", core.settings.hotkeys.custom_workflows.len() + 1);
                            wf.binding = HotkeyBinding::disabled();
                            core.settings.hotkeys.custom_workflows.push(wf);
                            core.persist_settings();
                            cx.notify();
                        });
                    }),
                ),
            ),
        );

        content.into_any_element()
    }
}

fn workflow_region_stepper(
    core: &Entity<RustyShareCore>,
    prefix: &'static str,
    label: &'static str,
    value: i64,
    workflow_id: String,
    field: u8,
    palette: &AppPalette,
) -> AnyElement {
    let core_d = core.clone();
    let core_i = core.clone();
    let id_d = workflow_id.clone();
    let id_i = workflow_id;
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(muted(label, palette))
        .child(stepper(
            prefix,
            value.to_string(),
            palette,
            move |_, cx| {
                let id = id_d.clone();
                core_d.update(cx, |core, cx| {
                    if let Some(w) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| w.id == id) {
                        match field {
                            0 => w.region.x -= 20,
                            1 => w.region.y -= 20,
                            2 => w.region.width = w.region.width.saturating_sub(20).max(20),
                            _ => w.region.height = w.region.height.saturating_sub(20).max(20),
                        }
                        core.persist_settings();
                    }
                    cx.notify();
                });
            },
            move |_, cx| {
                let id = id_i.clone();
                core_i.update(cx, |core, cx| {
                    if let Some(w) = core.settings.hotkeys.custom_workflows.iter_mut().find(|w| w.id == id) {
                        match field {
                            0 => w.region.x += 20,
                            1 => w.region.y += 20,
                            2 => w.region.width += 20,
                            _ => w.region.height += 20,
                        }
                        core.persist_settings();
                    }
                    cx.notify();
                });
            },
        ))
        .into_any_element()
}
