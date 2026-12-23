//! GPUI media viewer page for images, animated GIFs, videos, and audio recordings.

use crate::app::DashboardPage;
use crate::capture::copy_text_to_clipboard;
use crate::history::{HistoryEntry, MediaFilter, MediaKind};
use crate::playback::audio_player::AudioPlayer;
use crate::playback::gif_player::GifPlayer;
use crate::playback::video_player::VideoPlayer;
use crate::ui::dashboard::{empty_state, page_header, DashboardView};
use crate::ui::gpui_image::{into_render_image, rgba_to_render_image};
use crate::ui::theme::AppPalette;
use crate::ui::widgets::{
    accent_button, chip_button, muted, slider_bar, styled_button,
};
use gpui::{canvas, div, fill, img, point, prelude::*, px, size, AnyElement, Context, ObjectFit};
use image::RgbaImage;
use std::sync::Arc;
use std::time::Instant;

/// Loaded media backend for the viewer page.
pub enum ViewerMedia {
    Image(Arc<gpui::RenderImage>),
    Gif(GifPlayer),
    Video(VideoPlayer),
    Audio(AudioPlayer),
    Error(String),
}

/// Active viewer session stored in [`RustyShareCore`].
pub struct ViewerState {
    pub entry: HistoryEntry,
    pub media: ViewerMedia,
    pub last_tick: Instant,
    pub gif_playing: bool,
    /// Whether the video Trim / Export GIF bar is expanded.
    pub show_trim: bool,
    /// Trim range start in seconds.
    pub trim_start: f64,
    /// Trim range end in seconds (0 means "use full duration").
    pub trim_end: f64,
}

impl ViewerState {
    /// Opens a history entry's file with the matching playback backend.
    pub fn open(entry: HistoryEntry, volume: f32) -> Self {
        let path = entry.file_path.clone();
        let media = match entry.media_kind {
            MediaKind::Image => match image::open(&path) {
                Ok(img) => ViewerMedia::Image(rgba_to_render_image(&img.to_rgba8())),
                Err(err) => ViewerMedia::Error(format!("Could not open image: {err}")),
            },
            MediaKind::Gif => match GifPlayer::load(&path) {
                Ok(player) => ViewerMedia::Gif(player),
                Err(err) => ViewerMedia::Error(format!("Could not open GIF: {err}")),
            },
            MediaKind::Video => match VideoPlayer::open_with_volume(&path, volume) {
                Ok(player) => ViewerMedia::Video(player),
                Err(err) => ViewerMedia::Error(format!("Could not open video: {err}")),
            },
            MediaKind::Audio => match AudioPlayer::open_with_volume(&path, volume) {
                Ok(player) => ViewerMedia::Audio(player),
                Err(err) => ViewerMedia::Error(format!("Could not open audio: {err}")),
            },
        };
        Self {
            entry,
            media,
            last_tick: Instant::now(),
            gif_playing: true,
            show_trim: false,
            trim_start: 0.0,
            trim_end: 0.0,
        }
    }
}

fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn frame_box(palette: &AppPalette, child: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .min_h(px(220.0))
        .items_center()
        .justify_center()
        .rounded_lg()
        .bg(palette.input_bg)
        .border_1()
        .border_color(palette.card_border)
        .overflow_hidden()
        .child(child)
        .into_any_element()
}

impl DashboardView {
    pub(crate) fn render_viewer_page(
        &mut self,
        entry_id: &str,
        palette: &AppPalette,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = {
            let c = self.core.read(cx);
            c.viewer
                .as_ref()
                .filter(|v| v.entry.id == entry_id)
                .map(|v| v.entry.clone())
                .or_else(|| c.history.find_by_id(entry_id).cloned())
        };
        let Some(entry) = entry else {
            let core_back = self.core.clone();
            return div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .p(px(16.0))
                .child(page_header("Media Viewer", "The selected item is no longer available.", palette, div()))
                .child(empty_state("This history entry was removed.", palette))
                .child(
                    styled_button("viewer-back-missing", "Back to History", palette).on_click(move |_, _, cx| {
                        core_back.update(cx, |core, cx| {
                            core.dashboard_page = DashboardPage::History(MediaFilter::All);
                            cx.notify();
                        });
                    }),
                )
                .into_any_element();
        };

        if self.viewer_frame_entry != entry.id {
            self.viewer_frame_entry = entry.id.clone();
            self.viewer_frame = None;
            self.viewer_frame_gen = 0;
            self.viewer_last_tick = Instant::now();
        }

        // ---- Header action buttons ----
        let core_back = self.core.clone();
        let core_edit = self.core.clone();
        let edit_path = entry.file_path.clone();
        let core_copy = self.core.clone();
        let copy_path = entry.file_path.clone();
        let copy_name = entry.file_name.clone();
        let core_pin = self.core.clone();
        let pin_path = entry.file_path.clone();
        let pin_name = entry.file_name.clone();
        let core_upload = self.core.clone();
        let upload_id = entry.id.clone();
        let upload_path = entry.file_path.clone();
        let reveal_path = entry.file_path.clone();
        let core_delete = self.core.clone();
        let delete_id = entry.id.clone();
        let core_url = self.core.clone();
        let url_id = entry.id.clone();
        let uploaded = entry.uploaded_url.clone();
        let is_visual = matches!(entry.media_kind, MediaKind::Image | MediaKind::Gif);
        let is_image = entry.media_kind == MediaKind::Image;

        let meta = format!(
            "{} · {}×{} · {} · {}{}",
            entry.media_kind.label(),
            entry.width,
            entry.height,
            entry.formatted_size(),
            entry.created_at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M"),
            entry
                .formatted_duration()
                .map(|d| format!(" · {d}"))
                .unwrap_or_default()
        );

        let mut header_buttons = div().flex().items_center().flex_wrap().gap(px(5.0));
        header_buttons = header_buttons
            .child(
                styled_button("viewer-back", "← History", palette).on_click(move |_, _, cx| {
                    core_back.update(cx, |core, cx| {
                        core.dashboard_page = DashboardPage::History(MediaFilter::All);
                        cx.notify();
                    });
                }),
            )
            .child(
                styled_button("viewer-reveal", "Reveal", palette).on_click(move |_, _, cx| {
                    crate::ui::win32_window::reveal_file_in_explorer(&reveal_path);
                    cx.refresh_windows();
                }),
            )
            .child(
                styled_button("viewer-copy", "Copy Image", palette).on_click(move |_, _, cx| {
                    if let Ok(img) = image::open(&copy_path) {
                        let _ = crate::capture::copy_image_to_clipboard(&img.to_rgba8());
                        core_copy.update(cx, |core, cx| {
                            core.set_status(format!("Copied image '{copy_name}' to clipboard"));
                            cx.notify();
                        });
                    }
                }),
            )
            .child(
                accent_button("viewer-upload", "Upload", palette).on_click(move |_, _, cx| {
                    let id = upload_id.clone();
                    let path = upload_path.clone();
                    core_upload.update(cx, |core, cx| {
                        core.spawn_upload_job(
                            id.clone(),
                            path.clone(),
                            core.settings.after_capture.auto_copy_uploaded_url,
                        );
                        cx.notify();
                    });
                }),
            );
        if is_visual {
            header_buttons = header_buttons.child(
                accent_button("viewer-edit", "Edit in Editor", palette).on_click(move |_, _, cx| {
                    let path = edit_path.clone();
                    core_edit.update(cx, |core, cx| {
                        core.open_image_file_in_editor(&path);
                        cx.notify();
                    });
                }),
            );
        }
        if is_image {
            header_buttons = header_buttons.child(
                styled_button("viewer-pin", "Pin to Screen", palette).on_click(move |_, _, cx| {
                    if let Ok(img) = image::open(&pin_path) {
                        let rgba = img.to_rgba8();
                        let name = pin_name.clone();
                        core_pin.update(cx, |core, cx| {
                            core.pin_image(rgba, name.clone());
                            cx.notify();
                        });
                    }
                }),
            );
        }
        if uploaded.is_some() {
            let url_value = uploaded.clone().unwrap_or_default();
            header_buttons = header_buttons
                .child(
                    styled_button("viewer-copy-url", "Copy URL", palette).on_click(move |_, _, cx| {
                        if let Some(url) = core_url
                            .read(cx)
                            .history
                            .find_by_id(&url_id)
                            .and_then(|e| e.uploaded_url.clone())
                        {
                            let _ = copy_text_to_clipboard(&url);
                            core_url.update(cx, |core, cx| {
                                core.set_status("Copied uploaded URL to clipboard");
                                cx.notify();
                            });
                        }
                    }),
                )
                .child(
                    styled_button("viewer-open-url", "Open URL", palette).on_click(move |_, _, cx| {
                        crate::ui::win32_window::open_url_in_browser(&url_value);
                        cx.refresh_windows();
                    }),
                );
        }
        header_buttons = header_buttons.child(
            styled_button("viewer-delete", "Delete", palette).on_click(move |_, _, cx| {
                let id = delete_id.clone();
                core_delete.update(cx, |core, cx| {
                    let _ = core.history.remove_entry(&id, true);
                    core.viewer = None;
                    core.dashboard_page = DashboardPage::History(MediaFilter::All);
                    core.set_status("Removed item from history");
                    cx.notify();
                });
            }),
        );

        // ---- Determine playback needs & advance GIF/video frames ----
        let mut needs_animation = false;
        let mut audio_needs_refresh = false;
        let mut needs_paused_frames = false;
        {
            let c = self.core.read(cx);
            if let Some(v) = c.viewer.as_ref().filter(|v| v.entry.id == entry.id) {
                match &v.media {
                    ViewerMedia::Gif(_) => needs_animation = v.gif_playing,
                    ViewerMedia::Video(p) => {
                        needs_animation = p.is_playing();
                        needs_paused_frames = !needs_animation;
                    }
                    ViewerMedia::Audio(p) => audio_needs_refresh = p.waveform_pending() || p.is_playing(),
                    _ => {}
                }
            }
        }


        // A paused video still delivers a frame after seeking, and Play only takes effect a
        // moment after the click. Replacing the task keeps a single poll pending.
        self.paused_video_poll = needs_paused_frames.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
        if needs_animation || needs_paused_frames {
            let eid = entry.id.clone();
            let mut new_frame: Option<RgbaImage> = None;
            let mut new_gen: Option<u64> = None;
            let known_gen = self.viewer_frame_gen;
            self.core.update(cx, |core, cx| {
                if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                    match &mut v.media {
                        ViewerMedia::Gif(p) => {
                            let dt = v.last_tick.elapsed().as_secs_f64();
                            v.last_tick = Instant::now();
                            if v.gif_playing && p.tick(dt) {
                                new_frame = Some(p.current_frame().clone());
                            }
                        }
                        ViewerMedia::Video(p) => {
                            if let Some((generation, frame)) = p.take_new_frame(known_gen) {
                                new_gen = Some(generation);
                                new_frame = Some(frame);
                            }
                        }
                        _ => {}
                    }
                }
                if needs_animation {
                    cx.notify();
                }
            });
            if let Some(generation) = new_gen {
                self.viewer_frame_gen = generation;
            }
            if let Some(frame) = new_frame {
                self.viewer_frame = Some(into_render_image(frame));
            }
        }
        if audio_needs_refresh {
            window.request_animation_frame();
        }
        if needs_animation {
            window.request_animation_frame();
        }

        // ---- Build media body + controls ----
        let kind_of_media = {
            let c = self.core.read(cx);
            match c.viewer.as_ref().filter(|v| v.entry.id == entry.id).map(|v| &v.media) {
                Some(ViewerMedia::Image(_)) => 0,
                Some(ViewerMedia::Gif(_)) => 1,
                Some(ViewerMedia::Video(_)) => 2,
                Some(ViewerMedia::Audio(_)) => 3,
                Some(ViewerMedia::Error(_)) => 4,
                None => 5,
            }
        };

        let body: AnyElement = match kind_of_media {
            0 => {
                let render = {
                    let c = self.core.read(cx);
                    match c.viewer.as_ref().filter(|v| v.entry.id == entry.id).map(|v| &v.media) {
                        Some(ViewerMedia::Image(r)) => Some(Arc::clone(r)),
                        _ => None,
                    }
                };
                match render {
                    Some(r) => frame_box(palette, img(r).size_full().object_fit(ObjectFit::Contain)),
                    None => empty_state("Preview unavailable", palette).into_any_element(),
                }
            }
            1 => {
                // GIF: ensure first frame exists.
                let (playing, idx, count, elapsed, total) = {
                    let c = self.core.read(cx);
                    match c.viewer.as_ref().filter(|v| v.entry.id == entry.id) {
                        Some(v) => match &v.media {
                            ViewerMedia::Gif(p) => {
                                if self.viewer_frame.is_none() {
                                    self.viewer_frame = Some(rgba_to_render_image(p.current_frame()));
                                }
                                (
                                    v.gif_playing,
                                    p.current_frame_index(),
                                    p.frame_count(),
                                    p.elapsed_secs(),
                                    p.total_duration_secs(),
                                )
                            }
                            _ => (false, 0, 0, 0.0, 0.0),
                        },
                        None => (false, 0, 0, 0.0, 0.0),
                    }
                };
                let core_play = self.core.clone();
                let core_restart = self.core.clone();
                let eid_play = entry.id.clone();
                let eid_restart = entry.id.clone();
                let controls = div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        accent_button("gif-play", if playing { "Pause" } else { "Play" }, palette).on_click(
                            move |_, _, cx| {
                                let eid = eid_play.clone();
                                core_play.update(cx, |core, cx| {
                                    if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                                        v.gif_playing = !v.gif_playing;
                                        v.last_tick = Instant::now();
                                    }
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .child(styled_button("gif-restart", "Restart", palette).on_click(move |_, _, cx| {
                        let eid = eid_restart.clone();
                        core_restart.update(cx, |core, cx| {
                            if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                                if let ViewerMedia::Gif(p) = &mut v.media {
                                    p.restart();
                                }
                                v.last_tick = Instant::now();
                            }
                            cx.notify();
                        });
                    }))
                    .child(muted(
                        format!("Frame {}/{} · {} / {}", idx + 1, count, fmt_time(elapsed), fmt_time(total)),
                        palette,
                    ));
                let frame_el = match &self.viewer_frame {
                    Some(render) => frame_box(palette, img(Arc::clone(render)).size_full().object_fit(ObjectFit::Contain)),
                    None => empty_state("Loading frames...", palette).into_any_element(),
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(8.0))
                    .child(frame_el)
                    .child(controls)
                    .into_any_element()
            }
            2 => {
                let (playing, cur, dur, muted_flag, looping, has_audio, vol, err) = {
                    let c = self.core.read(cx);
                    match c.viewer.as_ref().filter(|v| v.entry.id == entry.id).map(|v| &v.media) {
                        Some(ViewerMedia::Video(p)) => (
                            p.is_playing(),
                            p.current_time_secs(),
                            p.duration_secs().max(0.001),
                            p.is_muted(),
                            p.is_looping(),
                            p.has_audio(),
                            p.volume(),
                            p.last_error(),
                        ),
                        _ => (false, 0.0, 1.0, false, false, false, 1.0, None),
                    }
                };
                let eid_play = entry.id.clone();
                let eid_restart = entry.id.clone();
                let eid_seek = entry.id.clone();
                let eid_mute = entry.id.clone();
                let eid_loop = entry.id.clone();
                let eid_vol = entry.id.clone();
                let eid_noise = entry.id.clone();
                let core_play = self.core.clone();
                let core_restart = self.core.clone();
                let core_seek = self.core.clone();
                let core_mute = self.core.clone();
                let core_loop = self.core.clone();
                let core_vol = self.core.clone();
                let mut row = div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(
                        accent_button("vid-play", if playing { "Pause" } else { "Play" }, palette).on_click({
                            let eid = eid_play.clone();
                            move |_, _, cx| {
                                let eid = eid_play.clone();
                                core_play.update(cx, |core, cx| {
                                    if let Some(ViewerMedia::Video(p)) =
                                        core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                    {
                                        p.toggle_play();
                                    }
                                    cx.notify();
                                });
                            }
                        }),
                    )
                    .child(styled_button("vid-restart", "Restart", palette).on_click({
                        let eid = eid_restart.clone();
                        move |_, _, cx| {
                            let eid = eid_restart.clone();
                            core_restart.update(cx, |core, cx| {
                                if let Some(ViewerMedia::Video(p)) =
                                    core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                {
                                    p.restart();
                                }
                                cx.notify();
                            });
                        }
                    }))
                    .child(muted(format!("{} / {}", fmt_time(cur), fmt_time(dur)), palette))
                    .child(
                        div().w(px(210.0)).child(slider_bar(
                            "vid-seek",
                            cur as f32,
                            0.0,
                            dur as f32,
                            palette,
                            move |value, _window, cx| {
                                let eid = eid_seek.clone();
                                core_seek.update(cx, |core, cx| {
                                    if let Some(ViewerMedia::Video(p)) =
                                        core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                    {
                                        p.seek(value as f64);
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                    );
                if has_audio {
                    row = row
                        .child(
                            chip_button("vid-mute", if muted_flag { "Unmute" } else { "Mute" }, palette, muted_flag)
                                .on_click({
                                    let eid = eid_mute.clone();
                                    move |_, _, cx| {
                                        let eid = eid_mute.clone();
                                        core_mute.update(cx, |core, cx| {
                                            if let Some(ViewerMedia::Video(p)) =
                                                core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                            {
                                                p.set_muted(!p.is_muted());
                                            }
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                        .child(chip_button("vid-loop", "Loop", palette, looping).on_click({
                            let eid = eid_loop.clone();
                            move |_, _, cx| {
                                let eid = eid_loop.clone();
                                core_loop.update(cx, |core, cx| {
                                    if let Some(ViewerMedia::Video(p)) =
                                        core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                    {
                                        p.set_looping(!p.is_looping());
                                    }
                                    cx.notify();
                                });
                            }
                        }))
                        .child(
                            div().w(px(110.0)).child(slider_bar(
                                "vid-vol",
                                vol,
                                0.0,
                                1.0,
                                palette,
                                move |value, _window, cx| {
                                    let eid = eid_vol.clone();
                                    core_vol.update(cx, |core, cx| {
                                        if let Some(ViewerMedia::Video(p)) =
                                            core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                        {
                                            p.set_volume(value);
                                        }
                                        cx.notify();
                                    });
                                },
                            )),
                        );
                } else {
                    row = row.child(muted("No audio track", palette));
                }
                if let Some(err) = err {
                    row = row.child(muted(format!("Decoder note: {err}"), palette));
                }
                // Trim / GIF export controls (restored from the original media viewer).
                let (show_trim, trim_start, trim_end_raw) = {
                    let c = self.core.read(cx);
                    c.viewer
                        .as_ref()
                        .filter(|v| v.entry.id == entry.id)
                        .map(|v| (v.show_trim, v.trim_start, v.trim_end))
                        .unwrap_or((false, 0.0, 0.0))
                };
                let trim_end = if trim_end_raw > trim_start + 0.05 {
                    trim_end_raw.min(dur)
                } else {
                    dur
                };
                let trim_start = trim_start.clamp(0.0, (dur - 0.1).max(0.0));
                let core_trim_toggle = self.core.clone();
                let eid_trim_toggle = entry.id.clone();
                row = row.child(
                    chip_button("vid-trim-toggle", if show_trim { "Hide Trim / Export GIF" } else { "Trim / Export GIF" }, palette, show_trim)
                        .on_click(move |_, _, cx| {
                            let eid = eid_trim_toggle.clone();
                            core_trim_toggle.update(cx, |core, cx| {
                                if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                                    v.show_trim = !v.show_trim;
                                }
                                cx.notify();
                            });
                        }),
                );
                let mut trim_panel = div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .p(px(10.0))
                    .rounded_md()
                    .bg(palette.subtle_bg())
                    .border_1()
                    .border_color(palette.card_border);
                if show_trim {
                    let core_s = self.core.clone();
                    let core_e = self.core.clone();
                    let core_mp4 = self.core.clone();
                    let core_gif = self.core.clone();
                    let eid_s = entry.id.clone();
                    let eid_e = entry.id.clone();
                    let eid_mp4 = entry.id.clone();
                    let eid_gif = entry.id.clone();
                    let source_mp4 = entry.file_path.clone();
                    let source_gif = entry.file_path.clone();
                    trim_panel = trim_panel
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(muted(format!("Start {}", fmt_time(trim_start)), palette))
                                .child(
                                    div().flex_1().min_w(px(160.0)).child(slider_bar(
                                        "vid-trim-start",
                                        trim_start as f32,
                                        0.0,
                                        dur as f32,
                                        palette,
                                        move |value, _window, cx| {
                                            let eid = eid_s.clone();
                                            core_s.update(cx, |core, cx| {
                                                if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                                                    let mut start = value as f64;
                                                    let end = if v.trim_end > 0.05 { v.trim_end } else { dur };
                                                    if start > end - 0.1 {
                                                        start = (end - 0.1).max(0.0);
                                                    }
                                                    v.trim_start = start.max(0.0);
                                                }
                                                cx.notify();
                                            });
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(muted(format!("End   {}", fmt_time(trim_end)), palette))
                                .child(
                                    div().flex_1().min_w(px(160.0)).child(slider_bar(
                                        "vid-trim-end",
                                        trim_end as f32,
                                        0.0,
                                        dur as f32,
                                        palette,
                                        move |value, _window, cx| {
                                            let eid = eid_e.clone();
                                            core_e.update(cx, |core, cx| {
                                                if let Some(v) = core.viewer.as_mut().filter(|v| v.entry.id == eid) {
                                                    v.trim_end = (value as f64).max(v.trim_start + 0.1).min(dur);
                                                }
                                                cx.notify();
                                            });
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    accent_button("vid-trim-mp4", "Trim MP4", palette).on_click(move |_, _, cx| {
                                        let eid = eid_mp4.clone();
                                        let source = source_mp4.clone();
                                        core_mp4.update(cx, |core, cx| {
                                            let range = core
                                                .viewer
                                                .as_ref()
                                                .filter(|v| v.entry.id == eid)
                                                .map(|v| {
                                                    let end = if v.trim_end > v.trim_start + 0.05 { v.trim_end } else { dur };
                                                    (v.trim_start, end)
                                                });
                                            if let Some((start, end)) = range {
                                                core.trim_video_clip(source, start, end);
                                            }
                                            cx.notify();
                                        });
                                    }),
                                )
                                .child(
                                    styled_button("vid-export-gif", "Export GIF", palette).on_click(move |_, _, cx| {
                                        let eid = eid_gif.clone();
                                        let source = source_gif.clone();
                                        core_gif.update(cx, |core, cx| {
                                            let range = core
                                                .viewer
                                                .as_ref()
                                                .filter(|v| v.entry.id == eid)
                                                .map(|v| {
                                                    let end = if v.trim_end > v.trim_start + 0.05 { v.trim_end } else { dur };
                                                    (v.trim_start, end)
                                                });
                                            if let Some((start, end)) = range {
                                                core.export_video_clip_to_gif(source, start, end, 12, 1.0);
                                            }
                                            cx.notify();
                                        });
                                    }),
                                )
                                .child(muted("Exports are saved to History and opened automatically.", palette)),
                        );
                }
                let frame_el = match &self.viewer_frame {
                    Some(render) => frame_box(palette, img(Arc::clone(render)).size_full().object_fit(ObjectFit::Contain)),
                    None => empty_state("Loading video frames...", palette).into_any_element(),
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(8.0))
                    .child(frame_el)
                    .child(row)
                    .when(show_trim, |d| d.child(trim_panel))
                    .into_any_element()
            }
            3 => {
                let (playing, cur, dur, vol, noise, peaks, progress) = {
                    let c = self.core.read(cx);
                    match c.viewer.as_ref().filter(|v| v.entry.id == entry.id).map(|v| &v.media) {
                        Some(ViewerMedia::Audio(p)) => (
                            p.is_playing(),
                            p.current_time_secs(),
                            p.duration_secs().max(0.001),
                            p.volume(),
                            p.noise_reduction(),
                            p.waveform_peaks().to_vec(),
                            if p.duration_secs() > 0.0 {
                                (p.current_time_secs() / p.duration_secs()).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            },
                        ),
                        _ => (false, 0.0, 1.0, 1.0, false, Vec::new(), 0.0),
                    }
                };
                let eid_play = entry.id.clone();
                let eid_restart = entry.id.clone();
                let eid_seek = entry.id.clone();
                let eid_mute = entry.id.clone();
                let eid_loop = entry.id.clone();
                let eid_vol = entry.id.clone();
                let eid_noise = entry.id.clone();
                let core_play = self.core.clone();
                let core_restart = self.core.clone();
                let core_seek = self.core.clone();
                let core_vol = self.core.clone();
                let core_noise = self.core.clone();
                let controls = div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(accent_button("aud-play", if playing { "Pause" } else { "Play" }, palette).on_click({
                        let eid = eid_play.clone();
                        move |_, _, cx| {
                            let eid = eid_play.clone();
                            core_play.update(cx, |core, cx| {
                                if let Some(ViewerMedia::Audio(p)) =
                                    core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                {
                                    p.toggle_play();
                                }
                                cx.notify();
                            });
                        }
                    }))
                    .child(styled_button("aud-restart", "Restart", palette).on_click({
                        let eid = eid_restart.clone();
                        move |_, _, cx| {
                            let eid = eid_restart.clone();
                            core_restart.update(cx, |core, cx| {
                                if let Some(ViewerMedia::Audio(p)) =
                                    core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                {
                                    p.restart();
                                }
                                cx.notify();
                            });
                        }
                    }))
                    .child(muted(format!("{} / {}", fmt_time(cur), fmt_time(dur)), palette))
                    .child(
                        div().w(px(220.0)).child(slider_bar(
                            "aud-seek",
                            cur as f32,
                            0.0,
                            dur as f32,
                            palette,
                            move |value, _window, cx| {
                                let eid = eid_seek.clone();
                                core_seek.update(cx, |core, cx| {
                                    if let Some(ViewerMedia::Audio(p)) =
                                        core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                    {
                                        p.seek(value as f64);
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                    )
                    .child(
                        div().w(px(110.0)).child(slider_bar(
                            "aud-vol",
                            vol,
                            0.0,
                            1.0,
                            palette,
                            move |value, _window, cx| {
                                let eid = eid_vol.clone();
                                core_vol.update(cx, |core, cx| {
                                    if let Some(ViewerMedia::Audio(p)) =
                                        core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                    {
                                        p.set_volume(value);
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                    )
                    .child(chip_button("aud-noise", "Noise Reduction", palette, noise).on_click({
                        let eid = eid_noise.clone();
                        move |_, _, cx| {
                            let eid = eid_noise.clone();
                            core_noise.update(cx, |core, cx| {
                                if let Some(ViewerMedia::Audio(p)) =
                                    core.viewer.as_mut().filter(|v| v.entry.id == eid).map(|v| &mut v.media)
                                {
                                    p.set_noise_reduction(!p.noise_reduction());
                                }
                                cx.notify();
                            });
                        }
                    }));
                let accent: gpui::Hsla = palette.accent.into();
                let dim: gpui::Hsla = palette.card_border.into();
                let bg: gpui::Hsla = palette.input_bg.into();
                let waveform = canvas(
                    move |bounds, _window, _cx| bounds,
                    move |bounds, _bounds, window, _cx| {
                        window.paint_quad(fill(bounds, bg));
                        let n = peaks.len().max(1);
                        let bar_w = (bounds.size.width.as_f32() / n as f32).max(1.5);
                        let mid = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                        let half_h = bounds.size.height.as_f32() * 0.46;
                        if peaks.is_empty() {
                            let line = gpui::Bounds::new(
                                point(bounds.left(), px(mid - 1.0)),
                                size(bounds.size.width, px(2.0)),
                            );
                            window.paint_quad(fill(line, dim));
                            return;
                        }
                        for (i, peak) in peaks.iter().enumerate() {
                            let x = bounds.left().as_f32() + i as f32 * bar_w;
                            let amp = (peak.abs().clamp(0.0, 1.0)).max(0.015) * half_h;
                            let played = (i as f32 / n as f32) <= progress;
                            let color = if played { accent } else { dim };
                            let bar = gpui::Bounds::new(
                                point(px(x), px(mid - amp)),
                                size(px((bar_w - 1.0).max(1.0)), px(amp * 2.0)),
                            );
                            window.paint_quad(fill(bar, color));
                        }
                    },
                )
                .w_full()
                .h(px(150.0));
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(220.0))
                    .gap(px(8.0))
                    .p(px(10.0))
                    .rounded_lg()
                    .bg(palette.input_bg)
                    .border_1()
                    .border_color(palette.card_border)
                    .child(waveform)
                    .child(controls)
                    .into_any_element()
            }
            4 => {
                let msg = {
                    let c = self.core.read(cx);
                    match c.viewer.as_ref().filter(|v| v.entry.id == entry.id).map(|v| &v.media) {
                        Some(ViewerMedia::Error(m)) => m.clone(),
                        _ => "Preview unavailable".to_string(),
                    }
                };
                empty_state(format!("Preview unavailable: {msg}"), palette).into_any_element()
            }
            _ => empty_state("Loading preview...", palette).into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(10.0))
            .p(px(16.0))
            .child(page_header(entry.file_name.clone(), meta, palette, header_buttons))
            .when(!entry.tags.is_empty(), |d| {
                d.child(muted(format!("Tags: {}", entry.tags.join(", ")), palette))
            })
            .child(body)
            .into_any_element()
    }
}
