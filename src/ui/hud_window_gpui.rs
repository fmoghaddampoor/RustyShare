//! GPUI floating recording HUD and video countdown window.

use crate::app::RustyShareCore;
use crate::recording::RecordingMode;
use crate::ui::button_help::button_help;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use crate::ui::widgets::help_tooltip;
use gpui::{
    div, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, Render, Subscription, Window,
    WindowControlArea,
};

/// Formats recorded time as `MM:SS`.
fn format_elapsed(elapsed_secs: f64) -> String {
    let total_secs = elapsed_secs.max(0.0) as u64;
    format!("{:02}:{:02}", total_secs / 60, total_secs % 60)
}

/// Compact always-on-top HUD showing recording status, elapsed time, and controls.
pub struct RecordingHudView {
    core: Entity<RustyShareCore>,
    focus_handle: FocusHandle,
    hovered_button_help: Option<&'static str>,
    _sub: Subscription,
}

impl RecordingHudView {
    /// Creates a HUD view bound to the shared core state.
    pub fn new(core: Entity<RustyShareCore>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&core, |_, _, cx| cx.notify());
        Self {
            core,
            focus_handle: cx.focus_handle(),
            hovered_button_help: None,
            _sub: sub,
        }
    }

    fn action_button(
        &self,
        id: &'static str,
        label: impl Into<gpui::SharedString>,
        palette: &AppPalette,
        bg: gpui::Rgba,
        fg: gpui::Rgba,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let hover = palette.hover_bg;
        div()
            .id(id)
            .px(px(8.0))
            .py(px(4.0))
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(palette.card_border)
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(fg)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(move |_, window, cx| on_click(window, cx))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered_button_help = button_help(id);
                } else if this.hovered_button_help == button_help(id) {
                    this.hovered_button_help = None;
                }
                cx.notify();
            }))
            .child(label.into())
    }
}

impl Render for RecordingHudView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (palette, countdown, recording, elapsed_secs, paused, stopping, mode, desktop_muted, mic_muted, desktop_available, mic_available) = {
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
                    state.is_desktop_available(),
                    state.is_mic_available(),
                )
            } else {
                (
                    core.palette.clone(),
                    countdown,
                    false,
                    0.0,
                    false,
                    false,
                    None,
                    false,
                    false,
                    false,
                    false,
                )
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
                .rounded_lg()
                .bg(rgba_u8(18, 20, 26, 242))
                .border_1()
                .border_color(palette.accent)
                .child(
                    div()
                        .text_size(px(42.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(palette.text_primary)
                        .child(format!("{seconds}")),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.text_secondary)
                        .child("Recording starts soon"),
                )
                .child(
                    div()
                        .id("hud-countdown-cancel")
                        .tooltip(help_tooltip(&palette, "hud-countdown-cancel"))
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
                            core_cancel.update(cx, |core, cx| {
                                core.cancel_recording_countdown();
                                cx.notify();
                            });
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
                .rounded_lg()
                .bg(palette.card_bg)
                .text_size(px(12.0))
                .text_color(palette.text_secondary)
                .child("Ready");
        }

        let elapsed_label = format_elapsed(elapsed_secs);
        let (mode_label, badge_color) = match mode.unwrap_or(RecordingMode::Video) {
            RecordingMode::Video => ("VIDEO", palette.danger),
            RecordingMode::Gif => ("GIF", palette.accent),
            RecordingMode::Audio => ("AUDIO", palette.success),
        };

        let core_pause = self.core.clone();
        let core_stop = self.core.clone();
        let core_desktop = self.core.clone();
        let core_mic = self.core.clone();
        let control_bg = palette.control_bg();
        let control_fg = palette.text_primary;
        let is_gif = mode == Some(RecordingMode::Gif);

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .size_full()
            .font_family("Inter")
            .px(px(12.0))
            .rounded_lg()
            .bg(rgba_u8(18, 20, 26, 246))
            .border_1()
            .border_color(palette.accent)
            .track_focus(&self.focus_handle)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .window_control_area(WindowControlArea::Drag)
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
                            .text_size(px(if self.hovered_button_help.is_some() { 11.5 } else { 15.0 }))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_primary)
                            // This bar is too low for a tooltip, so the timer's place explains the button.
                            .child(if let Some(button_help) = self.hovered_button_help {
                                button_help.to_string()
                            } else if stopping {
                                "Saving...".to_string()
                            } else if mode == Some(RecordingMode::Video) && elapsed_secs <= 0.0 {
                                // A hardware encoder can take seconds to open; nothing is captured yet.
                                "Starting...".to_string()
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
                    .when(!is_gif, |d| {
                        let label = if desktop_muted { "Desktop Muted" } else { "Desktop" };
                        d.child(
                            self.action_button("hud-desktop-mute", label, &palette, control_bg, control_fg, move |_, cx| {
                                core_desktop.update(cx, |core, cx| {
                                    if let Some(state) = core.recorder.state() {
                                        if desktop_available {
                                            let muted = state.toggle_desktop_mute();
                                            core.settings.video.record_desktop_audio = !muted;
                                            let _ = core.settings.save();
                                        }
                                    }
                                    cx.notify();
                                });
                            }, cx),
                        )
                    })
                    .when(!is_gif, |d| {
                        let label = if mic_muted { "Mic Muted" } else { "Mic" };
                        d.child(
                            self.action_button("hud-mic-mute", label, &palette, control_bg, control_fg, move |_, cx| {
                                core_mic.update(cx, |core, cx| {
                                    if let Some(state) = core.recorder.state() {
                                        if mic_available {
                                            let muted = state.toggle_mic_mute();
                                            core.settings.video.record_microphone = !muted;
                                            let _ = core.settings.save();
                                        }
                                    }
                                    cx.notify();
                                });
                            }, cx),
                        )
                    })
                    .child(self.action_button(
                        "hud-pause",
                        if paused { "Resume" } else { "Pause" },
                        &palette,
                        control_bg,
                        control_fg,
                        move |_, cx| {
                            core_pause.update(cx, |core, cx| {
                                if let Some(paused) = core.recorder.toggle_pause() {
                                    core.set_status(if paused {
                                        "Recording paused"
                                    } else {
                                        "Recording resumed"
                                    });
                                }
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .child(self.action_button(
                        "hud-stop",
                        "Stop",
                        &palette,
                        palette.danger,
                        rgb_u8(255, 255, 255),
                        move |_, cx| {
                            core_stop.update(cx, |core, cx| {
                                core.stop_active_recording();
                                cx.notify();
                            });
                        },
                        cx,
                    )),
            )
    }
}

impl Focusable for RecordingHudView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::format_elapsed;

    #[test]
    fn elapsed_time_counts_in_seconds() {
        assert_eq!(format_elapsed(0.0), "00:00");
        assert_eq!(format_elapsed(5.9), "00:05");
        assert_eq!(format_elapsed(83.0), "01:23");
    }
}
