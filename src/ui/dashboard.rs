//! Root GPUI dashboard window: titlebar, sidebar, page routing, inline editing, and modals.

use crate::app::{DashboardPage, RustyShareCore};
use crate::config::HotkeyAction;
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::ui::icons::{rustyshare_emblem, sidebar_icon, SidebarIcon};
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::{
    accent_button, body, modal_backdrop, muted, plain_card, section_card, status_badge,
    styled_button, usage_tooltip, TextInput,
};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseButton, SharedString, Subscription, Window,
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
    pub(crate) thumb_cache: crate::ui::gpui_image::ThumbnailCache,
    pub(crate) editor_drag: Option<crate::ui::editor_page::EditorDrag>,
    pub(crate) editor_preview: Option<crate::ui::editor_page::EditorPreview>,
    pub(crate) editor_preview_rev: u64,
    pub(crate) editor_view: std::rc::Rc<
        std::cell::Cell<Option<crate::ui::editor_page::EditorViewTransform>>,
    >,
    pub(crate) viewer_frame: Option<std::sync::Arc<gpui::RenderImage>>,
    pub(crate) viewer_frame_gen: u64,
    pub(crate) viewer_frame_entry: String,
    pub(crate) viewer_last_tick: std::time::Instant,
    pub(crate) viewer_animating: bool,
    pub(crate) tool_preview_cache: Option<(u64, std::sync::Arc<gpui::RenderImage>)>,
    pub(crate) hotkey_override_open: Option<crate::config::HotkeyAction>,
    pub(crate) workflow_override_open: Option<String>,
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
            thumb_cache: crate::ui::gpui_image::ThumbnailCache::new(),
            editor_drag: None,
            editor_preview: None,
            editor_preview_rev: 0,
            editor_view: std::rc::Rc::new(std::cell::Cell::new(None)),
            viewer_frame: None,
            viewer_frame_gen: 0,
            viewer_frame_entry: String::new(),
            viewer_last_tick: std::time::Instant::now(),
            viewer_animating: false,
            tool_preview_cache: None,
            hotkey_override_open: None,
            workflow_override_open: None,
        }
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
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
        let capturing = self.core.read(cx).hotkey_capture.is_some();
        if !capturing {
            return;
        }
        let key = event.keystroke.key.as_str();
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

    /// Starts editing a field and focuses the shared inline text input.
    pub(crate) fn start_edit(
        &self,
        key: &str,
        initial: &str,
        hint: &str,
        password: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.core.update(cx, |core, cx| {
            core.begin_edit(key, initial, hint, password);
            cx.notify();
        });
        window.focus(&self.edit_focus, cx);
    }

    fn render_titlebar(
        &self,
        palette: &AppPalette,
        preset_label: &str,
        is_maximized: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_maximized = window.is_maximized() || is_maximized;
        let core_theme = self.core.clone();
        let core_close = self.core.clone();
        let core_max = self.core.clone();
        let tip_palette = palette.clone();
        let tip_palette2 = palette.clone();

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(40.0))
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
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count >= 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(rustyshare_emblem(18.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .child(concat!("RustyShare v", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(status_badge(
                        format!("Theme: {preset_label}"),
                        palette.accent_soft(),
                        palette.accent,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("titlebar-theme-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(28.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover({
                                let hover = palette.hover_bg;
                                move |s| s.bg(hover)
                            })
                            .tooltip(move |_window, cx| {
                                usage_tooltip(
                                    &tip_palette,
                                    "Theme Gallery",
                                    "Choose from eight color themes: Graphite, Abyss, Ember, Void, Fjord, Moss, Paper, and Snow.",
                                    cx,
                                )
                            })
                            .on_click(move |_, _, cx| {
                                core_theme.update(cx, |core, cx| {
                                    core.show_theme_picker = !core.show_theme_picker;
                                    cx.notify();
                                });
                            })
                            .child(sidebar_icon(
                                SidebarIcon::ThemeSun,
                                15.0,
                                palette.text_primary,
                            )),
                    )
                    .child(
                        div()
                            .id("titlebar-min-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover({
                                let hover = palette.hover_bg;
                                move |s| s.bg(hover)
                            })
                            .on_click(|_, window, _| window.minimize_window())
                            .child(sidebar_icon(
                                SidebarIcon::WindowMinimize,
                                14.0,
                                palette.text_primary,
                            )),
                    )
                    .child(
                        div()
                            .id("titlebar-max-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover({
                                let hover = palette.hover_bg;
                                move |s| s.bg(hover)
                            })
                            .on_click(move |_, window, cx| {
                                window.zoom_window();
                                core_max.update(cx, |core, cx| {
                                    core.is_dashboard_maximized = window.is_maximized();
                                    core.save_dashboard_placement();
                                    cx.notify();
                                });
                            })
                            .child(sidebar_icon(
                                if is_maximized {
                                    SidebarIcon::WindowRestore
                                } else {
                                    SidebarIcon::WindowMaximize
                                },
                                14.0,
                                palette.text_primary,
                            )),
                    )
                    .child(
                        div()
                            .id("titlebar-close-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(30.0))
                            .h(px(26.0))
                            .rounded_sm()
                            .cursor_pointer()
                            .hover({
                                let danger = palette.danger;
                                move |s| s.bg(danger)
                            })
                            .on_click(move |_, window, cx| {
                                let close_to_tray = core_close.update(cx, |core, cx| {
                                    core.is_dashboard_maximized = window.is_maximized();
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
                            })
                            .child(sidebar_icon(
                                SidebarIcon::WindowClose,
                                14.0,
                                palette.text_primary,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn render_sidebar(
        &self,
        palette: &AppPalette,
        current_page: &DashboardPage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nav_items: &[(DashboardPage, SidebarIcon, &str, &str)] = &[
            (DashboardPage::Home, SidebarIcon::HomeShortcuts, "Home", "nav-home"),
            (
                DashboardPage::History(crate::history::MediaFilter::All),
                SidebarIcon::History,
                "History",
                "nav-history",
            ),
            (DashboardPage::Tools, SidebarIcon::Tools, "Tools", "nav-tools"),
            (DashboardPage::Hotkeys, SidebarIcon::Hotkeys, "Hotkeys", "nav-hotkeys"),
            (DashboardPage::Settings, SidebarIcon::Settings, "Settings", "nav-settings"),
        ];

        let mut top = div().flex().flex_col().gap(px(4.0)).child(
            div()
                .px(px(8.0))
                .pb(px(4.0))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_secondary)
                .child("WORKSPACE"),
        );

        for (page, icon, label, id_str) in nav_items {
            let active = matches_page(current_page, page);
            let target_page = page.clone();
            let core_nav = self.core.clone();
            let bg = if active {
                palette.accent
            } else {
                rgba_u8(0, 0, 0, 0)
            };
            let hover_bg = if active {
                palette.accent_hover()
            } else {
                palette.hover_bg
            };
            let fg = if active {
                rgb_u8(255, 255, 255)
            } else {
                palette.text_primary
            };
            top = top.child(
                div()
                    .id(*id_str)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded_md()
                    .bg(bg)
                    .text_size(px(13.0))
                    .text_color(fg)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, _, cx| {
                        core_nav.update(cx, |core, cx| {
                            core.dashboard_page = target_page.clone();
                            core.inline_edit = None;
                            cx.notify();
                        });
                    })
                    .child(sidebar_icon(*icon, 16.0, fg))
                    .child(*label),
            );
        }

        // Quick capture actions.
        let core_cap = self.core.clone();
        let core_full = self.core.clone();
        let core_vid = self.core.clone();
        let core_upload = self.core.clone();
        let core_folder = self.core.clone();
        let core_about = self.core.clone();
        let bottom = div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(palette.card_border)
            .child(
                div()
                    .px(px(4.0))
                    .pb(px(2.0))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_secondary)
                    .child("QUICK CAPTURE"),
            )
            .child(
                accent_button("nav-capture-region", "Capture Region", palette).on_click(
                    move |_, _, cx| {
                        core_cap.update(cx, |core, cx| {
                            core.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                styled_button("nav-capture-full", "Capture Fullscreen", palette).on_click(
                    move |_, _, cx| {
                        core_full.update(cx, |core, cx| {
                            core.capture_non_interactive("fullscreen", None, None);
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                styled_button("nav-record-video", "Record Video Region", palette).on_click(
                    move |_, _, cx| {
                        core_vid.update(cx, |core, cx| {
                            core.open_capture_overlay(CapturePurpose::PickVideoRegion);
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                styled_button("nav-upload-file", "Upload File...", palette).on_click(
                    move |_, _, cx| {
                        core_upload.update(cx, |core, cx| {
                            core.prompt_and_upload_file();
                            cx.notify();
                        });
                    },
                ),
            )
            .child(
                styled_button("nav-folder", "Screenshots Folder", palette).on_click(
                    move |_, _, cx| {
                        let dir = core_folder.read(cx).settings.output_directory.clone();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                    },
                ),
            )
            .child(
                styled_button("nav-about", "About RustyShare", palette).on_click(
                    move |_, _, cx| {
                        core_about.update(cx, |core, cx| {
                            core.show_about_dialog = true;
                            cx.notify();
                        });
                    },
                ),
            );

        div()
            .flex()
            .flex_col()
            .justify_between()
            .w(px(214.0))
            .h_full()
            .p(px(10.0))
            .bg(palette.sidebar_bg)
            .border_r_1()
            .border_color(palette.card_border)
            .child(div().flex().flex_col().gap(px(4.0)).child(top))
            .child(bottom)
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
        self.sync_inputs(cx);
        let (palette, page, is_maximized, preset_label, status_msg) = {
            let c = self.core.read(cx);
            (
                c.palette.clone(),
                c.dashboard_page.clone(),
                c.is_dashboard_maximized,
                c.settings.effective_preset().label(),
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

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette.window_bg)
            .text_color(palette.text_primary)
            .track_focus(&self.root_focus)
            .key_context("Dashboard")
            .on_key_down(cx.listener(Self::on_root_key_down))
            .child(self.render_titlebar(&palette, preset_label, is_maximized, window, cx))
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
