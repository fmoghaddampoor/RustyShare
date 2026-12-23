//! Root GPUI dashboard window: titlebar, sidebar, page routing, inline editing, and modals.

use crate::app::{DashboardPage, RustyShareCore};
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::ui::icons::{rustyshare_emblem, sidebar_icon, theme_icon, theme_mode_badge, SidebarIcon, ThemeIcon};
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::theme_picker::{theme_grid, CARD_GAP, CARD_HEIGHT, CARD_WIDTH};
use crate::ui::widgets::{
    accent_button, body, modal_backdrop, muted, plain_card, section_card, status_badge,
    styled_button, usage_tooltip, TextInput,
};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, SharedString, Stateful, Subscription, Window, WindowControlArea,
};

/// Root view of the main RustyShare dashboard window.
pub struct DashboardView {
    pub(crate) core: Entity<RustyShareCore>,
    pub(crate) root_focus: FocusHandle,
    pub(crate) edit_focus: FocusHandle,
    pub(crate) search_input: Entity<TextInput>,
    pub(crate) edit_input: Entity<TextInput>,
    pub(crate) _core_sub: Subscription,
    pub(crate) _search_sub: Subscription,
    pub(crate) last_edit_seq: u64,
    pub(crate) last_search_text: String,
    pub(crate) requested_thumbnails: std::collections::HashSet<String>,
    pub(crate) paused_video_poll: Option<gpui::Task<()>>,
    pub(crate) scrolling_preview_cache: Option<(usize, std::sync::Arc<gpui::RenderImage>)>,
    pub(crate) thumb_cache: crate::ui::gpui_image::ThumbnailCache,
    pub(crate) editor_drag: Option<crate::ui::editor_page::EditorDrag>,
    pub(crate) editor_preview: Option<crate::ui::editor_page::EditorPreview>,
    /// Layers shown instead of `editor_preview` while an annotation is being moved.
    pub(crate) editor_move_preview: Option<crate::ui::annotation_preview::AnnotationPreview>,
    pub(crate) editor_view: std::rc::Rc<
        std::cell::Cell<Option<crate::ui::editor_page::EditorViewTransform>>,
    >,
    pub(crate) viewer_frame: Option<std::sync::Arc<gpui::RenderImage>>,
    pub(crate) viewer_frame_gen: u64,
    pub(crate) viewer_frame_entry: String,
    pub(crate) viewer_last_tick: std::time::Instant,
    pub(crate) tool_preview_cache: Option<((crate::app::ToolsTab, u64), std::sync::Arc<gpui::RenderImage>)>,
    pub(crate) hotkey_override_open: Option<crate::config::HotkeyAction>,
    pub(crate) workflow_override_open: Option<String>,
    pub(crate) about_status: Option<String>,
    pub(crate) theme_menu_open: bool,
    pub(crate) theme_menu_anchor: Option<gpui::Bounds<gpui::Pixels>>,
    pub(crate) theme_btn_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Header press on a maximized dashboard that becomes a restore-and-move once it travels.
    pub(crate) maximized_drag_press: std::rc::Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
    /// Expiry deadline for ignoring the echo of our own posted `WM_NCLBUTTONDOWN` caption drag.
    pub(crate) drag_echo_until: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
}

impl DashboardView {
    /// Creates the dashboard view bound to the shared core entity.
    pub fn new(core: Entity<RustyShareCore>, cx: &mut Context<Self>) -> Self {
        let palette = core.read(cx).palette.clone();

        let core_search = core.clone();
        let search_input = cx.new(move |cx| {
            TextInput::new(
                cx,
                "",
                "Search history by filename, tag, or URL...",
                palette.clone(),
            )
            .on_change(move |text, _window, cx| {
                let text = text.to_string();
                core_search.update(cx, |core, cx| {
                    core.history_search = text;
                    cx.notify();
                });
            })
        });

        let core_edit = core.clone();
        let core_submit = core.clone();
        let edit_palette = core.read(cx).palette.clone();
        let edit_input = cx.new(move |cx| {
            TextInput::new(cx, "", "", edit_palette.clone())
                .on_change(move |text, _window, cx| {
                    let text = text.to_string();
                    core_edit.update(cx, |core, cx| {
                        core.apply_inline_edit(&text);
                        cx.notify();
                    });
                })
                .on_submit(move |_text, _window, cx| {
                    core_submit.update(cx, |core, cx| {
                        core.submit_inline_edit();
                        cx.notify();
                    });
                })
        });
        let edit_focus = edit_input.read(cx).focus_handle(cx).clone();

        let core_sub = cx.observe(&core, |this, core, cx| {
            let palette = core.read(cx).palette.clone();
            this.search_input.update(cx, |input, cx| input.set_palette(palette.clone(), cx));
            this.edit_input.update(cx, |input, cx| input.set_palette(palette, cx));
            cx.notify();
        });
        let search_sub = cx.observe(&search_input, |_, _, cx| cx.notify());

        Self {
            core,
            root_focus: cx.focus_handle(),
            edit_focus,
            search_input,
            edit_input,
            _core_sub: core_sub,
            _search_sub: search_sub,
            last_edit_seq: 0,
            last_search_text: String::new(),
            requested_thumbnails: std::collections::HashSet::new(),
            paused_video_poll: None,
            scrolling_preview_cache: None,
            thumb_cache: crate::ui::gpui_image::ThumbnailCache::new(),
            editor_drag: None,
            editor_preview: None,
            editor_move_preview: None,
            editor_view: std::rc::Rc::new(std::cell::Cell::new(None)),
            viewer_frame: None,
            viewer_frame_gen: 0,
            viewer_frame_entry: String::new(),
            viewer_last_tick: std::time::Instant::now(),
            tool_preview_cache: None,
            hotkey_override_open: None,
            workflow_override_open: None,
            about_status: None,
            theme_menu_open: false,
            theme_menu_anchor: None,
            theme_btn_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            maximized_drag_press: std::rc::Rc::new(std::cell::Cell::new(None)),
            drag_echo_until: std::rc::Rc::new(std::cell::Cell::new(None)),
        }
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (seq, edit_snapshot, search_text) = {
            let c = self.core.read(cx);
            (c.edit_seq, c.inline_edit.clone(), c.history_search.clone())
        };
        if seq != self.last_edit_seq {
            self.last_edit_seq = seq;
            if let Some(edit) = edit_snapshot {
                self.edit_input.update(cx, |input, cx| {
                    input.set_password(edit.password, cx);
                    input.set_placeholder(edit.hint.clone(), cx);
                    input.set_value(edit.value.clone(), cx);
                });
                window.focus(&self.edit_focus, cx);
            }
        }
        if search_text != self.last_search_text {
            self.last_search_text = search_text.clone();
            self.search_input.update(cx, |input, cx| input.set_value(search_text, cx));
        }
    }

    fn on_root_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if self.theme_menu_open && key.eq_ignore_ascii_case("escape") {
            self.theme_menu_open = false;
            cx.notify();
            return;
        }
        let capturing = self.core.read(cx).hotkey_capture.is_some();
        if !capturing {
            return;
        }
        if key.eq_ignore_ascii_case("escape") {
            self.core.update(cx, |core, cx| {
                core.hotkey_capture = None;
                core.set_status("Hotkey recording cancelled");
                cx.notify();
            });
            return;
        }
        let Some(binding_name) = crate::config::gpui_key_to_binding_name(key) else {
            return;
        };
        let mods = &event.keystroke.modifiers;
        self.core.update(cx, |core, cx| {
            let Some(target) = core.hotkey_capture.take() else { return };
            match target {
                crate::app::HotkeyCapture::Action(action) => {
                    let binding = core.settings.hotkeys.get_mut(action);
                    binding.enabled = true;
                    binding.ctrl = mods.control;
                    binding.shift = mods.shift;
                    binding.alt = mods.alt;
                    binding.super_key = mods.platform;
                    binding.key = binding_name.clone();
                    let display = binding.display_string();
                    core.reload_hotkeys();
                    core.persist_settings();
                    core.set_status(format!("{} → {}", action.label(), display));
                }
                crate::app::HotkeyCapture::Workflow(id) => {
                    if let Some(wf) = core
                        .settings
                        .hotkeys
                        .custom_workflows
                        .iter_mut()
                        .find(|w| w.id == id)
                    {
                        wf.binding.enabled = true;
                        wf.binding.ctrl = mods.control;
                        wf.binding.shift = mods.shift;
                        wf.binding.alt = mods.alt;
                        wf.binding.super_key = mods.platform;
                        wf.binding.key = binding_name.clone();
                        let display = wf.binding.display_string();
                        let name = wf.name.clone();
                        core.reload_hotkeys();
                        core.persist_settings();
                        core.set_status(format!("Workflow '{name}' → {display}"));
                    }
                }
            }
            cx.notify();
        });
        let _ = window;
    }

    /// Renders either an inline click-to-edit field or the live text input while editing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn editable_field(
        &self,
        id: impl Into<gpui::ElementId>,
        edit_key: &str,
        display: &str,
        initial: &str,
        hint: &str,
        password: bool,
        palette: &AppPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self
            .core
            .read(cx)
            .inline_edit
            .as_ref()
            .is_some_and(|e| e.key == edit_key);
        if editing {
            return div().w_full().min_w(px(160.0)).child(self.edit_input.clone()).into_any_element();
        }
        let core = self.core.clone();
        let edit_focus = self.edit_focus.clone();
        let key = edit_key.to_string();
        let init = initial.to_string();
        let hint_s = hint.to_string();
        let is_empty = display.is_empty();
        let shown = if password && !is_empty {
            "••••••••".to_string()
        } else if is_empty {
            hint.to_string()
        } else {
            display.to_string()
        };
        let fg = if is_empty {
            palette.text_secondary
        } else {
            palette.text_primary
        };
        let accent = palette.accent;
        div()
            .id(id)
            .flex()
            .items_center()
            .w_full()
            .min_w(px(140.0))
            .min_h(px(28.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded_md()
            .bg(palette.input_bg)
            .border_1()
            .border_color(palette.button_border())
            .text_size(px(12.5))
            .text_color(fg)
            .cursor_pointer()
            .overflow_hidden()
            .hover(move |s| s.border_color(accent))
            .on_click(move |_, window, cx| {
                core.update(cx, |core, cx| {
                    core.begin_edit(&key, &init, &hint_s, password);
                    cx.notify();
                });
                window.focus(&edit_focus, cx);
            })
            .child(shown)
            .into_any_element()
    }

    /// Restores a maximized dashboard and starts moving it once a header press has travelled.
    fn continue_maximized_drag(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(press_position) = self.maximized_drag_press.get() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.maximized_drag_press.set(None);
            return;
        }
        let horizontal_travel = (event.position.x - press_position.x).as_f32();
        let vertical_travel = (event.position.y - press_position.y).as_f32();
        if horizontal_travel.hypot(vertical_travel) < 4.0 {
            return;
        }
        self.maximized_drag_press.set(None);
        self.drag_echo_until.set(Some(
            std::time::Instant::now() + std::time::Duration::from_millis(600),
        ));
        self.core.update(cx, |core, cx| {
            core.restore_dashboard_for_drag();
            cx.notify();
        });
    }

    fn render_titlebar(
        &self,
        palette: &AppPalette,
        is_maximized: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (always_on_top, active_preset, show_about) = {
            let c = self.core.read(cx);
            (
                c.settings.always_on_top,
                c.settings.active_theme_preset(),
                c.show_about_dialog,
            )
        };
        let theme_open = self.theme_menu_open;

        let core_close = self.core.clone();
        let core_max = self.core.clone();
        let core_pin = self.core.clone();
        let core_about = self.core.clone();
        let core_drag = self.core.clone();
        let drag_echo = self.drag_echo_until.clone();
        let maximized_drag_press = self.maximized_drag_press.clone();
        let tip_palette_max = palette.clone();
        let tip_palette_min = palette.clone();
        let tip_palette_pin = palette.clone();
        let tip_palette_theme = palette.clone();
        let tip_palette_about = palette.clone();
        let tip_palette_close = palette.clone();
        let close_to_tray = self.core.read(cx).settings.close_to_tray;

        let theme_summary = format!(
            "Theme: {} — {}",
            active_preset.label(),
            active_preset.tagline()
        );
        let theme_usage = "Click to open the theme picker and choose one of the eight RustyShare themes. Changes apply instantly and are saved.";

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(40.0))
            .flex_none()
            .px(px(10.0))
            .bg(palette.header_bg)
            .border_b_1()
            .border_color(palette.card_border)
            .child(
                div()
                    .id("titlebar-drag-area")
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(8.0))
                    .h_full()
                    .min_w(px(0.0))
                    // Windows moves the window itself while the pointer is over a caption area. A
                    // maximized dashboard keeps the press in the client area instead, so it can
                    // be restored under the pointer before the native move starts.
                    .when(!is_maximized, |area| {
                        area.window_control_area(WindowControlArea::Drag)
                    })
                    .on_mouse_down(MouseButton::Left, move |event, _window, cx| {
                        maximized_drag_press.set(None);

                        // The caption press posted after restoring a maximized window only starts
                        // the native move loop; it is not a user click.
                        if let Some(echo_deadline) = drag_echo.take() {
                            if std::time::Instant::now() <= echo_deadline {
                                return;
                            }
                        }
                        if event.click_count >= 2 {
                            core_drag.update(cx, |core, cx| {
                                let next = !core.is_dashboard_maximized;
                                core.set_dashboard_maximized(next);
                                cx.notify();
                            });

                            // Keep DefWindowProc from also toggling the native maximized state.
                            cx.stop_propagation();
                        } else if core_drag.read(cx).is_dashboard_maximized {
                            maximized_drag_press.set(Some(event.position));
                        }
                    })
                    .child(rustyshare_emblem(26.0))
                    .child(
                        div()
                            .text_size(px(15.5))
                            .text_color(palette.accent)
                            .child("RustyShare"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.text_secondary)
                            .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.text_secondary)
                            .child("Capture · Edit · Record · OCR · MCP"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    // About (leftmost control, matching the original right-to-left layout)
                    .child(
                        titlebar_button(
                            "titlebar-about-btn",
                            SidebarIcon::About,
                            show_about,
                            false,
                            palette,
                        )
                        .tooltip(move |_window, cx| {
                            usage_tooltip(
                                &tip_palette_about,
                                "About RustyShare",
                                "View version information and the session log.",
                                cx,
                            )
                        })
                        .on_click(move |_, _, cx| {
                            core_about.update(cx, |core, cx| {
                                core.show_about_dialog = true;
                                cx.notify();
                            });
                        }),
                    )
                    // Theme picker button showing the active theme's icon
                    .child(
                        titlebar_theme_button(
                            palette,
                            active_preset,
                            theme_open,
                            self.theme_btn_bounds.clone(),
                        )
                        .tooltip(move |_window, cx| {
                            usage_tooltip(
                                &tip_palette_theme,
                                theme_summary.clone(),
                                theme_usage,
                                cx,
                            )
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.theme_menu_open = !this.theme_menu_open;
                            cx.notify();
                        })),
                    )
                    // Pin always on top
                    .child(
                        titlebar_button(
                            "titlebar-pin-btn",
                            SidebarIcon::Pin,
                            always_on_top,
                            false,
                            palette,
                        )
                        .tooltip(move |_window, cx| {
                            usage_tooltip(
                                &tip_palette_pin,
                                if always_on_top {
                                    "Always on Top: Enabled"
                                } else {
                                    "Pin Dashboard Always on Top"
                                },
                                if always_on_top {
                                    "Click to return the RustyShare window to normal stacking order."
                                } else {
                                    "Keep RustyShare floating above other application windows."
                                },
                                cx,
                            )
                        })
                        .on_click(move |_, _, cx| {
                            core_pin.update(cx, |core, cx| {
                                core.settings.always_on_top = !core.settings.always_on_top;
                                core.persist_settings();
                                if let Some(hwnd) = core.dashboard_hwnd {
                                    let _ = core.winop_tx.send(crate::app::WinOp::SetAlwaysOnTop {
                                        hwnd,
                                        on_top: core.settings.always_on_top,
                                    });
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(18.0))
                            .mx(px(4.5))
                            .bg(palette.card_border),
                    )
                    // Minimize to tray
                    .child(
                        titlebar_button(
                            "titlebar-min-btn",
                            SidebarIcon::WindowMinimize,
                            false,
                            false,
                            palette,
                        )
                        .tooltip(move |_window, cx| {
                            usage_tooltip(
                                &tip_palette_min,
                                "Minimize",
                                "Shrinks the window to the taskbar.",
                                cx,
                            )
                        })
                        .on_click(|_, window, _| window.minimize_window()),
                    )
                    // Maximize / restore
                    .child(
                        titlebar_button(
                            "titlebar-max-btn",
                            if is_maximized {
                                SidebarIcon::WindowRestore
                            } else {
                                SidebarIcon::WindowMaximize
                            },
                            false,
                            false,
                            palette,
                        )
                        .tooltip(move |_window, cx| {
                            usage_tooltip(
                                &tip_palette_max,
                                if is_maximized {
                                    "Restore Dashboard Size"
                                } else {
                                    "Maximize Dashboard Window"
                                },
                                if is_maximized {
                                    "Return to the previous dashboard size and position."
                                } else {
                                    "Fills the monitor work area cleanly without covering the taskbar."
                                },
                                cx,
                            )
                        })
                        .on_click(move |_, _, cx| {
                            core_max.update(cx, |core, cx| {
                                let next = !core.is_dashboard_maximized;
                                core.set_dashboard_maximized(next);
                                cx.notify();
                            });
                        }),
                    )
                    // Close
                    .child(
                        titlebar_button("titlebar-close-btn", SidebarIcon::WindowClose, false, true, palette)
                            .tooltip(move |_window, cx| {
                                usage_tooltip(
                                    &tip_palette_close,
                                    if close_to_tray {
                                        "Close the window"
                                    } else {
                                        "Quit RustyShare"
                                    },
                                    if close_to_tray {
                                        "RustyShare stays in the tray and its hotkeys keep working. To quit, use Exit in the tray menu."
                                    } else {
                                        "Closes the window and turns off the hotkeys."
                                    },
                                    cx,
                                )
                            })
                            .on_click(move |_, window, cx| {
                                let close_to_tray = core_close.update(cx, |core, cx| {
                                    core.save_dashboard_placement();
                                    cx.notify();
                                    core.settings.close_to_tray
                                });
                                if close_to_tray {
                                    window.remove_window();
                                } else {
                                    core_close.update(cx, |core, _| core.shutdown());
                                    cx.quit();
                                }
                            }),
                    ),
            )
            .into_any_element()
    }

}

impl Focusable for DashboardView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for DashboardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_inputs(window, cx);

        // Leaving the viewer ends its playback; reopening an item loads it again.
        let has_left_viewer = {
            let core = self.core.read(cx);
            core.viewer.is_some() && !matches!(core.dashboard_page, DashboardPage::Viewer(_))
        };
        if has_left_viewer {
            self.core.update(cx, |core, _| core.viewer = None);
            self.paused_video_poll = None;
        }
        let (palette, page, is_maximized, status_msg) = {
            let c = self.core.read(cx);
            (
                c.palette.clone(),
                c.dashboard_page.clone(),
                c.is_dashboard_maximized,
                c.status_message.as_ref().map(|(m, _)| m.clone()),
            )
        };

        let content: AnyElement = match &page {
            DashboardPage::Home => self.render_home_page(&palette, cx),
            DashboardPage::History(_) => self.render_history_page(&palette, cx),
            DashboardPage::Tools => self.render_tools_page(&palette, window, cx),
            DashboardPage::Hotkeys => self.render_hotkeys_page(&palette, window, cx),
            DashboardPage::Settings => self.render_settings_page(&palette, window, cx),
            DashboardPage::Viewer(id) => self.render_viewer_page(id, &palette, window, cx),
            DashboardPage::Editor => self.render_editor_page(&palette, window, cx),
        };

        let modals = self.render_modals(&palette, window, cx);
        self.theme_menu_anchor = self.theme_btn_bounds.get();
        let active_preset = self.core.read(cx).settings.active_theme_preset();
        let theme_popup = if self.theme_menu_open {
            self.theme_menu_anchor.map(|anchor| {
                let viewport = window.viewport_size();
                render_theme_dropdown(
                    &palette,
                    anchor,
                    active_preset,
                    f32::from(viewport.width),
                    f32::from(viewport.height),
                    self.core.clone(),
                    cx,
                )
            })
        } else {
            None
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .font_family("Inter")
            .bg(palette.window_bg)
            .text_color(palette.text_primary)
            .track_focus(&self.root_focus)
            .key_context("Dashboard")
            .on_key_down(cx.listener(Self::on_root_key_down))
            .on_mouse_move(cx.listener(|this, event, _window, cx| {
                this.continue_maximized_drag(event, cx);
            }))
            .child(self.render_titlebar(&palette, is_maximized, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_sidebar(&palette, &page, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .overflow_hidden()
                            .child(content),
                    ),
            )
            .when_some(status_msg, |d, msg| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(14.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded_md()
                                .bg(palette.card_header_bg)
                                .border_1()
                                .border_color(palette.accent)
                                .text_size(px(12.0))
                                .text_color(palette.text_primary)
                                .child(msg),
                        ),
                )
            })
            .when_some(modals, |d, m| d.child(m))
            .when_some(theme_popup, |d, p| d.child(p))
    }
}

fn matches_page(current: &DashboardPage, target: &DashboardPage) -> bool {
    match (current, target) {
        (DashboardPage::Home, DashboardPage::Home) => true,
        (DashboardPage::History(_), DashboardPage::History(_)) => true,
        (DashboardPage::Tools, DashboardPage::Tools) => true,
        (DashboardPage::Hotkeys, DashboardPage::Hotkeys) => true,
        (DashboardPage::Settings, DashboardPage::Settings) => true,
        _ => false,
    }
}

/// Shared helper rendering a labeled settings row with a control on the right.
pub(crate) fn setting_row(
    label: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    palette: &AppPalette,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .py(px(5.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .flex_1()
                .min_w(px(160.0))
                .child(body(label, palette))
                .child(muted(hint, palette)),
        )
        .child(div().flex().items_center().gap(px(8.0)).flex_shrink_0().child(control))
}

/// Shared helper for a page header with title and subtitle.
pub(crate) fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    palette: &AppPalette,
    right: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(19.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(palette.text_primary)
                        .child(title.into()),
                )
                .child(muted(subtitle, palette)),
        )
        .child(right)
}

/// Shared helper for an empty-state card.
pub(crate) fn empty_state(text: impl Into<SharedString>, palette: &AppPalette) -> impl IntoElement {
    plain_card(palette)
        .items_center()
        .justify_center()
        .py(px(26.0))
        .child(muted(text, palette))
}

/// Renders a compact section card wrapper re-exported for pages.
pub(crate) fn card_section(
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    palette: &AppPalette,
) -> gpui::Div {
    section_card(title, subtitle, palette)
}

/// Renders a modal shell centered on a dimmed backdrop.
/// Titlebar icon button matching the original 30x26 transparent/hover/accent treatment.
fn titlebar_button(
    id: &'static str,
    icon: SidebarIcon,
    active: bool,
    danger_hover: bool,
    palette: &AppPalette,
) -> Stateful<Div> {
    let hover_bg = palette.hover_bg;
    let danger = palette.danger;
    let border = palette.card_border;
    let accent = palette.accent;
    let fg = if active {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_primary
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .bg(if active { accent } else { rgba_u8(0, 0, 0, 0) })
        .border_1()
        .border_color(if active { accent } else { rgba_u8(0, 0, 0, 0) })
        .cursor_pointer()
        .hover(move |s| {
            if danger_hover {
                s.bg(danger).border_color(danger)
            } else if active {
                s.bg(accent).border_color(accent)
            } else {
                s.bg(hover_bg).border_color(border)
            }
        })
        .child(sidebar_icon(icon, titlebar_icon_size(icon), fg))
}

/// Matches the original titlebar glyph scale: About and Pin render at 20px, window controls at 16px.
fn titlebar_icon_size(icon: SidebarIcon) -> f32 {
    match icon {
        SidebarIcon::About | SidebarIcon::Pin => 20.0,
        _ => 16.0,
    }
}

/// Titlebar button showing the active theme's dedicated glyph tinted with the accent color.
fn titlebar_theme_button(
    palette: &AppPalette,
    preset: crate::config::ThemePreset,
    open: bool,
    bounds_sink: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
) -> Stateful<Div> {
    let hover_bg = palette.hover_bg;
    let border = palette.card_border;
    let accent = palette.accent;
    let icon = theme_icon(
        ThemeIcon::for_preset(preset),
        20.0,
        accent,
        accent,
    );
    let badge_bg = if open { hover_bg } else { palette.header_bg };
    let badge = theme_mode_badge(4.2, preset.is_dark(), accent, badge_bg);
    div()
        .id("titlebar-theme-btn")
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .bg(if open { hover_bg } else { rgba_u8(0, 0, 0, 0) })
        .border_1()
        .border_color(if open { accent } else { rgba_u8(0, 0, 0, 0) })
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).border_color(border))
        .child(
            gpui::canvas(
                move |_, _, _| {},
                move |bounds, _, _, _| {
                    bounds_sink.set(Some(bounds));
                },
            )
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w(px(30.0))
            .h(px(26.0)),
        )
        .child(
            div()
                .relative()
                .w(px(20.0))
                .h(px(20.0))
                .mb(px(1.0))
                .flex()
                .items_center()
                .justify_center()
                .child(icon)
                .child(
                    div()
                        .absolute()
                        .left(px(14.8))
                        .top(px(16.3))
                        .child(badge),
                ),
        )
}

/// Titlebar theme dropdown anchored below and right-aligned to the theme button.
fn render_theme_dropdown(
    palette: &AppPalette,
    anchor: gpui::Bounds<gpui::Pixels>,
    current: crate::config::ThemePreset,
    window_width: f32,
    window_height: f32,
    core: Entity<RustyShareCore>,
    cx: &mut Context<DashboardView>,
) -> AnyElement {
    let popup_w = CARD_WIDTH * 2.0 + CARD_GAP + 22.0;
    let popup_h = CARD_HEIGHT * 4.0 + CARD_GAP * 3.0 + 22.0;
    let anchor_right = f32::from(anchor.origin.x) + f32::from(anchor.size.width);
    let anchor_bottom = f32::from(anchor.origin.y) + f32::from(anchor.size.height);
    let mut left = anchor_right - popup_w;
    if left + popup_w > window_width - 4.0 {
        left = window_width - 4.0 - popup_w;
    }
    if left < 4.0 {
        left = 4.0;
    }
    let mut top = anchor_bottom + 6.0;
    if top + popup_h > window_height - 4.0 {
        top = (window_height - 4.0 - popup_h).max(4.0);
    }

    let core_pick = core.clone();
    let grid = theme_grid(palette, current, 2, move |p| {
        let c = core_pick.clone();
        Box::new(move |_, cx| {
            c.update(cx, |core, cx| {
                core.set_theme_preset(p);
                cx.notify();
            });
        })
    });

    let popup = div()
        .id("theme-picker-popup")
        .occlude()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(popup_w))
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .child(grid);

    let backdrop = div()
        .id("theme-picker-backdrop")
        .occlude()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .size_full()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.theme_menu_open = false;
                cx.notify();
            }),
        );

    div()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .size_full()
        .child(backdrop)
        .child(popup)
        .into_any_element()
}

pub(crate) fn modal_shell(
    id: &'static str,
    palette: &AppPalette,
    width: f32,
    content: impl IntoElement,
) -> AnyElement {
    modal_backdrop(id, palette)
        .child(
            div()
                .id(gpui::SharedString::from(format!("{id}-card")))
                .w(px(width))
                .max_h(px(620.0))
                .overflow_y_scroll()
                .rounded_lg()
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .p(px(16.0))
                .child(content),
        )
        .into_any_element()
}

/// Small helper to build a modal action row.
pub(crate) fn modal_actions(palette: &AppPalette, children: Vec<AnyElement>) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .pt(px(10.0))
        .border_t_1()
        .border_color(palette.card_border);
    for child in children {
        row = row.child(child);
    }
    row.into_any_element()
}
