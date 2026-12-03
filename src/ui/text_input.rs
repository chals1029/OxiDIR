use std::collections::VecDeque;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId,
    IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, Rgba, ShapedLine, SharedString, Style, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative,
    rgba, size,
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    chalz_input,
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
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Undo,
        Redo,
        Submit,
        Cancel,
    ]
);

pub fn bind_input_keys(cx: &mut App) {
    let ctx = Some("ChalzInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("ctrl-z", Undo, ctx),
        KeyBinding::new("ctrl-y", Redo, ctx),
        KeyBinding::new("ctrl-shift-z", Redo, ctx),
        KeyBinding::new("enter", Submit, ctx),
        KeyBinding::new("escape", Cancel, ctx),
    ]);
}

const TEXT_HISTORY_LIMIT: usize = 32;

#[derive(Default)]
struct TextEditHistory {
    undo_stack: VecDeque<(SharedString, Range<usize>)>,
    redo_stack: VecDeque<(SharedString, Range<usize>)>,
}

impl TextEditHistory {
    fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn record_before_edit(&mut self, content: SharedString, selected_range: Range<usize>) {
        if self
            .undo_stack
            .back()
            .is_some_and(|(prev, range)| prev == &content && range == &selected_range)
        {
            return;
        }
        self.undo_stack.push_back((content, selected_range));
        while self.undo_stack.len() > TEXT_HISTORY_LIMIT {
            self.undo_stack.pop_front();
        }
        self.redo_stack.clear();
    }

    fn undo(
        &mut self,
        current_content: SharedString,
        current_range: Range<usize>,
    ) -> Option<(SharedString, Range<usize>)> {
        let (prev_content, prev_range) = self.undo_stack.pop_back()?;
        self.redo_stack.push_back((current_content, current_range));
        while self.redo_stack.len() > TEXT_HISTORY_LIMIT {
            self.redo_stack.pop_front();
        }
        Some((prev_content, prev_range))
    }

    fn redo(
        &mut self,
        current_content: SharedString,
        current_range: Range<usize>,
    ) -> Option<(SharedString, Range<usize>)> {
        let (next_content, next_range) = self.redo_stack.pop_back()?;
        self.undo_stack.push_back((current_content, current_range));
        while self.undo_stack.len() > TEXT_HISTORY_LIMIT {
            self.undo_stack.pop_front();
        }
        Some((next_content, next_range))
    }
}

type SubmitHandler = Box<dyn Fn(&str, &mut Window, &mut Context<ChalzInput>)>;
type CancelHandler = Box<dyn Fn(&mut Window, &mut Context<ChalzInput>)>;
type ChangeHandler = Box<dyn Fn(&str, &mut Context<ChalzInput>)>;

pub struct ChalzInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    is_selecting: bool,
    history: TextEditHistory,
    text_color: Rgba,
    placeholder_color: Rgba,
    selection_color: Rgba,
    cursor_color: Rgba,
    text_size: Pixels,
    on_submit: Option<SubmitHandler>,
    on_cancel: Option<CancelHandler>,
    on_change: Option<ChangeHandler>,
}

impl ChalzInput {
    pub fn new(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.0),
            is_selecting: false,
            history: TextEditHistory::default(),
            text_color: rgba(0xFAFAFAFF),
            placeholder_color: rgba(0x8E8E96FF),
            selection_color: rgba(0xFFFFFF2E),
            cursor_color: rgba(0xFFFFFFFF),
            text_size: px(12.5),
            on_submit: None,
            on_cancel: None,
            on_change: None,
        }
    }

    pub fn set_colors(
        &mut self,
        text_color: Rgba,
        placeholder_color: Rgba,
        selection_color: Rgba,
        cursor_color: Rgba,
    ) {
        self.text_color = text_color;
        self.placeholder_color = placeholder_color;
        self.selection_color = selection_color;
        self.cursor_color = cursor_color;
    }

    pub fn set_text_size(&mut self, size: Pixels) {
        self.text_size = size;
    }

    pub fn on_submit(&mut self, handler: impl Fn(&str, &mut Window, &mut Context<Self>) + 'static) {
        self.on_submit = Some(Box::new(handler));
    }

    pub fn on_cancel(&mut self, handler: impl Fn(&mut Window, &mut Context<Self>) + 'static) {
        self.on_cancel = Some(Box::new(handler));
    }

    pub fn on_change(&mut self, handler: impl Fn(&str, &mut Context<Self>) + 'static) {
        self.on_change = Some(Box::new(handler));
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, select_all: bool, cx: &mut Context<Self>) {
        self.content = text.into();
        self.marked_range = None;
        self.selection_reversed = false;
        self.scroll_x = px(0.0);
        self.history.clear();
        let len = self.content.len();
        self.selected_range = if select_all { 0..len } else { len..len };
        cx.notify();
    }

    pub fn set_text_and_select_stem(
        &mut self,
        text: impl Into<SharedString>,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        self.content = text.into();
        self.marked_range = None;
        self.selection_reversed = false;
        self.scroll_x = px(0.0);
        self.history.clear();
        let len = self.content.len();
        let end = if is_dir {
            len
        } else {
            self.content
                .rfind('.')
                .filter(|&dot| dot > 0)
                .unwrap_or(len)
        };
        self.selected_range = 0..end;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            return;
        }
        self.history
            .record_before_edit(self.content.clone(), self.selected_range.clone());
        self.content = SharedString::default();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_x = px(0.0);
        self.emit_change(cx);
        cx.notify();
    }

    fn emit_change(&mut self, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_change.take() {
            let text = self.content.clone();
            cb(text.as_ref(), cx);
            self.on_change = Some(cb);
        }
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_submit.take() {
            let text = self.content.clone();
            cb(text.as_ref(), window, cx);
            self.on_submit = Some(cb);
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.on_cancel.take() {
            cb(window, cx);
            self.on_cancel = Some(cb);
        }
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selection_reversed = false;
        self.selected_range = 0..self.content.len();
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;
        if event.click_count >= 3 {
            self.selection_reversed = false;
            self.selected_range = 0..self.content.len();
            cx.notify();
        } else if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), cx);
        }
        cx.stop_propagation();
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let single_line = text.replace(['\r', '\n'], " ");
            self.replace_text_in_range(None, &single_line, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((prev_content, prev_range)) = self
            .history
            .undo(self.content.clone(), self.selected_range.clone())
        {
            self.apply_history_snapshot(prev_content, prev_range, cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((next_content, next_range)) = self
            .history
            .redo(self.content.clone(), self.selected_range.clone())
        {
            self.apply_history_snapshot(next_content, next_range, cx);
        }
    }

    fn apply_history_snapshot(
        &mut self,
        content: SharedString,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let len = content.len();
        let start = range.start.min(len);
        let end = range.end.min(len).max(start);
        self.content = content;
        self.selected_range = start..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.emit_change(cx);
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selection_reversed = false;
        self.selected_range = offset..offset;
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
        line.closest_index_for_x(position.x - bounds.left() + self.scroll_x)
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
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
}

impl EntityInputHandler for ChalzInput {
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

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let start = range.start.min(self.content.len());
        let end = range.end.min(self.content.len()).max(start);
        if start != end || !new_text.is_empty() {
            self.history
                .record_before_edit(self.content.clone(), self.selected_range.clone());
        }
        let mut next = String::with_capacity(self.content.len() - (end - start) + new_text.len());
        next.push_str(&self.content[..start]);
        next.push_str(new_text);
        next.push_str(&self.content[end..]);
        self.content = next.into();
        let caret = start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.emit_change(cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let start = range.start.min(self.content.len());
        let end = range.end.min(self.content.len()).max(start);
        if self.marked_range.is_none() && (start != end || !new_text.is_empty()) {
            self.history
                .record_before_edit(self.content.clone(), self.selected_range.clone());
        }
        let mut next = String::with_capacity(self.content.len() - (end - start) + new_text.len());
        next.push_str(&self.content[..start]);
        next.push_str(new_text);
        next.push_str(&self.content[end..]);
        self.content = next.into();
        if !new_text.is_empty() {
            self.marked_range = Some(start..start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .map(|new_range| (new_range.start + start)..(new_range.end + start))
            .unwrap_or_else(|| (start + new_text.len())..(start + new_text.len()));
        self.selection_reversed = false;
        self.emit_change(cx);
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
        Some(Bounds::from_corners(
            point(
                bounds.left() + last_layout.x_for_index(range.start) - self.scroll_x,
                bounds.top(),
            ),
            point(
                bounds.left() + last_layout.x_for_index(range.end) - self.scroll_x,
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        let utf8_index = last_layout.index_for_x(line_point.x + self.scroll_x)?;
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct ChalzTextElement {
    input: Entity<ChalzInput>,
}

struct PrepaintState {
    line: ShapedLine,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_x: Pixels,
    is_placeholder: bool,
}

impl IntoElement for ChalzTextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for ChalzTextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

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
        let selected_range = input.selected_range.clone();
        let cursor_idx = input.cursor_offset();
        let style = window.text_style();
        let is_placeholder = content.is_empty();

        let (display_text, text_color) = if is_placeholder {
            (input.placeholder.clone(), input.placeholder_color.into())
        } else {
            (content, input.text_color.into())
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if !is_placeholder {
            if let Some(marked_range) = input.marked_range.as_ref() {
                vec![
                    TextRun {
                        len: marked_range.start,
                        ..run.clone()
                    },
                    TextRun {
                        len: marked_range.end - marked_range.start,
                        underline: Some(UnderlineStyle {
                            color: Some(run.color),
                            thickness: px(1.0),
                            wavy: false,
                        }),
                        ..run.clone()
                    },
                    TextRun {
                        len: display_text.len() - marked_range.end,
                        ..run
                    },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            } else {
                vec![run]
            }
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let mut scroll_x = if is_placeholder {
            px(0.0)
        } else {
            input.scroll_x
        };
        let cursor_pos = if is_placeholder {
            px(0.0)
        } else {
            line.x_for_index(cursor_idx)
        };
        let avail_w = (bounds.size.width - px(2.0)).max(px(1.0));
        if cursor_pos - scroll_x > avail_w {
            scroll_x = cursor_pos - avail_w;
        } else if cursor_pos < scroll_x {
            scroll_x = cursor_pos;
        }
        if line.width <= avail_w {
            scroll_x = px(0.0);
        } else {
            scroll_x = scroll_x.clamp(px(0.0), (line.width - avail_w).max(px(0.0)));
        }

        let sel_color = input.selection_color;
        let cur_color = input.cursor_color;

        let (selection, cursor) = if is_placeholder || selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cursor_pos - scroll_x, bounds.top() + px(1.0)),
                        size(px(1.5), (bounds.bottom() - bounds.top() - px(2.0)).max(px(8.0))),
                    ),
                    cur_color,
                )),
            )
        } else {
            let x1 = (bounds.left() + line.x_for_index(selected_range.start) - scroll_x)
                .clamp(bounds.left(), bounds.right());
            let x2 = (bounds.left() + line.x_for_index(selected_range.end) - scroll_x)
                .clamp(bounds.left(), bounds.right());
            (
                Some(fill(
                    Bounds::from_corners(point(x1, bounds.top()), point(x2, bounds.bottom())),
                    sel_color,
                )),
                None,
            )
        };

        PrepaintState {
            line,
            cursor,
            selection,
            scroll_x,
            is_placeholder,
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

        let scroll_x = prepaint.scroll_x;
        let line = std::mem::replace(
            &mut prepaint.line,
            ShapedLine::default(),
        );

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            let text_origin = point(bounds.left() - scroll_x, bounds.top());
            let _ = line.paint(text_origin, window.line_height(), window, cx);
            if focus_handle.is_focused(window) {
                if let Some(cursor) = prepaint.cursor.take() {
                    window.paint_quad(cursor);
                }
            }
        });

        let is_placeholder = prepaint.is_placeholder;
        self.input.update(cx, |input, _cx| {
            input.scroll_x = scroll_x;
            input.last_layout = if is_placeholder { None } else { Some(line) };
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for ChalzInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line_h = (self.text_size + px(5.5)).round();
        div()
            .flex()
            .items_center()
            .w_full()
            .overflow_hidden()
            .key_context("ChalzInput")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .text_size(self.text_size)
            .line_height(line_h)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(ChalzTextElement { input: cx.entity() })
    }
}

impl Focusable for ChalzInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chalz_input_text_undo_redo_history() {
        let mut history = TextEditHistory::default();
        let mut text: SharedString = "".into();
        let mut sel: Range<usize> = 0..0;

        // Push 40 edits to verify bounded 32-entry history eviction.
        for i in 1..=40 {
            history.record_before_edit(text.clone(), sel.clone());
            text = format!("step-{i}").into();
            sel = text.len()..text.len();
        }
        assert_eq!(history.undo_stack.len(), TEXT_HISTORY_LIMIT);
        assert_eq!(
            history.undo_stack.front(),
            Some(&("step-8".into(), 6..6))
        );

        // Undo 2 steps, then redo 1 step.
        let (u1, r1) = history.undo(text.clone(), sel.clone()).unwrap();
        assert_eq!(u1.as_ref(), "step-39");
        assert_eq!(r1, 7..7);

        let (u2, r2) = history.undo(u1.clone(), r1.clone()).unwrap();
        assert_eq!(u2.as_ref(), "step-38");
        assert_eq!(r2, 7..7);

        let (redo1, rr1) = history.redo(u2.clone(), r2.clone()).unwrap();
        assert_eq!(redo1.as_ref(), "step-39");
        assert_eq!(rr1, 7..7);

        // New edit clears redo stack.
        history.record_before_edit(redo1.clone(), rr1.clone());
        assert!(history.redo_stack.is_empty());
        assert!(history.redo("branched".into(), 8..8).is_none());

        // Clear resets both stacks (matching set_text / set_text_and_select_stem).
        history.clear();
        assert!(history.undo_stack.is_empty());
        assert!(history.redo_stack.is_empty());
        assert!(history.undo("x".into(), 1..1).is_none());
    }
}
