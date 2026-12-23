//! GPUI Settings page with six tabs: General, Image & GIF, Video & Audio, Uploaders, MCP/IPC, Updates.

use crate::app::{RustyShareCore, SettingsTab};
use crate::config::{
    AppSettings, AudioOnlyFormat, FfmpegVideoCodec, ImageFormatSetting, ScrollMethodSetting,
    TrayClickAction, UrlCopyFormat, VideoCodec, VideoContainer, WebcamCorner,
};
use crate::tools::{ImageEffectLayer, WatermarkCorner};
use crate::ui::dashboard::{card_section, page_header, setting_row, DashboardView};
use crate::ui::theme::{rgba_u8, AppPalette};
use crate::ui::theme_picker::render_theme_gallery;
use crate::ui::widgets::{
    accent_button, body, chip_button, cycle_select, muted, setting_stepper, setting_tooltip,
    slider_bar, status_badge, styled_button, tab_button, toggle_switch, toggle_tooltip,
};
use crate::uploader::{UploaderProvider, UrlShortenerProvider, WatchFolderRule};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, SharedString};

fn toggle_row(
    core: &Entity<RustyShareCore>,
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    checked: bool,
    palette: &AppPalette,
    mutate: impl Fn(&mut RustyShareCore) + 'static,
) -> AnyElement {
    let core_t = core.clone();
    setting_row(
        label,
        hint,
        palette,
        toggle_switch(id, checked, palette).tooltip(toggle_tooltip(palette, checked, label, hint)).on_click(move |_, _, cx| {
            core_t.update(cx, |core, cx| {
                mutate(core);
                core.persist_settings();
                cx.notify();
            });
        }),
    )
    .into_any_element()
}

pub(crate) fn stepper_row(
    core: &Entity<RustyShareCore>,
    id_prefix: &'static str,
    label: &'static str,
    hint: &'static str,
    value: String,
    palette: &AppPalette,
    dec: impl Fn(&mut RustyShareCore) + 'static,
    inc: impl Fn(&mut RustyShareCore) + 'static,
) -> AnyElement {
    let core_d = core.clone();
    let core_i = core.clone();
    setting_row(
        label,
        hint,
        palette,
        setting_stepper(
            id_prefix,
            value,
            label,
            hint,
            palette,
            move |_, cx| {
                core_d.update(cx, |core, cx| {
                    dec(core);
                    core.persist_settings();
                    cx.notify();
                });
            },
            move |_, cx| {
                core_i.update(cx, |core, cx| {
                    inc(core);
                    core.persist_settings();
                    cx.notify();
                });
            },
        ),
    )
    .into_any_element()
}

fn cycle_row(
    core: &Entity<RustyShareCore>,
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    value: impl Into<SharedString>,
    palette: &AppPalette,
    on_cycle: impl Fn(&mut RustyShareCore) + 'static,
) -> AnyElement {
    let core_c = core.clone();
    setting_row(
        label,
        hint,
        palette,
        cycle_select(id, value, palette).tooltip(setting_tooltip(palette, format!("Switch to the next option: {label}"), hint)).on_click(move |_, _, cx| {
            core_c.update(cx, |core, cx| {
                on_cycle(core);
                core.persist_settings();
                cx.notify();
            });
        }),
    )
    .into_any_element()
}

fn next_in<T: Copy + PartialEq>(all: &[T], current: T) -> T {
    let idx = all.iter().position(|x| *x == current).unwrap_or(0);
    all[(idx + 1) % all.len()]
}

impl DashboardView {
    #[allow(clippy::too_many_arguments)]
    fn text_row(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        hint: &'static str,
        edit_key: &str,
        value: &str,
        placeholder: &str,
        password: bool,
        palette: &AppPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = self.editable_field(id, edit_key, value, value, placeholder, password, palette, cx);
        setting_row(label, hint, palette, div().w(px(300.0)).child(field)).into_any_element()
    }

    pub(crate) fn render_settings_page(
        &mut self,
        palette: &AppPalette,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (tab, preset, settings_snapshot) = {
            let c = self.core.read(cx);
            (c.settings_tab, c.settings.active_theme_preset(), c.settings.clone())
        };
        let s = &settings_snapshot;
        let core = self.core.clone();
        let delay_secs = self.core.read(cx).capture_delay_secs;

        // ---- Tab bar ----
        let mut tab_bar = div().flex().items_center().flex_wrap().gap(px(5.0));
        for t in SettingsTab::all() {
            let core_t = self.core.clone();
            let target = *t;
            tab_bar = tab_bar.child(
                tab_button(
                    SharedString::from(format!("settings-tab-{:?}", target)),
                    target.label(),
                    tab == target,
                    palette,
                )
                .on_click(move |_, _, cx| {
                    core_t.update(cx, |core, cx| {
                        core.settings_tab = target;
                        core.inline_edit = None;
                        cx.notify();
                    });
                }),
            );
        }

        let mut page_body = div().flex().flex_col().gap(px(10.0));

        match tab {
            SettingsTab::General => {
                // Theme gallery.
                let core_theme = self.core.clone();
                let gallery = render_theme_gallery(palette, preset, 1000.0, move |p| {
                    let c = core_theme.clone();
                    Box::new(move |_, cx| {
                        c.update(cx, |core, cx| {
                            core.set_theme_preset(p);
                            cx.notify();
                        });
                    })
                });
                page_body = page_body.child(
                    card_section(
                        "Theme Gallery",
                        Some("Pick one of eight carefully tuned color themes. The choice applies to every RustyShare window instantly.".into()),
                        palette,
                    )
                    .child(gallery)
                    .child(toggle_row(
                        &core,
                        "set-custom-theme",
                        "Enable custom theme color overrides",
                        "Override individual colors from custom_theme in settings.json",
                        s.custom_theme.enabled,
                        palette,
                        |core| core.settings.custom_theme.enabled = !core.settings.custom_theme.enabled,
                    )),
                );

                // Output & filenames.
                page_body = page_body.child(
                    card_section(
                        "Output & Filenames",
                        Some("Where captures are stored and how they are named.".into()),
                        palette,
                    )
                    .child(self.text_row(
                        "set-output-dir",
                        "Output directory",
                        "Base folder for screenshots and recordings",
                        "output_directory",
                        &s.output_directory.to_string_lossy(),
                        "C:\\Users\\...\\RustyShare\\Screenshots",
                        false,
                        palette,
                        cx,
                    ))
                    .child(
                        setting_row(
                            "Browse output folder",
                            "Pick a different folder with the system dialog",
                            palette,
                            styled_button("set-output-browse", "Browse...", palette).on_click({
                                let core_b = self.core.clone();
                                move |_, _, cx| {
                                    let core_b = core_b.clone();
                                    let dialog = rfd::FileDialog::new();
                                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_folder(), move |dir, cx| {
                                        core_b.update(cx, |core, cx| {
                                            core.settings.output_directory = dir;
                                            core.persist_settings();
                                            cx.notify();
                                        });
                                    });
                                }
                            }),
                        ),
                    )
                    .child(self.text_row(
                        "set-subfolder",
                        "Subfolder template",
                        "Date tokens create dated subfolders (empty = none)",
                        "subfolder_template",
                        &s.subfolder_template,
                        "%Y-%m-%d",
                        false,
                        palette,
                        cx,
                    ))
                    .child(self.text_row(
                        "set-filename",
                        "Filename template",
                        "Tokens: %t title, %pn process, %i counter, %ra/%rn/%ul random, %width/%height",
                        "filename_template",
                        &s.filename_template,
                        "RustyShare_%Y-%m-%d_%H-%M-%S",
                        false,
                        palette,
                        cx,
                    ))
                    .child(stepper_row(
                        &core,
                        "set-counter",
                        "Filename counter (%i)",
                        "Incremented for every saved capture",
                        s.filename_counter.to_string(),
                        palette,
                        |core| core.settings.filename_counter = core.settings.filename_counter.saturating_sub(1).max(1),
                        |core| core.settings.filename_counter += 1,
                    )),
                );

                // Capture behaviour.
                page_body = page_body.child(
                    card_section(
                        "Capture Behaviour",
                        Some("Hotkey timing, monitors, window handling, and notifications.".into()),
                        palette,
                    )
                    .child(stepper_row(
                        &core,
                        "set-delay",
                        "Capture delay",
                        "Seconds to wait before opening the region overlay",
                        format!("{}s", delay_secs),
                        palette,
                        |core| core.capture_delay_secs = core.capture_delay_secs.saturating_sub(1),
                        |core| core.capture_delay_secs = (core.capture_delay_secs + 1).min(30),
                    ))
                    .child(cycle_row(
                        &core,
                        "set-monitor",
                        "Target monitor",
                        "Monitor used by the Capture Monitor hotkey",
                        format!("Monitor {}", s.capture_monitor_index),
                        palette,
                        |core| {
                            let count = crate::capture::enumerate_monitors().len().max(1);
                            core.settings.capture_monitor_index = (core.settings.capture_monitor_index + 1) % count;
                        },
                    ))
                    .child(toggle_row(&core, "set-always-top", "Always on top", "Keep the dashboard above other windows", s.always_on_top, palette, |core| {
                        core.settings.always_on_top = !core.settings.always_on_top;
                        if let Some(hwnd) = core.dashboard_hwnd {
                            let _ = core.winop_tx.send(crate::app::WinOp::SetAlwaysOnTop { hwnd, on_top: core.settings.always_on_top });
                        }
                    }))
                    .child(toggle_row(&core, "set-startup", "Start with Windows", "Launch RustyShare when you sign in", s.start_with_windows, palette, |core| {
                        let next = !core.settings.start_with_windows;
                        match crate::ui::win32_window::set_start_with_windows(next) {
                            Ok(()) => core.settings.start_with_windows = next,
                            Err(err) => core.set_status(format!("Startup setting failed: {err}")),
                        }
                    }))
                    .child(toggle_row(&core, "set-start-min", "Start minimized to tray", "Open without showing the dashboard window", s.start_minimized_to_tray, palette, |core| core.settings.start_minimized_to_tray = !core.settings.start_minimized_to_tray))
                    .child(toggle_row(&core, "set-close-tray", "Close button hides to tray", "Keep tray, hotkeys, and MCP IPC running", s.close_to_tray, palette, |core| core.settings.close_to_tray = !core.settings.close_to_tray))
                    .child(toggle_row(&core, "set-capture-self", "Capture RustyShare window", "Keep the dashboard visible inside captures", s.capture_rustyshare_window, palette, |core| core.settings.capture_rustyshare_window = !core.settings.capture_rustyshare_window))
                    .child(toggle_row(&core, "set-dxgi", "Use DXGI capture", "Hardware desktop duplication with GDI fallback", s.use_dxgi_capture, palette, |core| core.settings.use_dxgi_capture = !core.settings.use_dxgi_capture))
                    .child(toggle_row(&core, "set-cursor", "Include mouse cursor", "Draw the cursor into screenshots", s.capture_cursor_in_screenshots, palette, |core| core.settings.capture_cursor_in_screenshots = !core.settings.capture_cursor_in_screenshots))
                    .child(toggle_row(&core, "set-sound", "Play capture sounds", "Shutter, upload-done, and error sounds", s.play_capture_sound, palette, |core| core.settings.play_capture_sound = !core.settings.play_capture_sound))
                    .child(toggle_row(&core, "set-toast", "Show capture toast", "Bottom-right notification after each capture", s.show_capture_toast, palette, |core| core.settings.show_capture_toast = !core.settings.show_capture_toast))
                    .child(toggle_row(&core, "set-show-main", "Show dashboard after capture", "Open History after a capture instead of staying in tray", s.show_main_window_after_capture, palette, |core| core.settings.show_main_window_after_capture = !core.settings.show_main_window_after_capture))
                    .child(toggle_row(&core, "set-confirm-upload", "Confirm before upload", "Ask before queueing uploads to a remote provider", s.confirm_before_upload, palette, |core| core.settings.confirm_before_upload = !core.settings.confirm_before_upload))
                    .child(toggle_row(&core, "set-check-updates", "Check for updates on startup", "Query GitHub releases once at launch", s.check_updates_on_startup, palette, |core| core.settings.check_updates_on_startup = !core.settings.check_updates_on_startup))
                    .child(toggle_row(&core, "set-context-menu", "Explorer right-click menu", "Add Upload with RustyShare to the Windows shell menu", s.explorer_context_menu, palette, |core| {
                        let next = !core.settings.explorer_context_menu;
                        match crate::ui::win32_window::set_explorer_context_menu(next) {
                            Ok(()) => core.settings.explorer_context_menu = next,
                            Err(err) => core.set_status(format!("Context menu change failed: {err}")),
                        }
                    }))
                    .child(toggle_row(&core, "set-sendto", "Send To menu shortcut", "Add RustyShare to the Explorer Send To menu", s.send_to_menu_enabled, palette, |core| {
                        let next = !core.settings.send_to_menu_enabled;
                        match crate::ui::win32_window::set_sendto_menu(next) {
                            Ok(()) => core.settings.send_to_menu_enabled = next,
                            Err(err) => core.set_status(format!("Send To change failed: {err}")),
                        }
                    })),
                );

                // Tray clicks.
                page_body = page_body.child(
                    card_section("Tray Mouse Actions", Some("Choose what each mouse action on the tray icon does.".into()), palette)
                        .child(cycle_row(&core, "set-tray-left", "Left click", "Action for a single left click on the tray icon", s.tray_left_click.label(), palette, |core| {
                            core.settings.tray_left_click = next_in(TrayClickAction::all(), core.settings.tray_left_click);
                        }))
                        .child(cycle_row(&core, "set-tray-middle", "Middle click", "Action for a middle click on the tray icon", s.tray_middle_click.label(), palette, |core| {
                            core.settings.tray_middle_click = next_in(TrayClickAction::all(), core.settings.tray_middle_click);
                        }))
                        .child(cycle_row(&core, "set-tray-double", "Double click", "Action for a double click on the tray icon", s.tray_double_click.label(), palette, |core| {
                            core.settings.tray_double_click = next_in(TrayClickAction::all(), core.settings.tray_double_click);
                        })),
                );

                // After-capture tasks.
                let ac = &s.after_capture;
                page_body = page_body.child(
                    card_section("After Capture Tasks", Some("Actions executed automatically after every snapshot.".into()), palette)
                        .child(toggle_row(&core, "ac-copy-img", "Copy image to clipboard", "Place the captured image on the clipboard", ac.copy_image_to_clipboard, palette, |core| core.settings.after_capture.copy_image_to_clipboard = !core.settings.after_capture.copy_image_to_clipboard))
                        .child(toggle_row(&core, "ac-save", "Save image to file", "Write the image to the output folder and history", ac.save_image_to_file, palette, |core| core.settings.after_capture.save_image_to_file = !core.settings.after_capture.save_image_to_file))
                        .child(toggle_row(&core, "ac-editor", "Open in editor", "Open the annotation editor after capture", ac.open_in_editor, palette, |core| core.settings.after_capture.open_in_editor = !core.settings.after_capture.open_in_editor))
                        .child(toggle_row(&core, "ac-photo", "Open in photo editor", "Open the Tools photo editor after capture", ac.open_in_photo_editor, palette, |core| core.settings.after_capture.open_in_photo_editor = !core.settings.after_capture.open_in_photo_editor))
                        .child(toggle_row(&core, "ac-copy-file", "Copy file to clipboard", "Copy the saved file (paste into Explorer)", ac.copy_file_to_clipboard, palette, |core| core.settings.after_capture.copy_file_to_clipboard = !core.settings.after_capture.copy_file_to_clipboard))
                        .child(toggle_row(&core, "ac-copy-path", "Copy file path", "Copy the saved file path as text", ac.copy_file_path_to_clipboard, palette, |core| core.settings.after_capture.copy_file_path_to_clipboard = !core.settings.after_capture.copy_file_path_to_clipboard))
                        .child(toggle_row(&core, "ac-copy-folder", "Copy folder path", "Copy the output folder path as text", ac.copy_folder_path_to_clipboard, palette, |core| core.settings.after_capture.copy_folder_path_to_clipboard = !core.settings.after_capture.copy_folder_path_to_clipboard))
                        .child(toggle_row(&core, "ac-reveal", "Reveal in Explorer", "Select the saved file in File Explorer", ac.reveal_in_explorer, palette, |core| core.settings.after_capture.reveal_in_explorer = !core.settings.after_capture.reveal_in_explorer))
                        .child(toggle_row(&core, "ac-pin", "Pin to screen", "Show the capture as an always-on-top window", ac.pin_to_screen, palette, |core| core.settings.after_capture.pin_to_screen = !core.settings.after_capture.pin_to_screen))
                        .child(toggle_row(&core, "ac-qr", "Scan QR code", "Decode QR codes in Tools after capture", ac.scan_qr, palette, |core| core.settings.after_capture.scan_qr = !core.settings.after_capture.scan_qr))
                        .child(toggle_row(&core, "ac-upload", "Auto upload", "Send captures to the configured uploader", ac.auto_upload, palette, |core| core.settings.after_capture.auto_upload = !core.settings.after_capture.auto_upload))
                        .child(toggle_row(&core, "ac-copy-url", "Copy uploaded URL", "Copy the link after a successful upload", ac.auto_copy_uploaded_url, palette, |core| core.settings.after_capture.auto_copy_uploaded_url = !core.settings.after_capture.auto_copy_uploaded_url))
                        .child(toggle_row(&core, "ac-menu", "Show action menu", "Open the after-capture quick action dialog", ac.show_action_menu, palette, |core| core.settings.after_capture.show_action_menu = !core.settings.after_capture.show_action_menu))
                        .child(toggle_row(&core, "ac-ocr", "Run OCR", "Extract text from every capture automatically", ac.perform_ocr, palette, |core| core.settings.after_capture.perform_ocr = !core.settings.after_capture.perform_ocr))
                        .child(toggle_row(&core, "ac-print", "Print image", "Send the capture to the default printer", ac.print_image, palette, |core| core.settings.after_capture.print_image = !core.settings.after_capture.print_image))
                        .child(toggle_row(&core, "ac-thumb", "Save thumbnail", "Write a _thumb.png next to the capture", ac.save_thumbnail, palette, |core| core.settings.after_capture.save_thumbnail = !core.settings.after_capture.save_thumbnail))
                        .child(toggle_row(&core, "ac-watermark", "Apply text watermark", "Stamp text onto every capture", ac.apply_watermark, palette, |core| core.settings.after_capture.apply_watermark = !core.settings.after_capture.apply_watermark))
                        .child(self.text_row("ac-watermark-text", "Watermark text", "Text drawn in the bottom-right corner", "after_capture.watermark_text", &ac.watermark_text, "RustyShare", false, palette, cx))
                        .child(self.text_row("ac-cli", "External CLI command", "Run a command after saving ({file} is replaced with the path)", "after_capture.global_external_cli", &ac.global_external_cli, "notepad.exe \"{file}\"", false, palette, cx)),
                );

                // After upload tasks.
                let au = &s.after_upload;
                page_body = page_body.child(
                    card_section("After Upload Tasks", Some("What happens once an upload completes.".into()), palette)
                        .child(toggle_row(&core, "au-result", "Show upload result dialog", "Display the link with copy/open buttons", au.show_result, palette, |core| core.settings.after_upload.show_result = !core.settings.after_upload.show_result))
                        .child(cycle_row(&core, "au-format", "Copied URL format", "How links are copied to the clipboard", au.copy_url_format.label(), palette, |core| {
                            core.settings.after_upload.copy_url_format = next_in(UrlCopyFormat::all(), core.settings.after_upload.copy_url_format);
                        }))
                        .child(toggle_row(&core, "au-open", "Open URL in browser", "Launch the uploaded link automatically", au.open_url_in_browser, palette, |core| core.settings.after_upload.open_url_in_browser = !core.settings.after_upload.open_url_in_browser))
                        .child(toggle_row(&core, "au-qr", "Show QR code", "Open the QR tool with the uploaded URL", au.show_qr_after_upload, palette, |core| core.settings.after_upload.show_qr_after_upload = !core.settings.after_upload.show_qr_after_upload))
                        .child(toggle_row(&core, "au-delete", "Delete local file", "Remove the local capture after a successful upload", au.delete_local_after_upload, palette, |core| core.settings.after_upload.delete_local_after_upload = !core.settings.after_upload.delete_local_after_upload)),
                );

                // OCR.
                page_body = page_body.child(
                    card_section("OCR", Some("Windows OCR language and behaviour.".into()), palette)
                        .child(self.text_row("set-ocr-lang", "OCR language tag", "Leave empty for the system default (e.g. en-US)", "ocr_language", s.ocr_language.as_deref().unwrap_or(""), "System default", false, palette, cx))
                        .child(toggle_row(&core, "set-ocr-copy", "Copy OCR text automatically", "Copy extracted text to the clipboard", s.ocr_auto_copy, palette, |core| core.settings.ocr_auto_copy = !core.settings.ocr_auto_copy))
                        .child(self.text_row("set-ocr-url", "OCR service URL", "Optional external OCR endpoint shown in the OCR dialog", "ocr_service_url", &s.ocr_service_url, "https://...", false, palette, cx)),
                );
            }
            SettingsTab::Image => {
                let fmt_label = s.image_format.label();
                let jpeg_quality = match s.image_format {
                    ImageFormatSetting::Jpeg { quality } => quality,
                    _ => 90,
                };
                page_body = page_body.child(
                    card_section("Image Format", Some("File format and compression for saved screenshots.".into()), palette)
                        .child(cycle_row(&core, "set-img-format", "Image format", "Output format for screenshots", fmt_label, palette, |core| {
                            core.settings.image_format = match core.settings.image_format {
                                ImageFormatSetting::Png => ImageFormatSetting::Jpeg { quality: 90 },
                                ImageFormatSetting::Jpeg { .. } => ImageFormatSetting::WebP,
                                ImageFormatSetting::WebP => ImageFormatSetting::Bmp,
                                ImageFormatSetting::Bmp => ImageFormatSetting::Tiff,
                                ImageFormatSetting::Tiff => ImageFormatSetting::Gif,
                                ImageFormatSetting::Gif => ImageFormatSetting::Png,
                            };
                        }))
                        .child(stepper_row(&core, "set-jpeg-q", "JPEG quality", "Used when the format is JPEG", jpeg_quality.to_string(), palette, |core| {
                            if let ImageFormatSetting::Jpeg { quality } = &mut core.settings.image_format {
                                *quality = quality.saturating_sub(5).max(30);
                            }
                        }, |core| {
                            if let ImageFormatSetting::Jpeg { quality } = &mut core.settings.image_format {
                                *quality = (*quality + 5).min(100);
                            }
                        }))
                        .child(toggle_row(&core, "set-opt-png", "Optimize PNG", "Slower save with best compression", s.optimize_png, palette, |core| core.settings.optimize_png = !core.settings.optimize_png))
                        .child(stepper_row(&core, "set-jpeg-thr", "Auto-JPEG threshold", "Switch PNG to JPEG when larger than this (KB, 0 = off)", format!("{} KB", s.auto_jpeg_threshold_kb), palette, |core| {
                            core.settings.auto_jpeg_threshold_kb = core.settings.auto_jpeg_threshold_kb.saturating_sub(100);
                        }, |core| {
                            core.settings.auto_jpeg_threshold_kb = (core.settings.auto_jpeg_threshold_kb + 100).min(20000);
                        })),
                );

                // Automatic effect preset.
                let fx = &s.image_effect_preset;
                page_body = page_body.child(
                    card_section("Automatic Image Effects", Some("ShareX-style preset applied to every screenshot before saving.".into()), palette)
                        .child(toggle_row(&core, "fx-enabled", "Enable effect preset", "Apply the preset to new captures", fx.enabled, palette, |core| {
                            core.settings.image_effect_preset.enabled = !core.settings.image_effect_preset.enabled;
                        }))
                        .child(stepper_row(&core, "fx-border", "Border width", "Pixels around the image (0 = none)", format!("{} px", fx.border_px), palette, |core| {
                            core.settings.image_effect_preset.border_px = core.settings.image_effect_preset.border_px.saturating_sub(1);
                        }, |core| {
                            core.settings.image_effect_preset.border_px = (core.settings.image_effect_preset.border_px + 1).min(40);
                        }))
                        .child(stepper_row(&core, "fx-padding", "Outer padding", "Pixels of canvas padding", format!("{} px", fx.padding_px), palette, |core| {
                            core.settings.image_effect_preset.padding_px = core.settings.image_effect_preset.padding_px.saturating_sub(2);
                        }, |core| {
                            core.settings.image_effect_preset.padding_px = (core.settings.image_effect_preset.padding_px + 2).min(120);
                        }))
                        .child(stepper_row(&core, "fx-shadow", "Drop shadow", "Shadow size in pixels", format!("{} px", fx.shadow_px), palette, |core| {
                            core.settings.image_effect_preset.shadow_px = core.settings.image_effect_preset.shadow_px.saturating_sub(2);
                        }, |core| {
                            core.settings.image_effect_preset.shadow_px = (core.settings.image_effect_preset.shadow_px + 2).min(60);
                        }))
                        .child(stepper_row(&core, "fx-radius", "Corner radius", "Rounded corner radius in pixels", format!("{} px", fx.corner_radius_px), palette, |core| {
                            core.settings.image_effect_preset.corner_radius_px = core.settings.image_effect_preset.corner_radius_px.saturating_sub(1);
                        }, |core| {
                            core.settings.image_effect_preset.corner_radius_px = (core.settings.image_effect_preset.corner_radius_px + 1).min(60);
                        }))
                        .child(stepper_row(&core, "fx-maxw", "Max width", "Downscale wider captures (0 = keep size)", format!("{} px", fx.max_width), palette, |core| {
                            core.settings.image_effect_preset.max_width = core.settings.image_effect_preset.max_width.saturating_sub(100);
                        }, |core| {
                            core.settings.image_effect_preset.max_width = (core.settings.image_effect_preset.max_width + 100).min(8000);
                        })),
                );

                // Effect layers.
                let mut layer_list = div().flex().flex_col().gap(px(4.0));
                if s.effect_layers.is_empty() {
                    layer_list = layer_list.child(muted("No effect layers. Add layers to stack filters on every capture.", palette));
                }
                for (idx, layer) in s.effect_layers.iter().enumerate() {
                    let core_del = self.core.clone();
                    layer_list = layer_list.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded_md()
                            .bg(palette.subtle_bg())
                            .child(body(format!("{}. {}", idx + 1, layer.label()), palette))
                            .child(chip_button(SharedString::from(format!("fx-del-{idx}")), "Remove", palette, false).on_click(move |_, _, cx| {
                                core_del.update(cx, |core, cx| {
                                    if idx < core.settings.effect_layers.len() {
                                        core.settings.effect_layers.remove(idx);
                                        core.persist_settings();
                                    }
                                    cx.notify();
                                });
                            })),
                    );
                }
                let adders: [(&'static str, ImageEffectLayer); 8] = [
                    ("Grayscale", ImageEffectLayer::Grayscale),
                    ("Invert", ImageEffectLayer::Invert),
                    ("Sepia", ImageEffectLayer::Sepia),
                    ("Sharpen", ImageEffectLayer::Sharpen { amount: 1.0 }),
                    ("Blur", ImageEffectLayer::Blur { sigma: 2.0 }),
                    ("Pixelate", ImageEffectLayer::Pixelate { block_size: 10 }),
                    ("Vignette", ImageEffectLayer::Vignette { strength: 0.35 }),
                    ("Text Watermark", ImageEffectLayer::TextWatermark {
                        text: s.after_capture.watermark_text.clone(),
                        font_size: 20.0,
                        color: [255, 255, 255, 190],
                        corner: WatermarkCorner::BottomRight,
                        margin: 16,
                    }),
                ];
                let mut add_row = div().flex().items_center().flex_wrap().gap(px(5.0));
                for (label, layer) in adders {
                    let core_add = self.core.clone();
                    add_row = add_row.child(chip_button(SharedString::from(format!("fx-add-{label}")), format!("+ {label}"), palette, false).on_click(move |_, _, cx| {
                        let layer = layer.clone();
                        core_add.update(cx, |core, cx| {
                            core.settings.effect_layers.push(layer);
                            core.persist_settings();
                            cx.notify();
                        });
                    }));
                }
                page_body = page_body.child(
                    card_section("Effect Layers", Some("Composable filters applied after the base preset.".into()), palette)
                        .child(layer_list)
                        .child(add_row),
                );

                // Scrolling capture.
                page_body = page_body.child(
                    card_section("Scrolling Capture", Some("Stitching method, frame budget, and trimming.".into()), palette)
                        .child(cycle_row(&core, "set-scroll-method", "Scroll method", "How pages are scrolled while capturing", s.scroll_method.label(), palette, |core| {
                            core.settings.scroll_method = next_in(ScrollMethodSetting::all(), core.settings.scroll_method);
                        }))
                        .child(stepper_row(&core, "set-scroll-frames", "Max frames", "Upper bound on captured frames", s.scroll_max_frames.to_string(), palette, |core| {
                            core.settings.scroll_max_frames = core.settings.scroll_max_frames.saturating_sub(1).max(2);
                        }, |core| {
                            core.settings.scroll_max_frames = (core.settings.scroll_max_frames + 1).min(200);
                        }))
                        .child(stepper_row(&core, "set-scroll-delay", "Delay between frames", "Milliseconds to wait after each scroll step", format!("{} ms", s.scroll_delay_ms), palette, |core| {
                            core.settings.scroll_delay_ms = core.settings.scroll_delay_ms.saturating_sub(20).max(50);
                        }, |core| {
                            core.settings.scroll_delay_ms = (core.settings.scroll_delay_ms + 20).min(2000);
                        }))
                        .child(stepper_row(&core, "set-scroll-start", "Start delay", "Milliseconds before the first scroll", format!("{} ms", s.scroll_start_delay_ms), palette, |core| {
                            core.settings.scroll_start_delay_ms = core.settings.scroll_start_delay_ms.saturating_sub(50);
                        }, |core| {
                            core.settings.scroll_start_delay_ms = (core.settings.scroll_start_delay_ms + 50).min(3000);
                        }))
                        .child(toggle_row(&core, "set-scroll-h", "Horizontal scrolling", "Scroll sideways instead of down", s.scroll_horizontal, palette, |core| core.settings.scroll_horizontal = !core.settings.scroll_horizontal))
                        .child(toggle_row(&core, "set-scroll-top", "Scroll to start first", "Send Ctrl+Home before capturing", s.scroll_to_start, palette, |core| core.settings.scroll_to_start = !core.settings.scroll_to_start))
                        .child(toggle_row(&core, "set-scroll-bottom", "Auto-ignore fixed footer", "Stop when the bottom region stops changing", s.scroll_auto_ignore_bottom, palette, |core| core.settings.scroll_auto_ignore_bottom = !core.settings.scroll_auto_ignore_bottom))
                        .child(toggle_row(&core, "set-scroll-preview", "Preview before saving", "Show the stitched result for review", s.scroll_preview, palette, |core| core.settings.scroll_preview = !core.settings.scroll_preview))
                        .child(stepper_row(&core, "set-scroll-toptrim", "Top trim", "Pixels removed from the top of each frame", format!("{} px", s.scroll_top_trim_px), palette, |core| {
                            core.settings.scroll_top_trim_px = core.settings.scroll_top_trim_px.saturating_sub(2);
                        }, |core| {
                            core.settings.scroll_top_trim_px += 2;
                        }))
                        .child(stepper_row(&core, "set-scroll-bottomtrim", "Bottom trim", "Pixels removed from the bottom of each frame", format!("{} px", s.scroll_bottom_trim_px), palette, |core| {
                            core.settings.scroll_bottom_trim_px = core.settings.scroll_bottom_trim_px.saturating_sub(2);
                        }, |core| {
                            core.settings.scroll_bottom_trim_px += 2;
                        }))
                        .child(stepper_row(&core, "set-scroll-righttrim", "Right trim", "Pixels removed from the right edge (scrollbars)", format!("{} px", s.scroll_right_trim_px), palette, |core| {
                            core.settings.scroll_right_trim_px = core.settings.scroll_right_trim_px.saturating_sub(2);
                        }, |core| {
                            core.settings.scroll_right_trim_px += 2;
                        }))
                        .child(stepper_row(&core, "set-scroll-overlap", "Fixed overlap", "Pixels of overlap between frames (0 = auto)", format!("{} px", s.scroll_overlap_px), palette, |core| {
                            core.settings.scroll_overlap_px = core.settings.scroll_overlap_px.saturating_sub(4);
                        }, |core| {
                            core.settings.scroll_overlap_px += 4;
                        })),
                );

                // GIF settings.
                let g = &s.gif;
                page_body = page_body.child(
                    card_section("GIF Recording", Some("Frame rate, scale, and palette quantization for animated GIFs.".into()), palette)
                        .child(stepper_row(&core, "set-gif-fps", "GIF frame rate", "Frames per second", format!("{} fps", g.fps), palette, |core| {
                            core.settings.gif.fps = core.settings.gif.fps.saturating_sub(1).max(2);
                        }, |core| {
                            core.settings.gif.fps = (core.settings.gif.fps + 1).min(30);
                        }))
                        .child(cycle_row(&core, "set-gif-scale", "GIF scale", "Resize captured frames before encoding", format!("{:.0}%", g.scale * 100.0), palette, |core| {
                            let steps = [0.25f32, 0.5, 0.75, 1.0];
                            let idx = steps.iter().position(|v| (v - core.settings.gif.scale).abs() < 0.01).unwrap_or(3);
                            core.settings.gif.scale = steps[(idx + 1) % steps.len()];
                        }))
                        .child(stepper_row(&core, "set-gif-quant", "Quantization speed", "Higher is faster, lower is better quality (1-30)", g.quantization_speed.to_string(), palette, |core| {
                            core.settings.gif.quantization_speed = (core.settings.gif.quantization_speed - 1).max(1);
                        }, |core| {
                            core.settings.gif.quantization_speed = (core.settings.gif.quantization_speed + 1).min(30);
                        })),
                );
            }
            SettingsTab::VideoAudio => {
                let v = &s.video;
                page_body = page_body.child(
                    card_section("Video Recording", Some("Encoder, frame rate, and container preferences.".into()), palette)
                        .child(stepper_row(&core, "vid-fps", "Frame rate", "Video frames per second (5-60)", format!("{} fps", v.fps), palette, |core| {
                            core.settings.video.fps = core.settings.video.fps.saturating_sub(1).max(5);
                        }, |core| {
                            core.settings.video.fps = (core.settings.video.fps + 1).min(60);
                        }))
                        .child(stepper_row(&core, "vid-bitrate", "Bitrate", "Target video bitrate in kbps", format!("{} kbps", v.bitrate_kbps), palette, |core| {
                            core.settings.video.bitrate_kbps = core.settings.video.bitrate_kbps.saturating_sub(500).max(500);
                        }, |core| {
                            core.settings.video.bitrate_kbps = (core.settings.video.bitrate_kbps + 500).min(60000);
                        }))
                        .child(stepper_row(&core, "vid-countdown", "Countdown", "Seconds before recording starts", format!("{}s", v.countdown_secs), palette, |core| {
                            core.settings.video.countdown_secs = core.settings.video.countdown_secs.saturating_sub(1);
                        }, |core| {
                            core.settings.video.countdown_secs = (core.settings.video.countdown_secs + 1).min(10);
                        }))
                        .child(cycle_row(&core, "vid-container", "Container", "Output video container", v.container.label(), palette, |core| {
                            core.settings.video.container = match core.settings.video.container {
                                VideoContainer::Mp4 => VideoContainer::Webm,
                                VideoContainer::Webm => VideoContainer::Mkv,
                                VideoContainer::Mkv => VideoContainer::Mp4,
                            };
                        }))
                        .child(cycle_row(&core, "vid-codec", "Codec", "Preferred video codec", v.codec.label(), palette, |core| {
                            core.settings.video.codec = match core.settings.video.codec {
                                VideoCodec::H264 => VideoCodec::Hevc,
                                VideoCodec::Hevc => VideoCodec::Vp9,
                                VideoCodec::Vp9 => VideoCodec::H264,
                            };
                        }))
                        .child(toggle_row(&core, "vid-cursor", "Show cursor", "Draw the mouse cursor into recordings", v.show_cursor, palette, |core| core.settings.video.show_cursor = !core.settings.video.show_cursor))
                        .child(toggle_row(&core, "vid-hw", "Hardware encoder", "Use Media Foundation hardware encoding when available", v.use_hardware_encoder, palette, |core| core.settings.video.use_hardware_encoder = !core.settings.video.use_hardware_encoder))
                        .child(toggle_row(&core, "vid-clicks", "Highlight mouse clicks", "Draw a ring around clicks in recordings", v.highlight_mouse_clicks, palette, |core| core.settings.video.highlight_mouse_clicks = !core.settings.video.highlight_mouse_clicks))
                        .child(toggle_row(&core, "vid-keys", "Keystroke overlay", "Show pressed keys on screen while recording", v.show_keystrokes_overlay, palette, |core| core.settings.video.show_keystrokes_overlay = !core.settings.video.show_keystrokes_overlay))
                        .child(cycle_row(&core, "vid-audiofmt", "Audio-only format", "Container for audio-only recordings", v.audio_only_format.label(), palette, |core| {
                            core.settings.video.audio_only_format = match core.settings.video.audio_only_format {
                                AudioOnlyFormat::Wav => AudioOnlyFormat::M4a,
                                AudioOnlyFormat::M4a => AudioOnlyFormat::Wav,
                            };
                        })),
                );

                // Webcam PiP.
                page_body = page_body.child(
                    card_section("Webcam Picture-in-Picture", Some("Optional camera overlay composited into video recordings.".into()), palette)
                        .child(toggle_row(&core, "cam-enabled", "Enable webcam PiP", "Composite the webcam onto video recordings", v.webcam_pip_enabled, palette, |core| core.settings.video.webcam_pip_enabled = !core.settings.video.webcam_pip_enabled))
                        .child(stepper_row(&core, "cam-index", "Camera index", "Device index reported by the system", v.webcam_device_index.to_string(), palette, |core| {
                            core.settings.video.webcam_device_index = core.settings.video.webcam_device_index.saturating_sub(1);
                        }, |core| {
                            core.settings.video.webcam_device_index += 1;
                        }))
                        .child(cycle_row(&core, "cam-corner", "PiP corner", "Screen corner for the camera feed", v.webcam_corner.label(), palette, |core| {
                            core.settings.video.webcam_corner = match core.settings.video.webcam_corner {
                                WebcamCorner::BottomRight => WebcamCorner::BottomLeft,
                                WebcamCorner::BottomLeft => WebcamCorner::TopRight,
                                WebcamCorner::TopRight => WebcamCorner::TopLeft,
                                WebcamCorner::TopLeft => WebcamCorner::BottomRight,
                            };
                        }))
                        .child(stepper_row(&core, "cam-width", "PiP width", "Webcam overlay width in pixels", format!("{} px", v.webcam_width_px), palette, |core| {
                            core.settings.video.webcam_width_px = core.settings.video.webcam_width_px.saturating_sub(20).max(80);
                        }, |core| {
                            core.settings.video.webcam_width_px = (core.settings.video.webcam_width_px + 20).min(960);
                        })),
                );

                // Audio.
                page_body = page_body.child(
                    card_section("Audio Capture", Some("WASAPI loopback, microphone, and playback preferences.".into()), palette)
                        .child(toggle_row(&core, "aud-desktop", "Record desktop audio", "Capture system playback via WASAPI loopback", v.record_desktop_audio, palette, |core| core.settings.video.record_desktop_audio = !core.settings.video.record_desktop_audio))
                        .child(self.text_row("aud-desktop-dev", "Desktop audio device", "Device ID or name (empty = default output)", "video.desktop_audio_device", v.desktop_audio_device.as_deref().unwrap_or(""), "Default playback device", false, palette, cx))
                        .child(setting_row(
                            "Desktop volume",
                            "Gain applied to desktop audio",
                            palette,
                            div().w(px(200.0)).child(slider_bar(
                                "aud-desktop-vol",
                                v.desktop_volume,
                                0.0,
                                1.5,
                                palette,
                                {
                                    let core_s = self.core.clone();
                                    move |value, _window, cx| {
                                        core_s.update(cx, |core, cx| {
                                            core.settings.video.desktop_volume = value;
                                            core.settings_save_pending = true;
                                            cx.notify();
                                        });
                                    }
                                },
                            )),
                        ))
                        .child(toggle_row(&core, "aud-mic", "Record microphone", "Capture the selected input device", v.record_microphone, palette, |core| core.settings.video.record_microphone = !core.settings.video.record_microphone))
                        .child(self.text_row("aud-mic-dev", "Microphone device", "Device ID or name (empty = default input)", "video.microphone_device", v.microphone_device.as_deref().unwrap_or(""), "Default microphone", false, palette, cx))
                        .child(setting_row(
                            "Microphone volume",
                            "Gain applied to microphone audio",
                            palette,
                            div().w(px(200.0)).child(slider_bar(
                                "aud-mic-vol",
                                v.microphone_volume,
                                0.0,
                                1.5,
                                palette,
                                {
                                    let core_s = self.core.clone();
                                    move |value, _window, cx| {
                                        core_s.update(cx, |core, cx| {
                                            core.settings.video.microphone_volume = value;
                                            core.settings_save_pending = true;
                                            cx.notify();
                                        });
                                    }
                                },
                            )),
                        ))
                        .child(setting_row(
                            "Playback volume",
                            "Default volume used by the media viewer",
                            palette,
                            div().w(px(200.0)).child(slider_bar(
                                "aud-play-vol",
                                s.audio_playback_volume,
                                0.0,
                                1.0,
                                palette,
                                {
                                    let core_s = self.core.clone();
                                    move |value, _window, cx| {
                                        core_s.update(cx, |core, cx| {
                                            core.settings.audio_playback_volume = value;
                                            core.settings_save_pending = true;
                                            cx.notify();
                                        });
                                    }
                                },
                            )),
                        )),
                );

                // FFmpeg pipeline.
                page_body = page_body.child(
                    card_section("FFmpeg Pipeline", Some("Optional external FFmpeg recording and post-processing.".into()), palette)
                        .child(toggle_row(&core, "ffmpeg-use", "Record with FFmpeg", "Use the FFmpeg CLI instead of the built-in encoder", v.ffmpeg_use_for_recording, palette, |core| core.settings.video.ffmpeg_use_for_recording = !core.settings.video.ffmpeg_use_for_recording))
                        .child(toggle_row(&core, "ffmpeg-tracks", "Separate audio tracks", "Write desktop and microphone audio as separate tracks", v.ffmpeg_separate_audio_tracks, palette, |core| core.settings.video.ffmpeg_separate_audio_tracks = !core.settings.video.ffmpeg_separate_audio_tracks))
                        .child(cycle_row(&core, "ffmpeg-codec", "FFmpeg codec", "Video encoder passed as -c:v", v.ffmpeg_codec.label(), palette, |core| {
                            core.settings.video.ffmpeg_codec = next_in(FfmpegVideoCodec::all(), core.settings.video.ffmpeg_codec);
                        }))
                        .child(stepper_row(&core, "ffmpeg-crf", "CRF quality", "Lower is better quality (0-51)", v.ffmpeg_crf.to_string(), palette, |core| {
                            core.settings.video.ffmpeg_crf = core.settings.video.ffmpeg_crf.saturating_sub(1);
                        }, |core| {
                            core.settings.video.ffmpeg_crf = (core.settings.video.ffmpeg_crf + 1).min(51);
                        }))
                        .child(self.text_row("ffmpeg-preset", "Encoder preset", "FFmpeg -preset value (e.g. veryfast, medium)", "video.ffmpeg_preset", &v.ffmpeg_preset, "veryfast", false, palette, cx))
                        .child(self.text_row("ffmpeg-path", "FFmpeg executable", "Custom ffmpeg.exe path (empty = bundled/auto)", "video.ffmpeg_custom_path", &v.ffmpeg_custom_path, "Auto-detect", false, palette, cx))
                        .child(self.text_row("ffmpeg-args", "Extra FFmpeg arguments", "Additional arguments appended to the command line", "video.ffmpeg_custom_args", &v.ffmpeg_custom_args, "", false, palette, cx)),
                );
            }
            SettingsTab::Uploaders => {
                let up = &s.uploader;
                page_body = page_body.child(
                    card_section("Default Destination", Some("Primary uploader used for images, files, and text.".into()), palette)
                        .child(cycle_row(&core, "up-provider", "Upload provider", "Default destination for uploads", up.provider.label(), palette, |core| {
                            core.settings.uploader.provider = next_in(UploaderProvider::all(), core.settings.uploader.provider);
                        }))
                        .child(cycle_row(&core, "up-text", "Text upload override", "Provider used for text uploads (None = default)", up.text_provider.unwrap_or(UploaderProvider::None).label(), palette, |core| {
                            let cur = core.settings.uploader.text_provider.unwrap_or(UploaderProvider::None);
                            let next = next_in(UploaderProvider::all(), cur);
                            core.settings.uploader.text_provider = if next == UploaderProvider::None { None } else { Some(next) };
                        }))
                        .child(cycle_row(&core, "up-file", "File upload override", "Provider used for non-image files (None = default)", up.file_provider.unwrap_or(UploaderProvider::None).label(), palette, |core| {
                            let cur = core.settings.uploader.file_provider.unwrap_or(UploaderProvider::None);
                            let next = next_in(UploaderProvider::all(), cur);
                            core.settings.uploader.file_provider = if next == UploaderProvider::None { None } else { Some(next) };
                        }))
                        .child(muted(
                            format!(
                                "Routing: images → {}, files → {}, text → {}",
                                up.provider.label(),
                                up.file_provider.unwrap_or(up.provider).label(),
                                up.text_provider.unwrap_or(up.provider).label()
                            ),
                            palette,
                        )),
                );

                // Provider credentials.
                let mut creds = card_section(
                    format!("{} Settings", up.provider.label()),
                    Some("Credentials are stored locally in settings.json.".into()),
                    palette,
                );
                match up.provider {
                    UploaderProvider::Imgur => {
                        creds = creds
                            .child(self.text_row("up-imgur-id", "Imgur Client ID", "Anonymous or account client ID", "uploader.imgur_client_id", &up.imgur_client_id, "Client ID", false, palette, cx))
                            .child(self.text_row("up-imgur-token", "Imgur Bearer Token", "Optional OAuth bearer token", "uploader.imgur_bearer_token", &up.imgur_bearer_token, "(optional)", true, palette, cx));
                    }
                    UploaderProvider::S3Compatible => {
                        creds = creds
                            .child(self.text_row("up-s3-endpoint", "Endpoint URL", "S3-compatible endpoint (AWS or R2)", "uploader.s3_endpoint_url", &up.s3_endpoint_url, "https://s3.amazonaws.com", false, palette, cx))
                            .child(self.text_row("up-s3-bucket", "Bucket", "Target bucket name", "uploader.s3_bucket", &up.s3_bucket, "my-bucket", false, palette, cx))
                            .child(self.text_row("up-s3-region", "Region", "Bucket region (auto for R2)", "uploader.s3_region", &up.s3_region, "us-east-1", false, palette, cx))
                            .child(self.text_row("up-s3-key", "Access key ID", "S3 access key", "uploader.s3_access_key", &up.s3_access_key, "AKIA...", false, palette, cx))
                            .child(self.text_row("up-s3-secret", "Secret access key", "S3 secret key", "uploader.s3_secret_key", &up.s3_secret_key, "••••••••", true, palette, cx))
                            .child(self.text_row("up-s3-prefix", "Key prefix", "Optional folder prefix inside the bucket", "uploader.s3_key_prefix", &up.s3_key_prefix, "uploads/", false, palette, cx))
                            .child(self.text_row("up-s3-public", "Public base URL", "Base URL used to build public links", "uploader.s3_public_base_url", &up.s3_public_base_url, "https://cdn.example.com", false, palette, cx));
                    }
                    UploaderProvider::FtpSftp => {
                        creds = creds
                            .child(cycle_row(&core, "up-ftp-proto", "Protocol", "FTP, FTPS, or SFTP", match up.ftp_protocol { crate::uploader::FtpProtocol::Ftp => "FTP", crate::uploader::FtpProtocol::Ftps => "FTPS", crate::uploader::FtpProtocol::Sftp => "SFTP" }, palette, |core| {
                                core.settings.uploader.ftp_protocol = match core.settings.uploader.ftp_protocol {
                                    crate::uploader::FtpProtocol::Ftp => crate::uploader::FtpProtocol::Ftps,
                                    crate::uploader::FtpProtocol::Ftps => crate::uploader::FtpProtocol::Sftp,
                                    crate::uploader::FtpProtocol::Sftp => crate::uploader::FtpProtocol::Ftp,
                                };
                            }))
                            .child(self.text_row("up-ftp-host", "Host", "FTP/SFTP server hostname", "uploader.ftp_host", &up.ftp_host, "ftp.example.com", false, palette, cx))
                            .child(self.text_row("up-ftp-port", "Port", "Server port (21 / 22)", "uploader.ftp_port", &up.ftp_port.to_string(), "21", false, palette, cx))
                            .child(self.text_row("up-ftp-user", "Username", "Login user name", "uploader.ftp_username", &up.ftp_username, "user", false, palette, cx))
                            .child(self.text_row("up-ftp-pass", "Password", "Login password", "uploader.ftp_password", &up.ftp_password, "••••••••", true, palette, cx))
                            .child(self.text_row("up-ftp-dir", "Remote directory", "Directory to upload into", "uploader.ftp_remote_dir", &up.ftp_remote_dir, "/uploads", false, palette, cx))
                            .child(self.text_row("up-ftp-public", "Public base URL", "Base URL for uploaded files", "uploader.ftp_public_base_url", &up.ftp_public_base_url, "https://files.example.com", false, palette, cx));
                    }
                    UploaderProvider::Nextcloud => {
                        creds = creds
                            .child(self.text_row("up-nc-url", "Nextcloud URL", "Base URL of the Nextcloud / ownCloud server", "uploader.nextcloud_url", &up.nextcloud_url, "https://cloud.example.com", false, palette, cx))
                            .child(self.text_row("up-nc-user", "Username", "WebDAV user name", "uploader.nextcloud_username", &up.nextcloud_username, "user", false, palette, cx))
                            .child(self.text_row("up-nc-pass", "Password", "App password or login password", "uploader.nextcloud_password", &up.nextcloud_password, "••••••••", true, palette, cx))
                            .child(self.text_row("up-nc-folder", "Upload folder", "Remote folder for uploads", "uploader.nextcloud_folder", &up.nextcloud_folder, "/RustyShare", false, palette, cx))
                            .child(toggle_row(&core, "up-nc-public", "Create public link", "Share uploaded files via a public link", up.nextcloud_public_link, palette, |core| core.settings.uploader.nextcloud_public_link = !core.settings.uploader.nextcloud_public_link));
                    }
                    UploaderProvider::Box => {
                        creds = creds
                            .child(self.text_row("up-box-token", "Box access token", "OAuth access token", "uploader.box_access_token", &up.box_access_token, "Access token", true, palette, cx))
                            .child(self.text_row("up-box-folder", "Folder ID", "Destination folder id (0 = root)", "uploader.box_folder_id", &up.box_folder_id, "0", false, palette, cx))
                            .child(toggle_row(&core, "up-box-public", "Create shared link", "Request a public shared link after upload", up.box_public_link, palette, |core| core.settings.uploader.box_public_link = !core.settings.uploader.box_public_link));
                    }
                    UploaderProvider::Dropbox | UploaderProvider::OneDrive | UploaderProvider::GoogleDrive => {
                        let provider = crate::uploader::OAuthProvider::for_uploader(up.provider);
                        let token_val = match up.provider {
                            UploaderProvider::Dropbox => up.dropbox_access_token.clone(),
                            UploaderProvider::OneDrive => up.onedrive_access_token.clone(),
                            _ => up.gdrive_access_token.clone(),
                        };
                        creds = creds.child(self.text_row("up-oauth-token", "Access token", "OAuth access token (use Connect for browser sign-in)", "uploader.oauth_token_field", &token_val, "Access token", true, palette, cx));
                        if let Some(p) = provider {
                            let core_oauth = self.core.clone();
                            creds = creds.child(
                                setting_row(
                                    "Connect account",
                                    "Sign in through your browser to obtain a refreshable token",
                                    palette,
                                    accent_button("up-oauth-connect", "Connect with Browser...", palette).on_click(move |_, _, cx| {
                                        core_oauth.update(cx, |core, cx| {
                                            core.oauth_modal = Some((p, String::new(), String::new()));
                                            core.begin_edit(
                                                &format!("oauth.{p:?}.id"),
                                                "",
                                                &format!("{} OAuth client ID", p.label()),
                                                false,
                                            );
                                            cx.notify();
                                        });
                                    }),
                                ),
                            );
                        }
                        if up.provider == UploaderProvider::Dropbox {
                            creds = creds.child(self.text_row("up-dropbox-folder", "Dropbox folder", "Optional destination folder", "uploader.dropbox_folder", &up.dropbox_folder, "/RustyShare", false, palette, cx));
                        } else if up.provider == UploaderProvider::OneDrive {
                            creds = creds.child(self.text_row("up-onedrive-folder", "OneDrive folder", "Optional destination folder", "uploader.onedrive_folder", &up.onedrive_folder, "/RustyShare", false, palette, cx));
                        } else {
                            creds = creds.child(self.text_row("up-gdrive-folder", "Drive folder ID", "Optional destination folder id", "uploader.gdrive_folder_id", &up.gdrive_folder_id, "", false, palette, cx));
                        }
                    }
                    UploaderProvider::GitHubGist => {
                        creds = creds
                            .child(self.text_row("up-gist-token", "GitHub token", "Personal access token with gist scope", "uploader.github_gist_token", &up.github_gist_token, "ghp_...", true, palette, cx))
                            .child(toggle_row(&core, "up-gist-public", "Public gist", "Create public instead of secret gists", up.github_gist_public, palette, |core| core.settings.uploader.github_gist_public = !core.settings.uploader.github_gist_public));
                    }
                    UploaderProvider::Pastebin => {
                        creds = creds
                            .child(self.text_row("up-pastebin-key", "Pastebin developer key", "API dev key from pastebin.com", "uploader.pastebin_api_dev_key", &up.pastebin_api_dev_key, "Dev key", true, palette, cx))
                            .child(self.text_row("up-pastebin-exp", "Expiration", "e.g. N, 10M, 1H, 1D, 1W, 2W, 1M", "uploader.pastebin_expire", &up.pastebin_expire, "1W", false, palette, cx));
                    }
                    UploaderProvider::DiscordWebhook => {
                        creds = creds.child(self.text_row("up-discord", "Webhook URL", "Discord channel webhook URL", "uploader.discord_webhook_url", &up.discord_webhook_url, "https://discord.com/api/webhooks/...", true, palette, cx));
                    }
                    UploaderProvider::BackblazeB2 => {
                        creds = creds
                            .child(self.text_row("up-b2-keyid", "Key ID", "Backblaze B2 application key ID", "uploader.b2_key_id", &up.b2_key_id, "Key ID", false, palette, cx))
                            .child(self.text_row("up-b2-appkey", "Application key", "Backblaze B2 application key", "uploader.b2_app_key", &up.b2_app_key, "••••••••", true, palette, cx))
                            .child(self.text_row("up-b2-bucketid", "Bucket ID", "Bucket identifier", "uploader.b2_bucket_id", &up.b2_bucket_id, "Bucket ID", false, palette, cx))
                            .child(self.text_row("up-b2-bucket", "Bucket name", "Bucket name", "uploader.b2_bucket_name", &up.b2_bucket_name, "my-bucket", false, palette, cx));
                    }
                    UploaderProvider::AzureBlob => {
                        creds = creds.child(self.text_row("up-azure", "Container SAS URL", "Container URL including the SAS query string", "uploader.azure_sas_url", &up.azure_sas_url, "https://account.blob.core.windows.net/container?sig=...", true, palette, cx));
                    }
                    UploaderProvider::Chevereto => {
                        creds = creds
                            .child(self.text_row("up-chevereto-url", "Chevereto URL", "Base URL of the Chevereto site", "uploader.chevereto_url", &up.chevereto_url, "https://img.example.com", false, palette, cx))
                            .child(self.text_row("up-chevereto-key", "API key", "Chevereto API v1 key", "uploader.chevereto_api_key", &up.chevereto_api_key, "API key", true, palette, cx));
                    }
                    UploaderProvider::SmtpEmail => {
                        creds = creds
                            .child(self.text_row("up-smtp-host", "SMTP host", "Mail server hostname", "uploader.smtp_host", &up.smtp_host, "smtp.example.com", false, palette, cx))
                            .child(self.text_row("up-smtp-port", "SMTP port", "Usually 465 (TLS) or 587 (STARTTLS)", "uploader.smtp_port", &up.smtp_port.to_string(), "465", false, palette, cx))
                            .child(self.text_row("up-smtp-user", "SMTP user", "Login user name", "uploader.smtp_user", &up.smtp_user, "user@example.com", false, palette, cx))
                            .child(self.text_row("up-smtp-pass", "SMTP password", "Login password or app password", "uploader.smtp_pass", &up.smtp_pass, "••••••••", true, palette, cx))
                            .child(self.text_row("up-smtp-to", "Send to", "Recipient address", "uploader.smtp_to", &up.smtp_to, "you@example.com", false, palette, cx));
                    }
                    UploaderProvider::CustomHttp => {
                        creds = creds
                            .child(self.text_row("up-custom-url", "Request URL", "Endpoint that receives the upload", "uploader.custom_url", &up.custom_url, "https://api.example.com/upload", false, palette, cx))
                            .child(self.text_row("up-custom-method", "HTTP method", "POST or PUT", "uploader.custom_method", &up.custom_method, "POST", false, palette, cx))
                            .child(self.text_row("up-custom-headers", "Extra headers", "One Name: Value per line", "uploader.custom_headers", &up.custom_headers, "Authorization: Bearer ...", false, palette, cx))
                            .child(self.text_row("up-custom-field", "Form field name", "Multipart field containing the file", "uploader.custom_form_field", &up.custom_form_field, "file", false, palette, cx))
                            .child(self.text_row("up-custom-json", "Response JSON path", "Dot path to the URL in the JSON response", "uploader.custom_json_path", &up.custom_json_path, "data.url", false, palette, cx))
                            .child(self.text_row("up-custom-prefix", "URL prefix", "Optional prefix for relative URLs", "uploader.custom_url_prefix", &up.custom_url_prefix, "https://cdn.example.com/", false, palette, cx));
                    }
                    other => {
                        creds = creds.child(muted(
                            format!(
                                "{} uses its built-in defaults or extra destination settings. Switch to a provider above to edit its dedicated credentials.",
                                other.label()
                            ),
                            palette,
                        ));
                    }
                }
                page_body = page_body.child(creds);

                // URL shortener.
                let sh = &s.url_shortener;
                page_body = page_body.child(
                    card_section("URL Shortener", Some("Optionally shorten uploaded links before copying.".into()), palette)
                        .child(cycle_row(&core, "sh-provider", "Shortener provider", "Service used to shorten links", sh.provider.label(), palette, |core| {
                            core.settings.url_shortener.provider = next_in(UrlShortenerProvider::all(), core.settings.url_shortener.provider);
                        }))
                        .child(self.text_row("sh-key", "API key", "API key or token for the shortener", "shortener.api_key", &s.shortener_api_key, "API key", true, palette, cx))
                        .child(self.text_row("sh-endpoint", "Endpoint URL", "Custom endpoint or Shlink/Yourls base URL", "shortener.endpoint", &s.shortener_endpoint_url, "https://...", false, palette, cx))
                        .child(self.text_row("sh-template", "Custom URL template", "Template with {url} placeholder for Custom provider", "shortener.custom_template", &sh.custom_url_template, "https://short.example/?u={url}", false, palette, cx))
                        .child(self.text_row("sh-json", "Custom JSON path", "Dot path to the shortened URL in the response", "shortener.custom_json_path", &sh.custom_json_path, "short.url", false, palette, cx)),
                );

                // Watch folders.
                let mut wf_list = div().flex().flex_col().gap(px(4.0));
                if s.watch_folders.is_empty() {
                    wf_list = wf_list.child(muted("No watched folders. Files dropped into watched folders are ingested automatically.", palette));
                }
                for (idx, rule) in s.watch_folders.iter().enumerate() {
                    let core_t = self.core.clone();
                    let core_u = self.core.clone();
                    let core_e = self.core.clone();
                    let core_c = self.core.clone();
                    let core_d = self.core.clone();
                    let core_del = self.core.clone();
                    wf_list = wf_list.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .p(px(8.0))
                            .rounded_md()
                            .bg(palette.subtle_bg())
                            .border_1()
                            .border_color(palette.card_border)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(body(rule.folder_path.to_string_lossy().to_string(), palette))
                                    .child(chip_button(SharedString::from(format!("watch-del-{idx}")), "Remove", palette, false).on_click(move |_, _, cx| {
                                        core_del.update(cx, |core, cx| {
                                            if idx < core.settings.watch_folders.len() {
                                                core.settings.watch_folders.remove(idx);
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap(px(6.0))
                                    .child(chip_button(SharedString::from(format!("watch-en-{idx}")), if rule.enabled { "Enabled" } else { "Disabled" }, palette, rule.enabled).on_click(move |_, _, cx| {
                                        core_t.update(cx, |core, cx| {
                                            if let Some(r) = core.settings.watch_folders.get_mut(idx) {
                                                r.enabled = !r.enabled;
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    }))
                                    .child(chip_button(SharedString::from(format!("watch-up-{idx}")), "Auto Upload", palette, rule.auto_upload).on_click(move |_, _, cx| {
                                        core_u.update(cx, |core, cx| {
                                            if let Some(r) = core.settings.watch_folders.get_mut(idx) {
                                                r.auto_upload = !r.auto_upload;
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    }))
                                    .child(chip_button(SharedString::from(format!("watch-fx-{idx}")), "Apply Effects", palette, rule.apply_effects).on_click(move |_, _, cx| {
                                        core_e.update(cx, |core, cx| {
                                            if let Some(r) = core.settings.watch_folders.get_mut(idx) {
                                                r.apply_effects = !r.apply_effects;
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    }))
                                    .child(chip_button(SharedString::from(format!("watch-copy-{idx}")), "Copy URL", palette, rule.copy_url).on_click(move |_, _, cx| {
                                        core_c.update(cx, |core, cx| {
                                            if let Some(r) = core.settings.watch_folders.get_mut(idx) {
                                                r.copy_url = !r.copy_url;
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    }))
                                    .child(chip_button(SharedString::from(format!("watch-delete-{idx}")), "Delete After Upload", palette, rule.delete_after_upload).on_click(move |_, _, cx| {
                                        core_d.update(cx, |core, cx| {
                                            if let Some(r) = core.settings.watch_folders.get_mut(idx) {
                                                r.delete_after_upload = !r.delete_after_upload;
                                                core.persist_settings();
                                            }
                                            cx.notify();
                                        });
                                    })),
                            ),
                    );
                }
                let core_add_watch = self.core.clone();
                page_body = page_body.child(
                    card_section("Watched Folders", Some("Automatically ingest and optionally upload files added to these folders.".into()), palette)
                        .child(wf_list)
                        .child(
                            div().flex().items_center().gap(px(8.0)).child(
                                accent_button("watch-add-btn", "+ Add Watch Folder...", palette).on_click(move |_, _, cx| {
                                    let core_add_watch = core_add_watch.clone();
                                    let dialog = rfd::FileDialog::new();
                                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_folder(), move |dir, cx| {
                                        core_add_watch.update(cx, |core, cx| {
                                            let mut rule = WatchFolderRule::default();
                                            rule.folder_path = dir;
                                            core.settings.watch_folders.push(rule);
                                            core.persist_settings();
                                            cx.notify();
                                        });
                                    });
                                }),
                            ),
                        ),
                );
            }
            SettingsTab::McpControl => {
                let ipc_running = self.core.read(cx).ipc_server.is_some();
                let mut body_ipc = card_section(
                    "MCP / IPC Server",
                    Some("Local TCP endpoint used by the rustyshare-mcp stdio bridge and browser extension.".into()),
                    palette,
                )
                .child(setting_row(
                    "Server status",
                    "Changes to port or enablement require a restart",
                    palette,
                    if ipc_running {
                        status_badge(format!("Listening on 127.0.0.1:{}", s.mcp_ipc_port), rgba_u8(48, 164, 108, 36), palette.success)
                    } else {
                        status_badge("Stopped", rgba_u8(229, 72, 77, 36), palette.danger)
                    },
                ))
                .child(toggle_row(&core, "mcp-enabled", "Enable local IPC server", "Allow MCP and browser extension requests", s.mcp_ipc_enabled, palette, |core| {
                    core.settings.mcp_ipc_enabled = !core.settings.mcp_ipc_enabled;
                    core.reload_ipc_server();
                }))
                .child(self.text_row("mcp-port", "IPC port", "TCP port bound on 127.0.0.1 (default 47891)", "mcp_port", &s.mcp_ipc_port.to_string(), "47891", false, palette, cx))
                .child(setting_row(
                    "Apply port change",
                    "Restarts the IPC listener with the current port",
                    palette,
                    accent_button("mcp-restart", "Apply & Restart IPC", palette).on_click({
                        let core_r = self.core.clone();
                        move |_, _, cx| {
                            core_r.update(cx, |core, cx| {
                                core.reload_ipc_server();
                                let ok = core.ipc_server.is_some();
                                core.set_status(if ok {
                                    format!("IPC server listening on 127.0.0.1:{}", core.settings.mcp_ipc_port)
                                } else {
                                    format!("IPC server failed to bind port {}", core.settings.mcp_ipc_port)
                                });
                                cx.notify();
                            });
                        }
                    }),
                ));
                page_body = page_body.child(body_ipc);

                page_body = page_body.child(
                    card_section("Browser Extension", Some("Native messaging host id used by the RustyShare browser extension.".into()), palette)
                        .child(self.text_row("mcp-ext", "Extension ID", "Chrome/Edge extension id allowed to send uploads", "browser_extension_id", &s.browser_extension_id, "Extension ID", false, palette, cx)),
                );

                page_body = page_body.child(
                    card_section("Settings Backup & Portable Mode", Some("Export or import settings.json, or switch to portable data storage.".into()), palette)
                        .child(toggle_row(&core, "mcp-portable", "Portable mode", "Store settings and history in RustyShare_Data next to the executable (restart required)", AppSettings::is_portable_mode(), palette, |core| {
                            let enable = !AppSettings::is_portable_mode();
                            match AppSettings::set_portable_mode(enable) {
                                Ok(dir) => core.set_status(format!("Portable mode {}: {}", if enable { "enabled" } else { "disabled" }, dir.display())),
                                Err(err) => core.set_status(format!("Portable mode change failed: {err}")),
                            }
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(styled_button("mcp-export", "Export Settings...", palette).on_click({
                                    let core_e = self.core.clone();
                                    move |_, _, cx| {
                                        let core_e = core_e.clone();
                                        let dialog = rfd::FileDialog::new()
                                            .add_filter("JSON", &["json"])
                                            .set_file_name("rustyshare-settings.json");
                                        crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                                            core_e.update(cx, |core, cx| {
                                                match core.settings.export_settings_bundle(&dest) {
                                                    Ok(()) => core.set_status(format!("Exported settings -> {}", dest.display())),
                                                    Err(err) => core.set_status(format!("Export failed: {err}")),
                                                }
                                                cx.notify();
                                            });
                                        });
                                    }
                                }))
                                .child(styled_button("mcp-import", "Import Settings...", palette).on_click({
                                    let core_i = self.core.clone();
                                    move |_, _, cx| {
                                        let core_i = core_i.clone();
                                        let dialog = rfd::FileDialog::new().add_filter("JSON", &["json"]);
                                        crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |src, cx| {
                                            core_i.update(cx, |core, cx| {
                                                match AppSettings::import_settings_bundle(&src) {
                                                    Ok(loaded) => {
                                                        core.settings = loaded;
                                                        core.refresh_palette();
                                                        core.reload_hotkeys();
                                                        core.reload_ipc_server();
                                                        core.persist_settings();
                                                        core.set_status("Imported settings bundle");
                                                    }
                                                    Err(err) => core.set_status(format!("Import failed: {err}")),
                                                }
                                                cx.notify();
                                            });
                                        });
                                    }
                                }))
                                .child(muted(
                                    format!("Settings file: {}", AppSettings::default_settings_path().display()),
                                    palette,
                                )),
                        ),
                );
            }
            SettingsTab::Updates => {
                let info = self.core.read(cx).available_update.clone();
                let downloading = self.core.read(cx).update_downloading;
                let downloaded = self.core.read(cx).downloaded_update.clone();
                let ffmpeg_installing = self.core.read(cx).ffmpeg_installing;
                let mut upd = card_section(
                    "Application Updates",
                    Some("RustyShare checks GitHub releases and installs signed MSI packages.".into()),
                    palette,
                )
                .child(setting_row(
                    "Installed version",
                    "Current RustyShare build",
                    palette,
                    status_badge(concat!("v", env!("CARGO_PKG_VERSION")), palette.accent_soft(), palette.accent),
                ))
                .child(setting_row(
                    "Check for updates",
                    "Query the latest GitHub release",
                    palette,
                    styled_button("upd-check", "Check Now", palette).on_click({
                        let core_c = self.core.clone();
                        move |_, _, cx| {
                            core_c.update(cx, |core, cx| {
                                core.check_for_updates();
                                cx.notify();
                            });
                        }
                    }),
                ));
                if let Some(info) = &info {
                    upd = upd.child(setting_row(
                        "Latest release",
                        format!("{} — {}", info.latest_version, info.notes_summary),
                        palette,
                        if info.is_newer {
                            status_badge(format!("Update available: v{}", info.latest_version), rgba_u8(245, 166, 35, 36), palette.warning)
                        } else {
                            status_badge("Up to date", rgba_u8(48, 164, 108, 36), palette.success)
                        },
                    ));
                    if info.is_newer {
                        let core_dl = self.core.clone();
                        upd = upd.child(setting_row(
                            "Download update",
                            if downloading { "Downloading installer..." } else { "Download the verified MSI installer" },
                            palette,
                            accent_button("upd-download", if downloading { "Downloading..." } else { "Download Update" }, palette).on_click(move |_, _, cx| {
                                core_dl.update(cx, |core, cx| {
                                    core.download_update();
                                    cx.notify();
                                });
                            }),
                        ));
                    }
                }
                if let Some(path) = downloaded {
                    let core_inst = self.core.clone();
                    upd = upd.child(setting_row(
                        "Update ready",
                        path.to_string_lossy().to_string(),
                        palette,
                        accent_button("upd-install", "Install Update", palette).on_click(move |_, _, cx| {
                            core_inst.update(cx, |core, cx| {
                                core.install_downloaded_update();
                                cx.notify();
                            });
                        }),
                    ));
                }
                page_body = page_body.child(upd);

                page_body = page_body.child(
                    card_section("FFmpeg Setup", Some("FFmpeg is optional and used for external recording, trimming, GIF export, and video tools.".into()), palette)
                        .child(setting_row(
                            "FFmpeg path",
                            "Leave empty to auto-detect or install a managed copy",
                            palette,
                            status_badge(
                                if s.video.ffmpeg_custom_path.trim().is_empty() { "Not configured".to_string() } else { s.video.ffmpeg_custom_path.clone() },
                                palette.subtle_bg(),
                                palette.text_secondary,
                            ),
                        ))
                        .child(setting_row(
                            "Managed install",
                            "Download and configure a verified FFmpeg build",
                            palette,
                            accent_button("ffmpeg-install", if ffmpeg_installing { "Installing..." } else { "Install FFmpeg" }, palette).on_click({
                                let core_f = self.core.clone();
                                move |_, _, cx| {
                                    core_f.update(cx, |core, cx| {
                                        core.install_ffmpeg();
                                        cx.notify();
                                    });
                                }
                            }),
                        )),
                );

                page_body = page_body.child(
                    card_section("Diagnostics", Some("Session logs and support information.".into()), palette)
                        .child(setting_row(
                            "Logs folder",
                            "Open the folder containing session logs",
                            palette,
                            styled_button("upd-open-logs", "Open Logs Folder", palette).on_click(move |_, _, cx| {
                                let dir = AppSettings::config_directory().join("logs");
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                                cx.refresh_windows();
                            }),
                        ))
                        .child(muted("RustyShare GPUI • Direct3D 11 hardware accelerated • MIT licensed open-source components", palette)),
                );
            }
        }

        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(page_header(
                "Settings",
                "Themes, capture behaviour, image effects, recording, uploaders, and integrations.",
                palette,
                div(),
            ))
            .child(tab_bar)
            .child(page_body)
            .into_any_element()
    }
}
