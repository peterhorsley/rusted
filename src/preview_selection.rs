use crate::document::DocumentText;
use crate::search::PreviewHighlights;
use eframe::egui::{self, FontId, Key, Modifiers};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Point {
    line: usize,
    byte: usize,
    next_row: bool,
}

#[derive(Clone, Copy)]
struct RectPoint {
    point: Point,
    x: f32,
    marker_row: bool,
}

enum Selection {
    Linear { anchor: Point, head: Point },
    Rectangular { anchor: RectPoint, head: RectPoint },
}

#[derive(Default)]
pub(crate) struct PreviewSelection {
    selection: Option<Selection>,
    revision: u64,
    dragging: bool,
    copy_requested: bool,
}

impl PreviewSelection {
    pub(crate) fn has_selection(&self) -> bool {
        match &self.selection {
            Some(Selection::Linear { anchor, head }) => (anchor.line, anchor.byte) != (head.line, head.byte),
            Some(Selection::Rectangular { anchor, head }) => anchor.x != head.x,
            None => false,
        }
    }

    pub(crate) fn request_copy(&mut self) {
        self.copy_requested = true;
    }

    pub(crate) fn has_cursor(&self) -> bool {
        self.selection.is_some()
    }

    pub(crate) fn preserve_after_append(&mut self, previous: u64, revision: u64) {
        if self.revision == previous {
            self.revision = revision;
        } else {
            self.sync_revision(revision);
        }
    }

    fn sync_revision(&mut self, revision: u64) {
        if self.revision != revision {
            self.selection = None;
            self.dragging = false;
            self.revision = revision;
        }
    }
}

pub(crate) struct DisplayedLine {
    pub(crate) line: usize,
    pub(crate) pos: egui::Pos2,
    pub(crate) galley: Arc<egui::Galley>,
    pub(crate) text_len: usize,
    pub(crate) terminated: bool,
    pub(crate) newline_wraps: bool,
}

fn byte_at(text: &str, char_index: usize) -> usize {
    text.char_indices().nth(char_index).map_or(text.len(), |(byte, _)| byte)
}

fn char_at(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

fn hit(lines: &[DisplayedLine], pos: egui::Pos2) -> Option<RectPoint> {
    let line = lines.iter().min_by(|a, b| {
        let distance = |line: &DisplayedLine| {
            let top = line.pos.y;
            let extra = if line.newline_wraps { line.galley.rows[0].rect().height() } else { 0.0 };
            let bottom = top + line.galley.size().y + extra;
            if pos.y < top { top - pos.y } else if pos.y > bottom { pos.y - bottom } else { 0.0 }
        };
        distance(a).total_cmp(&distance(b))
    })?;
    let local = pos - line.pos;
    let text = &line.galley.job.text[..line.text_len];
    let marker_row = line.newline_wraps && local.y >= line.galley.size().y;
    let cursor = if marker_row {
        egui::text::CCursor { index: text.chars().count().into(), prefer_next_row: false }
    } else {
        line.galley.cursor_from_pos(local)
    };
    let byte = byte_at(text, usize::from(cursor.index));
    let row_index = line.galley.layout_from_cursor(cursor).row.min(line.galley.rows.len() - 1);
    let row = &line.galley.rows[row_index];
    let x = local.x.max(0.0);
    let x = if !marker_row && x <= row.pos.x + row.size.x {
        row.pos.x + row.x_offset(row.char_at(x - row.pos.x))
    } else {
        x
    };
    Some(RectPoint {
        point: Point { line: line.line, byte, next_row: cursor.prefer_next_row },
        x,
        marker_row,
    })
}

fn cursor(point: Point, text: &str) -> egui::text::CCursor {
    egui::text::CCursor { index: char_at(text, point.byte).into(), prefer_next_row: point.next_row }
}

fn layout_line(ui: &egui::Ui, doc: &mut DocumentText, line: usize, font: &FontId, width: f32, highlights: &PreviewHighlights<'_>) -> Arc<egui::Galley> {
    let (text, truncated) = doc.preview_lines_from(line).expect("selection line exists").next().expect("selection line exists");
    highlights.layout(ui, line, text, truncated, font, width)
}

fn has_marker_row(ui: &egui::Ui, doc: &mut DocumentText, line: usize, galley: &egui::Galley, font: &FontId, width: f32, hidden: bool) -> bool {
    if !hidden || !width.is_finite() || line + 1 >= doc.line_count() {
        return false;
    }
    let (_, truncated) = doc.preview_lines_from(line).expect("selection line exists").next().expect("selection line exists");
    let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(font, '¶'));
    !truncated && crate::virtual_preview::newline_wraps(galley, width, marker_width)
}

fn endpoint_row(ui: &egui::Ui, doc: &mut DocumentText, point: RectPoint, font: &FontId, width: f32, hidden: bool, highlights: &PreviewHighlights<'_>) -> usize {
    let galley = layout_line(ui, doc, point.point.line, font, width, highlights);
    if point.marker_row && has_marker_row(ui, doc, point.point.line, &galley, font, width, hidden) {
        return galley.rows.len();
    }
    let range = doc.line_range(point.point.line).expect("selection line exists");
    let end = point.point.byte.min(range.len());
    let text = &doc[range.start..range.start + end];
    galley.layout_from_cursor(egui::text::CCursor {
        index: text.chars().count().into(), prefer_next_row: point.point.next_row,
    }).row.min(galley.rows.len() - 1)
}

fn move_horizontal(doc: &mut DocumentText, point: Point, right: bool) -> Point {
    let range = doc.line_range(point.line).expect("selection line exists");
    let byte = point.byte.min(range.len());
    if right {
        if byte < range.len() {
            let ch = doc[range.start + byte..range.end].chars().next().expect("character exists");
            return Point { byte: byte + ch.len_utf8(), next_row: true, ..point };
        }
        if point.line + 1 < doc.line_count() {
            return Point { line: point.line + 1, byte: 0, next_row: true };
        }
    } else {
        if byte > 0 {
            let ch = doc[range.start..range.start + byte].chars().next_back().expect("character exists");
            return Point { byte: byte - ch.len_utf8(), next_row: true, ..point };
        }
        if point.line > 0 {
            let previous = doc.line_range(point.line - 1).expect("previous line exists");
            return Point { line: point.line - 1, byte: previous.len(), next_row: false };
        }
    }
    point
}

fn visual_move(
    ui: &egui::Ui, doc: &mut DocumentText, point: Point, font: &FontId, width: f32,
    key: Key, highlights: &PreviewHighlights<'_>,
) -> Point {
    let galley = layout_line(ui, doc, point.line, font, width, highlights);
    let range = doc.line_range(point.line).expect("selection line exists");
    let text = &doc[range.start..range.start + point.byte.min(range.len())];
    let current = galley.layout_from_cursor(egui::text::CCursor {
        index: text.chars().count().into(), prefer_next_row: point.next_row,
    });
    let row_index = current.row.min(galley.rows.len() - 1);
    let row = &galley.rows[row_index];
    let x = row.pos.x + row.x_offset(current.column);
    let (line, target_galley, target_row) = match key {
        Key::ArrowUp if row_index > 0 => (point.line, galley.clone(), row_index - 1),
        Key::ArrowDown if row_index + 1 < galley.rows.len() => (point.line, galley.clone(), row_index + 1),
        Key::ArrowUp if point.line > 0 => {
            let line = point.line - 1;
            let previous = layout_line(ui, doc, line, font, width, highlights);
            let row = previous.rows.len() - 1;
            (line, previous, row)
        }
        Key::ArrowDown if point.line + 1 < doc.line_count() => {
            let line = point.line + 1;
            (line, layout_line(ui, doc, line, font, width, highlights), 0)
        }
        Key::Home | Key::End => (point.line, galley.clone(), row_index),
        _ => return point,
    };
    let row = &target_galley.rows[target_row];
    let col = match key {
        Key::Home => 0,
        Key::End => usize::from(row.char_count_excluding_newline()),
        _ => usize::from(row.char_at(x - row.pos.x)),
    };
    let start: usize = target_galley.rows[..target_row].iter()
        .map(|row| usize::from(row.char_count_including_newline())).sum();
    let (text, _) = doc.preview_lines_from(line).expect("selection line exists").next().expect("selection line exists");
    Point {
        line,
        byte: byte_at(text, start + col),
        next_row: col < usize::from(row.char_count_excluding_newline()),
    }
}

fn key_movement(
    ui: &mut egui::Ui, doc: &mut DocumentText, state: &mut PreviewSelection,
    lines: &[DisplayedLine], clip: egui::Rect, font: &FontId, width: f32, highlights: &PreviewHighlights<'_>,
) -> Option<usize> {
    let mut action = None;
    ui.input_mut(|input| {
        for (modifiers, extend, document) in [
            (Modifiers::COMMAND | Modifiers::SHIFT, true, true),
            (Modifiers::COMMAND, false, true),
            (Modifiers::SHIFT, true, false),
            (Modifiers::NONE, false, false),
        ] {
            if !extend && !state.has_cursor() {
                continue;
            }
            for key in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End] {
                if document && !matches!(key, Key::Home | Key::End) {
                    continue;
                }
                if input.consume_key(modifiers, key) {
                    action = Some((key, extend, document));
                    return;
                }
            }
        }
    });
    let (key, extend, document) = action?;
    let fallback = Point { line: lines.first()?.line, byte: 0, next_row: true };
    let (old_anchor, head) = match &state.selection {
        Some(Selection::Linear { anchor, head }) => (*anchor, *head),
        Some(Selection::Rectangular { head, .. }) => (head.point, head.point),
        None => (fallback, fallback),
    };
    let collapse = !extend && (old_anchor.line, old_anchor.byte) != (head.line, head.byte)
        && matches!(key, Key::ArrowLeft | Key::ArrowRight);
    let new_head = if collapse {
        if key == Key::ArrowLeft { old_anchor.min(head) } else { old_anchor.max(head) }
    } else if document {
        if key == Key::Home {
            Point { line: 0, byte: 0, next_row: true }
        } else {
            let line = doc.line_count() - 1;
            Point { line, byte: doc.line_range(line).expect("last line exists").len(), next_row: false }
        }
    } else if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
        move_horizontal(doc, head, key == Key::ArrowRight)
    } else {
        visual_move(ui, doc, head, font, width, key, highlights)
    };
    state.selection = Some(Selection::Linear { anchor: if extend { old_anchor } else { new_head }, head: new_head });
    if let Some(line) = lines.iter().find(|line| line.line == new_head.line && new_head.byte <= line.text_len) {
        let text = &line.galley.job.text[..line.text_len];
        let rect = line.galley.pos_from_cursor(cursor(new_head, text)).translate(line.pos.to_vec2());
        if !clip.contains_rect(rect) {
            ui.scroll_to_rect(rect, None);
        }
        None
    } else if new_head.line != head.line {
        Some(new_head.line)
    } else {
        None
    }
}

fn copy_selection(ui: &egui::Ui, doc: &mut DocumentText, selection: &Selection, font: &FontId, width: f32, hidden: bool, highlights: &PreviewHighlights<'_>) -> String {
    match selection {
        Selection::Linear { anchor, head } => {
            let (start, end) = if (anchor.line, anchor.byte) <= (head.line, head.byte) { (anchor, head) } else { (head, anchor) };
            let first = doc.line_range(start.line).expect("selection line exists");
            let last = doc.line_range(end.line).expect("selection line exists");
            doc[first.start + start.byte.min(first.len())..last.start + end.byte.min(last.len())].to_owned()
        }
        Selection::Rectangular { anchor, head } => {
            let a = (anchor.point.line, endpoint_row(ui, doc, *anchor, font, width, hidden, highlights));
            let b = (head.point.line, endpoint_row(ui, doc, *head, font, width, hidden, highlights));
            let (first, last) = if a <= b { (a, b) } else { (b, a) };
            let (left, right) = (anchor.x.min(head.x), anchor.x.max(head.x));
            let mut output = String::new();
            let mut first_row = true;
            let total = doc.line_count();
            let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(font, '¶'));
            let lines = doc.preview_lines_from(first.0).expect("selection line exists");
            for (offset, (text, truncated)) in lines.take(last.0 - first.0 + 1).enumerate() {
                let line = first.0 + offset;
                let galley = highlights.layout(ui, line, text, truncated, font, width);
                let mut start_char = 0;
                for (row_index, row) in galley.rows.iter().enumerate() {
                    let count = usize::from(row.char_count_excluding_newline());
                    if (line, row_index) >= first && (line, row_index) <= last {
                        if !first_row { output.push('\n'); }
                        first_row = false;
                        let left_col = usize::from(row.char_at(left - row.pos.x));
                        let right_col = usize::from(row.char_at(right - row.pos.x));
                        let a = byte_at(text, start_char + left_col);
                        let b = byte_at(text, start_char + right_col);
                        output.push_str(&text[a..b]);
                    }
                    start_char += count;
                }
                let marker = hidden && !truncated && line + 1 < total && width.is_finite()
                    && crate::virtual_preview::newline_wraps(&galley, width, marker_width);
                if marker && (line, galley.rows.len()) >= first && (line, galley.rows.len()) <= last {
                    if !first_row { output.push('\n'); }
                    first_row = false;
                }
            }
            output
        }
    }
}

pub(crate) fn show(
    ui: &mut egui::Ui, doc: &mut DocumentText, state: &mut PreviewSelection,
    lines: &[DisplayedLine], clip: egui::Rect, font: &FontId, width: f32,
    focus_id: egui::Id, focus: bool, hidden: bool, highlights: &PreviewHighlights<'_>,
) -> Option<usize> {
    state.sync_revision(doc.revision());
    let response = ui.interact(clip, focus_id, egui::Sense::click_and_drag());
    let (pressed, down, pos, modifiers) = ui.input(|input| (
        input.pointer.primary_pressed(), input.pointer.primary_down(), input.pointer.latest_pos(), input.modifiers,
    ));
    if focus {
        response.request_focus();
    }
    if pressed && response.is_pointer_button_down_on() {
        if let Some(point) = pos.and_then(|p| hit(lines, p)) {
            response.request_focus();
            if modifiers.alt {
                state.selection = Some(Selection::Rectangular { anchor: point, head: point });
            } else {
                let anchor = if modifiers.shift {
                    match &state.selection {
                        Some(Selection::Linear { anchor, .. }) => *anchor,
                        _ => point.point,
                    }
                } else {
                    point.point
                };
                state.selection = Some(Selection::Linear { anchor, head: point.point });
            }
            state.dragging = true;
        }
    } else if state.dragging && down {
        if let Some(pos) = pos {
            if let Some(point) = hit(lines, pos) {
                match &mut state.selection {
                    Some(Selection::Linear { head, .. }) => *head = point.point,
                    Some(Selection::Rectangular { head, .. }) => *head = point,
                    None => {}
                }
            }
            let delta = if pos.y < clip.top() { (clip.top() - pos.y).min(60.0) }
                else if pos.y > clip.bottom() { -(pos.y - clip.bottom()).min(60.0) } else { 0.0 };
            if delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, delta));
                ui.ctx().request_repaint();
            }
        }
    }
    if !down {
        state.dragging = false;
    }
    let focused = ui.memory(|memory| memory.has_focus(focus_id));
    if focused && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::A)) {
        let line = doc.line_count() - 1;
        let last = doc.line_range(line).expect("last line exists");
        state.selection = Some(Selection::Linear {
            anchor: Point { line: 0, byte: 0, next_row: true },
            head: Point { line, byte: last.len(), next_row: false },
        });
    }
    let scroll_to = if focused { key_movement(ui, doc, state, lines, clip, font, width, highlights) } else { None };
    let copy = focused && state.has_selection() && ui.input_mut(|input| {
        let mut copy = false;
        input.events.retain(|event| {
            if matches!(event, egui::Event::Copy) { copy = true; false } else { true }
        });
        copy
    });
    if (copy || std::mem::take(&mut state.copy_requested)) && state.has_selection() {
        let selection = state.selection.as_ref().expect("selection exists");
        ui.ctx().copy_text(copy_selection(ui, doc, selection, font, width, hidden, highlights));
    }

    let rect_bounds = match &state.selection {
        Some(Selection::Rectangular { anchor, head }) => {
            let a = (anchor.point.line, endpoint_row(ui, doc, *anchor, font, width, hidden, highlights));
            let b = (head.point.line, endpoint_row(ui, doc, *head, font, width, hidden, highlights));
            Some((a.min(b), a.max(b), anchor.x.min(head.x), anchor.x.max(head.x)))
        }
        _ => None,
    };
    let painter = ui.painter().with_clip_rect(clip);
    let fill = ui.visuals().selection.bg_fill;
    for line in lines {
        let text = &line.galley.job.text[..line.text_len];
        let mut row_start = 0;
        for (row_index, row) in line.galley.rows.iter().enumerate() {
            let count = usize::from(row.char_count_excluding_newline());
            let y = line.pos.y + row.rect().top();
            if let Some(Selection::Linear { anchor, head }) = &state.selection {
                let (start, end) = if (anchor.line, anchor.byte) <= (head.line, head.byte) { (anchor, head) } else { (head, anchor) };
                if line.line >= start.line && line.line <= end.line {
                    let from = if line.line == start.line { char_at(text, start.byte.min(text.len())) } else { 0 };
                    let to = if line.line == end.line { char_at(text, end.byte.min(text.len())) } else { text.chars().count() };
                    let a = from.max(row_start).min(row_start + count) - row_start;
                    let b = to.max(row_start).min(row_start + count) - row_start;
                    if b > a {
                        let x0 = line.pos.x + row.pos.x + row.x_offset(a.into());
                        let x1 = line.pos.x + row.pos.x + row.x_offset(b.into());
                        painter.rect_filled(egui::Rect::from_min_max(
                            egui::pos2(x0, y), egui::pos2(x1, y + row.rect().height()),
                        ), 0.0, fill);
                    }
                }
            }
            if let Some((first, last, left, right)) = rect_bounds {
                if (line.line, row_index) >= first && (line.line, row_index) <= last {
                    painter.rect_filled(egui::Rect::from_min_max(
                        egui::pos2(line.pos.x + left, y),
                        egui::pos2(line.pos.x + right.max(left + 1.0), y + row.rect().height()),
                    ), 0.0, fill);
                }
            }
            row_start += count;
        }
        if line.newline_wraps {
            if let Some((first, last, left, right)) = rect_bounds {
                if (line.line, line.galley.rows.len()) >= first && (line.line, line.galley.rows.len()) <= last {
                    let y = line.pos.y + line.galley.size().y;
                    painter.rect_filled(egui::Rect::from_min_max(
                        egui::pos2(line.pos.x + left, y),
                        egui::pos2(line.pos.x + right.max(left + 1.0), y + line.galley.rows[0].rect().height()),
                    ), 0.0, fill);
                }
            }
        }
        if focused {
            if let Some(Selection::Linear { head, .. }) = &state.selection {
                if head.line == line.line && head.byte <= line.text_len {
                    let rect = line.galley.pos_from_cursor(cursor(*head, text)).translate(line.pos.to_vec2());
                    painter.line_segment([rect.left_top(), rect.left_bottom()], egui::Stroke::new(1.0, ui.visuals().text_color()));
                }
            }
        }
    }
    scroll_to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "manual release-mode selection profile"]
    fn profile_preview_rectangular_copy() {
        let count = 10_000;
        let text = (0..count).map(|i| format!("row {i:05} sample text\n")).collect::<String>();
        let mut doc: DocumentText = text.into();
        let selection = Selection::Rectangular {
            anchor: RectPoint { point: Point { line: 0, byte: 0, next_row: true }, x: 0.0, marker_row: false },
            head: RectPoint { point: Point { line: count - 1, byte: 3, next_row: true }, x: 24.0, marker_row: false },
        };
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let start = std::time::Instant::now();
            let search = crate::search::SearchHighlights::default();
            let highlights = PreviewHighlights::new(&search, doc.revision(), None, crate::search::HighlightColor::default(), false);
            let copied = copy_selection(ui, &mut doc, &selection, &FontId::monospace(14.0), f32::INFINITY, false, &highlights);
            eprintln!("rectangular copy of {count} lines: {:?}", start.elapsed());
            assert_eq!(copied.lines().count(), count);
        });
    }
}
