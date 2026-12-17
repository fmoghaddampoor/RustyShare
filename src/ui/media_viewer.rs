use crate::history::{HistoryEntry, MediaKind};
use crate::playback::{AudioPlayer, GifPlayer, VideoAudioWaveform, VideoPlayer};
use crate::tools::ReverseSearchEngine;
use crate::ui::icons::{icon_square_button, SidebarIcon};
use crate::ui::theme::{styled_checkbox, with_usage_tip, AppPalette};
use egui::{Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use image::RgbaImage;
use std::path::PathBuf;

/// Actions triggered inside the built-in Image/GIF/Video/Audio viewer & replayer.
pub enum MediaViewerEvent {
    BackToHistory,
    AudioPlaybackVolume(f32),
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
    OpenUrl(String),
    DeleteRemote(String),
    PrintImage(PathBuf),
    ReverseImageSearch {
        id: String,
        engine: ReverseSearchEngine,
    },
    TrimVideo {
        source: PathBuf,
        start_secs: f64,
        end_secs: f64,
    },
    /// Save a selected range of the currently decoded GIF.
    TrimGif {
        /// Shared decoded GIF frames for the background export.
        player: GifPlayer,
        /// First zero-based frame to include.
        first_frame: usize,
        /// Last zero-based frame to include.
        last_frame: usize,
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
        trim_range: Option<(usize, usize)>,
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
        Self::open_with_audio_volume(ctx, entry, 1.0)
    }

    pub(crate) fn open_with_audio_volume(ctx: &egui::Context, entry: HistoryEntry, volume: f32) -> Self {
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
                        trim_range: None,
                    }
                }
                Err(err) => LoadedMedia::LoadError(format!("Failed to open GIF: {err}")),
            },
            MediaKind::Video => match VideoPlayer::open_with_volume(&entry.file_path, volume) {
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
            MediaKind::Audio => match AudioPlayer::open_with_volume(&entry.file_path, volume) {
                Ok(player) => LoadedMedia::Audio { player },
                Err(err) => LoadedMedia::LoadError(format!("Failed to open audio: {err}")),
            },
        };
        Self { entry, media }
    }

    /// Returns `true` when viewing a video whose background audio waveform scan has finished.
    pub fn is_video_waveform_ready(&self) -> bool {
        match &self.media {
            LoadedMedia::Video { player, .. } => player.waveform_snapshot().is_some(),
            _ => true,
        }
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
                            if with_usage_tip(
                                ui.button("Open URL"),
                                "Open uploaded URL in browser",
                                &format!("Click to open {url} in your default browser."),
                            )
                            .clicked()
                            {
                                event = Some(MediaViewerEvent::OpenUrl(url.clone()));
                            }
                            if let Some(ref del) = self.entry.deletion_url {
                                let _ = del;
                                if with_usage_tip(
                                    ui.button("Delete Remote"),
                                    "Delete uploaded file on remote host",
                                    "Sends a delete request to the host's recorded deletion URL.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::DeleteRemote(self.entry.id.clone()));
                                }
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
                                    ui.button("Print"),
                                    "Print image",
                                    "Opens Windows print dialog for this image.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::PrintImage(
                                        self.entry.file_path.clone(),
                                    ));
                                }
                                if with_usage_tip(
                                    ui.button("Lens Search"),
                                    "Reverse image search",
                                    "Uploads if needed or searches the uploaded image URL in Google Lens.",
                                )
                                .clicked()
                                {
                                    event = Some(MediaViewerEvent::ReverseImageSearch {
                                        id: self.entry.id.clone(),
                                        engine: ReverseSearchEngine::GoogleLens,
                                    });
                                }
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
                trim_range,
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
                let ctrl_h = if trim_range.is_some() { 112.0 } else { 60.0 };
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
                            if with_usage_tip(
                                ui.button("Trim GIF"),
                                "Select a frame range to keep",
                                "Open the trim controls and set the first and last frames.",
                            )
                            .clicked() {
                                *trim_range = if trim_range.is_some() {
                                    None
                                } else {
                                    Some((1, player.frame_count()))
                                };
                            }
                        });
                        if let Some((first, last)) = trim_range {
                            ui.horizontal(|ui| {
                                ui.label("First frame");
                                ui.add(egui::DragValue::new(first).range(1..=*last));
                                ui.label("Last frame");
                                ui.add(egui::DragValue::new(last).range(*first..=player.frame_count()));
                                if with_usage_tip(
                                    ui.button("Save trimmed GIF"),
                                    "Export the selected GIF frames",
                                    "Set the range first, then save the result as a new History item.",
                                )
                                .clicked() {
                                    event = Some(MediaViewerEvent::TrimGif {
                                        player: player.clone(),
                                        first_frame: *first - 1,
                                        last_frame: *last - 1,
                                    });
                                }
                            });
                        }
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
                } else if player.has_audio() && player.waveform_snapshot().is_none() {
                    // Keep refreshing briefly while background audio scan finishes for paused videos.
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }

                let mut volume = player.volume();
                if player.has_audio() {
                    volume = playback_wheel_volume(ui, volume);
                }
                let ctrl_h = if *show_trim_bar { 200.0 } else { 152.0 };
                let canvas_h = (ui.available_height() - ctrl_h).max(40.0);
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
                        ui.horizontal_wrapped(|ui| {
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
                                with_usage_tip(
                                    ui.add(
                                        egui::Slider::new(&mut volume, 0.0..=1.0)
                                            .text("Vol")
                                            .show_value(false),
                                    ),
                                    "Playback volume",
                                    "Drag the slider or scroll over the focused video viewer.",
                                );
                                ui.label(format!("{:.0}%", volume * 100.0));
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
                        ui.add_space(4.0);
                        render_video_audio_waveform_strip(
                            ui,
                            palette,
                            player,
                            *show_trim_bar,
                            *trim_start,
                            *trim_end,
                        );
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
                if volume != player.volume() {
                    player.set_volume(volume);
                    if event.is_none() {
                        event = Some(MediaViewerEvent::AudioPlaybackVolume(volume));
                    }
                }
            }
            LoadedMedia::Audio { player } => {
                if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                    player.toggle_play();
                }
                let volume = playback_wheel_volume(ui, player.volume());
                if volume != player.volume() {
                    player.set_volume(volume);
                    if event.is_none() {
                        event = Some(MediaViewerEvent::AudioPlaybackVolume(volume));
                    }
                }
                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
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
                                ctx.request_repaint_after(std::time::Duration::from_millis(33));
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
                                        .show_value(false),
                                ),
                                "Audio playback volume",
                                "Drag the slider or scroll over the audio player to adjust playback volume.",
                            )
                            .changed()
                            {
                                player.set_volume(vol);
                                if event.is_none() { event = Some(MediaViewerEvent::AudioPlaybackVolume(vol)); }
                            }
                            ui.label(format!("Vol {:.0}%", vol * 100.0));
                            let mut reduce_noise = player.noise_reduction();
                            if with_usage_tip(
                                styled_checkbox(ui, palette, &mut reduce_noise, "Noise reduction"),
                                "Reduce noise during playback",
                                "Attenuate low rumble and quiet background noise in this playback.",
                            ).changed() {
                                player.set_noise_reduction(reduce_noise);
                            }
                            if player.waveform_pending() {
                                ui.label("Updating waveform…");
                            }
                        });
                    });

                render_audio_waveform(ui, palette, player);
                if player.is_playing() || player.waveform_pending() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                }
            }
        }

        event
    }
}

fn render_audio_waveform(ui: &mut Ui, palette: &AppPalette, player: &AudioPlayer) {
    let (area, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
    let painter = ui.painter_at(area);
    painter.rect_filled(area, CornerRadius::same(8), palette.card_bg);
    let plot = area.shrink2(Vec2::new((area.width() * 0.05).min(36.0), (area.height() * 0.08).min(20.0)));
    if plot.width() <= 0.0 || plot.height() <= 0.0 {
        return;
    }

    let fraction = |x: f32| ((x - plot.left()) / plot.width()).clamp(0.0, 1.0);
    let duration = player.duration_secs();
    let mut progress = (player.current_time_secs() / duration).clamp(0.0, 1.0) as f32;
    if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.clicked()) {
        progress = fraction(pointer.x);
        player.seek(f64::from(progress) * duration);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }

    let bars = player.waveform_peaks();
    let step = plot.width() / bars.len().max(1) as f32;
    for (index, peak) in bars.iter().enumerate() {
        let x = plot.left() + (index as f32 + 0.5) * step;
        let height = (peak.sqrt() * plot.height() * 0.72).max(1.0);
        let color = if fraction(x) <= progress { palette.accent } else { palette.card_border };
        let bar = egui::Rect::from_center_size(egui::pos2(x, plot.center().y), Vec2::new(step * 0.65, height));
        painter.rect_filled(bar, CornerRadius::same(2), color);
    }

    let blue = Color32::from_rgb(49, 127, 245);
    let playhead_x = plot.left() + progress * plot.width();
    painter.vline(playhead_x, plot.y_range(), Stroke::new(1.5_f32, blue.gamma_multiply(0.65)));
    painter.line_segment(
        [egui::pos2(playhead_x - 4.0, plot.top()), egui::pos2(playhead_x + 4.0, plot.top())],
        Stroke::new(2.0_f32, blue),
    );
    if let Some(pointer) = response.hover_pos() {
        let x = pointer.x.clamp(plot.left(), plot.right());
        painter.vline(x, plot.y_range(), Stroke::new(1.5_f32, blue));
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

fn playback_wheel_volume(ui: &Ui, volume: f32) -> f32 {
    if !ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
        return volume;
    }
    let scroll = ui.input(|i| {
        if i.focused && !i.modifiers.ctrl {
            i.raw_scroll_delta.y
        } else {
            0.0
        }
    });
    (volume + scroll * (0.05 / 40.0)).clamp(0.0, 1.0)
}

fn render_video_audio_waveform_strip(
    ui: &mut Ui,
    palette: &AppPalette,
    player: &VideoPlayer,
    show_trim_bar: bool,
    trim_start: f64,
    trim_end: f64,
) {
    let strip_height = 78.0;
    let snapshot: Option<VideoAudioWaveform> = player.waveform_snapshot();
    let live_level = player.live_audio_level().clamp(0.0, 1.0);
    let duration_secs = player.duration_secs().max(0.1);
    let progress = (player.current_time_secs() / duration_secs).clamp(0.0, 1.0) as f32;

    ui.horizontal(|ui| {
        let (status_label, status_color, status_detail) = if !player.has_audio() {
            ("No Audio", palette.text_secondary, "No audio track in clip")
        } else {
            match snapshot.as_ref() {
                None => ("Scanning...", palette.warning, "Reading audio waveform"),
                Some(wf) if wf.has_audible_sound => {
                    ("Sound", palette.success, "Audio waveform detected")
                }
                Some(_) => ("Silent", palette.text_secondary, "Audio track has silence only"),
            }
        };

        // Compact VU meter + status badge so muted playback still shows live sound presence.
        let (meter_rect, meter_resp) =
            ui.allocate_exact_size(Vec2::new(8.0, strip_height), egui::Sense::hover());
        with_usage_tip(
            meter_resp,
            "Live audio output meter",
            "Pulses with the video's decoded sound level even when speakers are muted or off.",
        );
        let painter = ui.painter();
        painter.rect_filled(meter_rect, CornerRadius::same(3), palette.window_bg);
        painter.rect_stroke(
            meter_rect,
            CornerRadius::same(3),
            Stroke::new(1.0_f32, palette.card_border),
            egui::StrokeKind::Inside,
        );
        if live_level > 0.01 {
            let meter_inner = meter_rect.shrink(1.5);
            let fill_h = (meter_inner.height() * live_level).max(3.0);
            let fill_rect = egui::Rect::from_min_max(
                egui::pos2(meter_inner.min.x, meter_inner.max.y - fill_h),
                meter_inner.max,
            );
            let meter_col = if live_level > 0.78 {
                palette.warning
            } else {
                palette.success
            };
            painter.rect_filled(fill_rect, CornerRadius::same(2), meter_col);
        }

        ui.allocate_ui_with_layout(
            Vec2::new(92.0, strip_height),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(status_label)
                        .size(11.5)
                        .strong()
                        .color(status_color),
                );
                let sub_text = if player.has_audio() && player.is_muted() {
                    "Muted view"
                } else {
                    status_detail
                };
                ui.label(
                    RichText::new(sub_text)
                        .size(9.5)
                        .color(palette.text_secondary),
                );
            },
        );

        let wave_w = ui.available_width().max(80.0);
        let (wave_rect, raw_resp) =
            ui.allocate_exact_size(Vec2::new(wave_w, strip_height), egui::Sense::click_and_drag());
        let wave_resp = with_usage_tip(
            raw_resp,
            "Video audio waveform",
            "Displays sound waves across the full recording even with speakers off. Click or drag to seek.",
        );

        let wave_painter = ui.painter_at(wave_rect);
        wave_painter.rect_filled(wave_rect, CornerRadius::same(4), palette.window_bg);
        wave_painter.rect_stroke(
            wave_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, palette.card_border),
            egui::StrokeKind::Inside,
        );

        let inner = wave_rect.shrink2(Vec2::new(4.0, 3.0));
        let baseline_col = Color32::from_rgba_unmultiplied(
            palette.card_border.r(),
            palette.card_border.g(),
            palette.card_border.b(),
            120,
        );
        wave_painter.line_segment(
            [
                egui::pos2(inner.min.x, inner.center().y),
                egui::pos2(inner.max.x, inner.center().y),
            ],
            Stroke::new(1.0_f32, baseline_col),
        );

        if show_trim_bar && duration_secs > 0.05 {
            let start_frac = (trim_start / duration_secs).clamp(0.0, 1.0) as f32;
            let end_frac = (trim_end / duration_secs).clamp(start_frac as f64, 1.0) as f32;
            let trim_rect = egui::Rect::from_min_max(
                egui::pos2(inner.min.x + start_frac * inner.width(), inner.min.y),
                egui::pos2(inner.min.x + end_frac * inner.width(), inner.max.y),
            );
            let trim_fill = Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                32,
            );
            wave_painter.rect_filled(trim_rect, CornerRadius::same(2), trim_fill);
        }

        match snapshot.as_ref() {
            Some(wf) if wf.has_audible_sound && !wf.peaks.is_empty() => {
                let count = wf.peaks.len();
                let step = inner.width() / (count as f32);
                let bar_w = (step * 0.8).max(1.0);
                let max_bar_h = (inner.height() - 2.0).max(4.0);
                let reference_peak = wf.peak_level.max(0.01);
                let unplayed_col = Color32::from_rgba_unmultiplied(
                    palette.success.r(),
                    palette.success.g(),
                    palette.success.b(),
                    185,
                );
                for (idx, &amp) in wf.peaks.iter().enumerate() {
                    let frac = (idx as f32 + 0.5) / (count as f32);
                    let cx = inner.min.x + frac * inner.width();
                    let h = if amp == 0.0 {
                        1.0
                    } else {
                        ((amp / reference_peak).sqrt() * max_bar_h).clamp(2.0, max_bar_h)
                    };
                    let col = if amp == 0.0 {
                        palette.card_border
                    } else if frac <= progress {
                        palette.accent
                    } else {
                        unplayed_col
                    };
                    let bar_rect = egui::Rect::from_center_size(
                        egui::pos2(cx, inner.center().y),
                        Vec2::new(bar_w, h),
                    );
                    wave_painter.rect_filled(bar_rect, CornerRadius::same(1), col);
                }
            }
            Some(wf) => {
                let empty_msg = if wf.has_audio_stream {
                    "Audio track contains silence only"
                } else {
                    "Video has no audio stream"
                };
                wave_painter.text(
                    inner.center(),
                    egui::Align2::CENTER_CENTER,
                    empty_msg,
                    egui::FontId::proportional(10.5),
                    palette.text_secondary,
                );
            }
            None => {
                wave_painter.text(
                    inner.center(),
                    egui::Align2::CENTER_CENTER,
                    "Scanning audio waveform...",
                    egui::FontId::proportional(10.5),
                    palette.text_secondary,
                );
            }
        }

        let playhead_x = inner.min.x + progress * inner.width();
        wave_painter.line_segment(
            [
                egui::pos2(playhead_x, wave_rect.min.y + 2.0),
                egui::pos2(playhead_x, wave_rect.max.y - 2.0),
            ],
            Stroke::new(1.5_f32, Color32::WHITE),
        );
        if live_level > 0.02 && player.is_playing() {
            wave_painter.circle_filled(
                egui::pos2(playhead_x, wave_rect.min.y + 4.0),
                (2.2 + live_level * 2.0).min(4.0),
                palette.success,
            );
        }

        if let Some(pos) = wave_resp.hover_pos() {
            let x = pos.x.clamp(inner.min.x, inner.max.x);
            wave_painter.vline(
                x,
                inner.y_range(),
                Stroke::new(1.0_f32, Color32::from_rgb(65, 160, 255)),
            );
        }
        if wave_resp.clicked() || wave_resp.dragged() {
            if let Some(pos) = wave_resp.interact_pointer_pos() {
                let frac = ((pos.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
                player.seek((frac as f64) * duration_secs);
            }
        }
    });
}
