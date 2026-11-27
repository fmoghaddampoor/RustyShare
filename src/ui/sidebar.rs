use crate::config::AppSettings;
use crate::history::MediaFilter;
use crate::ui::icons::{paint_sidebar_icon, SidebarIcon};
use crate::ui::theme::{styled_checkbox, AppPalette};
use egui::{CornerRadius, RichText, Stroke, Ui, Vec2};

/// Active page inside the RustyShare main dashboard window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardPage {
    Home,
    History(MediaFilter),
    Viewer(String),
    Editor,
    Hotkeys,
    Settings,
}

/// Action emitted by the left navigation sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    CaptureRegion,
    CaptureFullscreen,
    CaptureActiveWindow,
    OcrRegion,
    ColorPicker,
    RepeatLastRegion,
    RecordVideoRegion,
    RecordVideoFullscreen,
    RecordGifRegion,
    StopRecording,
    OpenImageEditor,
    OpenScreenshotsFolder,
    OpenAbout,
    Navigate(DashboardPage),
    SaveSettings,
}

/// Renders the left sidebar navigation panel with bespoke RustyShare vector icons.
pub fn render_sidebar(
    ui: &mut Ui,
    palette: &AppPalette,
    current_page: &DashboardPage,
    settings: &mut AppSettings,
    is_recording: bool,
    capture_delay_secs: &mut u64,
    has_last_region: bool,
) -> Option<SidebarEvent> {
    let mut event: Option<SidebarEvent> = None;

    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
    ui.add_space(4.0);

    section_label(ui, palette, "CAPTURE");
    if sidebar_button(ui, palette, SidebarIcon::CaptureRegion, "Capture Region", false) {
        event = Some(SidebarEvent::CaptureRegion);
    }
    if has_last_region
        && sidebar_button(ui, palette, SidebarIcon::CaptureRegion, "Repeat Last Region", false)
    {
        event = Some(SidebarEvent::RepeatLastRegion);
    }
    if sidebar_button(ui, palette, SidebarIcon::CaptureFullscreen, "Capture Fullscreen", false) {
        event = Some(SidebarEvent::CaptureFullscreen);
    }
    if sidebar_button(ui, palette, SidebarIcon::CaptureActiveWindow, "Capture Active Window", false) {
        event = Some(SidebarEvent::CaptureActiveWindow);
    }
    if sidebar_button(ui, palette, SidebarIcon::OcrRegion, "OCR Text (Region)", false) {
        event = Some(SidebarEvent::OcrRegion);
    }
    if sidebar_button(ui, palette, SidebarIcon::CaptureRegion, "Screen Color Picker", false) {
        event = Some(SidebarEvent::ColorPicker);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(
            RichText::new("Delay:")
                .size(11.5)
                .color(palette.text_secondary),
        );
        for d in [0u64, 3, 5] {
            let active = *capture_delay_secs == d;
            let pill = egui::Button::new(
                RichText::new(format!("{d}s"))
                    .size(11.0)
                    .color(if active {
                        egui::Color32::WHITE
                    } else {
                        palette.text_primary
                    }),
            )
            .fill(if active {
                palette.accent
            } else {
                palette.card_bg
            })
            .stroke(Stroke::new(
                1.0_f32,
                if active {
                    palette.accent
                } else {
                    palette.card_border
                },
            ))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(30.0, 20.0));
            if ui.add(pill).on_hover_text("Capture countdown delay").clicked() {
                *capture_delay_secs = d;
            }
        }
    });

    ui.add_space(4.0);
    section_label(ui, palette, "RECORDING");
    if !is_recording {
        if sidebar_button(ui, palette, SidebarIcon::RecordVideoRegion, "Record Video (Region)", false) {
            event = Some(SidebarEvent::RecordVideoRegion);
        }
        if sidebar_button(ui, palette, SidebarIcon::RecordVideoScreen, "Record Video (Screen)", false) {
            event = Some(SidebarEvent::RecordVideoFullscreen);
        }
        if sidebar_button(ui, palette, SidebarIcon::RecordGif, "Record GIF (Region)", false) {
            event = Some(SidebarEvent::RecordGifRegion);
        }
    } else {
        let stop_btn = egui::Button::new(
            RichText::new("Stop Recording")
                .color(egui::Color32::WHITE)
                .strong(),
        )
        .fill(palette.danger)
        .min_size(Vec2::new(ui.available_width(), 30.0));
        if ui.add(stop_btn).clicked() {
            event = Some(SidebarEvent::StopRecording);
        }
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    section_label(ui, palette, "LIBRARY & TOOLS");
    let is_home = matches!(current_page, DashboardPage::Home);
    if sidebar_button(ui, palette, SidebarIcon::HomeShortcuts, "Shortcuts (Home)", is_home) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Home));
    }
    let is_all = matches!(current_page, DashboardPage::History(MediaFilter::All));
    if sidebar_button(ui, palette, SidebarIcon::History, "History", is_all) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::All,
        )));
    }
    let is_img = matches!(current_page, DashboardPage::History(MediaFilter::Images));
    if sidebar_button(ui, palette, SidebarIcon::ImageHistory, "Image history", is_img) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Images,
        )));
    }
    let is_gif = matches!(current_page, DashboardPage::History(MediaFilter::Gifs));
    if sidebar_button(ui, palette, SidebarIcon::GifHistory, "GIF history", is_gif) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Gifs,
        )));
    }
    let is_vid = matches!(current_page, DashboardPage::History(MediaFilter::Videos));
    if sidebar_button(ui, palette, SidebarIcon::VideoHistory, "Video history", is_vid) {
        event = Some(SidebarEvent::Navigate(DashboardPage::History(
            MediaFilter::Videos,
        )));
    }
    let is_editor = matches!(current_page, DashboardPage::Editor);
    if sidebar_button(ui, palette, SidebarIcon::ImageEditor, "Image Editor...", is_editor) {
        event = Some(SidebarEvent::OpenImageEditor);
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    section_label(ui, palette, "AFTER CAPTURE");
    let mut changed = false;
    changed |= styled_checkbox(
        ui,
        palette,
        &mut settings.after_capture.copy_image_to_clipboard,
        "Copy image to clipboard",
    )
    .changed();
    changed |= styled_checkbox(
        ui,
        palette,
        &mut settings.after_capture.save_image_to_file,
        "Save image to file",
    )
    .changed();
    changed |= styled_checkbox(
        ui,
        palette,
        &mut settings.after_capture.open_in_editor,
        "Open in image editor",
    )
    .changed();
    if changed && event.is_none() {
        event = Some(SidebarEvent::SaveSettings);
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    section_label(ui, palette, "CONFIGURATION");
    let is_settings = matches!(current_page, DashboardPage::Settings);
    if sidebar_button(ui, palette, SidebarIcon::Settings, "Application settings...", is_settings) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Settings));
    }
    let is_hotkeys = matches!(current_page, DashboardPage::Hotkeys);
    if sidebar_button(ui, palette, SidebarIcon::Hotkeys, "Hotkey settings...", is_hotkeys) {
        event = Some(SidebarEvent::Navigate(DashboardPage::Hotkeys));
    }
    if sidebar_button(ui, palette, SidebarIcon::Folder, "Screenshots folder...", false) {
        event = Some(SidebarEvent::OpenScreenshotsFolder);
    }
    if sidebar_button(ui, palette, SidebarIcon::About, "About...", false) {
        event = Some(SidebarEvent::OpenAbout);
    }

    event
}

fn section_label(ui: &mut Ui, palette: &AppPalette, title: &str) {
    ui.label(
        RichText::new(title)
            .size(10.5)
            .strong()
            .color(palette.text_secondary),
    );
}

fn sidebar_button(
    ui: &mut Ui,
    palette: &AppPalette,
    icon: SidebarIcon,
    text: &str,
    active: bool,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
    let fill = if active {
        palette.accent
    } else if resp.hovered() {
        palette.hover_bg
    } else {
        egui::Color32::TRANSPARENT
    };
    let fg = if active {
        egui::Color32::WHITE
    } else {
        palette.text_primary
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), fill);
    if active {
        painter.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, palette.card_border),
            egui::StrokeKind::Inside,
        );
    }

    let icon_rect = egui::Rect::from_min_size(
        rect.min + Vec2::new(8.0, 5.0),
        Vec2::new(18.0, 18.0),
    );
    paint_sidebar_icon(painter, icon_rect, icon, fg);
    painter.text(
        egui::Pos2::new(rect.min.x + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(13.0),
        fg,
    );

    resp.clicked()
}