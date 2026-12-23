//! GPUI Tools & Utilities workspace with sixteen tool tabs.

use crate::app::{RustyShareCore, ToolsTab};
use crate::capture::copy_text_to_clipboard;
use crate::config::ImageFormatSetting;
use crate::tools::{
    apply_dns_preset, apply_effect_stack, batch_convert_images, compute_file_hashes,
    decode_qr_from_image, format_color_variants, generate_directory_index, generate_qr_image,
    list_network_adapters, render_code_snippet_image, split_image_grid, DnsPreset,
    ImageEffectLayer, IndexFormat, WatermarkCorner,
};
use crate::ui::dashboard::{card_section, empty_state, page_header, setting_row, DashboardView};
use crate::ui::gpui_image::rgba_to_render_image;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::settings_page::stepper_row;
use crate::ui::widgets::{
    accent_button, body, chip_button, danger_button, help_tooltip, muted, slider_bar,
    status_badge, stepper, styled_button,
};
use crate::uploader::UploadTaskStatus;
use gpui::{div, img, prelude::*, px, AnyElement, Context, FontWeight, ObjectFit, SharedString};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;

/// UI-only state for the Tools workspace (persisted across tab switches while the app runs).
pub struct ToolsUiState {
    pub preview_rev: u64,
    pub combine_vertical: bool,
    pub combine_spacing: u32,
    pub split_source: Option<(String, RgbaImage)>,
    pub split_rows: u32,
    pub split_cols: u32,
    pub batch_inputs: Vec<PathBuf>,
    pub batch_format_idx: usize,
    pub batch_max_width: u32,
    pub hash_path: Option<PathBuf>,
    pub hash_compare: String,
    pub index_dir: Option<PathBuf>,
    pub index_depth: usize,
    pub index_hidden: bool,
    pub index_format_idx: usize,
    pub code_dark: bool,
}

impl Default for ToolsUiState {
    fn default() -> Self {
        Self {
            preview_rev: 0,
            combine_vertical: true,
            combine_spacing: 8,
            split_source: None,
            split_rows: 2,
            split_cols: 2,
            batch_inputs: Vec::new(),
            batch_format_idx: 0,
            batch_max_width: 0,
            hash_path: None,
            hash_compare: String::new(),
            index_dir: None,
            index_depth: 3,
            index_hidden: false,
            index_format_idx: 0,
            code_dark: true,
        }
    }
}

fn load_last_capture(core: &mut RustyShareCore) -> Option<(String, RgbaImage)> {
    let latest = core.history.latest_image().cloned()?;
    match image::open(&latest.file_path) {
        Ok(img) => Some((latest.file_name, img.to_rgba8())),
        Err(err) => {
            core.set_status(format!("Could not load last capture: {err}"));
            None
        }
    }
}

impl DashboardView {
    fn preview_panel(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (tab, rev, img_opt) = {
            let c = self.core.read(cx);
            let img = match c.tools_tab {
                ToolsTab::QrCode => c.tools_qr_image.as_ref(),
                ToolsTab::Effects => c.tools_effect_preview.as_ref().or(c.tools_effect_source.as_ref()),
                ToolsTab::Combine | ToolsTab::CodeShot | ToolsTab::Split => c.tools_preview_image.as_ref(),
                ToolsTab::BackgroundRemover => c.tools_background_preview.as_ref().or(c.tools_background_image.as_ref().map(|(_, i)| i)),
                ToolsTab::PhotoEditor => c.tools_photo_preview.as_ref().or(c.tools_photo_source.as_ref().map(|(_, i)| i)),
                _ => None,
            };
            (c.tools_tab, c.tools_ui.preview_rev, img.cloned())
        };
        let Some(preview_img) = img_opt else {
            return empty_state("No preview yet — choose an image or generate one above.", palette).into_any_element();
        };
        if self.tool_preview_cache.as_ref().map(|(key, _)| *key) != Some((tab, rev)) {
            self.tool_preview_cache = Some(((tab, rev), rgba_to_render_image(&preview_img)));
        }
        let render = self.tool_preview_cache.as_ref().map(|(_, r)| Arc::clone(r));
        let core_save = self.core.clone();
        let core_copy = self.core.clone();
        let core_pin = self.core.clone();
        let img_for_save = preview_img.clone();
        let img_for_copy = preview_img.clone();
        let img_for_pin = preview_img.clone();

        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        accent_button("tool-preview-save", "Save to History", palette).on_click(move |_, _, cx| {
                            let img = img_for_save.clone();
                            core_save.update(cx, |core, cx| {
                                match core.save_tool_image(img, false) {
                                    Ok(entry) => core.set_status(format!("Saved {}", entry.file_name)),
                                    Err(err) => core.set_status(format!("Save failed: {err}")),
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        styled_button("tool-preview-copy", "Copy Image", palette).on_click(move |_, _, cx| {
                            let _ = crate::capture::copy_image_to_clipboard(&img_for_copy);
                            core_copy.update(cx, |core, cx| {
                                core.set_status("Copied tool image to clipboard");
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        styled_button("tool-preview-pin", "Pin to Screen", palette).on_click(move |_, _, cx| {
                            let img = img_for_pin.clone();
                            core_pin.update(cx, |core, cx| {
                                core.pin_image(img, "Tool output".to_string());
                                cx.notify();
                            });
                        }),
                    )
                    .child(muted(format!("{} × {} px", preview_img.width(), preview_img.height()), palette)),
            );
        if let Some(render) = render {
            panel = panel.child(
                div()
                    .w_full()
                    .h(px(300.0))
                    .rounded_lg()
                    .overflow_hidden()
                    .bg(palette.input_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .child(img(render).size_full().object_fit(ObjectFit::Contain)),
            );
        }
        panel.into_any_element()
    }

    pub(crate) fn render_tools_page(
        &mut self,
        palette: &AppPalette,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.core.read(cx).tools_tab;

        // Horizontal wrapped tab strip, matching the original Tools & Utilities layout.
        let mut tab_strip = div().flex().flex_wrap().gap(px(6.0));
        for t in ToolsTab::all() {
            let core_t = self.core.clone();
            let target = *t;
            let active = tab == target;
            let fg = if active { rgb_u8(255, 255, 255) } else { palette.text_primary };
            let sub_fg = if active { rgba_u8(255, 255, 255, 210) } else { palette.text_secondary };
            let hover = if active { palette.accent_hover() } else { palette.hover_bg };
            tab_strip = tab_strip.child(
                div()
                    .id(SharedString::from(format!("tools-tab-{:?}", target)))
                    .tooltip(help_tooltip(palette, format!("tools-tab-{:?}", target)))
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded_md()
                    .bg(if active { palette.accent } else { palette.card_bg })
                    .border_1()
                    .border_color(if active { palette.accent } else { palette.card_border })
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(move |_, _, cx| {
                        core_t.update(cx, |core, cx| {
                            core.tools_tab = target;
                            core.inline_edit = None;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(target.label()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(sub_fg)
                            .child(target.subtitle()),
                    ),
            );
        }

        let content: AnyElement = match tab {
            ToolsTab::QrCode => self.render_tools_qr(palette, cx),
            ToolsTab::Effects => self.render_tools_effects(palette, cx),
            ToolsTab::Colors => self.render_tools_colors(palette, cx),
            ToolsTab::Combine => self.render_tools_combine(palette, cx),
            ToolsTab::Split => self.render_tools_split(palette, cx),
            ToolsTab::BatchConvert => self.render_tools_batch(palette, cx),
            ToolsTab::HashCheck => self.render_tools_hash(palette, cx),
            ToolsTab::DirIndexer => self.render_tools_index(palette, cx),
            ToolsTab::Ocr => self.render_tools_ocr(palette, cx),
            ToolsTab::CodeShot => self.render_tools_code(palette, cx),
            ToolsTab::DnsChanger => self.render_tools_dns(palette, cx),
            ToolsTab::Network => self.render_tools_network(palette, cx),
            ToolsTab::AutoCapture => self.render_tools_autocapture(palette, cx),
            ToolsTab::BackgroundRemover => self.render_tools_bgremover(palette, cx),
            ToolsTab::PhotoEditor => self.render_tools_photo(palette, cx),
            ToolsTab::UploadQueue => self.render_tools_upload_queue(palette, cx),
        };

        let status = self.core.read(cx).tools_status.clone();

        div()
            .id("tools-scroll")
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(14.0))
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(
                div()
                    .text_size(px(20.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(palette.text_primary)
                    .child("Tools & Image Utilities"),
            )
            .child(tab_strip)
            .when_some(status, |d, msg| {
                d.child(
                    div()
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded_md()
                        .bg(palette.subtle_bg())
                        .border_1()
                        .border_color(palette.card_border)
                        .child(body(msg, palette)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .w_full()
                    .p(px(16.0))
                    .rounded_lg()
                    .bg(palette.card_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .child(content),
            )
            .into_any_element()
    }

    // ---- QR Code ----
    fn render_tools_qr(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (text, decode) = {
            let c = self.core.read(cx);
            (c.tools_qr_text.clone(), c.tools_qr_decode.clone())
        };
        let core_gen = self.core.clone();
        let core_file = self.core.clone();
        let core_scan = self.core.clone();
        let text_for_gen = text.clone();
        let mut decode_list = div().flex().flex_col().gap(px(4.0));
        match &decode {
            Some(Ok(items)) if !items.is_empty() => {
                for (i, item) in items.iter().enumerate() {
                    let core_cp = self.core.clone();
                    let value = item.clone();
                    decode_list = decode_list.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded_md()
                            .bg(palette.subtle_bg())
                            .child(div().text_size(px(12.0)).text_color(palette.text_primary).child(format!("{}. {}", i + 1, item)))
                            .child(chip_button(SharedString::from(format!("qr-copy-{i}")), "Copy", palette, false).on_click(move |_, _, cx| {
                                let _ = copy_text_to_clipboard(&value);
                                core_cp.update(cx, |core, cx| {
                                    core.set_status("Copied QR payload to clipboard");
                                    cx.notify();
                                });
                            })),
                    );
                }
            }
            Some(Ok(_)) => {
                decode_list = decode_list.child(muted("No QR codes were found in the image.", palette));
            }
            Some(Err(err)) => {
                decode_list = decode_list.child(muted(format!("Decode failed: {err}"), palette));
            }
            None => {
                decode_list = decode_list.child(muted("Decode a QR code from a file or capture a screen region.", palette));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("QR Code Generator", Some("Type text or a URL and generate a QR code image.".into()), palette)
                    .child(setting_row(
                        "Content",
                        "The text encoded into the QR code",
                        palette,
                        div().w(px(340.0)).child(self.editable_field("tools-qr-text", "tools.qr_text", &text, &text, "https://example.com", false, palette, cx)),
                    ))
                    .child(
                        div().flex().items_center().gap(px(6.0)).child(
                            accent_button("qr-generate", "Generate QR Code", palette).on_click(move |_, _, cx| {
                                let text = text_for_gen.clone();
                                core_gen.update(cx, |core, cx| {
                                    match generate_qr_image(text.trim(), 8) {
                                        Ok(img) => {
                                            core.tools_qr_image = Some(img);
                                            core.tools_ui.preview_rev += 1;
                                            core.tools_status = Some("Generated QR code".to_string());
                                        }
                                        Err(err) => core.tools_status = Some(format!("QR generation failed: {err}")),
                                    }
                                    cx.notify();
                                });
                            }),
                        ),
                    ),
            )
            .child(
                card_section("QR Code Decoder", Some("Read QR codes from image files or directly from the screen.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(styled_button("qr-decode-file", "Decode Image File...", palette).on_click(move |_, _, cx| {
                                let core_file = core_file.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    let result = image::open(&path)
                                        .map_err(|e| format!("Could not open image: {e}"))
                                        .and_then(|img| decode_qr_from_image(&img.to_rgba8()));
                                    if let Ok(list) = &result {
                                        if let Some(first) = list.first() {
                                            let _ = copy_text_to_clipboard(first);
                                        }
                                    }
                                    core_file.update(cx, |core, cx| {
                                        core.tools_qr_decode = Some(result);
                                        core.tools_status = Some("Decoded QR code from file".to_string());
                                        cx.notify();
                                    });
                                });
                            }))
                            .child(accent_button("qr-scan-screen", "Scan QR from Screen", palette).on_click(move |_, _, cx| {
                                core_scan.update(cx, |core, cx| {
                                    core.open_capture_overlay(crate::ui::capture_overlay_gpui::CapturePurpose::ScanQrRegion);
                                    cx.notify();
                                });
                            })),
                    )
                    .child(decode_list),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Effects ----
    fn render_tools_effects(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (has_source, preset_enabled, layers, preview_rev) = {
            let c = self.core.read(cx);
            (
                c.tools_effect_source.is_some(),
                c.settings.image_effect_preset.enabled,
                c.settings.effect_layers.clone(),
                c.tools_ui.preview_rev,
            )
        };
        let _ = preview_rev;
        let core_pick = self.core.clone();
        let core_last = self.core.clone();
        let core_apply = self.core.clone();
        let core_toggle = self.core.clone();
        let core_reset = self.core.clone();
        let core_add_wm = self.core.clone();
        let core_add_gray = self.core.clone();
        let core_add_blur = self.core.clone();
        let core_add_pix = self.core.clone();
        let core_add_vig = self.core.clone();
        let core_add_inv = self.core.clone();

        let mut layer_list = div().flex().flex_col().gap(px(4.0));
        if layers.is_empty() {
            layer_list = layer_list.child(muted("No effect layers yet.", palette));
        }
        for (idx, layer) in layers.iter().enumerate() {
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
                    .child(chip_button(SharedString::from(format!("teff-del-{idx}")), "Remove", palette, false).on_click(move |_, _, cx| {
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

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Image Effects Stack", Some("Pick an image, stack ShareX-style layers, preview, then save or pin.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("teff-pick", "Choose Image...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    if let Ok(img) = image::open(&path) {
                                        let rgba = img.to_rgba8();
                                        core_pick.update(cx, |core, cx| {
                                            core.tools_effect_source = Some(rgba);
                                            core.tools_effect_preview = None;
                                            core.tools_ui.preview_rev += 1;
                                            core.tools_status = Some(format!("Loaded {}", path.display()));
                                            cx.notify();
                                        });
                                    }
                                });
                            }))
                            .child(styled_button("teff-last", "Use Last Capture", palette).on_click(move |_, _, cx| {
                                core_last.update(cx, |core, cx| {
                                    if let Some((name, rgba)) = load_last_capture(core) {
                                        core.tools_effect_source = Some(rgba);
                                        core.tools_effect_preview = None;
                                        core.tools_ui.preview_rev += 1;
                                        core.tools_status = Some(format!("Loaded {name}"));
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-preset", "Preset Frame (border/padding)", palette, preset_enabled).on_click(move |_, _, cx| {
                                core_toggle.update(cx, |core, cx| {
                                    core.settings.image_effect_preset.enabled = !core.settings.image_effect_preset.enabled;
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(accent_button("teff-apply", "Apply & Preview", palette).on_click(move |_, _, cx| {
                                core_apply.update(cx, |core, cx| {
                                    if let Some(src) = core.tools_effect_source.clone() {
                                        let out = apply_effect_stack(&src, &core.settings.image_effect_preset, &core.settings.effect_layers);
                                        core.tools_effect_preview = Some(out);
                                        core.tools_ui.preview_rev += 1;
                                        core.tools_status = Some("Applied effect stack".to_string());
                                    } else {
                                        core.tools_status = Some("Choose an image first".to_string());
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("teff-reset", "Clear Preview", palette).on_click(move |_, _, cx| {
                                core_reset.update(cx, |core, cx| {
                                    core.tools_effect_preview = None;
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            })),
                    )
                    .child(layer_list)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(5.0))
                            .child(chip_button("teff-add-grayscale", "+ Grayscale", palette, false).on_click(move |_, _, cx| {
                                core_add_gray.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::Grayscale);
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-add-invert", "+ Invert", palette, false).on_click(move |_, _, cx| {
                                core_add_inv.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::Invert);
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-add-blur", "+ Blur", palette, false).on_click(move |_, _, cx| {
                                core_add_blur.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::Blur { sigma: 3.0 });
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-add-pixelate", "+ Pixelate", palette, false).on_click(move |_, _, cx| {
                                core_add_pix.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::Pixelate { block_size: 12 });
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-add-vignette", "+ Vignette", palette, false).on_click(move |_, _, cx| {
                                core_add_vig.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::Vignette { strength: 0.4 });
                                    core.persist_settings();
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("teff-add-watermark", "+ Watermark", palette, false).on_click(move |_, _, cx| {
                                core_add_wm.update(cx, |core, cx| {
                                    core.settings.effect_layers.push(ImageEffectLayer::TextWatermark {
                                        text: core.settings.after_capture.watermark_text.clone(),
                                        font_size: 22.0,
                                        color: [255, 255, 255, 200],
                                        corner: WatermarkCorner::BottomRight,
                                        margin: 18,
                                    });
                                    core.persist_settings();
                                    cx.notify();
                                });
                            })),
                    )
                    .when(!has_source, |d| d.child(muted("Load an image to enable previewing.", palette))),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Colors ----
    fn render_tools_colors(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (rgb, history) = {
            let c = self.core.read(cx);
            (c.tools_color_rgb, c.tools_color_history.clone())
        };
        let variants = format_color_variants(rgb);
        let hex = variants.hex.clone();
        let core_pick = self.core.clone();
        let core_edit_hex = self.core.clone();
        let rows: Vec<(&str, String)> = vec![
            ("HEX", variants.hex.clone()),
            ("RGB", variants.rgb.clone()),
            ("HSL", variants.hsl.clone()),
            ("HSV", variants.hsv.clone()),
            ("CMYK", variants.cmyk.clone()),
            ("Decimal", variants.decimal.to_string()),
        ];
        let mut variant_list = div().flex().flex_col().gap(px(4.0));
        for (label, value) in rows {
            let core_cp = self.core.clone();
            let val = value.clone();
            variant_list = variant_list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(div().w(px(64.0)).child(muted(label, palette)))
                            .child(div().text_size(px(12.5)).text_color(palette.text_primary).child(value)),
                    )
                    .child(chip_button(SharedString::from(format!("color-copy-{label}")), "Copy", palette, false).on_click(move |_, _, cx| {
                        let _ = copy_text_to_clipboard(&val);
                        core_cp.update(cx, |core, cx| {
                            core.set_status(format!("Copied {label} value"));
                            cx.notify();
                        });
                    })),
            );
        }
        let mut swatches = div().flex().items_center().flex_wrap().gap(px(5.0));
        for (i, col) in history.iter().enumerate() {
            let core_sw = self.core.clone();
            let col = *col;
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("color-hist-{i}")))
                    .tooltip(help_tooltip(palette, "color-hist-"))
                    .size(px(22.0))
                    .rounded_sm()
                    .bg(rgb_u8(col[0], col[1], col[2]))
                    .border_1()
                    .border_color(palette.card_border)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        core_sw.update(cx, |core, cx| {
                            core.tools_color_rgb = col;
                            cx.notify();
                        });
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Color Picker & Converter", Some("Sample a pixel from the screen or type a hex value to see every color format.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .size(px(44.0))
                                    .rounded_md()
                                    .bg(rgb_u8(rgb[0], rgb[1], rgb[2]))
                                    .border_1()
                                    .border_color(palette.card_border),
                            )
                            .child(div().w(px(160.0)).child(self.editable_field("tools-color-hex", "tools.color_hex", &hex, &hex, "#2F7CF6", false, palette, cx)))
                            .child(accent_button("color-pick-screen", "Pick from Screen", palette).on_click(move |_, _, cx| {
                                core_pick.update(cx, |core, cx| {
                                    core.open_capture_overlay(crate::ui::capture_overlay_gpui::CapturePurpose::ColorPicker);
                                    cx.notify();
                                });
                            })),
                    )
                    .child(variant_list)
                    .child(div().flex().flex_col().gap(px(4.0)).child(muted("Recent colors", palette)).child(swatches))
                    .child(
                        div().flex().items_center().gap(px(6.0)).child(
                            styled_button("color-copy-hex", "Copy Hex", palette).on_click(move |_, _, cx| {
                                let _ = copy_text_to_clipboard(&hex);
                                core_edit_hex.update(cx, |core, cx| {
                                    core.set_status("Copied hex color");
                                    cx.notify();
                                });
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    // ---- Combine ----
    fn render_tools_combine(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (items, vertical, spacing) = {
            let c = self.core.read(cx);
            (
                c.tools_combine_images.iter().map(|(n, i)| (n.clone(), i.width(), i.height())).collect::<Vec<_>>(),
                c.tools_ui.combine_vertical,
                c.tools_ui.combine_spacing,
            )
        };
        let core_add = self.core.clone();
        let core_add_last = self.core.clone();
        let core_dir = self.core.clone();
        let core_run = self.core.clone();
        let core_clear = self.core.clone();
        let mut list = div().flex().flex_col().gap(px(4.0));
        if items.is_empty() {
            list = list.child(muted("No images queued. Add two or more images to combine.", palette));
        }
        for (i, (name, w, h)) in items.iter().enumerate() {
            let core_del = self.core.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .child(body(format!("{}. {name} ({w}×{h})", i + 1), palette))
                    .child(chip_button(SharedString::from(format!("combine-del-{i}")), "Remove", palette, false).on_click(move |_, _, cx| {
                        core_del.update(cx, |core, cx| {
                            if i < core.tools_combine_images.len() {
                                core.tools_combine_images.remove(i);
                            }
                            cx.notify();
                        });
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Image Combiner", Some("Stitch multiple images side-by-side or stacked vertically.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("combine-add", "Add Images...", palette).on_click(move |_, _, cx| {
                                let core_add = core_add.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_files(), move |paths, cx| {
                                    core_add.update(cx, |core, cx| {
                                        for path in paths {
                                            if let Ok(img) = image::open(&path) {
                                                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                                                core.tools_combine_images.push((name, img.to_rgba8()));
                                            }
                                        }
                                        cx.notify();
                                    });
                                });
                            }))
                            .child(styled_button("combine-add-last", "Add Last Capture", palette).on_click(move |_, _, cx| {
                                core_add_last.update(cx, |core, cx| {
                                    if let Some((name, rgba)) = load_last_capture(core) {
                                        core.tools_combine_images.push((name, rgba));
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("combine-dir", if vertical { "Direction: Vertical" } else { "Direction: Horizontal" }, palette, false).on_click(move |_, _, cx| {
                                core_dir.update(cx, |core, cx| {
                                    core.tools_ui.combine_vertical = !core.tools_ui.combine_vertical;
                                    cx.notify();
                                });
                            }))
                            .child(accent_button("combine-run", "Combine & Preview", palette).on_click(move |_, _, cx| {
                                core_run.update(cx, |core, cx| {
                                    let v = core.tools_ui.combine_vertical;
                                    let sp = core.tools_ui.combine_spacing;
                                    match core.combine_tool_images(v, sp) {
                                        Ok(()) => {
                                            core.tools_ui.preview_rev += 1;
                                            core.tools_status = Some("Combined images".to_string());
                                        }
                                        Err(err) => core.tools_status = Some(err),
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("combine-clear", "Clear Queue", palette).on_click(move |_, _, cx| {
                                core_clear.update(cx, |core, cx| {
                                    core.tools_combine_images.clear();
                                    cx.notify();
                                });
                            })),
                    )
                    .child(list)
                    .child(muted(format!("Spacing: {spacing}px"), palette)),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Split ----
    fn render_tools_split(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (source_name, rows, cols, pieces) = {
            let c = self.core.read(cx);
            (
                c.tools_ui.split_source.as_ref().map(|(n, i)| format!("{n} ({}×{})", i.width(), i.height())),
                c.tools_ui.split_rows,
                c.tools_ui.split_cols,
                c.tools_split_images.iter().map(|(n, i)| format!("{n} ({}×{})", i.width(), i.height())).collect::<Vec<_>>(),
            )
        };
        let core_pick = self.core.clone();
        let core_last = self.core.clone();
        let core_rows_d = self.core.clone();
        let core_rows_i = self.core.clone();
        let core_cols_d = self.core.clone();
        let core_cols_i = self.core.clone();
        let core_split = self.core.clone();
        let core_save_all = self.core.clone();
        let mut piece_list = div().flex().flex_col().gap(px(3.0));
        for p in &pieces {
            piece_list = piece_list.child(muted(format!("• {p}"), palette));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Image Splitter", Some("Cut an image into an even grid of tiles.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("split-pick", "Choose Image...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    if let Ok(img) = image::open(&path) {
                                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                                        core_pick.update(cx, |core, cx| {
                                            core.tools_ui.split_source = Some((name, img.to_rgba8()));
                                            core.tools_split_images.clear();
                                            cx.notify();
                                        });
                                    }
                                });
                            }))
                            .child(styled_button("split-last", "Use Last Capture", palette).on_click(move |_, _, cx| {
                                core_last.update(cx, |core, cx| {
                                    if let Some(pair) = load_last_capture(core) {
                                        core.tools_ui.split_source = Some(pair);
                                        core.tools_split_images.clear();
                                    }
                                    cx.notify();
                                });
                            })),
                    )
                    .child(match source_name {
                        Some(name) => body(format!("Source: {name}"), palette),
                        None => muted("No source image selected.", palette),
                    })
                    .child(setting_row(
                        "Rows",
                        "Number of horizontal slices",
                        palette,
                        stepper("split-rows", rows.to_string(), palette, move |_, cx| {
                            core_rows_d.update(cx, |core, cx| {
                                core.tools_ui.split_rows = core.tools_ui.split_rows.saturating_sub(1).max(1);
                                cx.notify();
                            });
                        }, move |_, cx| {
                            core_rows_i.update(cx, |core, cx| {
                                core.tools_ui.split_rows = (core.tools_ui.split_rows + 1).min(12);
                                cx.notify();
                            });
                        }),
                    ))
                    .child(setting_row(
                        "Columns",
                        "Number of vertical slices",
                        palette,
                        stepper("split-cols", cols.to_string(), palette, move |_, cx| {
                            core_cols_d.update(cx, |core, cx| {
                                core.tools_ui.split_cols = core.tools_ui.split_cols.saturating_sub(1).max(1);
                                cx.notify();
                            });
                        }, move |_, cx| {
                            core_cols_i.update(cx, |core, cx| {
                                core.tools_ui.split_cols = (core.tools_ui.split_cols + 1).min(12);
                                cx.notify();
                            });
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(accent_button("split-run", "Split Image", palette).on_click(move |_, _, cx| {
                                core_split.update(cx, |core, cx| {
                                    let Some((name, src)) = core.tools_ui.split_source.clone() else {
                                        core.tools_status = Some("Choose an image first".to_string());
                                        return;
                                    };
                                    let r = core.tools_ui.split_rows;
                                    let c = core.tools_ui.split_cols;
                                    let tiles = split_image_grid(&src, r, c);
                                    let stem = name.rsplit('.').nth(1).map(|_| name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| name.clone())).unwrap_or_else(|| name.clone());
                                    core.tools_split_images = tiles
                                        .into_iter()
                                        .enumerate()
                                        .map(|(i, t)| (format!("{stem}_part{:02}.png", i + 1), t))
                                        .collect();
                                    if let Some((_, first)) = core.tools_split_images.first() {
                                        core.tools_preview_image = Some(first.clone());
                                        core.tools_ui.preview_rev += 1;
                                    }
                                    core.tools_status = Some(format!("Split into {} tiles", core.tools_split_images.len()));
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("split-save-all", "Save All to Output Folder", palette).on_click(move |_, _, cx| {
                                core_save_all.update(cx, |core, cx| {
                                    let tiles = core.tools_split_images.clone();
                                    if tiles.is_empty() {
                                        core.tools_status = Some("Nothing to save".to_string());
                                        return;
                                    }
                                    let dir = core.settings.output_directory.clone();
                                    let mut saved = 0usize;
                                    for (name, img) in tiles {
                                        let path = dir.join(&name);
                                        if crate::capture::save_image_to_file(&img, &path, ImageFormatSetting::Png).is_ok() {
                                            saved += 1;
                                        }
                                    }
                                    core.tools_status = Some(format!("Saved {saved} tile(s) to {}", dir.display()));
                                    cx.notify();
                                });
                            })),
                    )
                    .child(piece_list),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Batch Convert ----
    fn render_tools_batch(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (inputs, fmt_idx, max_w) = {
            let c = self.core.read(cx);
            (
                c.tools_ui.batch_inputs.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
                c.tools_ui.batch_format_idx,
                c.tools_ui.batch_max_width,
            )
        };
        const FORMATS: &[(&str, ImageFormatSetting)] = &[
            ("PNG", ImageFormatSetting::Png),
            ("JPEG", ImageFormatSetting::Jpeg { quality: 90 }),
            ("WebP", ImageFormatSetting::WebP),
            ("BMP", ImageFormatSetting::Bmp),
        ];
        let core_add = self.core.clone();
        let core_fmt = self.core.clone();
        let core_clear = self.core.clone();
        let core_run = self.core.clone();
        let core_wd = self.core.clone();
        let core_wi = self.core.clone();
        let mut list = div().flex().flex_col().gap(px(2.0));
        if inputs.is_empty() {
            list = list.child(muted("No input images selected.", palette));
        }
        for (i, p) in inputs.iter().enumerate() {
            let core_del = self.core.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(6.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .child(muted(p.clone(), palette))
                    .child(chip_button(SharedString::from(format!("batch-del-{i}")), "Remove", palette, false).on_click(move |_, _, cx| {
                        core_del.update(cx, |core, cx| {
                            if i < core.tools_ui.batch_inputs.len() {
                                core.tools_ui.batch_inputs.remove(i);
                            }
                            cx.notify();
                        });
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Batch Image Converter", Some("Convert many images to a chosen format and optional max width.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("batch-add", "Add Images...", palette).on_click(move |_, _, cx| {
                                let core_add = core_add.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_files(), move |paths, cx| {
                                    core_add.update(cx, |core, cx| {
                                        core.tools_ui.batch_inputs.extend(paths);
                                        cx.notify();
                                    });
                                });
                            }))
                            .child(chip_button("batch-fmt", format!("Format: {}", FORMATS[fmt_idx % FORMATS.len()].0), palette, false).on_click(move |_, _, cx| {
                                core_fmt.update(cx, |core, cx| {
                                    core.tools_ui.batch_format_idx = (core.tools_ui.batch_format_idx + 1) % 4;
                                    cx.notify();
                                });
                            }))
                            .child(stepper("batch-maxw", if max_w == 0 { "Original".to_string() } else { format!("{max_w}px") }, palette, move |_, cx| {
                                core_wd.update(cx, |core, cx| {
                                    core.tools_ui.batch_max_width = core.tools_ui.batch_max_width.saturating_sub(200);
                                    cx.notify();
                                });
                            }, move |_, cx| {
                                core_wi.update(cx, |core, cx| {
                                    core.tools_ui.batch_max_width = (core.tools_ui.batch_max_width + 200).min(8000);
                                    cx.notify();
                                });
                            }))
                            .child(accent_button("batch-run", "Convert & Save", palette).on_click(move |_, _, cx| {
                                core_run.update(cx, |core, cx| {
                                    let inputs = core.tools_ui.batch_inputs.clone();
                                    if inputs.is_empty() {
                                        core.tools_status = Some("Add images to convert first".to_string());
                                        return;
                                    }
                                    let fmt = FORMATS[core.tools_ui.batch_format_idx % FORMATS.len()].1;
                                    let out_dir = core.settings.output_directory.join("converted");
                                    match batch_convert_images(&inputs, &out_dir, fmt, core.tools_ui.batch_max_width) {
                                        Ok(count) => core.tools_status = Some(format!("Converted {count} image(s) → {}", out_dir.display())),
                                        Err(err) => core.tools_status = Some(format!("Batch convert failed: {err}")),
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("batch-clear", "Clear List", palette).on_click(move |_, _, cx| {
                                core_clear.update(cx, |core, cx| {
                                    core.tools_ui.batch_inputs.clear();
                                    cx.notify();
                                });
                            })),
                    )
                    .child(list),
            )
            .into_any_element()
    }

    // ---- Hash Check ----
    fn render_tools_hash(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (path_label, result) = {
            let c = self.core.read(cx);
            (
                c.tools_ui.hash_path.as_ref().map(|p| p.to_string_lossy().to_string()),
                c.tools_hash_result.clone(),
            )
        };
        let core_pick = self.core.clone();
        let mut out = div().flex().flex_col().gap(px(4.0));
        match &result {
            Some(Ok(report)) => {
                let rows = vec![
                    ("Size", format!("{} bytes", report.size_bytes)),
                    ("CRC-32", report.crc32.clone()),
                    ("MD5", report.md5.clone()),
                    ("SHA-1", report.sha1.clone()),
                    ("SHA-256", report.sha256.clone()),
                    ("SHA-512", report.sha512.clone()),
                ];
                for (label, value) in rows {
                    let core_cp = self.core.clone();
                    let val = value.clone();
                    out = out.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded_md()
                            .bg(palette.subtle_bg())
                            .child(div().w(px(70.0)).child(muted(label, palette)))
                            .child(div().flex_1().text_size(px(11.5)).text_color(palette.text_primary).overflow_hidden().child(value))
                            .child(chip_button(SharedString::from(format!("hash-copy-{label}")), "Copy", palette, false).on_click(move |_, _, cx| {
                                let _ = copy_text_to_clipboard(&val);
                                core_cp.update(cx, |core, cx| {
                                    core.set_status(format!("Copied {label} digest"));
                                    cx.notify();
                                });
                            })),
                    );
                }
            }
            Some(Err(err)) => {
                out = out.child(muted(format!("Hashing failed: {err}"), palette));
            }
            None => {
                out = out.child(muted("Choose a file to compute CRC-32, MD5, SHA-1, SHA-256, and SHA-512.", palette));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("File Hash Checker", Some("Compute common checksums for any file.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(accent_button("hash-pick", "Choose File...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new();
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    let res = compute_file_hashes(&path);
                                    core_pick.update(cx, |core, cx| {
                                        core.tools_ui.hash_path = Some(path);
                                        core.tools_hash_result = Some(res);
                                        cx.notify();
                                    });
                                });
                            }))
                            .child(match path_label {
                                Some(p) => muted(p, palette),
                                None => muted("No file selected", palette),
                            }),
                    )
                    .child(out),
            )
            .into_any_element()
    }

    // ---- Directory index ----
    fn render_tools_index(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (dir, depth, hidden, fmt_idx, output) = {
            let c = self.core.read(cx);
            (
                c.tools_ui.index_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
                c.tools_ui.index_depth,
                c.tools_ui.index_hidden,
                c.tools_ui.index_format_idx,
                c.tools_index_html.clone().unwrap_or_default(),
            )
        };
        const FORMATS: &[(&str, IndexFormat)] = &[("Markdown", IndexFormat::Markdown), ("HTML", IndexFormat::Html), ("Plain Text", IndexFormat::PlainText)];
        let core_pick = self.core.clone();
        let core_run = self.core.clone();
        let core_d = self.core.clone();
        let core_i = self.core.clone();
        let core_h = self.core.clone();
        let core_f = self.core.clone();
        let core_cp = self.core.clone();
        let core_save = self.core.clone();
        let preview_text: String = output.chars().take(4000).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Directory Indexer", Some("Generate a Markdown, HTML, or text listing of a folder tree.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("index-pick", "Choose Folder...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new();
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_folder(), move |dir, cx| {
                                    core_pick.update(cx, |core, cx| {
                                        core.tools_ui.index_dir = Some(dir);
                                        cx.notify();
                                    });
                                });
                            }))
                            .child(stepper("index-depth", format!("{} levels", depth), palette, move |_, cx| {
                                core_d.update(cx, |core, cx| {
                                    core.tools_ui.index_depth = core.tools_ui.index_depth.saturating_sub(1).max(1);
                                    cx.notify();
                                });
                            }, move |_, cx| {
                                core_i.update(cx, |core, cx| {
                                    core.tools_ui.index_depth = (core.tools_ui.index_depth + 1).min(12);
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("index-hidden", "Include Hidden", palette, hidden).on_click(move |_, _, cx| {
                                core_h.update(cx, |core, cx| {
                                    core.tools_ui.index_hidden = !core.tools_ui.index_hidden;
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("index-format", format!("Format: {}", FORMATS[fmt_idx % FORMATS.len()].0), palette, false).on_click(move |_, _, cx| {
                                core_f.update(cx, |core, cx| {
                                    core.tools_ui.index_format_idx = (core.tools_ui.index_format_idx + 1) % FORMATS.len();
                                    cx.notify();
                                });
                            }))
                            .child(accent_button("index-run", "Generate Index", palette).on_click(move |_, _, cx| {
                                core_run.update(cx, |core, cx| {
                                    let Some(dir) = core.tools_ui.index_dir.clone() else {
                                        core.tools_status = Some("Choose a folder first".to_string());
                                        return;
                                    };
                                    let fmt = FORMATS[core.tools_ui.index_format_idx % FORMATS.len()].1;
                                    match generate_directory_index(&dir, core.tools_ui.index_depth, core.tools_ui.index_hidden, fmt) {
                                        Ok(text) => {
                                            core.tools_index_html = Some(text);
                                            core.tools_status = Some("Generated directory index".to_string());
                                        }
                                        Err(err) => core.tools_status = Some(format!("Index failed: {err}")),
                                    }
                                    cx.notify();
                                });
                            })),
                    )
                    .child(match dir {
                        Some(d) => muted(format!("Folder: {d}"), palette),
                        None => muted("No folder selected", palette),
                    }),
            )
            .when(!output.is_empty(), |d| {
                d.child(
                    card_section("Index Output", None, palette)
                        .child(
                            div()
                                .p(px(8.0))
                                .rounded_md()
                                .bg(palette.input_bg)
                                .border_1()
                                .border_color(palette.card_border)
                                .text_size(px(11.5))
                                .text_color(palette.text_primary)
                                .child(preview_text.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(styled_button("index-copy", "Copy Index", palette).on_click(move |_, _, cx| {
                                    let _ = copy_text_to_clipboard(&output);
                                    core_cp.update(cx, |core, cx| {
                                        core.set_status("Copied directory index");
                                        cx.notify();
                                    });
                                }))
                                .child(styled_button("index-save", "Save As...", palette).on_click(move |_, _, cx| {
                                    let core_save = core_save.clone();
                                    let dialog = rfd::FileDialog::new().set_file_name("directory_index.md");
                                    crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.save_file(), move |dest, cx| {
                                        let text = core_save.read(cx).tools_index_html.clone().unwrap_or_default();
                                        core_save.update(cx, |core, cx| {
                                            match std::fs::write(&dest, text) {
                                                Ok(()) => core.set_status(format!("Saved index → {}", dest.display())),
                                                Err(err) => core.set_status(format!("Save failed: {err}")),
                                            }
                                            cx.notify();
                                        });
                                    });
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    // ---- OCR ----
    fn render_tools_ocr(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (busy, result, dialog_open) = {
            let c = self.core.read(cx);
            (c.ocr_busy, c.ocr_result.clone(), c.show_ocr_dialog)
        };
        let core_file = self.core.clone();
        let core_region = self.core.clone();
        let core_last = self.core.clone();
        let core_dialog = self.core.clone();
        let mut out = div().flex().flex_col().gap(px(4.0));
        match &result {
            Some(Ok(res)) => {
                out = out
                    .child(muted(format!("Language: {} · {} line(s)", res.language, res.lines.len()), palette))
                    .child(
                        div()
                            .p(px(8.0))
                            .rounded_md()
                            .bg(palette.input_bg)
                            .border_1()
                            .border_color(palette.card_border)
                            .text_size(px(12.0))
                            .text_color(palette.text_primary)
                            .child(res.full_text.clone()),
                    );
            }
            Some(Err(err)) => out = out.child(muted(format!("OCR failed: {err}"), palette)),
            None if busy => out = out.child(muted("Running Windows OCR...", palette)),
            None => out = out.child(muted("Pick an image, a screen region, or the last capture to extract text.", palette)),
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("OCR Text Extraction", Some("Uses the built-in Windows OCR engine — no internet connection required.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("ocr-file", "OCR Image File...", palette).on_click(move |_, _, cx| {
                                let core_file = core_file.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    if let Ok(img) = image::open(&path) {
                                        let rgba = img.to_rgba8();
                                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                                        core_file.update(cx, |core, cx| {
                                            core.run_ocr_on_image(name, rgba);
                                            cx.notify();
                                        });
                                    }
                                });
                            }))
                            .child(accent_button("ocr-region", "OCR Screen Region", palette).on_click(move |_, _, cx| {
                                core_region.update(cx, |core, cx| {
                                    core.schedule_or_open_capture_overlay(crate::ui::capture_overlay_gpui::CapturePurpose::OcrRegion);
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("ocr-last", "OCR Last Capture", palette).on_click(move |_, _, cx| {
                                core_last.update(cx, |core, cx| {
                                    if let Some((name, rgba)) = load_last_capture(core) {
                                        core.run_ocr_on_image(name, rgba);
                                    }
                                    cx.notify();
                                });
                            }))
                            .when(result.is_some() && !dialog_open, |d| {
                                d.child(styled_button("ocr-open-dialog", "Open OCR Result Dialog", palette).on_click(move |_, _, cx| {
                                    core_dialog.update(cx, |core, cx| {
                                        core.show_ocr_dialog = true;
                                        cx.notify();
                                    });
                                }))
                            }),
                    )
                    .child(out),
            )
            .into_any_element()
    }

    // ---- Code Shot ----
    fn render_tools_code(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (text, title, dark) = {
            let c = self.core.read(cx);
            (c.tools_code_text.clone(), c.tools_code_title.clone(), c.tools_ui.code_dark)
        };
        let core_render = self.core.clone();
        let core_dark = self.core.clone();
        let text_for_render = text.clone();
        let title_for_render = title.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Code Shot", Some("Render a syntax-tinted code snippet image ready for sharing.".into()), palette)
                    .child(setting_row(
                        "File title",
                        "Shown in the window bar of the rendered snippet",
                        palette,
                        div().w(px(280.0)).child(self.editable_field("tools-code-title", "tools.code_title", &title, &title, "main.rs", false, palette, cx)),
                    ))
                    .child(setting_row(
                        "Code",
                        "Type or paste code (single line editing supported)",
                        palette,
                        div().w(px(420.0)).child(self.editable_field("tools-code-text", "tools.code_text", &text, &text, "fn main() {}", false, palette, cx)),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(chip_button("tools-code-dark", "Dark Theme", palette, dark).on_click(move |_, _, cx| {
                                core_dark.update(cx, |core, cx| {
                                    core.tools_ui.code_dark = !core.tools_ui.code_dark;
                                    cx.notify();
                                });
                            }))
                            .child(accent_button("tools-code-render", "Render Snippet", palette).on_click(move |_, _, cx| {
                                let code = text_for_render.clone();
                                let title = title_for_render.clone();
                                core_render.update(cx, |core, cx| {
                                    let dark = core.tools_ui.code_dark;
                                    let img = render_code_snippet_image(&code, &title, dark);
                                    core.tools_preview_image = Some(img);
                                    core.tools_ui.preview_rev += 1;
                                    core.tools_status = Some("Rendered code snippet".to_string());
                                    cx.notify();
                                });
                            })),
                    ),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- DNS ----
    fn render_tools_dns(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (adapters, selected, status) = {
            let c = self.core.read(cx);
            (c.tools_network_adapters.clone(), c.tools_selected_adapter, c.tools_dns_status.clone())
        };
        let core_refresh = self.core.clone();
        let mut adapter_chips = div().flex().items_center().flex_wrap().gap(px(5.0));
        if adapters.is_empty() {
            adapter_chips = adapter_chips.child(muted("Click Refresh to enumerate network adapters.", palette));
        }
        for (i, name) in adapters.iter().enumerate() {
            let core_sel = self.core.clone();
            adapter_chips = adapter_chips.child(
                chip_button(SharedString::from(format!("dns-adapter-{i}")), name.clone(), palette, i == selected).on_click(move |_, _, cx| {
                    core_sel.update(cx, |core, cx| {
                        core.tools_selected_adapter = i;
                        cx.notify();
                    });
                }),
            );
        }
        let mut presets = div().flex().items_center().flex_wrap().gap(px(5.0));
        for preset in DnsPreset::all() {
            let core_apply = self.core.clone();
            let p = *preset;
            presets = presets.child(chip_button(SharedString::from(format!("dns-preset-{:?}", p)), p.label(), palette, false).on_click(move |_, _, cx| {
                core_apply.update(cx, |core, cx| {
                    let Some(adapter) = core.tools_network_adapters.get(core.tools_selected_adapter).cloned() else {
                        core.tools_dns_status = Some("Select an adapter first".to_string());
                        return;
                    };
                    match apply_dns_preset(&adapter, p) {
                        Ok(msg) => core.tools_dns_status = Some(msg),
                        Err(err) => core.tools_dns_status = Some(format!("DNS change failed: {err}")),
                    }
                    cx.notify();
                });
            }));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("DNS Changer", Some("Switch a network adapter between DHCP and public DNS presets (may require administrator rights).".into()), palette)
                    .child(
                        div().flex().items_center().gap(px(6.0)).child(styled_button("dns-refresh", "Refresh Adapters", palette).on_click(move |_, _, cx| {
                            core_refresh.update(cx, |core, cx| {
                                core.tools_network_adapters = list_network_adapters();
                                if core.tools_selected_adapter >= core.tools_network_adapters.len() {
                                    core.tools_selected_adapter = 0;
                                }
                                core.tools_dns_status = Some(format!("Found {} adapter(s)", core.tools_network_adapters.len()));
                                cx.notify();
                            });
                        })),
                    )
                    .child(adapter_chips)
                    .child(presets)
                    .when_some(status, |d, s| d.child(body(s, palette))),
            )
            .into_any_element()
    }

    // ---- Network ----
    fn render_tools_network(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let adapters = self.core.read(cx).tools_network_adapters.clone();
        let core_refresh = self.core.clone();
        let mut list = div().flex().flex_col().gap(px(3.0));
        if adapters.is_empty() {
            list = list.child(muted("No adapters enumerated yet.", palette));
        }
        for name in &adapters {
            list = list.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .child(body(name.clone(), palette)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Network Adapters", Some("Inspect the network interfaces available on this machine.".into()), palette)
                    .child(styled_button("net-refresh", "Refresh Adapters", palette).on_click(move |_, _, cx| {
                        core_refresh.update(cx, |core, cx| {
                            core.tools_network_adapters = list_network_adapters();
                            cx.notify();
                        });
                    }))
                    .child(list),
            )
            .into_any_element()
    }

    // ---- Auto Capture ----
    fn render_tools_autocapture(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (active, count, interval, region) = {
            let c = self.core.read(cx);
            (c.auto_capture_region.is_some(), c.auto_capture_count, c.settings.auto_capture_interval_secs, c.auto_capture_region)
        };
        let core_toggle = self.core.clone();
        let core_int_d = self.core.clone();
        let core_int_i = self.core.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Auto Capture", Some("Repeatedly capture the full primary monitor at a fixed interval.".into()), palette)
                    .child(setting_row(
                        "Status",
                        "Running or stopped",
                        palette,
                        if active {
                            status_badge(format!("Running · {count} captured"), rgba_u8(48, 164, 108, 36), palette.success)
                        } else {
                            status_badge("Stopped", palette.subtle_bg(), palette.text_secondary)
                        },
                    ))
                    .child(stepper_row(
                        &self.core,
                        "autocap-interval",
                        "Interval",
                        "Seconds between automatic captures",
                        format!("{}s", interval),
                        palette,
                        |core| core.settings.auto_capture_interval_secs = core.settings.auto_capture_interval_secs.saturating_sub(1).max(1),
                        |core| core.settings.auto_capture_interval_secs = (core.settings.auto_capture_interval_secs + 1).min(3600),
                    ))
                    .when_some(region, |d, r| d.child(muted(format!("Region: {}×{} at ({}, {})", r.width, r.height, r.x, r.y), palette)))
                    .child(
                        div().flex().items_center().gap(px(6.0)).child(
                            if active {
                                danger_button("autocap-stop", "Stop Auto Capture", palette)
                            } else {
                                accent_button("autocap-start", "Start Fullscreen Auto Capture", palette)
                            }
                            .on_click(move |_, _, cx| {
                                core_toggle.update(cx, |core, cx| {
                                    if core.auto_capture_region.is_some() {
                                        core.auto_capture_region = None;
                                        core.auto_capture_next_at = None;
                                        core.set_status("Stopped Auto Capture");
                                    } else {
                                        core.auto_capture_region = Some(crate::capture::get_primary_monitor_rect());
                                        core.auto_capture_next_at = Some(std::time::Instant::now());
                                        core.auto_capture_count = 0;
                                        core.set_status("Started fullscreen Auto Capture");
                                    }
                                    cx.notify();
                                });
                            }),
                        )
                        .child(styled_button("autocap-reset", "Reset Counter", palette).on_click(move |_, _, cx| {
                            core_int_d.update(cx, |core, cx| {
                                core.auto_capture_count = 0;
                                cx.notify();
                            });
                        })),
                    ),
            )
            .into_any_element()
    }

    // ---- Background Remover ----
    fn render_tools_bgremover(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (source, tolerance) = {
            let c = self.core.read(cx);
            (c.tools_background_image.as_ref().map(|(n, _)| n.clone()), c.tools_background_tolerance)
        };
        let core_pick = self.core.clone();
        let core_last = self.core.clone();
        let core_tol = self.core.clone();
        let core_apply = self.core.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Background Remover", Some("Remove a connected background color and export a transparent PNG.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("bg-pick", "Choose Image...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    if let Ok(img) = image::open(&path) {
                                        let rgba = img.to_rgba8();
                                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                                        core_pick.update(cx, |core, cx| {
                                            core.tools_background_image = Some((name, rgba));
                                            core.tools_background_preview = None;
                                            core.tools_ui.preview_rev += 1;
                                            cx.notify();
                                        });
                                    }
                                });
                            }))
                            .child(styled_button("bg-last", "Use Last Capture", palette).on_click(move |_, _, cx| {
                                core_last.update(cx, |core, cx| {
                                    if let Some((name, rgba)) = load_last_capture(core) {
                                        core.tools_background_image = Some((name, rgba));
                                        core.tools_background_preview = None;
                                        core.tools_ui.preview_rev += 1;
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(match source {
                                Some(n) => muted(format!("Source: {n}"), palette),
                                None => muted("No image selected", palette),
                            }),
                    )
                    .child(setting_row(
                        "Tolerance",
                        "Higher values remove more shades near the corner color",
                        palette,
                        div().w(px(220.0)).child(slider_bar(
                            "bg-tol",
                            tolerance as f32,
                            0.0,
                            255.0,
                            palette,
                            move |value, _window, cx| {
                                core_tol.update(cx, |core, cx| {
                                    core.tools_background_tolerance = value.round().clamp(0.0, 255.0) as u8;
                                    cx.notify();
                                });
                            },
                        )),
                    ))
                    .child(
                        div().flex().items_center().gap(px(6.0)).child(
                            accent_button("bg-apply", "Remove Background & Preview", palette).on_click(move |_, _, cx| {
                                core_apply.update(cx, |core, cx| {
                                    if core.tools_background_image.is_none() {
                                        core.tools_status = Some("Choose an image first".to_string());
                                    } else {
                                        core.refresh_background_remover_preview();
                                        core.tools_ui.preview_rev += 1;
                                        core.tools_status = Some("Removed connected background".to_string());
                                    }
                                    cx.notify();
                                });
                            }),
                        ),
                    ),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Photo Editor ----
    fn render_tools_photo(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let (source, brightness, contrast, blur, gray, sepia, invert) = {
            let c = self.core.read(cx);
            (
                c.tools_photo_source.as_ref().map(|(n, i)| format!("{n} ({}×{})", i.width(), i.height())),
                c.tools_photo_brightness,
                c.tools_photo_contrast,
                c.tools_photo_blur,
                c.tools_photo_grayscale,
                c.tools_photo_sepia,
                c.tools_photo_invert,
            )
        };
        let core_pick = self.core.clone();
        let core_last = self.core.clone();
        let core_reset = self.core.clone();
        let core_bd = self.core.clone();
        let core_bi = self.core.clone();
        let core_cd = self.core.clone();
        let core_ci = self.core.clone();
        let core_bld = self.core.clone();
        let core_bli = self.core.clone();
        let core_gray = self.core.clone();
        let core_sepia = self.core.clone();
        let core_invert = self.core.clone();
        let core_sliders = self.core.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Photo Editor", Some("Quick adjustments — brightness, contrast, blur, and color filters.".into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("photo-pick", "Choose Image...", palette).on_click(move |_, _, cx| {
                                let core_pick = core_pick.clone();
                                let dialog = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff"]);
                                crate::ui::file_dialog::choose(cx, dialog, |dialog| dialog.pick_file(), move |path, cx| {
                                    if let Ok(img) = image::open(&path) {
                                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
                                        core_pick.update(cx, |core, cx| {
                                            core.open_in_photo_editor(img.to_rgba8(), name);
                                            core.tools_ui.preview_rev += 1;
                                            cx.notify();
                                        });
                                    }
                                });
                            }))
                            .child(styled_button("photo-last", "Use Last Capture", palette).on_click(move |_, _, cx| {
                                core_last.update(cx, |core, cx| {
                                    if let Some((name, rgba)) = load_last_capture(core) {
                                        core.open_in_photo_editor(rgba, name);
                                        core.tools_ui.preview_rev += 1;
                                    }
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("photo-reset", "Reset Adjustments", palette).on_click(move |_, _, cx| {
                                core_reset.update(cx, |core, cx| {
                                    core.tools_photo_brightness = 0;
                                    core.tools_photo_contrast = 1.0;
                                    core.tools_photo_blur = 0.0;
                                    core.tools_photo_grayscale = false;
                                    core.tools_photo_sepia = false;
                                    core.tools_photo_invert = false;
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(match source {
                                Some(s) => muted(s, palette),
                                None => muted("No image selected", palette),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(muted("Brightness", palette))
                            .child(stepper("photo-b", format!("{brightness:+}"), palette, move |_, cx| {
                                core_bd.update(cx, |core, cx| {
                                    core.tools_photo_brightness = (core.tools_photo_brightness - 5).clamp(-100, 100);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }, move |_, cx| {
                                core_bi.update(cx, |core, cx| {
                                    core.tools_photo_brightness = (core.tools_photo_brightness + 5).clamp(-100, 100);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(muted("Contrast", palette))
                            .child(stepper("photo-c", format!("{contrast:.1}"), palette, move |_, cx| {
                                core_cd.update(cx, |core, cx| {
                                    core.tools_photo_contrast = (core.tools_photo_contrast - 0.1).clamp(0.2, 3.0);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }, move |_, cx| {
                                core_ci.update(cx, |core, cx| {
                                    core.tools_photo_contrast = (core.tools_photo_contrast + 0.1).clamp(0.2, 3.0);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(muted("Blur", palette))
                            .child(stepper("photo-blur", format!("{blur:.1}"), palette, move |_, cx| {
                                core_bld.update(cx, |core, cx| {
                                    core.tools_photo_blur = (core.tools_photo_blur - 0.5).clamp(0.0, 20.0);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }, move |_, cx| {
                                core_bli.update(cx, |core, cx| {
                                    core.tools_photo_blur = (core.tools_photo_blur + 0.5).clamp(0.0, 20.0);
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(5.0))
                            .child(chip_button("photo-gray", "Grayscale", palette, gray).on_click(move |_, _, cx| {
                                core_gray.update(cx, |core, cx| {
                                    core.tools_photo_grayscale = !core.tools_photo_grayscale;
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("photo-sepia", "Sepia", palette, sepia).on_click(move |_, _, cx| {
                                core_sepia.update(cx, |core, cx| {
                                    core.tools_photo_sepia = !core.tools_photo_sepia;
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(chip_button("photo-invert", "Invert", palette, invert).on_click(move |_, _, cx| {
                                core_invert.update(cx, |core, cx| {
                                    core.tools_photo_invert = !core.tools_photo_invert;
                                    core.refresh_photo_editor_preview();
                                    core.tools_ui.preview_rev += 1;
                                    cx.notify();
                                });
                            }))
                            .child(muted("Tip: use the Image Editor for annotations, crops, and rotation.", palette)),
                    ),
            )
            .child(self.preview_panel(palette, cx))
            .into_any_element()
    }

    // ---- Upload Queue ----
    fn render_tools_upload_queue(&mut self, palette: &AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.core.read(cx).upload_queue.entries().to_vec();
        let pending = self.core.read(cx).pending_uploads.len();
        let provider = self.core.read(cx).settings.uploader.provider.label().to_string();
        let core_file = self.core.clone();
        let core_clip = self.core.clone();
        let core_folder = self.core.clone();
        let core_text = self.core.clone();
        let core_url = self.core.clone();
        let core_stop = self.core.clone();
        let core_clear = self.core.clone();

        let mut list = div().flex().flex_col().gap(px(6.0));
        if entries.is_empty() {
            list = list.child(muted("No uploads yet. Queue a file, clipboard content, text, or URL above.", palette));
        }
        for entry in &entries {
            let id_cancel = entry.id.clone();
            let id_retry = entry.id.clone();
            let core_cancel = self.core.clone();
            let core_retry = self.core.clone();
            let status_label = entry.status.label().to_string();
            let (tone_bg, tone_fg) = match &entry.status {
                UploadTaskStatus::Completed { .. } => (rgba_u8(48, 164, 108, 36), palette.success),
                UploadTaskStatus::Failed(_) => (rgba_u8(229, 72, 77, 36), palette.danger),
                UploadTaskStatus::Cancelled => (palette.subtle_bg(), palette.text_secondary),
                _ => (palette.accent_soft(), palette.accent),
            };
            let fraction = entry.progress_fraction();
            let speed = entry.speed_kbps();
            let accent: gpui::Hsla = palette.accent.into();
            let track: gpui::Hsla = palette.control_bg().into();
            let progress_canvas = gpui::canvas(
                move |bounds, _window, _cx| bounds,
                move |bounds, _bounds, window, _cx| {
                    window.paint_quad(gpui::fill(bounds, track));
                    let w = bounds.size.width.as_f32() * fraction.clamp(0.0, 1.0);
                    if w > 0.5 {
                        let bar = gpui::Bounds::new(bounds.origin, gpui::size(gpui::px(w), bounds.size.height));
                        window.paint_quad(gpui::fill(bar, accent));
                    }
                },
            )
            .w_full()
            .h(px(6.0));

            let mut row = div()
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
                        .gap(px(8.0))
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
                                        .truncate()
                                        .child(entry.file_name.clone()),
                                )
                                .child(muted(
                                    format!(
                                        "{} · {} · {:.1} KB/s",
                                        entry.provider_label,
                                        crate::history::HistoryEntry::format_bytes(entry.total_bytes),
                                        speed
                                    ),
                                    palette,
                                )),
                        )
                        .child(status_badge(status_label, tone_bg, tone_fg))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(chip_button(SharedString::from(format!("uq-cancel-{}", entry.id)), "Cancel", palette, false).on_click(move |_, _, cx| {
                                    let id = id_cancel.clone();
                                    core_cancel.update(cx, |core, cx| {
                                        core.upload_queue.cancel(&id);
                                        cx.notify();
                                    });
                                }))
                                .child(chip_button(SharedString::from(format!("uq-retry-{}", entry.id)), "Retry", palette, false).on_click(move |_, _, cx| {
                                    let id = id_retry.clone();
                                    core_retry.update(cx, |core, cx| {
                                        if let Some((entry_id, path, copy_url)) = core.upload_queue.retry_payload(&id) {
                                            let prefs = crate::uploader::queue::UploadPreferences {
                                                after_upload: core.settings.after_upload.clone(),
                                                ..Default::default()
                                            };
                                            core.spawn_upload_job_with_options(entry_id, path, copy_url, prefs);
                                        }
                                        cx.notify();
                                    });
                                })),
                        ),
                )
                .child(progress_canvas);
            match &entry.status {
                UploadTaskStatus::Completed { final_url, .. } => {
                    row = row.child(div().text_size(px(11.5)).text_color(palette.success).overflow_hidden().child(final_url.clone()));
                }
                UploadTaskStatus::Failed(err) => {
                    row = row.child(div().text_size(px(11.5)).text_color(palette.danger).child(err.clone()));
                }
                _ => {}
            }
            list = list.child(row);
        }

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                card_section("Upload Queue", Some(format!("Default destination: {provider} · {pending} awaiting confirmation").into()), palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(accent_button("uq-file", "Upload File...", palette).on_click(move |_, _, cx| {
                                core_file.update(cx, |core, cx| {
                                    core.prompt_and_upload_file();
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("uq-clip", "Upload Clipboard", palette).on_click(move |_, _, cx| {
                                core_clip.update(cx, |core, cx| {
                                    core.upload_clipboard_content();
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("uq-folder", "Upload Folder (ZIP)...", palette).on_click(move |_, _, cx| {
                                core_folder.update(cx, |core, cx| {
                                    core.prompt_and_upload_folder();
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("uq-text", "Upload Text...", palette).on_click(move |_, _, cx| {
                                core_text.update(cx, |core, cx| {
                                    core.upload_text_modal = Some(String::new());
                                    core.begin_edit("modal.upload_text", "", "Paste or type the text to upload...", false);
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("uq-url", "Upload from URL...", palette).on_click(move |_, _, cx| {
                                core_url.update(cx, |core, cx| {
                                    core.upload_url_modal = Some(String::new());
                                    core.begin_edit("modal.upload_url", "", "https://example.com/file.png", false);
                                    cx.notify();
                                });
                            }))
                            .child(danger_button("uq-stop", "Stop All", palette).on_click(move |_, _, cx| {
                                core_stop.update(cx, |core, cx| {
                                    let n = core.upload_queue.cancel_all() + core.pending_uploads.len();
                                    core.pending_uploads.clear();
                                    core.set_status(format!("Stopped {n} upload(s)"));
                                    cx.notify();
                                });
                            }))
                            .child(styled_button("uq-clear", "Clear Finished", palette).on_click(move |_, _, cx| {
                                core_clear.update(cx, |core, cx| {
                                    core.upload_queue.clear_finished();
                                    cx.notify();
                                });
                            })),
                    )
                    .child(list),
            )
            .into_any_element()
    }
}
