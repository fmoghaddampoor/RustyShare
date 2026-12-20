//! GPUI Home dashboard page: quick capture grid, hotkey shortcuts, and recent captures.

use crate::app::{DashboardPage, RustyShareCore};
use crate::config::HotkeyAction;
use crate::history::MediaFilter;
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::ui::dashboard::{card_section, page_header, DashboardView};
use crate::ui::icons::{sidebar_icon, SidebarIcon};
use crate::ui::theme::{rgba_u8, AppPalette};
use crate::ui::widgets::{body, muted, status_badge};
use gpui::{div, img, prelude::*, px, AnyElement, Context, ObjectFit, Stateful};

fn quick_tile(
    id: &'static str,
    icon: SidebarIcon,
    label: &'static str,
    palette: &AppPalette,
    on_click: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<gpui::Div> {
    let hover = palette.hover_bg;
    let bg = palette.control_bg();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(8.0))
        .min_w(px(168.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(palette.card_border)
        .cursor_pointer()
        .hover(move |s| s.bg(hover).border_color(palette.accent))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(sidebar_icon(icon, 15.0, palette.accent))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(palette.text_primary)
                .child(label),
        )
}

impl DashboardView {
    pub(crate) fn render_home_page(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let core_ref = self.core.read(cx);
        let tray_ok = core_ref.tray.is_some();
        let hk_ok = core_ref.hotkey_mgr.is_some();
        let ipc_running = core_ref.ipc_server.is_some();
        let ipc_enabled = core_ref.settings.mcp_ipc_enabled;
        let ipc_port = core_ref.settings.mcp_ipc_port;
        let history_count = core_ref.history.entries().len();
        let recent: Vec<crate::history::HistoryEntry> =
            core_ref.history.entries().iter().rev().take(6).cloned().collect();
        let update = core_ref.available_update.clone();
        let auto_capture = core_ref.auto_capture_region.is_some();
        let auto_count = core_ref.auto_capture_count;
        let delay = core_ref.capture_delay_secs;
        let recording = core_ref.recorder.is_recording();
        drop(core_ref);

        let tray_badge = if tray_ok {
            status_badge("Tray: Active", rgba_u8(48, 164, 108, 36), palette.success)
        } else {
            status_badge("Tray: Unavailable", rgba_u8(229, 72, 77, 36), palette.danger)
        };
        let hk_badge = if hk_ok {
            status_badge("Hotkeys: Registered", rgba_u8(48, 164, 108, 36), palette.success)
        } else {
            status_badge("Hotkeys: Failed", rgba_u8(245, 166, 35, 36), palette.warning)
        };
        let ipc_label = if !ipc_enabled {
            "IPC: Disabled".to_string()
        } else if ipc_running {
            format!("IPC: 127.0.0.1:{ipc_port}")
        } else {
            format!("IPC: Failed ({ipc_port})")
        };
        let ipc_badge = if ipc_running {
            status_badge(ipc_label, rgba_u8(47, 124, 246, 36), palette.accent)
        } else {
            status_badge(ipc_label, rgba_u8(245, 166, 35, 36), palette.warning)
        };

        // Quick capture tiles.
        let mut tiles = div().flex().flex_wrap().gap(px(8.0));
        macro_rules! tile {
            ($id:expr, $icon:expr, $label:expr, $core:ident => $body:expr) => {{
                let $core = self.core.clone();
                tiles = tiles.child(quick_tile($id, $icon, $label, palette, move |_, cx| {
                    $core.update(cx, |core, cx| {
                        #[allow(clippy::redundant_closure_call)]
                        ($body)(core);
                        cx.notify();
                    });
                }));
            }};
        }
        tile!("home-cap-region", SidebarIcon::CaptureRegion, "Capture Region", c => |core: &mut RustyShareCore| core.schedule_or_open_capture_overlay(CapturePurpose::SnapshotAnnotate));
        tile!("home-cap-full", SidebarIcon::CaptureFullscreen, "Capture Fullscreen", c => |core: &mut RustyShareCore| core.capture_non_interactive("fullscreen", None, None));
        tile!("home-cap-window", SidebarIcon::CaptureActiveWindow, "Active Window", c => |core: &mut RustyShareCore| core.capture_non_interactive("active_window", None, None));
        tile!("home-repeat", SidebarIcon::RepeatLastRegion, "Repeat Last Region", c => |core: &mut RustyShareCore| {
            if let Some(rect) = core.last_capture_region {
                core.capture_non_interactive("region", Some(rect), None);
            } else {
                core.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
            }
        });
        tile!("home-scroll", SidebarIcon::ScrollingCapture, "Scrolling Capture", c => |core: &mut RustyShareCore| core.schedule_or_open_capture_overlay(CapturePurpose::PickScrollingRegion));
        tile!("home-ruler", SidebarIcon::ScreenRuler, "Screen Ruler", c => |core: &mut RustyShareCore| core.open_capture_overlay(CapturePurpose::ScreenRuler));
        tile!("home-color", SidebarIcon::ColorPicker, "Color Picker", c => |core: &mut RustyShareCore| core.open_capture_overlay(CapturePurpose::ColorPicker));
        tile!("home-qr", SidebarIcon::ScanQr, "Scan QR Region", c => |core: &mut RustyShareCore| core.open_capture_overlay(CapturePurpose::ScanQrRegion));
        tile!("home-ocr", SidebarIcon::OcrRegion, "OCR Region", c => |core: &mut RustyShareCore| core.schedule_or_open_capture_overlay(CapturePurpose::OcrRegion));
        tile!("home-pin", SidebarIcon::Pin, "Pin Region", c => |core: &mut RustyShareCore| core.open_capture_overlay(CapturePurpose::PinRegion));
        tile!("home-rec-video", SidebarIcon::RecordVideoRegion, "Record Video Region", c => |core: &mut RustyShareCore| core.schedule_or_open_capture_overlay(CapturePurpose::PickVideoRegion));
        tile!("home-rec-full", SidebarIcon::RecordVideoScreen, "Record Fullscreen", c => |core: &mut RustyShareCore| {
            let rect = crate::capture::get_primary_monitor_rect();
            core.begin_video_recording(rect, None);
        });
        tile!("home-rec-gif", SidebarIcon::RecordGif, "Record GIF Region", c => |core: &mut RustyShareCore| core.schedule_or_open_capture_overlay(CapturePurpose::PickGifRegion));
        tile!("home-rec-audio", SidebarIcon::RecordAudio, "Record Audio", c => |core: &mut RustyShareCore| core.begin_audio_recording());
        tile!("home-stop-rec", SidebarIcon::StopRecording, "Stop Recording", c => |core: &mut RustyShareCore| core.stop_active_recording());
        tile!("home-editor", SidebarIcon::ImageEditor, "Open Last in Editor", c => |core: &mut RustyShareCore| {
            if let Some(latest) = core.history.latest_image().cloned() {
                core.open_image_file_in_editor(&latest.file_path);
            }
        });
        tile!("home-upload-clip", SidebarIcon::Folder, "Upload Clipboard", c => |core: &mut RustyShareCore| core.upload_clipboard_content());

        let mut capture_card = card_section(
            "Quick Actions",
            Some("One-click captures, recording, OCR, and upload tools.".into()),
            palette,
        )
        .child(tiles);
        if delay > 0 {
            capture_card = capture_card.child(muted(
                format!("Capture delay: {delay}s (configurable in Settings → General)"),
                palette,
            ));
        }
        if auto_capture {
            capture_card = capture_card.child(status_badge(
                format!("Auto Capture running · {auto_count} captured"),
                rgba_u8(48, 164, 108, 36),
                palette.success,
            ));
        }
        if recording {
            capture_card = capture_card.child(status_badge(
                "Recording in progress",
                rgba_u8(229, 72, 77, 36),
                palette.danger,
            ));
        }

        // Hotkey shortcuts list.
        let mut hk_list = div().flex().flex_col().gap(px(4.0));
        for action in HotkeyAction::all() {
            let binding = self.core.read(cx).settings.hotkeys.get(*action).display_string();
            let core_trigger = self.core.clone();
            let act = *action;
            hk_list = hk_list.child(
                div()
                    .id(gpui::SharedString::from(format!("home-hk-{act:?}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .cursor_pointer()
                    .hover({
                        let hover = palette.hover_bg;
                        move |s| s.bg(hover)
                    })
                    .on_click(move |_, _, cx| {
                        core_trigger.update(cx, |core, cx| {
                            core.trigger_hotkey_action(act);
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.text_primary)
                            .child(act.label()),
                    )
                    .child(status_badge(binding, palette.accent_soft(), palette.accent)),
            );
        }
        let hk_card = card_section(
            "Hotkey Shortcuts",
            Some("Click any shortcut to run it right now.".into()),
            palette,
        )
        .child(hk_list);

        // Recent captures.
        let mut recent_list = div().flex().flex_col().gap(px(6.0));
        if recent.is_empty() {
            recent_list = recent_list.child(muted("No captures yet. Press a capture shortcut to get started.", palette));
        }
        for entry in &recent {
            let thumb = self.entry_thumbnail(entry, cx);
            let id = entry.id.clone();
            let core_open = self.core.clone();
            let kind_label = entry.media_kind.label();
            let time_label = entry
                .created_at
                .with_timezone(&chrono::Local)
                .format("%m-%d %H:%M")
                .to_string();
            let mut row = div()
                .id(gpui::SharedString::from(format!("home-recent-{}", entry.id)))
                .flex()
                .items_center()
                .gap(px(8.0))
                .p(px(5.0))
                .rounded_md()
                .bg(palette.subtle_bg())
                .cursor_pointer()
                .hover({
                    let hover = palette.hover_bg;
                    move |s| s.bg(hover)
                })
                .on_click(move |_, _, cx| {
                    core_open.update(cx, |core, cx| {
                        core.open_viewer_for_id(&id);
                        cx.notify();
                    });
                });
            if let Some(render) = thumb {
                row = row.child(
                    div()
                        .w(px(64.0))
                        .h(px(40.0))
                        .rounded_sm()
                        .overflow_hidden()
                        .bg(palette.input_bg)
                        .border_1()
                        .border_color(palette.card_border)
                        .child(img(render).size_full().object_fit(ObjectFit::Cover)),
                );
            }
            recent_list = recent_list.child(row.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.text_primary)
                            .overflow_hidden()
                            .child(entry.file_name.clone()),
                    )
                    .child(muted(format!("{kind_label} · {time_label} · {}", entry.formatted_size()), palette)),
            ));
        }
        let recent_card = card_section(
            "Recent Captures",
            Some(format!("{history_count} items in history").into()),
            palette,
        )
        .child(recent_list);

        let columns = div()
            .flex()
            .gap(px(12.0))
            .items_start()
            .child(div().flex().flex_col().flex_1().min_w(px(0.0)).child(hk_card))
            .child(div().flex().flex_col().flex_1().min_w(px(0.0)).child(recent_card));

        let mut content = div()
            .id("home-scroll")
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(page_header(
                "Dashboard Home",
                "Capture, annotate, record, and share from one place.",
                palette,
                div().flex().items_center().gap(px(6.0)).child(tray_badge).child(hk_badge).child(ipc_badge),
            ));

        if let Some(info) = update {
            let core_dl = self.core.clone();
            let core_check = self.core.clone();
            content = content.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded_lg()
                    .bg(palette.accent_soft())
                    .border_1()
                    .border_color(palette.accent)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(body(
                                format!("Update available: v{} (current v{})", info.latest_version, info.current_version),
                                palette,
                            ))
                            .child(muted("Open Settings → Updates to download and install the new release.", palette)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                crate::ui::widgets::accent_button("home-update-btn", "Download Update", palette)
                                    .on_click(move |_, _, cx| {
                                        core_dl.update(cx, |core, cx| {
                                            core.download_update();
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                crate::ui::widgets::styled_button("home-recheck-btn", "Re-check", palette)
                                    .on_click(move |_, _, cx| {
                                        core_check.update(cx, |core, cx| {
                                            core.check_for_updates();
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            );
        }

        content = content
            .child(capture_card)
            .child(columns)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        crate::ui::widgets::styled_button("home-open-history", "Open History", palette).on_click({
                            let core_h = self.core.clone();
                            move |_, _, cx| {
                                core_h.update(cx, |core, cx| {
                                    core.dashboard_page = DashboardPage::History(MediaFilter::All);
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        crate::ui::widgets::styled_button("home-open-tools", "Open Tools", palette).on_click({
                            let core_t = self.core.clone();
                            move |_, _, cx| {
                                core_t.update(cx, |core, cx| {
                                    core.dashboard_page = DashboardPage::Tools;
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(
                        crate::ui::widgets::styled_button("home-open-settings", "Open Settings", palette).on_click({
                            let core_s = self.core.clone();
                            move |_, _, cx| {
                                core_s.update(cx, |core, cx| {
                                    core.dashboard_page = DashboardPage::Settings;
                                    cx.notify();
                                });
                            }
                        }),
                    ),
            );

        content.into_any_element()
    }
}
