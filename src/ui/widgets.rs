//! Reusable GPUI controls, tooltips, and single-line text input for RustyShare.

use crate::ui::icons::{sidebar_icon, SidebarIcon};
use crate::ui::button_help::button_help;
use crate::ui::theme::{rgb_u8, rgba_u8, AppPalette};
use gpui::{
    actions, canvas, div, fill, point, prelude::*, px, relative, size, AnyView, App, Bounds,
    ClipboardItem, Context, CursorStyle, Div, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    Rgba, ShapedLine, SharedString, Stateful, Style, TextRun, UTF16Selection, UnderlineStyle,
    Window,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    rustyshare_text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Submit,
    ]
);

/// Registers Windows keyboard bindings for all `TextInput` instances.
pub fn bind_text_input_keys(cx: &mut App) {
    let context = Some("TextInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("ctrl-x", Cut, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("enter", Submit, context),
    ]);
}

type TextInputCallback = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Single-line text editor entity supporting selection, clipboard actions, password masking, and IME.
pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    password: bool,
    palette: AppPalette,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    on_change_cb: Option<TextInputCallback>,
    on_submit_cb: Option<TextInputCallback>,
}

impl TextInput {
    /// Creates a new `TextInput` with initial text, placeholder copy, and palette styling.
    pub fn new(
        cx: &mut Context<Self>,
        content: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        palette: AppPalette,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: content.into(),
            placeholder: placeholder.into(),
            password: false,
            palette,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            on_change_cb: None,
            on_submit_cb: None,
        }
    }

    /// Toggles bullet masking for sensitive inputs such as API keys or S3/FTP secrets.
    pub fn with_password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Updates bullet masking on an existing input.
    pub fn set_password(&mut self, password: bool, cx: &mut Context<Self>) {
        if self.password != password {
            self.password = password;
            cx.notify();
        }
    }

    /// Replaces the placeholder copy shown while the input is empty.
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = placeholder.into();
        if self.placeholder != next {
            self.placeholder = next;
            cx.notify();
        }
    }

    /// Attaches a change listener invoked after every edit.
    pub fn on_change(mut self, callback: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change_cb = Some(Rc::new(callback));
        self
    }

    /// Attaches a submit listener invoked when Enter is pressed inside the field.
    pub fn on_submit(mut self, callback: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_submit_cb = Some(Rc::new(callback));
        self
    }

    /// Updates the theme palette used to paint background, border, text, and caret colors.
    pub fn set_palette(&mut self, palette: AppPalette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            cx.notify();
        }
    }

    /// Returns the current unmasked text value.
    pub fn value(&self) -> &str {
        self.content.as_ref()
    }

    /// Replaces the text value programmatically without triggering the change callback.
    pub fn set_value(&mut self, value: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = value.into();
        if self.content != next {
            self.content = next;
            let end = self.content.len();
            self.selected_range = end..end;
            self.selection_reversed = false;
            self.marked_range = None;
            cx.notify();
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_submit_cb.clone() {
            let text = self.content.to_string();
            cb(&text, window, cx);
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text.replace(['\r', '\n'], " "), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.password && !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.password && !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let display_idx = line.closest_index_for_x(position.x - bounds.left());
        if self.password {
            display_to_content_offset(self.content.as_ref(), display_idx)
        } else {
            display_idx.min(self.content.len())
        }
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = clamped;
        } else {
            self.selected_range.end = clamped;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    fn emit_change(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_change_cb.clone() {
            let text = self.content.to_string();
            cb(&text, window, cx);
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        let caret = range.start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        self.emit_change(window, cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        self.emit_change(window, cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let last_layout = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let (start_x, end_x) = if self.password {
            let s = content_to_display_offset(self.content.as_ref(), range.start);
            let e = content_to_display_offset(self.content.as_ref(), range.end);
            (last_layout.x_for_index(s), last_layout.x_for_index(e))
        } else {
            if last_layout.text != self.content {
                return None;
            }
            (
                last_layout.x_for_index(range.start),
                last_layout.x_for_index(range.end),
            )
        };
        Some(Bounds::from_corners(
            point(bounds.left() + start_x, bounds.top()),
            point(bounds.left() + end_x, bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        let display_idx = last_layout.closest_index_for_x(line_point.x);
        let utf8_index = if self.password {
            display_to_content_offset(self.content.as_ref(), display_idx)
        } else {
            if last_layout.text != self.content {
                return None;
            }
            display_idx
        };
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct TextPrepaintState {
    line: ShapedLine,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = TextPrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let placeholder = input.placeholder.clone();
        let password = input.password;
        let palette = input.palette.clone();
        let selected_range = input.selected_range.clone();
        let cursor_raw = input.cursor_offset();
        let marked_range = if password {
            None
        } else {
            input.marked_range.clone()
        };
        let style = window.text_style();

        let (display_text, text_color): (SharedString, gpui::Hsla) = if content.is_empty() {
            (placeholder, palette.text_secondary.into())
        } else if password {
            let masked: String = "*".repeat(content.chars().count());
            (masked.into(), palette.text_primary.into())
        } else {
            (content.clone(), palette.text_primary.into())
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked) = marked_range {
            vec![
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end.saturating_sub(marked.start),
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len().saturating_sub(marked.end),
                    ..run
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_idx = if content.is_empty() {
            0
        } else if password {
            content_to_display_offset(content.as_ref(), cursor_raw)
        } else {
            cursor_raw.min(content.len())
        };
        let sel_start = if password {
            content_to_display_offset(content.as_ref(), selected_range.start)
        } else {
            selected_range.start.min(content.len())
        };
        let sel_end = if password {
            content_to_display_offset(content.as_ref(), selected_range.end)
        } else {
            selected_range.end.min(content.len())
        };

        let (selection, cursor) = if selected_range.is_empty() {
            let cursor_pos = line.x_for_index(cursor_idx);
            let caret_color: gpui::Hsla = palette.accent.into();
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cursor_pos, bounds.top()),
                        size(px(1.5), bounds.bottom() - bounds.top()),
                    ),
                    caret_color,
                )),
            )
        } else {
            let mut sel_color: gpui::Hsla = palette.accent.into();
            sel_color.a = 0.28;
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + line.x_for_index(sel_start), bounds.top()),
                        point(bounds.left() + line.x_for_index(sel_end), bounds.bottom()),
                    ),
                    sel_color,
                )),
                None,
            )
        };

        TextPrepaintState {
            line,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line = prepaint.line.clone();
        let _ = line.paint(
            bounds.origin,
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }
        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let border_color = if focused {
            self.palette.accent
        } else {
            self.palette.button_border()
        };

        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(30.0))
            .px(px(9.0))
            .rounded_md()
            .bg(self.palette.input_bg)
            .border_1()
            .border_color(border_color)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

struct UsageTooltipView {
    palette: AppPalette,
    summary: String,
    usage: String,
}

impl Render for UsageTooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(10.0))
            .py(px(6.0))
            // Wrapped text would be measured as a single line and spill out of the box.
            .whitespace_nowrap()
            .rounded_md()
            .bg(self.palette.card_header_bg)
            .border_1()
            .border_color(self.palette.card_border)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(self.palette.text_primary)
                    .child(self.summary.clone()),
            )
            .when(!self.usage.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(self.palette.text_secondary)
                        .child(self.usage.clone()),
                )
            })
    }
}

/// Builds a two-line tooltip view displaying an action summary and optional hotkey/usage hint.
pub fn usage_tooltip(
    palette: &AppPalette,
    summary: impl Into<String>,
    usage: impl Into<String>,
    cx: &mut App,
) -> AnyView {
    let palette = palette.clone();
    let summary = summary.into();
    let usage = usage.into();
    cx.new(|_| UsageTooltipView {
        palette,
        summary,
        usage,
    })
    .into()
}

/// Tooltip callback showing one line of text, for `.tooltip(...)`.
pub fn text_tooltip(
    palette: &AppPalette,
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let palette = palette.clone();
    let text = text.into();
    move |_window, cx| usage_tooltip(&palette, text.clone(), "", cx)
}

/// Tooltip callback telling what the button with this id does (see `button_help`).
pub fn help_tooltip(
    palette: &AppPalette,
    id: impl Into<ElementId>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let palette = palette.clone();
    let id = id.into();
    move |_window, cx| {
        let description = button_help(&id.to_string()).unwrap_or_default();
        usage_tooltip(&palette, description, "", cx)
    }
}

/// Tooltip callback for a setting's control: what a click does, then what the setting is for.
pub fn setting_tooltip(
    palette: &AppPalette,
    action: impl Into<SharedString>,
    hint: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let palette = palette.clone();
    let action = action.into();
    let hint = hint.into();
    move |_window, cx| usage_tooltip(&palette, action.clone(), hint.clone(), cx)
}

/// Tooltip callback for an on/off switch, naming the setting that a click changes.
pub fn toggle_tooltip(
    palette: &AppPalette,
    is_on: bool,
    setting_name: &'static str,
    hint: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let action = if is_on { "Turn off" } else { "Turn on" };
    setting_tooltip(palette, format!("{action}: {setting_name}"), hint)
}

/// Secondary button styled with the theme's control surface and border tokens.
/// Matches the original egui button metrics: 13px label, 10x5 padding, 6px radius, 26px height.
pub fn styled_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let bg = palette.control_bg();
    let hover = palette.hover_bg;
    let border = palette.button_border();
    let accent = palette.accent;
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .justify_center()
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(13.0))
        .text_color(palette.text_primary)
        .cursor_pointer()
        .hover(move |style| style.bg(hover).border_color(accent))
        .child(label.into())
}

/// Primary accent button styled with the active theme's brand accent color.
pub fn accent_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let bg = palette.accent;
    let hover = palette.accent_hover();
    let border = palette.button_border();
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .justify_center()
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(13.0))
        .text_color(rgb_u8(255, 255, 255))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
}

/// Destructive button styled with the theme's danger color.
pub fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let bg = palette.danger;
    let hover = brighten_rgba(palette.danger, 14.0);
    let border = palette.button_border();
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .justify_center()
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(13.0))
        .text_color(rgb_u8(255, 255, 255))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
}

/// Square or pill icon button wrapping `icons::sidebar_icon`.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: SidebarIcon,
    size_px: f32,
    palette: &AppPalette,
    active: bool,
) -> Stateful<Div> {
    let bg = if active {
        palette.accent
    } else {
        palette.control_bg()
    };
    let hover = if active {
        palette.accent_hover()
    } else {
        palette.hover_bg
    };
    let fg = if active {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_primary
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .p(px(5.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(if active {
            palette.accent
        } else {
            palette.button_border()
        })
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(sidebar_icon(icon, size_px, fg))
}

/// Pill-shaped boolean toggle switch with a sliding circular thumb.
pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    palette: &AppPalette,
) -> Stateful<Div> {
    let track_bg = if checked {
        palette.accent
    } else {
        palette.control_bg()
    };
    let track_hover = if checked {
        palette.accent_hover()
    } else {
        palette.hover_bg
    };
    let thumb_bg = if checked {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_secondary
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .when(!checked, |d| d.justify_start())
        .w(px(36.0))
        .h(px(20.0))
        .p(px(2.0))
        .rounded_full()
        .bg(track_bg)
        .border_1()
        .border_color(if checked {
            palette.accent
        } else {
            palette.button_border()
        })
        .cursor_pointer()
        .hover(move |style| style.bg(track_hover))
        .child(
            div()
                .size(px(14.0))
                .rounded_full()
                .bg(thumb_bg),
        )
}

/// Interactive labeled checkbox control with an explicit drawn checkmark.
/// Mirrors the original 17px box, 13px label, 22px row height and hover treatment.
pub fn styled_checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    label: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let box_bg = if checked {
        palette.accent
    } else {
        palette.input_bg
    };
    let box_border = if checked {
        palette.accent
    } else {
        palette.card_border
    };
    let accent = palette.accent;
    let box_hover_bg = palette.hover_bg;
    let check_color = rgb_u8(255, 255, 255);
    let label_text: SharedString = label.into();

    let box_el = div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(17.0))
        .flex_none()
        .rounded(px(4.0))
        .bg(box_bg)
        .border(px(if checked { 1.0 } else { 1.4 }))
        .border_color(box_border)
        .hover(move |style| {
            if checked {
                style.border_color(accent)
            } else {
                style.bg(box_hover_bg).border_color(accent)
            }
        })
        .when(checked, |d| {
            d.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        crate::ui::icons::paint_checkmark(window, bounds, check_color);
                    },
                )
                .absolute()
                .inset_0(),
            )
        });

    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    let mut row = div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(22.0))
        .cursor_pointer()
        .child(box_el);
    if !label_text.is_empty() {
        row = row.child(
            div()
                .text_size(px(13.0))
                .text_color(palette.text_primary)
                .child(label_text),
        );
    }
    row
}

/// Horizontal range slider supporting mouse click and drag scrubbing.
pub fn slider_bar(
    id: impl Into<ElementId>,
    value: f32,
    min: f32,
    max: f32,
    palette: &AppPalette,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let span = (max - min).abs().max(f32::EPSILON);
    let ratio = ((value - min) / span).clamp(0.0, 1.0);
    let track_bg = palette.control_bg();
    let accent = palette.accent;
    let thumb_fg = rgb_u8(255, 255, 255);
    let bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let on_change_rc: Rc<dyn Fn(f32, &mut Window, &mut App)> = Rc::new(on_change);

    let bounds_for_paint = Rc::clone(&bounds_cell);
    let bounds_for_down = Rc::clone(&bounds_cell);
    let bounds_for_move = Rc::clone(&bounds_cell);
    let cb_down = Rc::clone(&on_change_rc);
    let cb_move = Rc::clone(&on_change_rc);

    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .w_full()
        .h(px(20.0))
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            if let Some(bounds) = bounds_for_down.get() {
                if let Some(next) = slider_value_from_x(event.position.x, bounds, min, max) {
                    cb_down(next, window, cx);
                }
            }
        })
        .on_mouse_move(move |event, window, cx| {
            // Each change re-renders the slider, so the button state must come from the event.
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            if let Some(bounds) = bounds_for_move.get() {
                if let Some(next) = slider_value_from_x(event.position.x, bounds, min, max) {
                    cb_move(next, window, cx);
                }
            }
        })
        .child(
            canvas(
                move |bounds, _, _| {
                    bounds_for_paint.set(Some(bounds));
                },
                move |bounds, _, window, _| {
                    let cy = bounds.origin.y + bounds.size.height * 0.5;
                    let track_h = px(4.0);
                    let track_bounds = Bounds::new(
                        point(bounds.left(), cy - track_h * 0.5),
                        size(bounds.size.width, track_h),
                    );
                    window.paint_quad(fill(track_bounds, hsla_from_rgba(track_bg)));
                    let fill_w = bounds.size.width * ratio;
                    if fill_w > px(0.0) {
                        let fill_bounds = Bounds::new(
                            point(bounds.left(), cy - track_h * 0.5),
                            size(fill_w, track_h),
                        );
                        window.paint_quad(fill(fill_bounds, hsla_from_rgba(accent)));
                    }
                    let knob_d = px(12.0);
                    let knob_x = bounds.left() + fill_w - knob_d * 0.5;
                    let clamped_x = knob_x
                        .max(bounds.left())
                        .min((bounds.right() - knob_d).max(bounds.left()));
                    let knob_bounds = Bounds::new(
                        point(clamped_x, cy - knob_d * 0.5),
                        size(knob_d, knob_d),
                    );
                    let knob_quad = gpui::quad(
                        knob_bounds,
                        px(6.0),
                        hsla_from_rgba(thumb_fg),
                        px(1.5),
                        hsla_from_rgba(accent),
                        gpui::BorderStyle::Solid,
                    );
                    window.paint_quad(knob_quad);
                },
            )
            .w_full()
            .h(px(16.0)),
        )
}

/// Horizontal or sub-navigation tab pill with selected underline/fill treatment.
pub fn tab_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    palette: &AppPalette,
) -> Stateful<Div> {
    let bg = if selected {
        palette.accent
    } else {
        palette.control_bg()
    };
    let hover = if selected {
        palette.accent_hover()
    } else {
        palette.hover_bg
    };
    let fg = if selected {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_primary
    };
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .px(px(10.0))
        .py(px(4.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(if selected {
            palette.accent
        } else {
            palette.card_border
        })
        .text_size(px(12.0))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
}

/// Compact cycle-button selector showing the current choice and a trailing chevron.
pub fn cycle_select(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let bg = palette.input_bg;
    let hover = palette.hover_bg;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .min_w(px(130.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(palette.button_border())
        .text_size(px(12.5))
        .text_color(palette.text_primary)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
        .child(sidebar_icon(
            SidebarIcon::ChevronDown,
            12.0,
            palette.text_secondary,
        ))
}

/// Framed card container with header title and optional muted subtitle.
pub fn section_card(
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    palette: &AppPalette,
) -> Div {
    let title_str = title.into();
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded_lg()
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .pb(px(6.0))
                .border_b_1()
                .border_color(palette.card_border)
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child(title_str),
                )
                .when_some(subtitle, |d, sub| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.text_secondary)
                            .child(sub),
                    )
                }),
        )
}

/// Compact rounded badge pill for live state indicators.
pub fn status_badge(
    label: impl Into<SharedString>,
    tone_bg: Rgba,
    tone_fg: Rgba,
) -> Div {
    div()
        .flex()
        .items_center()
        .px(px(8.0))
        .py(px(2.0))
        .rounded_full()
        .bg(tone_bg)
        .text_size(px(11.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(tone_fg)
        .child(label.into())
}

/// Full-window translucent backdrop that blocks clicks behind modal overlays.
pub fn modal_backdrop(id: impl Into<ElementId>, palette: &AppPalette) -> Stateful<Div> {
    let _ = palette;
    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba_u8(0, 0, 0, 148))
        .occlude()
}


/// Section heading text with the primary foreground color.
pub fn heading(text: impl Into<SharedString>, palette: &AppPalette) -> Div {
    div()
        .text_size(px(19.0))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(palette.text_primary)
        .child(text.into())
}

/// Card or panel title text.
pub fn panel_title(text: impl Into<SharedString>, palette: &AppPalette) -> Div {
    div()
        .text_size(px(13.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(palette.text_primary)
        .child(text.into())
}

/// Standard body copy with the primary foreground color.
pub fn body(text: impl Into<SharedString>, palette: &AppPalette) -> Div {
    div()
        .text_size(px(12.5))
        .text_color(palette.text_primary)
        .child(text.into())
}

/// Secondary muted caption text.
pub fn muted(text: impl Into<SharedString>, palette: &AppPalette) -> Div {
    div()
        .text_size(px(11.5))
        .text_color(palette.text_secondary)
        .child(text.into())
}

/// Plain padded card surface without a header.
pub fn plain_card(palette: &AppPalette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded_lg()
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
}

/// Compact "−  value  +" numeric stepper with decrement and increment callbacks.
pub fn stepper(
    id_prefix: &'static str,
    value_label: impl Into<SharedString>,
    palette: &AppPalette,
    on_dec: impl Fn(&mut Window, &mut App) + 'static,
    on_inc: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let value_name = button_help(id_prefix).unwrap_or_default();
    setting_stepper(id_prefix, value_label, value_name, "", palette, on_dec, on_inc)
}

/// Stepper whose tooltips name the value it changes and explain what the value is for.
pub fn setting_stepper(
    id_prefix: &'static str,
    value_label: impl Into<SharedString>,
    value_name: &'static str,
    hint: &'static str,
    palette: &AppPalette,
    on_dec: impl Fn(&mut Window, &mut App) + 'static,
    on_inc: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let dec = plain_mini_icon_button(
        SharedString::from(format!("{id_prefix}-dec")),
        "−",
        palette,
    )
    .tooltip(setting_tooltip(palette, format!("Decrease: {value_name}"), hint))
    .on_click(move |_, window, cx| on_dec(window, cx));
    let inc = plain_mini_icon_button(
        SharedString::from(format!("{id_prefix}-inc")),
        "+",
        palette,
    )
    .tooltip(setting_tooltip(palette, format!("Increase: {value_name}"), hint))
    .on_click(move |_, window, cx| on_inc(window, cx));
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(dec)
        .child(
            div()
                .min_w(px(44.0))
                .text_align(gpui::TextAlign::Center)
                .text_size(px(12.5))
                .text_color(palette.text_primary)
                .child(value_label.into()),
        )
        .child(inc)
}

/// Small square button showing a single glyph, used by compact toolbars.
pub fn mini_icon_button(
    id: impl Into<ElementId>,
    glyph: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    plain_mini_icon_button(id, glyph, palette).tooltip(tooltip)
}

/// `mini_icon_button` without a tooltip.
fn plain_mini_icon_button(
    id: impl Into<ElementId>,
    glyph: impl Into<SharedString>,
    palette: &AppPalette,
) -> Stateful<Div> {
    let hover = palette.hover_bg;
    let bg = palette.control_bg();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(24.0))
        .h(px(24.0))
        .px(px(6.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(palette.button_border())
        .text_size(px(12.5))
        .text_color(palette.text_primary)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(glyph.into())
}

/// Compact chip-style button for dense action rows.
pub fn chip_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &AppPalette,
    active: bool,
) -> Stateful<Div> {
    let bg = if active { palette.accent } else { palette.control_bg() };
    let hover = if active { palette.accent_hover() } else { palette.hover_bg };
    let fg = if active {
        rgb_u8(255, 255, 255)
    } else {
        palette.text_primary
    };
    let id = id.into();
    let tooltip = help_tooltip(palette, id.clone());
    div()
        .id(id)
        .tooltip(tooltip)
        .flex()
        .items_center()
        .justify_center()
        .px(px(8.0))
        .py(px(3.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(if active {
            palette.accent
        } else {
            palette.card_border
        })
        .text_size(px(11.5))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
}

/// Maps a UTF-8 byte index in `content` to a UTF-8 byte index in its `*`-masked string.
fn content_to_display_offset(content: &str, content_byte_idx: usize) -> usize {
    let clamped = content_byte_idx.min(content.len());
    content[..clamped].chars().count()
}

/// Maps a byte offset inside a `*`-masked string back to a valid UTF-8 byte index in `content`.
fn display_to_content_offset(content: &str, display_byte_idx: usize) -> usize {
    content
        .char_indices()
        .nth(display_byte_idx)
        .map(|(idx, _)| idx)
        .unwrap_or(content.len())
}

/// Converts a pointer X coordinate inside `bounds` into a clamped `[min, max]` slider value.
fn slider_value_from_x(x: Pixels, bounds: Bounds<Pixels>, min: f32, max: f32) -> Option<f32> {
    if bounds.size.width <= px(0.0) {
        return None;
    }
    let ratio = ((x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0);
    Some(min + ratio * (max - min))
}

/// Returns an `Rgba` shifted slightly brighter for hover feedback.
fn brighten_rgba(color: Rgba, delta_u8: f32) -> Rgba {
    let d = delta_u8 / 255.0;
    Rgba {
        r: (color.r + d).min(1.0),
        g: (color.g + d).min(1.0),
        b: (color.b + d).min(1.0),
        a: color.a,
    }
}

/// Converts `Rgba` into `gpui::Hsla` for quad painting.
fn hsla_from_rgba(color: Rgba) -> gpui::Hsla {
    color.into()
}