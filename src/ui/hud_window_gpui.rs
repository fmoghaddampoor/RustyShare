//! GPUI floating recording HUD and video countdown window.

use crate::app::RustyShareCore;
use crate::recording::RecordingMode;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use gpui::{
    div, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, Render, Window,
};

/// Compact always-on-top HUD showing recording status, elapsed time, and controls.
pub struct RecordingHudView {
    core: Entity<RustyShareCore>,
    palette: AppPalette,
    focus_handle: FocusHandle,
}

impl RecordingHudView {
    /// Creates a HUD view bound to the shared core state.
    pub fn new(core: Entity<RustyShareCore>, palette: AppPalette, cx: &mut Context<Self>) -> Self {
        Self {
            core,
            palette,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for RecordingHudView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (palette, countdown, recording, elapsed_ms, paused, stopping, mode, desktop_muted, mic_muted) = {
            let core = self.core.read(cx);
            let countdown = core.pending_video_countdown.as_ref().map(|cd| {
                let rem = cd.start_at.saturating_duration_since(std::time::Instant::now());
                rem.as_secs_f32().ceil().max(0.0) as u32
            });
            if let Some(state) = core.recorder.state() {
                (
                    core.palette.clone(),
                    countdown,
                    true,
                    state.elapsed_secs(),
                    state.is_paused(),
                    state.is_stopping(),
                    Some(state.mode),
                    state.is_desktop_muted(),
                    state.is_mic_muted(),
                )
            } else {
                (core.palette.clone(), countdown, false, 0.0, false, false, None, false, false)
            }
        };

        if let Some(seconds) = countdown {
            let core_cancel = self.core.clone();
            return div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .size_full()
                .bg(rgba_u8(18, 20, 26, 240))
                .border_1()
                .border_color(palette.accent)
                .child(
                    div()
                        .text_size(px(40.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(palette.text_primary)
                        .child(format!("{seconds}")),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(palette.text_secondary)
                        .child("Recording starts soon"),
                )
                .child(
                    div()
                        .id("hud-countdown-cancel")
                        .mt(px(2.0))
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded_md()
                        .bg(palette.control_bg())
                        .border_1()
                        .border_color(palette.card_border)
                        .text_size(px(11.0))
                        .text_color(palette.text_primary)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            core_cancel.update(cx, |core, cx| core.cancel_recording_countdown(cx));
                        })
                        .child("Cancel"),
                );
        }

        if !recording {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .bg(palette.card_bg)
                .text_size(px(12.0))
                .text_color(palette.text_secondary)
                .child("Ready");
        }

        let total_secs = (elapsed_ms / 1000.0).floor() as u64;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        let elapsed_label = format!("{mins:02}:{secs:02}");
        let (mode_label, badge_color) = match mode.unwrap_or(RecordingMode::Video) {
            RecordingMode::Video => ("VIDEO", palette.danger),
            RecordingMode::Gif => ("GIF", palette.accent),
            RecordingMode::Audio => ("AUDIO", palette.success),
        };

        let core_pause = self.core.clone();
        let core_stop = self.core.clone();
        let core_desktop = self.core.clone();
        let core_mic = self.core.clone();

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .size_full()
            .px(px(12.0))
            .bg(rgba_u8(18, 20, 26, 245))
            .border_1()
            .border_color(palette.accent)
            .track_focus(&self.focus_handle)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded_sm()
                            .bg(badge_color)
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb_u8(255, 255, 255))
                            .child(mode_label),
                    )
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            .child(if stopping {
                                "Saving...".to_string()
                            } else {
                                elapsed_label
                            }),
                    )
                    .when(paused, |d| {
                        d.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(palette.warning)
                                .child("Paused"),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(mode != Some(RecordingMode::Gif), |d| {
                        let label = if desktop_muted { "Desktop Muted" } else { "Desktop" };
                        d.child(
                            div()
                                .id("hud-desktop-mute")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded_md()
                                .bg(palette.control_bg())
                                .border_1()
                                .border_color(palette.card_border)
                                .text_size(px(11.0))
                                .text_color(palette.text_primary)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    core_desktop.update(cx, |core, _| {
                                        if let Some(state) = core.recorder.state() {
                                            let muted = state.toggle_desktop_mute();
                                            core.settings.video.record_desktop_audio = !muted;
                                            let _ = core.settings.save();
                                        }
                                    });
                                })
                                .child(label),
                        )
                    })
                    .when(mode != Some(RecordingMode::Gif), |d| {
                        let label = if mic_muted { "Mic Muted" } else { "Mic" };
                        d.child(
                            div()
                                .id("hud-mic-mute")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded_md()
                                .bg(palette.control_bg())
                                .border_1()
                                .border_color(palette.card_border)
                                .text_size(px(11.0))
                                .text_color(palette.text_primary)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    core_mic.update(cx, |core, _| {
                                        if let Some(state) = core.recorder.state() {
                                            let muted = state.toggle_mic_mute();
                                            core.settings.video.record_microphone = !muted;
                                            let _ = core.settings.save();
                                        }
                                    });
                                })
                                .child(label),
                        )
                    })
                    .child(
                        div()
                            .id("hud-pause")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded_md()
                            .bg(palette.control_bg())
                            .border_1()
                            .border_color(palette.card_border)
                            .text_size(px(11.0))
                            .text_color(palette.text_primary)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                core_pause.update(cx, |core, _| {
                                    if let Some(paused) = core.recorder.toggle_pause() {
                                        core.set_status(if paused {
                                            "Recording paused"
                                        } else {
                                            "Recording resumed"
                                        });
                                    }
                                });
                            })
                            .child(if paused { "Resume" } else { "Pause" }),
                    )
                    .child(
                        div()
                            .id("hud-stop")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded_md()
                            .bg(palette.danger)
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb_u8(255, 255, 255))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                core_stop.update(cx, |core, cx| core.stop_active_recording(cx));
                            })
                            .child("Stop"),
                    ),
            )
    }
}

impl Focusable for RecordingHudView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
