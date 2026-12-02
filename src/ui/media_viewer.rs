use crate::history::{HistoryEntry, MediaKind};
use crate::playback::{AudioPlayer, GifPlayer, VideoPlayer};
use crate::ui::icons::{icon_square_button, SidebarIcon};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use image::RgbaImage;
use std::path::PathBuf;

/// Actions triggered inside the built-in Image/GIF/Video/Audio viewer & replayer.
pub enum MediaViewerEvent {
    BackToHistory,
    NavigateDelta(isize),
    EditImageFile(PathBuf),
    EditFrameImage(RgbaImage),
    PinImage(RgbaImage),
    OcrImage(RgbaImage),
    CopyImage(RgbaImage),
    CopyPath(PathBuf),
    OpenExternal(PathBuf),
    UploadEntry(String),
    CopyUrl(String),
    TrimVideo {
        source: PathBuf,
        start_secs: f64,
        end_secs: f64,
    },
    ConvertVideoToGif {
        source: PathBuf,
        start_secs: f64,
        end_secs: f64,
        fps: u32,
        scale: f32,
    },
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
        show_trim_bar: bool,
        trim_start: f64,
        trim_end: f64,
        gif_fps: u32,
        gif_scale: f32,
    },
    Audio {
        player: AudioPlayer,
    },
    LoadError(String),
}

/// Built-in viewer and replayer for snapshots, animated GIFs, MP4/WebM videos, and WAV/M4A audio.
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
                    let dur = player.duration_secs().max(0.2);
                    let (gen, tex) = match player.take_new_frame(0) {
                        Some((g, img)) => (g, Some(upload_rgba_texture(ctx, "viewer_vid", &img))),
                        None => (0, None),
                    };
                    LoadedMedia::Video {
                        player,
                        texture: tex,
                        known_generation: gen,
                        show_trim_bar: false,
                        trim_start: 0.0,
                        trim_end: dur,
                        gif_fps: 15,
                        gif_scale: 0.75,
                    }
                }
                Err(err) => LoadedMedia::LoadError(format!("Failed to open video: {err}")),
            },
            MediaKind::Audio => match AudioPlayer::open(&entry.file_path) {
                Ok(player) => LoadedMedia::Audio { player },
                Err(err) => LoadedMedia::LoadError(format!("Failed to open audio: {err}")),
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
                    ui.spacing_mut().interact_size.y = 26.0;
                    if with_usage_tip(
                        ui.add(egui::Button::new("<- Back").min_size(Vec2::new(0.0, 26.0))),
                        "Return to History browser",
                        "Click or press Esc to close the viewer and return to thumbnails.",
                    )
                    .clicked()
                    {
                        event = Some(MediaViewerEvent::BackToHistory);
                    }
                    if with_usage_tip(
                        icon_square_button(
                            ui,
                            palette,
                            SidebarIcon::ChevronLeft,
                            Vec2::new(28.0, 26.0),
                            egui::Sense::click(),
                            false,
                            None,
                        ),
                        "Previous capture",
                        "Click or press Left Arrow to view the previous item in History.",
                    )
                    .clicked()
                    {
                        event = Some(MediaViewerEvent::NavigateDelta(-1));
                    }
                    if with_usage_tip(
                        icon_square_button(
                            ui,
                            palette,
                            SidebarIcon::ChevronRight,
                            Vec2::new(28.0, 26.0),
                            egui::Sense::click(),
                            false,
                            None,
                        ),
                        "Next capture",
                        "Click or press Right Arrow to view the next item in History.",
                    )
                    .clicked()
                    {
                        event = Some(MediaViewerEvent::NavigateDelta(1));
                    }
                    ui.separator();
                    let info_max_w = (ui.available_width() - 680.0).max(90.0);
                    ui.add_sized(
                        Vec2::new(info_max_w, 24.0),
                        egui::Label::new(
                            RichText::new(format!(
                                "{}  ({}×{}, {})",
                                self.entry.file_name,
                                self.entry.width,
                                self.entry.height,
                                self.entry.formatted_size()
                            ))
                            .strong()
                            .color(palette.text_primary),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if with_usage_tip(
                            ui.button("Delete"),
                            "Delete this capture",
                            "Click to remove from History and delete the file from disk.",
                        )
                        .clicked()
                        {
                            event = Some(MediaViewerEvent::DeleteEntry(self.entry.id.clone()));
                        }
                        if with_usage_tip(
                            ui.button("Open External"),
                            "Open in default Windows app",
                            "Click to open this file with your system Photos or media player.",
                        )
                        .clicked()
                        {
                            event = Some(MediaViewerEvent::OpenExternal(self.entry.file_path.clone()));
                        }
                        if with_usage_tip(
                            ui.button("Copy Path"),
                            "Copy full file path",
                            "Click to copy the Windows path on disk to your clipboard.",
                        )
                        .clicked()
                        {
                            event = Some(MediaViewerEvent::CopyPath(self.entry.file_path.clone()));
                        }
                        if let Some(ref url) = self.entry.uploaded_url {
                            if with_usage_tip(
                                ui.button("Copy URL"),
                                "Copy uploaded link",
                                &format!("Click to copy {url} to your clipboard."),
                            )
                            .clicked()
                            {
                                event = Some(MediaViewerEvent::CopyUrl(url.clone()));
                            }
                        }
                        if with_usage_tip(
                            ui.button("Upload"),
                            "Upload to Cloud / Custom",
                            "Click to upload this capture using your configured uploader in Settings.",
                        )
                        .clicked()
                        {
                            event = Some(MediaViewerEvent::UploadEntry(self.entry.id.clone()));
                        }
                        match &mut self.media {
                            LoadedMedia::Image { image, .. } => {
                                if with_usage_tip(
                                    ui.button("Pin to Screen"),
                                    "Pin floating reference window",
                                    "Click to float this image always-on-top over any application.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::PinImage(image.clone()));
                                }
                                if with_usage_tip(
                                    ui.button("OCR Text"),
                                    "Extract text via Windows OCR",
                                    "Click to recognize readable text inside this image.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::OcrImage(image.clone()));
                                }
                                if with_usage_tip(
                                    ui.button("Copy Image"),
                                    "Copy image to clipboard",
                                    "Click to place this image onto your clipboard for pasting.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::CopyImage(image.clone()));
                                }
                                if with_usage_tip(
                                    ui.add(
                                        egui::Button::new(
                                            RichText::new("Edit Image").color(Color32::WHITE),
                                        )
                                        .fill(palette.accent)
                                        .stroke(egui::Stroke::new(1.0_f32, palette.accent)),
                                    ),
                                    "Open in Image Editor",
                                    "Click to annotate with arrows, boxes, live blur/pixelate, text, or crop.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::EditImageFile(
                                        self.entry.file_path.clone(),
                                    ));
                                }
                            }
                            LoadedMedia::Gif { player, .. } => {
                                if with_usage_tip(
                                    ui.button("OCR Frame"),
                                    "OCR current GIF frame",
                                    "Click to extract readable text from the currently paused/displayed frame.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::OcrImage(
                                        player.current_frame().clone(),
                                    ));
                                }
                                if with_usage_tip(
                                    ui.button("Edit Frame"),
                                    "Edit current GIF frame",
                                    "Click to send this GIF frame as a snapshot into the Image Editor.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::EditFrameImage(
                                        player.current_frame().clone(),
                                    ));
                                }
                            }
                            LoadedMedia::Video {
                                player,
                                show_trim_bar,
                                ..
                            } => {
                                if with_usage_tip(
                                    ui.button(if *show_trim_bar {
                                        "Hide Trim / GIF"
                                    } else {
                                        "Trim / Export GIF"
                                    }),
                                    "Toggle Video Trimmer & GIF Converter",
                                    "Click to open In/Out trim sliders and MP4-to-GIF export controls below.",
                                )
                                .clicked()
                                {
                                    *show_trim_bar = !*show_trim_bar;
                                }
                                if with_usage_tip(
                                    ui.button("OCR Frame"),
                                    "OCR current video frame",
                                    "Click to recognize text visible on the current video frame.",
                                )
                                .clicked()
                                {
                                    if let Some(frame) = player.grab_current_frame() {
                                        event = Some(MediaViewerEvent::OcrImage(frame));
                                    }
                                }
                                if with_usage_tip(
                                    ui.button("Grab Frame to Editor"),
                                    "Extract still frame to Editor",
                                    "Click to capture the current video frame and open it in the Image Editor.",
                                )
                                .clicked()
                                {
                                    if let Some(frame) = player.grab_current_frame() {
                                        event = Some(MediaViewerEvent::EditFrameImage(frame));
                                    }
                                }
                            }
                            LoadedMedia::Audio { .. } | LoadedMedia::LoadError(_) => {}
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
                    if with_usage_tip(
                        ui.add(fit_btn),
                        "Fit image inside window",
                        "Click to scale the image automatically to fit the viewer area.",
                    )
                    .clicked()
                    {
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
                    if with_usage_tip(
                        ui.add(zoom_100_btn),
                        "Zoom to 100% (actual pixels)",
                        "Click to inspect the screenshot at native 1:1 pixel resolution.",
                    )
                    .clicked()
                    {
                        *fit_to_window = false;
                        *zoom = 1.0;
                    }
                    if with_usage_tip(
                        ui.button("−"),
                        "Zoom out",
                        "Click to shrink preview scale (down to 10%).",
                    )
                    .clicked()
                    {
                        *fit_to_window = false;
                        *zoom = (*zoom * 0.8).max(0.1);
                    }
                    ui.label(format!("{:.0}%", *zoom * 100.0));
                    if with_usage_tip(
                        ui.button("+"),
                        "Zoom in",
                        "Click to magnify pixel details (up to 600%).",
                    )
                    .clicked()
                    {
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
                            if with_usage_tip(
                                ui.button(play_text),
                                "Play / Pause GIF",
                                "Click or press Space to toggle animated GIF playback.",
                            )
                            .clicked()
                            {
                                player.toggle_play();
                            }
                            if with_usage_tip(
                                ui.button("Restart"),
                                "Restart from frame 1",
                                "Click to jump back to the first GIF frame.",
                            )
                            .clicked()
                            {
                                player.restart();
                            }
                            let max_idx = player.frame_count().saturating_sub(1);
                            let mut frame_idx = player.current_frame_index();
                            if with_usage_tip(
                                ui.add(
                                    egui::Slider::new(&mut frame_idx, 0..=max_idx)
                                        .show_value(false),
                                ),
                                "Scrub GIF frames",
                                "Drag to inspect any individual frame; use Edit Frame above to annotate it.",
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
                            with_usage_tip(
                                styled_checkbox(ui, palette, &mut player.looping, "Loop"),
                                "Loop GIF playback",
                                "Check to replay continuously when reaching the final frame.",
                            );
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
                                if with_usage_tip(
                                    ui.add(spd_btn),
                                    &format!("Set GIF playback speed to {spd}x"),
                                    "Click to preview frames slower (0.5x) or faster (2x).",
                                )
                                .clicked()
                                {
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
                show_trim_bar,
                trim_start,
                trim_end,
                gif_fps,
                gif_scale,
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

                let ctrl_h = if *show_trim_bar { 104.0 } else { 56.0 };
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
                            if with_usage_tip(
                                ui.button(play_text),
                                "Play / Pause video",
                                "Click or press Space to play or pause video and synced audio.",
                            )
                            .clicked()
                            {
                                player.toggle_play();
                            }
                            if with_usage_tip(
                                ui.button("Restart"),
                                "Restart from 00:00",
                                "Click to jump back to the beginning of the recording.",
                            )
                            .clicked()
                            {
                                player.restart();
                            }
                            let dur = player.duration_secs().max(0.1);
                            let mut cur = player.current_time_secs().clamp(0.0, dur.max(0.0));
                            if with_usage_tip(
                                ui.add(
                                    egui::Slider::new(&mut cur, 0.0..=dur)
                                        .show_value(false),
                                ),
                                "Seek video timeline",
                                "Drag to scrub cleanly to any timestamp in the recording.",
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
                            if with_usage_tip(
                                styled_checkbox(ui, palette, &mut muted, "Mute"),
                                "Mute playback audio",
                                "Check to silence desktop/microphone audio tracks while previewing.",
                            )
                            .changed()
                            {
                                player.set_muted(muted);
                            }
                            if player.has_audio() {
                                let mut vol = player.volume();
                                if with_usage_tip(
                                    ui.add(
                                        egui::Slider::new(&mut vol, 0.0..=1.0)
                                            .text("Vol")
                                            .show_value(false),
                                    ),
                                    "Playback volume",
                                    "Drag left/right to adjust preview loudness (0% to 100%).",
                                )
                                .changed()
                                {
                                    player.set_volume(vol);
                                }
                            } else {
                                ui.label(RichText::new("No Audio").color(palette.text_secondary));
                            }
                            let mut looping = player.is_looping();
                            if with_usage_tip(
                                styled_checkbox(ui, palette, &mut looping, "Loop"),
                                "Loop video playback",
                                "Check to automatically restart when the video finishes.",
                            )
                            .changed()
                            {
                                player.set_looping(looping);
                            }
                        });
                        if *show_trim_bar {
                            ui.add_space(4.0);
                            ui.separator();
                            let dur = player.duration_secs().max(0.2);
                            *trim_start = trim_start.clamp(0.0, (dur - 0.1).max(0.0));
                            *trim_end = trim_end.clamp((*trim_start + 0.1).min(dur), dur);
                            ui.horizontal(|ui| {
                                ui.label("In:");
                                with_usage_tip(
                                    ui.add(
                                        egui::Slider::new(trim_start, 0.0..=(dur - 0.1).max(0.05))
                                            .max_decimals(1)
                                            .suffix("s"),
                                    ),
                                    "Trim start timestamp (In)",
                                    "Drag to set where the trimmed MP4 or exported GIF begins.",
                                );
                                ui.label("Out:");
                                with_usage_tip(
                                    ui.add(
                                        egui::Slider::new(
                                            trim_end,
                                            (*trim_start + 0.1).min(dur)..=dur,
                                        )
                                        .max_decimals(1)
                                        .suffix("s"),
                                    ),
                                    "Trim end timestamp (Out)",
                                    "Drag to set where the trimmed MP4 or exported GIF ends.",
                                );
                                if with_usage_tip(
                                    ui.button("Export Trimmed MP4"),
                                    "Save trimmed MP4 clip",
                                    "Click to re-encode the [In..Out] range as a new MP4 in History.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::TrimVideo {
                                        source: self.entry.file_path.clone(),
                                        start_secs: *trim_start,
                                        end_secs: *trim_end,
                                    });
                                }
                                with_usage_tip(
                                    ui.add(
                                        egui::DragValue::new(gif_fps)
                                            .range(5..=24)
                                            .suffix(" fps"),
                                    ),
                                    "GIF frame rate",
                                    "Drag to choose 5–24 FPS for MP4-to-GIF export (12–15 fps balances smoothness & size).",
                                );
                                with_usage_tip(
                                    ui.add(
                                        egui::DragValue::new(gif_scale)
                                            .range(0.25..=1.0)
                                            .speed(0.05)
                                            .prefix("×"),
                                    ),
                                    "GIF resolution scale",
                                    "Drag between ×0.25 and ×1.0 to shrink GIF dimensions for smaller file sizes.",
                                );
                                if with_usage_tip(
                                    ui.button("Export as GIF"),
                                    "Convert video clip to GIF",
                                    "Click to export the [In..Out] range as an animated GIF added to History.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::ConvertVideoToGif {
                                        source: self.entry.file_path.clone(),
                                        start_secs: *trim_start,
                                        end_secs: *trim_end,
                                        fps: *gif_fps,
                                        scale: *gif_scale,
                                    });
                                }
                            });
                        }
                    });
            }
            LoadedMedia::Audio { player } => {
                if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                    player.toggle_play();
                }
                if player.is_playing() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                }
                let ctrl_h = 56.0;
                let canvas_h = (ui.available_height() - ctrl_h).max(160.0);
                let avail = Vec2::new(ui.available_width(), canvas_h);
                ui.allocate_ui(avail, |ui| {
                    let area = ui.available_rect_before_wrap();
                    let painter = ui.painter_at(area);
                    painter.rect_filled(area, CornerRadius::same(8), palette.card_bg);
                    let bars = player.waveform_peaks();
                    let dur = player.duration_secs().max(0.1);
                    let progress = (player.current_time_secs() / dur).clamp(0.0, 1.0) as f32;
                    let pad_x = 36.0;
                    let usable_w = (area.width() - pad_x * 2.0).max(40.0);
                    let step = usable_w / (bars.len().max(1) as f32);
                    let cy = area.center().y;
                    let max_h = (area.height() * 0.65).max(30.0);
                    for (idx, amp) in bars.iter().enumerate() {
                        let frac = (idx as f32) / (bars.len().max(1) as f32);
                        let x = area.min.x + pad_x + (idx as f32) * step;
                        let h = (amp * max_h).max(4.0);
                        let col = if frac <= progress {
                            palette.accent
                        } else {
                            palette.card_border
                        };
                        let r = egui::Rect::from_center_size(
                            egui::pos2(x + step * 0.4, cy),
                            Vec2::new((step * 0.65).max(2.0), h),
                        );
                        painter.rect_filled(r, CornerRadius::same(2), col);
                    }
                });

                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let play_text = if player.is_playing() { "Pause" } else { "Play" };
                            if with_usage_tip(
                                ui.button(play_text),
                                "Play / Pause audio",
                                "Click or press Space to play or pause this audio clip.",
                            )
                            .clicked()
                            {
                                player.toggle_play();
                            }
                            if with_usage_tip(
                                ui.button("Restart"),
                                "Restart from 00:00",
                                "Click to rewind to the beginning of the audio file.",
                            )
                            .clicked()
                            {
                                player.restart();
                            }
                            let dur = player.duration_secs().max(0.1);
                            let mut cur = player.current_time_secs().clamp(0.0, dur);
                            if with_usage_tip(
                                ui.add(egui::Slider::new(&mut cur, 0.0..=dur).show_value(false)),
                                "Seek audio timeline",
                                "Drag to jump to any position along the waveform.",
                            )
                            .changed()
                            {
                                player.seek(cur);
                            }
                            ui.label(format!("{} / {}", format_mm_ss(cur), format_mm_ss(dur)));
                            let mut muted = player.is_muted();
                            if with_usage_tip(
                                styled_checkbox(ui, palette, &mut muted, "Mute"),
                                "Mute audio output",
                                "Check to silence playback without pausing the timeline.",
                            )
                            .changed()
                            {
                                player.set_muted(muted);
                            }
                            let mut vol = player.volume();
                            if with_usage_tip(
                                ui.add(
                                    egui::Slider::new(&mut vol, 0.0..=1.0)
                                        .text("Vol")
                                        .show_value(false),
                                ),
                                "Audio playback volume",
                                "Drag left/right to adjust speaker volume (0% to 100%).",
                            )
                            .changed()
                            {
                                player.set_volume(vol);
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