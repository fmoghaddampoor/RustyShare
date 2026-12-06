use crate::capture::copy_text_to_clipboard;
use crate::config::AppSettings;
use crate::ocr::{list_supported_ocr_languages, recognize_rgba_image, OcrLanguageInfo};
use crate::ui::about_dialog::{
    apply_dialog_drag_cursor, paint_bottom_right_resize_grip,
};
use crate::ui::window_layout::{remember_dialog, show_dialog};
use crate::ui::theme::{with_usage_tip, AppPalette};
use crate::ui::win32_window;
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};
use image::RgbaImage;

/// State for the built-in Windows OCR text extraction modal dialog.
pub struct OcrDialogState {
    pub open: bool,
    pub source_label: String,
    source_image: Option<RgbaImage>,
    selected_lang: Option<String>,
    available_languages: Vec<OcrLanguageInfo>,
    extracted_text: String,
    detected_language: String,
    error: Option<String>,
    auto_copied: bool,
}

impl Default for OcrDialogState {
    fn default() -> Self {
        Self::new()
    }
}

impl OcrDialogState {
    /// Creates an initially closed `OcrDialogState`.
    pub fn new() -> Self {
        Self {
            open: false,
            source_label: String::new(),
            source_image: None,
            selected_lang: None,
            available_languages: Vec::new(),
            extracted_text: String::new(),
            detected_language: String::new(),
            error: None,
            auto_copied: false,
        }
    }

    /// Sets the initial OCR language preference from persisted settings.
    pub fn set_preferred_language(&mut self, tag: Option<String>) {
        self.selected_lang = tag;
    }

    /// Runs OCR on `image` and opens the modal dialog displaying extracted text.
    pub fn run_on_image_with_prefs(
        &mut self,
        source_label: impl Into<String>,
        image: RgbaImage,
        preferred_lang: Option<&str>,
        auto_copy: bool,
    ) {
        self.available_languages = list_supported_ocr_languages();
        if self.selected_lang.is_none() && preferred_lang.is_some() {
            self.selected_lang = preferred_lang.map(|s| s.to_string());
        }
        self.source_label = source_label.into();
        self.source_image = Some(image);
        self.open = true;
        self.reprocess();
        if auto_copy && self.error.is_none() && !self.extracted_text.trim().is_empty() {
            let _ = copy_text_to_clipboard(&self.extracted_text);
            self.auto_copied = true;
        } else {
            self.auto_copied = false;
        }
    }

    /// Runs OCR on `image` and opens the modal dialog displaying extracted text.
    pub fn run_on_image(&mut self, source_label: impl Into<String>, image: RgbaImage) {
        self.run_on_image_with_prefs(source_label, image, None, false);
    }

    fn reprocess(&mut self) {
        let Some(ref img) = self.source_image else {
            return;
        };
        match recognize_rgba_image(img, self.selected_lang.as_deref()) {
            Ok(res) => {
                self.detected_language = res.language;
                self.extracted_text = res.full_text;
                self.error = None;
            }
            Err(err) => {
                self.extracted_text.clear();
                self.error = Some(err);
            }
        }
    }

    /// Renders the OCR modal window (movable & resizable inside the app) and returns an optional toast.
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        palette: &AppPalette,
        settings: &mut AppSettings,
    ) -> Option<&'static str> {
        if !self.open {
            return None;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            return None;
        }

        let mut toast: Option<&'static str> = if self.auto_copied {
            self.auto_copied = false;
            Some("OCR text auto-copied to clipboard")
        } else {
            None
        };
        let mut is_open = self.open;
        let mut close_clicked = false;
        let mut re_run = false;

        let window = egui::Window::new("RustyShare - OCR Text Recognition")
            .open(&mut is_open)
            .collapsible(false)
            .movable(true)
            .resizable(true)
            .min_size(Vec2::new(420.0, 300.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(16)),
            );
        let (win_resp, placement) = show_dialog(
            ctx, "ocr", settings.window_layout.dialogs.get("ocr").copied(), window, Vec2::new(620.0, 420.0),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.label(
                        RichText::new(format!("Source: {}", self.source_label))
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if with_usage_tip(
                            ui.button("Re-run OCR"),
                            "Re-run Windows OCR",
                            "Re-scan the source image using the currently selected OCR language.",
                        )
                        .clicked()
                        {
                            re_run = true;
                        }
                        let current_label = self
                            .selected_lang
                            .as_deref()
                            .and_then(|tag| {
                                self.available_languages
                                    .iter()
                                    .find(|l| l.tag.eq_ignore_ascii_case(tag))
                                    .map(|l| format!("{} [{}]", l.display_name, l.tag))
                            })
                            .unwrap_or_else(|| "Auto (Profile Language)".to_string());
                        let lang_combo = egui::ComboBox::from_id_salt("ocr_lang_combo")
                            .selected_text(current_label)
                            .width(235.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(self.selected_lang.is_none(), "Auto (Profile Language)")
                                    .clicked()
                                {
                                    self.selected_lang = None;
                                    settings.ocr_language = None;
                                    let _ = settings.save();
                                    re_run = true;
                                }
                                for lang in &self.available_languages {
                                    let sel = self.selected_lang.as_deref() == Some(lang.tag.as_str());
                                    let entry_label = if lang.installed {
                                        format!("{} [{}]", lang.display_name, lang.tag)
                                    } else {
                                        format!("{} [{}] (install pack)", lang.display_name, lang.tag)
                                    };
                                    if ui.selectable_label(sel, entry_label).clicked() {
                                        self.selected_lang = Some(lang.tag.clone());
                                        settings.ocr_language = Some(lang.tag.clone());
                                        let _ = settings.save();
                                        re_run = true;
                                    }
                                }
                            });
                        with_usage_tip(
                            lang_combo.response,
                            "OCR Recognition Language",
                            "Choose an installed Windows OCR language pack; automatically re-runs scan.",
                        );
                    });
                });

                let missing_tag = self.selected_lang.as_deref().filter(|tag| {
                    self.available_languages
                        .iter()
                        .any(|l| l.tag.eq_ignore_ascii_case(tag) && !l.installed)
                });
                if let Some(tag) = missing_tag {
                    let tag_owned = tag.to_string();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Selected Windows OCR pack not installed locally.")
                                .size(12.0)
                                .color(palette.warning),
                        );
                        if with_usage_tip(
                            ui.button("Install Pack (Admin)"),
                            "Install Windows OCR Language Pack",
                            "Launch elevated installer to add OCR capability for this language.",
                        )
                        .clicked()
                        {
                            win32_window::install_ocr_language_pack_elevated(&tag_owned);
                            toast = Some("Launched elevated Windows OCR pack installer");
                        }
                        if with_usage_tip(
                            ui.button("Windows Settings..."),
                            "Open Windows Language Settings",
                            "Manage Windows speech/OCR language packs in System Settings.",
                        )
                        .clicked()
                        {
                            let _ = std::process::Command::new("explorer.exe")
                                .arg("ms-settings:regionlanguage")
                                .spawn();
                        }
                        if with_usage_tip(
                            ui.button("Refresh"),
                            "Refresh Language Packs",
                            "Re-check installed Windows OCR packs and re-run recognition.",
                        )
                        .clicked()
                        {
                            self.available_languages = list_supported_ocr_languages();
                            re_run = true;
                        }
                    });
                }

                ui.add_space(8.0);
                if let Some(ref err) = self.error {
                    ui.colored_label(palette.danger, err);
                } else if self.extracted_text.trim().is_empty() {
                    ui.label(
                        RichText::new("No text detected in the selected image.")
                            .color(palette.text_secondary),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("Detected ({}) — editable text:", self.detected_language))
                            .size(12.0)
                            .color(palette.text_secondary),
                    );
                }

                ui.add_space(6.0);
                let text_h = (ui.available_height() - 44.0).max(160.0);
                egui::ScrollArea::vertical()
                    .max_height(text_h)
                    .show(ui, |ui| {
                        let txt = ui.add_sized(
                            Vec2::new(ui.available_width(), text_h),
                            egui::TextEdit::multiline(&mut self.extracted_text)
                                .font(egui::TextStyle::Monospace),
                        );
                        with_usage_tip(
                            txt,
                            "Extracted OCR Text",
                            "Edit recognized text inline if needed, or press Copy All Text below.",
                        );
                    });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.extracted_text.is_empty(), egui::Button::new("Join lines")).clicked() {
                        self.extracted_text = self.extracted_text.split_whitespace().collect::<Vec<_>>().join(" ");
                    }
                    if let Some(url) = ocr_service_link(
                        "https://translate.google.com/?sl=auto&tl=en&text={text}&op=translate",
                        &self.extracted_text,
                    ) {
                        ui.hyperlink_to("Translate", url);
                    }
                    if let Some(url) = ocr_service_link(&settings.ocr_service_url, &self.extracted_text) {
                        ui.hyperlink_to("Open custom service", url);
                    }
                    let service_settings = ui.menu_button("OCR service settings", |ui| {
                        if ui.add(egui::TextEdit::singleline(&mut settings.ocr_service_url)
                            .hint_text("https://example.com/?q={text}")
                            .desired_width(270.0)).changed()
                        {
                            let _ = settings.save();
                        }
                    });
                    with_usage_tip(
                        service_settings.response,
                        "Set a web service for recognized text",
                        "Enter a URL template with {text} where the recognized text should go.",
                    );
                    if with_usage_tip(
                        ui.add(
                            egui::Button::new(RichText::new("Copy All Text").color(Color32::WHITE))
                                .fill(palette.accent),
                        ),
                        "Copy All OCR Text",
                        "Copy the full recognized text block to the clipboard.",
                    )
                    .clicked()
                    {
                        let _ = copy_text_to_clipboard(&self.extracted_text);
                        toast = Some("Copied OCR text to clipboard");
                    }
                    if with_usage_tip(
                        ui.button("Close"),
                        "Close OCR Window",
                        "Dismiss OCR dialog (shortcut: Esc).",
                    )
                    .clicked()
                    {
                        close_clicked = true;
                    }
                });

                paint_bottom_right_resize_grip(ui, palette);
            });
        remember_dialog(&mut settings.window_layout, "ocr", placement);

        if let Some(ref resp) = win_resp {
            apply_dialog_drag_cursor(ctx, resp.response.rect);
        }
        self.open = is_open && !close_clicked;
        if re_run {
            self.reprocess();
        }
        toast
    }
}

fn ocr_service_link(template: &str, extracted_text: &str) -> Option<String> {
    let template = template.trim();
    if extracted_text.trim().is_empty() || !template.starts_with("https://") || !template.contains("{text}") {
        return None;
    }
    Some(template.replace("{text}", &crate::uploader::crypto::url_encode(extracted_text)))
}
