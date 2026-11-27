use crate::history::{HistoryEntry, MediaKind};
use crate::playback::{GifPlayer, VideoPlayer};
use crate::ui::theme::{styled_checkbox, AppPalette};
use egui::{Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use image::RgbaImage;
use std::path::PathBuf;

/// Actions triggered inside the built-in Image/GIF/Video viewer & replayer.
pub enum MediaViewerEvent {
    BackToHistory,
    NavigateDelta(isize),
    EditImageFile(PathBuf),
    EditFrameImage(RgbaImage),
    OcrImage(RgbaImage),
    CopyImage(RgbaImage),
    CopyPath(PathBuf),
    OpenExternal(PathBuf),
    DeleteEntry(String),
}

enum LoadedMedia {
    Image {
        image: RgbaImage,
        texture: TextureHandle,
        zoom: f32,
        fit_to_window: bool,
    },
    Gif {
        player: GifPlayer,
        texture: TextureHandle,
        last_frame_idx: usize,
    },
    Video {
        player: VideoPlayer,
        texture: Option<TextureHandle>,
        known_generation: u64,
    },
    LoadError(String),
}

/// Built-in viewer and replayer for PNG/JPG snapshots, animated GIFs, and MP4 videos with audio.
pub struct MediaViewerState {
    pub entry: HistoryEntry,
    media: LoadedMedia,
}

impl MediaViewerState {
    /// Opens `entry` for viewing or live replay.
    pub fn open(ctx: &egui::Context, entry: HistoryEntry) -> Self {
        let media = match entry.media_kind {
            MediaKind::Image => match image::open(&entry.file_path) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let tex = upload_rgba_texture(ctx, "viewer_img", &rgba);
                    LoadedMedia::Image {
                        image: rgba,
                        texture: tex,
                        zoom: 1.0,
                        fit_to_window: true,
                    }
                }
                Err(err) => LoadedMedia::LoadError(format!("Failed to load image: {err}")),
            },
            MediaKind::Gif => match GifPlayer::load(&entry.file_path) {
                Ok(player) => {
                    let tex = upload_rgba_texture(ctx, "viewer_gif", player.current_frame());
                    let idx = player.current_frame_index();
                    LoadedMedia::Gif {
                        player,
                        texture: tex,
                        last_frame_idx: idx,
                    }
                }
                Err(err) => LoadedMedia::LoadError(format!("Failed to open GIF: {err}")),
            },
            MediaKind::Video => match VideoPlayer::open(&entry.file_path) {
                Ok(player) => {
                    let (gen, tex) = match player.take_new_frame(0) {
                        Some((g, img)) => (g, Some(upload_rgba_texture(ctx, "viewer_vid", &img))),
                        None => (0, None),
                    };
                    LoadedMedia::Video {
                        player,
                        texture: tex,
                        known_generation: gen,
                    }
                }
                Err(err) => LoadedMedia::LoadError(format!("Failed to open video: {err}")),
            },
        };
        Self { entry, media }
    }

    /// Renders the viewer/replayer UI and returns any user-triggered event.
    pub fn render(&mut self, ui: &mut Ui, ctx: &egui::Context, palette: &AppPalette) -> Option<MediaViewerEvent> {
        let mut event: Option<MediaViewerEvent> = None;

        if !ctx.wants_keyboard_input() {
            let (esc, prev, next) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                )
            });
            if esc {
                return Some(MediaViewerEvent::BackToHistory);
            }
            if prev {
                event = Some(MediaViewerEvent::NavigateDelta(-1));
            } else if next {
                event = Some(MediaViewerEvent::NavigateDelta(1));
            }
        }

        // Top toolbar
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0_f32, palette.card_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("← Back to History").clicked() {
                        event = Some(MediaViewerEvent::BackToHistory);
                    }
                    if ui.button("◀").on_hover_text("Previous capture (Left Arrow)").clicked() {
                        event = Some(MediaViewerEvent::NavigateDelta(-1));
                    }
                    if ui.button("▶").on_hover_text("Next capture (Right Arrow)").clicked() {
                        event = Some(MediaViewerEvent::NavigateDelta(1));
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(&self.entry.file_name)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new(format!(
                            "({}x{}, {})",
                            self.entry.width,
                            self.entry.height,
                            self.entry.formatted_size()
                        ))
                        .color(palette.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Delete").clicked() {
                            event = Some(MediaViewerEvent::DeleteEntry(self.entry.id.clone()));
                        }
                        if ui.button("Open External").clicked() {
                            event = Some(MediaViewerEvent::OpenExternal(self.entry.file_path.clone()));
                        }
                        if ui.button("Copy Path").clicked() {
                            event = Some(MediaViewerEvent::CopyPath(self.entry.file_path.clone()));
                        }
                        match &self.media {
                            LoadedMedia::Image { image, .. } => {
                                if ui.button("OCR Text").clicked() {
                                    event = Some(MediaViewerEvent::OcrImage(image.clone()));
                                }
                                if ui.button("Copy Image").clicked() {
                                    event = Some(MediaViewerEvent::CopyImage(image.clone()));
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Edit Image").color(Color32::WHITE),
                                        )
                                        .fill(palette.accent)
                                        .stroke(egui::Stroke::new(1.0_f32, palette.accent)),
                                    )
                                    .clicked()
                                {
                                    event = Some(MediaViewerEvent::EditImageFile(
                                        self.entry.file_path.clone(),
                                    ));
                                }
                            }
                            LoadedMedia::Gif { player, .. } => {
                                if ui.button("OCR Frame").clicked() {
                                    event = Some(MediaViewerEvent::OcrImage(
                                        player.current_frame().clone(),
                                    ));
                                }
                                if ui.button("Edit Frame").clicked() {
                                    event = Some(MediaViewerEvent::EditFrameImage(
                                        player.current_frame().clone(),
                                    ));
                                }
                            }
                            LoadedMedia::Video { player, .. } => {
                                if ui.button("OCR Frame").clicked() {
                                    if let Some(frame) = player.grab_current_frame() {
                                        event = Some(MediaViewerEvent::OcrImage(frame));
                                    }
                                }
                                if ui.button("Grab Frame to Editor").clicked() {
                                    if let Some(frame) = player.grab_current_frame() {
                                        event = Some(MediaViewerEvent::EditFrameImage(frame));
                                    }
                                }
                            }
                            LoadedMedia::LoadError(_) => {}
                        }
                    });
                });
            });

        ui.add_space(8.0);

        match &mut self.media {
            LoadedMedia::LoadError(err) => {
                ui.colored_label(palette.danger, err.as_str());
            }
            LoadedMedia::Image {
                texture,
                zoom,
                fit_to_window,
                ..
            } => {
                ui.horizontal(|ui| {
                    let fit_btn = egui::Button::new(
                        RichText::new("Fit").color(if *fit_to_window {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                    )
                    .fill(if *fit_to_window {
                        palette.accent
                    } else {
                        palette.card_header_bg
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if *fit_to_window {
                            palette.accent
                        } else {
                            palette.card_border
                        },
                    ));
                    if ui.add(fit_btn).clicked() {
                        *fit_to_window = true;
                    }
                    let is_100 = !*fit_to_window && (*zoom - 1.0).abs() < 0.01;
                    let zoom_100_btn = egui::Button::new(
                        RichText::new("100%").color(if is_100 {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                    )
                    .fill(if is_100 {
                        palette.accent
                    } else {
                        palette.card_header_bg
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if is_100 {
                            palette.accent
                        } else {
                            palette.card_border
                        },
                    ));
                    if ui.add(zoom_100_btn).clicked() {
                        *fit_to_window = false;
                        *zoom = 1.0;
                    }
                    if ui.button("−").clicked() {
                        *fit_to_window = false;
                        *zoom = (*zoom * 0.8).max(0.1);
                    }
                    ui.label(format!("{:.0}%", *zoom * 100.0));
                    if ui.button("+").clicked() {
                        *fit_to_window = false;
                        *zoom = (*zoom * 1.25).min(6.0);
                    }
                });
                ui.add_space(4.0);
                let avail = ui.available_size();
                let tex_size = texture.size_vec2();
                if *fit_to_window {
                    let scale = (avail.x / tex_size.x.max(1.0))
                        .min(avail.y / tex_size.y.max(1.0))
                        .min(1.0);
                    *zoom = scale;
                    ui.centered_and_justified(|ui| {
                        ui.image((texture.id(), tex_size * scale));
                    });
                } else {
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.image((texture.id(), tex_size * *zoom));
                    });
                }
            }
            LoadedMedia::Gif {
                player,
                texture,
                last_frame_idx,
            } => {
                let dt = ctx.input(|i| i.unstable_dt) as f64;
                if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                    player.toggle_play();
                }
                if player.tick(dt) || player.current_frame_index() != *last_frame_idx {
                    *last_frame_idx = player.current_frame_index();
                    update_rgba_texture(texture, player.current_frame());
                }
                if player.is_playing {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }

                // Video/GIF canvas
                let ctrl_h = 54.0;
                let canvas_h = (ui.available_height() - ctrl_h).max(160.0);
                let avail = Vec2::new(ui.available_width(), canvas_h);
                let tex_size = texture.size_vec2();
                let scale = (avail.x / tex_size.x.max(1.0))
                    .min(avail.y / tex_size.y.max(1.0))
                    .min(2.0);
                ui.allocate_ui(avail, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.image((texture.id(), tex_size * scale));
                    });
                });

                // GIF transport bar
                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let play_text = if player.is_playing { "Pause" } else { "Play" };
                            if ui.button(play_text).clicked() {
                                player.toggle_play();
                            }
                            if ui.button("Restart").clicked() {
                                player.restart();
                            }
                            let max_idx = player.frame_count().saturating_sub(1);
                            let mut frame_idx = player.current_frame_index();
                            if ui
                                .add(
                                    egui::Slider::new(&mut frame_idx, 0..=max_idx)
                                        .show_value(false),
                                )
                                .changed()
                            {
                                player.is_playing = false;
                                player.seek_frame(frame_idx);
                                update_rgba_texture(texture, player.current_frame());
                            }
                            ui.label(format!(
                                "Frame {}/{} ({:.1}s/{:.1}s)",
                                player.current_frame_index() + 1,
                                player.frame_count(),
                                player.elapsed_secs(),
                                player.total_duration_secs()
                            ));
                            styled_checkbox(ui, palette, &mut player.looping, "Loop");
                            ui.label("Speed:");
                            for spd in [0.5f32, 1.0, 2.0] {
                                let selected_spd = (player.speed - spd).abs() < 0.05;
                                let spd_btn = egui::Button::new(
                                    RichText::new(format!("{spd}x")).color(if selected_spd {
                                        Color32::WHITE
                                    } else {
                                        palette.text_primary
                                    }),
                                )
                                .fill(if selected_spd {
                                    palette.accent
                                } else {
                                    palette.card_header_bg
                                })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if selected_spd {
                                        palette.accent
                                    } else {
                                        palette.card_border
                                    },
                                ));
                                if ui.add(spd_btn).clicked() {
                                    player.speed = spd;
                                }
                            }
                        });
                    });
            }
            LoadedMedia::Video {
                player,
                texture,
                known_generation,
            } => {
                if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                    player.toggle_play();
                }
                if let Some((gen, img)) = player.take_new_frame(*known_generation) {
                    *known_generation = gen;
                    match texture {
                        Some(tex) => update_rgba_texture(tex, &img),
                        None => *texture = Some(upload_rgba_texture(ctx, "viewer_vid", &img)),
                    }
                }
                if player.is_playing() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(16));
                }

                let ctrl_h = 56.0;
                let canvas_h = (ui.available_height() - ctrl_h).max(160.0);
                let avail = Vec2::new(ui.available_width(), canvas_h);
                ui.allocate_ui(avail, |ui| {
                    ui.centered_and_justified(|ui| {
                        if let Some(tex) = texture {
                            let tex_size = tex.size_vec2();
                            let scale = (avail.x / tex_size.x.max(1.0))
                                .min(avail.y / tex_size.y.max(1.0))
                                .min(2.0);
                            ui.image((tex.id(), tex_size * scale));
                        } else {
                            ui.spinner();
                        }
                    });
                });

                // MP4 Video + Audio transport controls
                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let play_text = if player.is_playing() { "Pause" } else { "Play" };
                            if ui.button(play_text).clicked() {
                                player.toggle_play();
                            }
                            if ui.button("Restart").clicked() {
                                player.restart();
                            }
                            let dur = player.duration_secs().max(0.1);
                            let mut cur = player.current_time_secs().clamp(0.0, dur);
                            if ui
                                .add(
                                    egui::Slider::new(&mut cur, 0.0..=dur)
                                        .show_value(false),
                                )
                                .changed()
                            {
                                player.seek(cur);
                            }
                            ui.label(format!(
                                "{} / {}",
                                format_mm_ss(cur),
                                format_mm_ss(dur)
                            ));

                            let mut muted = player.is_muted();
                            if styled_checkbox(ui, palette, &mut muted, "Mute").changed() {
                                player.set_muted(muted);
                            }
                            if player.has_audio() {
                                let mut vol = player.volume();
                                if ui
                                    .add(
                                        egui::Slider::new(&mut vol, 0.0..=1.0)
                                            .text("Vol")
                                            .show_value(false),
                                    )
                                    .changed()
                                {
                                    player.set_volume(vol);
                                }
                            } else {
                                ui.label(RichText::new("No Audio").color(palette.text_secondary));
                            }
                            let mut looping = player.is_looping();
                            if styled_checkbox(ui, palette, &mut looping, "Loop").changed() {
                                player.set_looping(looping);
                            }
                        });
                    });
            }
        }

        event
    }
}

fn upload_rgba_texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> TextureHandle {
    let color_img = ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    ctx.load_texture(name, color_img, TextureOptions::LINEAR)
}

fn update_rgba_texture(texture: &mut TextureHandle, img: &RgbaImage) {
    let color_img = ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    texture.set(color_img, TextureOptions::LINEAR);
}

fn format_mm_ss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m:02}:{s:02}")
}