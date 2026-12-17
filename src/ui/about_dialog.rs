use crate::capture::copy_text_to_clipboard;
use crate::config::settings::WindowLayout;
use crate::logging::current_session_log_path;
use crate::tools::check_github_latest_release;
use crate::ui::icons::paint_rustyshare_emblem;
use crate::ui::theme::{with_usage_tip, AppPalette};
use crate::ui::win32_window;
use crate::ui::window_layout::{remember_dialog, show_dialog};
use egui::{Color32, CornerRadius, Pos2, RichText, Stroke, Vec2};

/// Renders a crisp 3-line diagonal resize grip in the bottom-right corner of an in-app dialog.
pub fn paint_bottom_right_resize_grip(ui: &egui::Ui, palette: &AppPalette) {
    let rect = ui.max_rect();
    let br = Pos2::new(rect.max.x + 12.0, rect.max.y + 12.0);
    let grip_stroke = Stroke::new(1.4_f32, palette.text_secondary);
    let painter = ui.painter();
    for offset in [4.0_f32, 8.0_f32, 12.0_f32] {
        painter.line_segment(
            [
                Pos2::new(br.x - offset, br.y - 2.0),
                Pos2::new(br.x - 2.0, br.y - offset),
            ],
            grip_stroke,
        );
    }
}

/// Applies visual grab/grabbing and resize cursor icons over dialog titlebar and bottom-right grip.
pub fn apply_dialog_drag_cursor(ctx: &egui::Context, win_rect: egui::Rect) {
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let resize_grip = egui::Rect::from_min_max(
        Pos2::new(win_rect.max.x - 20.0, win_rect.max.y - 20.0),
        win_rect.max,
    );
    let title_bar = egui::Rect::from_min_max(
        win_rect.min,
        Pos2::new((win_rect.max.x - 36.0).max(win_rect.min.x), win_rect.min.y + 36.0),
    );
    if resize_grip.contains(pos) {
        ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    } else if title_bar.contains(pos) {
        ctx.set_cursor_icon(if primary_down {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
    }
}

/// Renders the clean RustyShare About dialog (movable & resizable inside the app window).
pub fn render_about_dialog(
    ctx: &egui::Context,
    palette: &AppPalette,
    open: &mut bool,
    layout: &mut WindowLayout,
) -> Option<&'static str> {
    if !*open {
        return None;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return None;
    }

    let mut toast: Option<&'static str> = None;
    let mut is_open = *open;
    let content_style = ctx.style();
    let window = egui::Window::new("RustyShare - About")
        .open(&mut is_open)
        .collapsible(false)
        .movable(true)
        .resizable(true)
        .min_size(Vec2::new(420.0, 290.0))
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(20)),
        );
    // Egui uses the context style for the title bar and a child style for the dialog body.
    let mut title_style = content_style.as_ref().clone();
    title_style.visuals.widgets.hovered.fg_stroke.color = palette.danger;
    title_style.visuals.widgets.active.fg_stroke.color = palette.danger;
    ctx.set_style(title_style);
    let (win_resp, placement) = show_dialog(
        ctx, "about", layout.dialogs.get("about").copied(), window, Vec2::new(560.0, 340.0),
        |ui| {
            ui.set_style(content_style.clone());
            ui.vertical_centered(|ui| {
                let (logo_rect, _) =
                    ui.allocate_exact_size(Vec2::new(88.0, 88.0), egui::Sense::hover());
                paint_rustyshare_emblem(ui.painter(), logo_rect.center(), 38.0);

                ui.add_space(8.0);
                ui.label(
                    RichText::new("RustyShare")
                        .size(23.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                        .size(13.5)
                        .color(palette.text_secondary),
                );
            });

            ui.add_space(14.0);
            ui.separator();
            ui.add_space(10.0);

            let log_path = current_session_log_path();
            let log_str = log_path.to_string_lossy().to_string();

            ui.label(
                RichText::new("Session Log File (AppData)")
                    .size(12.5)
                    .strong()
                    .color(palette.text_secondary),
            );
            ui.add_space(4.0);

            // `&mut &str` is natively read-only and fully selectable for mouse + Ctrl+C + context menu
            let mut readonly_slice = log_str.as_str();
            let path_resp = with_usage_tip(
                ui.add(
                    egui::TextEdit::singleline(&mut readonly_slice)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(ui.available_width()),
                ),
                "Active Session Log File",
                "Select and press Ctrl+C or right-click to copy, open, or reveal log.",
            );
            path_resp.context_menu(|ui| {
                ui.set_min_width(170.0);
                if with_usage_tip(
                    ui.button("Copy Log Path"),
                    "Copy Log Path",
                    "Copy the full file path of the current log to clipboard.",
                )
                .clicked()
                {
                    let _ = copy_text_to_clipboard(&log_str);
                    toast = Some("Copied session log path to clipboard");
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Open Log"),
                    "Open Log in Text Editor",
                    "Open in Notepad++ if installed, otherwise Windows Notepad.",
                )
                .clicked()
                {
                    toast = Some(win32_window::open_log_in_text_editor(&log_path));
                    ui.close_menu();
                }
                if with_usage_tip(
                    ui.button("Reveal Log in Explorer"),
                    "Reveal in Explorer",
                    "Highlight this log file inside Windows File Explorer.",
                )
                .clicked()
                {
                    win32_window::reveal_file_in_explorer(&log_path);
                    ui.close_menu();
                }
            });

            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if with_usage_tip(
                    ui.add(
                        egui::Button::new(RichText::new("Open Log").color(Color32::WHITE))
                            .fill(palette.accent),
                    ),
                    "Open Session Log",
                    "Open in Notepad++ if installed, otherwise Notepad, to inspect diagnostics/crashes.",
                )
                .clicked()
                {
                    toast = Some(win32_window::open_log_in_text_editor(&log_path));
                }

                if with_usage_tip(
                    ui.button("Reveal Log"),
                    "Reveal Log in Explorer",
                    "Open `%APPDATA%\\RustyShare\\logs` and select the active log file.",
                )
                .clicked()
                {
                    win32_window::reveal_file_in_explorer(&log_path);
                }

                if with_usage_tip(
                    ui.button("Copy Log Path"),
                    "Copy Log File Path",
                    "Copy the full path of this session log to clipboard.",
                )
                .clicked()
                {
                    let _ = copy_text_to_clipboard(&log_str);
                    toast = Some("Copied session log path to clipboard");
                }

                if with_usage_tip(
                    ui.button("Check Updates"),
                    "Check GitHub Releases",
                    "Queries GitHub Releases for newer RustyShare builds.",
                )
                .clicked()
                {
                    let status = match check_github_latest_release("fmoghaddampoor/RustyShare") {
                        Ok(info) if info.is_newer => {
                            win32_window::open_url_in_browser(&info.release_url);
                            format!("Update available: v{} (opened release page)", info.latest_version)
                        }
                        Ok(info) => format!("Up to date (latest: v{})", info.latest_version),
                        Err(err) => format!("Update check failed: {err}"),
                    };
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("about_update_status"), status));
                }
            });

            if let Some(status) = ctx.data(|d| d.get_temp::<String>(egui::Id::new("about_update_status"))) {
                ui.add_space(6.0);
                ui.label(RichText::new(status).size(12.0).color(palette.accent));
            }

            paint_bottom_right_resize_grip(ui, palette);
        });
    ctx.set_style(content_style);
    remember_dialog(layout, "about", placement);

    if let Some(ref resp) = win_resp {
        apply_dialog_drag_cursor(ctx, resp.response.rect);
    }
    *open = is_open;
    toast
}
