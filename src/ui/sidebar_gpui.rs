//! ShareX-style left sidebar with capture, recording, upload, library, after-capture,
//! and configuration sections, ported one-to-one from the original desktop layout.

use crate::app::{DashboardPage, RustyShareCore, ToolsTab};
use crate::config::tr;
use crate::history::MediaFilter;
use crate::tray::TrayAction;
use crate::ui::capture_overlay_gpui::CapturePurpose;
use crate::ui::dashboard::DashboardView;
use crate::ui::icons::{sidebar_icon, SidebarIcon};
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::{help_tooltip, styled_checkbox};
use gpui::{div, prelude::*, px, Context, ElementId, FontWeight, SharedString, Stateful};

/// Runs a closure against the shared core entity and notifies observers.
fn with_core(
    core: &gpui::Entity<RustyShareCore>,
    cx: &mut gpui::App,
    f: impl FnOnce(&mut RustyShareCore),
) {
    core.update(cx, |core, cx| {
        f(core);
        cx.notify();
    });
}

fn section_label(title: impl Into<SharedString>, palette: &AppPalette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .h(px(13.0))
        .text_size(px(10.5))
        .text_color(palette.text_secondary)
        .child(title.into())
}

fn separator(palette: &AppPalette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .my(px(2.0))
        .h(px(6.0))
        .w_full()
        .child(div().w_full().h(px(1.0)).bg(palette.card_border))
}

/// Compact 22px-tall sidebar row with a 16px vector icon and 13px label.
fn sidebar_row(
    id: impl Into<ElementId>,
    icon: SidebarIcon,
    label: impl Into<SharedString>,
    active: bool,
    palette: &AppPalette,
) -> Stateful<gpui::Div> {
    let fg = if active {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_primary
    };
    let hover = palette.hover_bg;
    let border_hover = palette.card_border;
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .gap(px(8.0))
        .w_full()
        .h(px(22.0))
        .pl(px(8.0))
        .pr(px(4.0))
        .rounded_md()
        .bg(if active {
            palette.accent
        } else {
            rgba_u8(0, 0, 0, 0)
        })
        .border_1()
        .border_color(if active {
            palette.accent
        } else {
            rgba_u8(0, 0, 0, 0)
        })
        .text_size(px(13.0))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover).border_color(border_hover))
        .child(sidebar_icon(icon, 16.0, fg))
        .child(label.into())
}

impl DashboardView {
    pub(crate) fn render_sidebar(
        &mut self,
        palette: &AppPalette,
        current_page: &DashboardPage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let c = self.core.read(cx);
        let lang = c.settings.ui_language;
        let is_recording = c.recorder.is_recording();
        let has_last_region = c.last_capture_region.is_some();
        let capture_delay_secs = c.capture_delay_secs;
        let capture_own_window = c.settings.capture_rustyshare_window;
        let active_uploads = c.upload_queue.active_count();
        let after_capture = c.settings.after_capture.clone();
        let show_toast = c.settings.show_capture_toast;
        drop(c);

        let core = self.core.clone();
        let mut col = div()
            .id("sidebar-scroll")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .w(px(227.0))
            .h_full()
            .flex_none()
            .px(px(10.0))
            .pt(px(10.0))
            .pb(px(8.0))
            .bg(palette.sidebar_bg)
            .border_r_1()
            .border_color(palette.card_border)
            .overflow_y_scroll();

        // ---- CAPTURE ----
        col = col.child(section_label(tr(lang, "section.capture"), palette));

        let row = sidebar_row("sb-capture-region", SidebarIcon::CaptureRegion, tr(lang, "capture.region"), false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.schedule_or_open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                    });
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-capture-light", SidebarIcon::CaptureRegion, "Region (Light / Pin)", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.schedule_or_open_capture_overlay(CapturePurpose::SnapshotLight);
                    });
                }
            });
        col = col.child(row);

        if has_last_region {
            let row = sidebar_row("sb-repeat-region", SidebarIcon::RepeatLastRegion, "Repeat Last Region", false, palette)
                .on_click({
                    let core = core.clone();
                    move |_, _, cx| {
                        with_core(&core, cx, |core| {
                            if let Some(rect) = core.last_capture_region {
                                core.capture_non_interactive("region", Some(rect), None);
                            } else {
                                core.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                            }
                        });
                    }
                });
            col = col.child(row);
        }

        let row = sidebar_row("sb-capture-full", SidebarIcon::CaptureFullscreen, "Capture Fullscreen", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| core.capture_non_interactive("fullscreen", None, None));
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-capture-window", SidebarIcon::CaptureActiveWindow, "Capture Active Window", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| core.capture_non_interactive("active_window", None, None));
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-scrolling", SidebarIcon::ScrollingCapture, "Scrolling Capture", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.schedule_or_open_capture_overlay(CapturePurpose::PickScrollingRegion);
                    });
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-ruler", SidebarIcon::ScreenRuler, "Screen Ruler", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| core.open_capture_overlay(CapturePurpose::ScreenRuler));
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-scan-qr", SidebarIcon::ScanQr, "Scan QR Code", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| core.open_capture_overlay(CapturePurpose::ScanQrRegion));
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-ocr-region", SidebarIcon::OcrRegion, "OCR Text (Region)", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.schedule_or_open_capture_overlay(CapturePurpose::OcrRegion);
                    });
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-color-picker", SidebarIcon::ColorPicker, "Screen Color Picker", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| core.open_capture_overlay(CapturePurpose::ColorPicker));
                }
            });
        col = col.child(row);

        // ---- Delay pills ----
        let mut delay_row = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .h(px(24.0))
            .pl(px(8.0))
            .mt(px(6.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(palette.text_secondary)
                    .child("Delay:"),
            );
        for d in [0u64, 3, 5] {
            let active = capture_delay_secs == d;
            let core_d = core.clone();
            delay_row = delay_row.child(
                div()
                    .id(SharedString::from(format!("sb-delay-{d}")))
                    .tooltip(help_tooltip(palette, "sb-delay-"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(px(32.0))
                    .h(px(22.0))
                    .px(px(6.0))
                    .rounded_md()
                    .bg(if active { palette.accent } else { palette.card_bg })
                    .border_1()
                    .border_color(if active { palette.accent } else { palette.card_border })
                    .text_size(px(11.5))
                    .text_color(if active { rgb_u8(255, 255, 255) } else { palette.text_primary })
                    .cursor_pointer()
                    .hover({
                        let hover = palette.hover_bg;
                        move |s| s.bg(hover)
                    })
                    .on_click(move |_, _, cx| {
                        with_core(&core_d, cx, |core| {
                            core.capture_delay_secs = d;
                            core.persist_settings();
                        });
                    })
                    .child(format!("{d}s")),
            );
        }
        col = col.child(delay_row);

        let core_check = core.clone();
        col = col.child(
            div().pl(px(6.0)).mt(px(4.0)).child(
                styled_checkbox(
                    "sb-capture-own-window",
                    capture_own_window,
                    "Capture RustyShare UI",
                    palette,
                )
                .on_click(move |_, _, cx| {
                    with_core(&core_check, cx, |core| {
                        core.settings.capture_rustyshare_window = !core.settings.capture_rustyshare_window;
                        core.persist_settings();
                    });
                }),
            ),
        );

        // ---- RECORDING ----
        col = col.child(section_label("RECORDING", palette).mt(px(2.0)));
        if !is_recording {
            let row = sidebar_row("sb-rec-video-region", SidebarIcon::RecordVideoRegion, "Record Video (Region)", false, palette)
                .on_click({
                    let core = core.clone();
                    move |_, _, cx| {
                        with_core(&core, cx, |core| {
                            core.open_capture_overlay(CapturePurpose::PickVideoRegion);
                        });
                    }
                });
            col = col.child(row);

            let row = sidebar_row("sb-rec-video-screen", SidebarIcon::RecordVideoScreen, "Record Video (Screen)", false, palette)
                .on_click({
                    let core = core.clone();
                    move |_, _, cx| {
                        with_core(&core, cx, |core| {
                            let rect = crate::capture::get_primary_monitor_rect();
                            core.begin_video_recording(rect, None);
                        });
                    }
                });
            col = col.child(row);

            let row = sidebar_row("sb-rec-gif", SidebarIcon::RecordGif, "Record GIF (Region)", false, palette)
                .on_click({
                    let core = core.clone();
                    move |_, _, cx| {
                        with_core(&core, cx, |core| {
                            core.open_capture_overlay(CapturePurpose::PickGifRegion);
                        });
                    }
                });
            col = col.child(row);

            let row = sidebar_row("sb-rec-audio", SidebarIcon::RecordAudio, "Record Audio Only", false, palette)
                .on_click({
                    let core = core.clone();
                    move |_, _, cx| {
                        with_core(&core, cx, |core| core.begin_audio_recording());
                    }
                });
            col = col.child(row);
        } else {
            let core_stop = core.clone();
            col = col.child(
                div()
                    .id("sb-stop-recording")
                    .tooltip(help_tooltip(palette, "sb-stop-recording"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(30.0))
                    .mt(px(2.0))
                    .rounded_md()
                    .bg(palette.danger)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb_u8(255, 255, 255))
                    .cursor_pointer()
                    .hover({
                        let hover = crate::ui::theme::rgb_u8(200, 50, 55);
                        move |s| s.bg(hover)
                    })
                    .on_click(move |_, _, cx| {
                        with_core(&core_stop, cx, |core| core.stop_active_recording());
                    })
                    .child("Stop Recording"),
            );
        }

        // ---- UPLOAD ----
        col = col.child(separator(palette));
        col = col.child(section_label(tr(lang, "section.upload"), palette));

        let row = sidebar_row("sb-upload-file", SidebarIcon::Folder, tr(lang, "upload.file"), false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| with_core(&core, cx, |core| core.prompt_and_upload_file())
            });
        col = col.child(row);

        let row = sidebar_row("sb-upload-folder", SidebarIcon::Folder, "Upload Folder…", false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| with_core(&core, cx, |core| core.prompt_and_upload_folder())
            });
        col = col.child(row);

        let row = sidebar_row("sb-upload-clipboard", SidebarIcon::ImageEditor, tr(lang, "upload.clipboard"), false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| with_core(&core, cx, |core| core.upload_clipboard_content())
            });
        col = col.child(row);

        let row = sidebar_row("sb-upload-text", SidebarIcon::OcrRegion, tr(lang, "upload.text"), false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.upload_text_modal = Some(String::new());
                        core.begin_edit(
                            "modal.upload_text",
                            "",
                            "Paste or type the text to upload...",
                            false,
                        );
                    });
                }
            });
        col = col.child(row);

        let row = sidebar_row("sb-upload-url", SidebarIcon::CaptureRegion, tr(lang, "upload.url"), false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.upload_url_modal = Some(String::new());
                        core.begin_edit(
                            "modal.upload_url",
                            "",
                            "Paste an image or file URL to download and upload...",
                            false,
                        );
                    });
                }
            });
        col = col.child(row);

        let queue_label = if active_uploads > 0 {
            format!("{} ({active_uploads})", tr(lang, "upload.queue"))
        } else {
            tr(lang, "upload.queue").to_string()
        };
        let row = sidebar_row("sb-upload-queue", SidebarIcon::History, queue_label, false, palette)
            .on_click({
                let core = core.clone();
                move |_, _, cx| {
                    with_core(&core, cx, |core| {
                        core.tools_tab = ToolsTab::UploadQueue;
                        core.dashboard_page = DashboardPage::Tools;
                    });
                }
            });
        col = col.child(row);

        // ---- LIBRARY ----
        col = col.child(separator(palette));
        col = col.child(section_label(tr(lang, "section.library"), palette));

        let nav_items: &[(DashboardPage, SidebarIcon, &str, &str)] = &[
            (DashboardPage::Home, SidebarIcon::HomeShortcuts, "Shortcuts (Home)", "sb-nav-home"),
            (DashboardPage::History(MediaFilter::All), SidebarIcon::History, "History", "sb-nav-history"),
            (DashboardPage::History(MediaFilter::Images), SidebarIcon::ImageHistory, "Image history", "sb-nav-images"),
            (DashboardPage::History(MediaFilter::Gifs), SidebarIcon::GifHistory, "GIF history", "sb-nav-gifs"),
            (DashboardPage::History(MediaFilter::Videos), SidebarIcon::VideoHistory, "Video history", "sb-nav-videos"),
            (DashboardPage::History(MediaFilter::Audio), SidebarIcon::AudioHistory, "Audio history", "sb-nav-audio"),
        ];
        for (page, icon, label, id_str) in nav_items {
            let active = match (current_page, page) {
                (DashboardPage::History(cur), DashboardPage::History(target)) => cur == target,
                (a, b) => a == b,
            };
            let target_page = page.clone();
            let core_nav = core.clone();
            col = col.child(
                sidebar_row(*id_str, *icon, *label, active, palette).on_click(move |_, _, cx| {
                    with_core(&core_nav, cx, |core| {
                        core.dashboard_page = target_page.clone();
                        core.inline_edit = None;
                    });
                }),
            );
        }

        let editor_active = matches!(current_page, DashboardPage::Editor);
        let core_editor = core.clone();
        col = col.child(
            sidebar_row("sb-nav-editor", SidebarIcon::ImageEditor, "Image Editor...", editor_active, palette)
                .on_click(move |_, _, cx| {
                    with_core(&core_editor, cx, |core| {
                        if core.editor.is_some() {
                            core.dashboard_page = DashboardPage::Editor;
                        } else if let Some(latest) = core.history.latest_image().cloned() {
                            core.open_image_file_in_editor(&latest.file_path);
                        } else {
                            core.open_capture_overlay(CapturePurpose::SnapshotAnnotate);
                        }
                    });
                }),
        );

        let tools_active = matches!(current_page, DashboardPage::Tools);
        let core_tools = core.clone();
        col = col.child(
            sidebar_row("sb-nav-tools", SidebarIcon::Tools, tr(lang, "nav.tools"), tools_active, palette)
                .on_click(move |_, _, cx| {
                    with_core(&core_tools, cx, |core| {
                        core.dashboard_page = DashboardPage::Tools;
                        core.inline_edit = None;
                    });
                }),
        );

        // ---- AFTER CAPTURE ----
        col = col.child(separator(palette));
        col = col.child(section_label(tr(lang, "section.after_capture"), palette));

        let mut checks = div().flex().flex_col().gap(px(2.0)).pl(px(6.0));
        let check_rows: [(&'static str, bool, &'static str, u8); 4] = [
            (
                "sb-after-copy",
                after_capture.copy_image_to_clipboard,
                "Copy image to clipboard",
                0,
            ),
            (
                "sb-after-save",
                after_capture.save_image_to_file,
                "Save image to file",
                1,
            ),
            (
                "sb-after-editor",
                after_capture.open_in_editor,
                "Open in image editor",
                2,
            ),
            (
                "sb-after-toast",
                show_toast,
                "Show capture notification",
                3,
            ),
        ];
        for (id, checked, label, which) in check_rows {
            let core_chk = core.clone();
            checks = checks.child(
                styled_checkbox(id, checked, label, palette).on_click(move |_, _, cx| {
                    with_core(&core_chk, cx, |core| {
                        match which {
                            0 => {
                                core.settings.after_capture.copy_image_to_clipboard =
                                    !core.settings.after_capture.copy_image_to_clipboard
                            }
                            1 => {
                                core.settings.after_capture.save_image_to_file =
                                    !core.settings.after_capture.save_image_to_file
                            }
                            2 => {
                                core.settings.after_capture.open_in_editor =
                                    !core.settings.after_capture.open_in_editor
                            }
                            _ => core.settings.show_capture_toast = !core.settings.show_capture_toast,
                        }
                        core.persist_settings();
                    });
                }),
            );
        }
        col = col.child(checks);

        // ---- CONFIG ----
        col = col.child(separator(palette));
        col = col.child(section_label(tr(lang, "section.config"), palette));

        let settings_active = matches!(current_page, DashboardPage::Settings);
        let core_settings = core.clone();
        col = col.child(
            sidebar_row("sb-nav-settings", SidebarIcon::Settings, tr(lang, "nav.settings"), settings_active, palette)
                .on_click(move |_, _, cx| {
                    with_core(&core_settings, cx, |core| {
                        core.dashboard_page = DashboardPage::Settings;
                        core.inline_edit = None;
                    });
                }),
        );

        let hotkeys_active = matches!(current_page, DashboardPage::Hotkeys);
        let core_hotkeys = core.clone();
        col = col.child(
            sidebar_row("sb-nav-hotkeys", SidebarIcon::Hotkeys, "Hotkey settings...", hotkeys_active, palette)
                .on_click(move |_, _, cx| {
                    with_core(&core_hotkeys, cx, |core| {
                        core.dashboard_page = DashboardPage::Hotkeys;
                        core.inline_edit = None;
                    });
                }),
        );

        let core_folder = core.clone();
        col = col.child(
            sidebar_row("sb-open-folder", SidebarIcon::Folder, "Screenshots folder...", false, palette)
                .on_click(move |_, _, cx| {
                    with_core(&core_folder, cx, |core| {
                        core.run_tray_action(TrayAction::OpenScreenshotsFolder);
                    });
                }),
        );

        col.into_any_element()
    }
}
