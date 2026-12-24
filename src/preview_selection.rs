use crate::app::Tab;
use crate::document::DocumentText;
use crate::search::PreviewHighlights;
use crate::toolbar::EditAction;
use eframe::egui::{self, FontId, Key, Modifiers};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
struct Point {
    line: usize,
    byte: usize,
    next_row: bool,
}

#[derive(Clone, Copy)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
struct RectPoint {
    point: Point,
    x: f32,
    marker_row: bool,
}

#[derive(Clone)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
enum Selection {
    Linear { anchor: Point, head: Point },
    Rectangular { anchor: RectPoint, head: RectPoint },
    Carets { points: Vec<ColumnCaret>, primary: usize },
}

#[derive(Clone, Copy)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
struct ColumnCaret {
    point: Point,
    padding: usize,
}

#[derive(Clone, Copy)]
enum SelectionGranularity {
    Word,
    Line,
}

#[derive(Default)]
pub(crate) struct PreviewSelection {
    selection: Option<Selection>,
    revision: u64,
    dragging: bool,
    copy_requested: bool,
    pending: Option<EditAction>,
    undo: Vec<EditRecord>,
    redo: Vec<EditRecord>,
    ime_preedit: Option<String>,
    scroll_to_cursor: bool,
    last_interaction_time: f64,
    caret_column: Option<(u64, Point, usize)>,
}

#[cfg(windows)]
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct SelectionSnapshot(Selection);

#[cfg(windows)]
impl SelectionSnapshot {
    pub(crate) fn validate(&self, text: &str) -> bool {
        let mut points = Vec::new();
        match &self.0 {
            Selection::Linear { anchor, head } => points.extend([*anchor, *head]),
            Selection::Rectangular { anchor, head } => {
                if !anchor.x.is_finite() || !head.x.is_finite() {
                    return false;
                }
                points.extend([anchor.point, head.point]);
            }
            Selection::Carets { points: carets, primary } => {
                if carets.is_empty() || *primary >= carets.len() {
                    return false;
                }
                points.extend(carets.iter().map(|caret| caret.point));
            }
        }
        points.sort_unstable_by_key(|point| point.line);
        let mut lines = text.split('\n');
        let mut current = 0;
        let mut line = lines.next().expect("split always yields a line");
        for point in points {
            while current < point.line {
                let Some(next) = lines.next() else { return false };
                current += 1;
                line = next;
            }
            if point.byte > line.len() || !line.is_char_boundary(point.byte) {
                return false;
            }
        }
        true
    }
}

struct EditRecord {
    start: usize,
    start_line: usize,
    removed: String,
    inserted: String,
    before: Selection,
    after: Selection,
}

pub(crate) enum InputAction {
    Insert(String),
    Paste(String),
    Backspace(bool),
    Delete(bool),
    DeleteLine,
    Cut,
    Undo,
    Redo,
    DeleteSurrounding(usize, usize),
    Move { key: Key, modifiers: Modifiers },
    SelectAll,
    Copy,
}

impl PreviewSelection {
    #[cfg(windows)]
    pub(crate) fn snapshot(&self, revision: u64) -> Option<SelectionSnapshot> {
        (self.revision == revision).then(|| self.selection.clone()).flatten().map(SelectionSnapshot)
    }

    #[cfg(windows)]
    pub(crate) fn restore_snapshot(&mut self, snapshot: Option<SelectionSnapshot>, revision: u64) {
        *self = Self::default();
        self.selection = snapshot.map(|snapshot| snapshot.0);
        self.revision = revision;
    }

    pub(crate) fn has_selection(&self) -> bool {
        match &self.selection {
            Some(Selection::Linear { anchor, head }) => (anchor.line, anchor.byte) != (head.line, head.byte),
            Some(Selection::Rectangular { anchor, head }) => anchor.x != head.x,
            Some(Selection::Carets { .. }) => false,
            None => false,
        }
    }

    pub(crate) fn request_copy(&mut self) {
        self.copy_requested = true;
    }

    pub(crate) fn request_edit(&mut self, action: EditAction) {
        self.pending = Some(action);
    }

    pub(crate) fn history_availability(&self, revision: u64) -> (bool, bool) {
        (self.revision == revision && !self.undo.is_empty(), self.revision == revision && !self.redo.is_empty())
    }

    pub(crate) fn has_cursor(&self) -> bool {
        self.selection.is_some()
    }

    pub(crate) fn caret_position(&mut self, doc: &mut DocumentText) -> Option<(usize, usize)> {
        let revision = doc.revision();
        if self.revision != revision {
            return None;
        }
        let point = match self.selection.as_ref()? {
            Selection::Linear { head, .. } => *head,
            Selection::Rectangular { head, .. } => head.point,
            Selection::Carets { points, primary } => points.get(*primary).expect("primary caret exists").point,
        };
        let column = match self.caret_column {
            Some((cached_revision, cached_point, column)) if cached_revision == revision && cached_point == point => column,
            _ => {
                let range = doc.line_range(point.line).expect("caret line exists");
                let text = &doc[range.start..range.start + point.byte];
                let column = if text.is_ascii() { text.len() } else { text.chars().count() } + 1;
                self.caret_column = Some((revision, point, column));
                column
            }
        };
        Some((point.line + 1, column))
    }

    pub(crate) fn move_to_line(&mut self, revision: u64, line: usize) {
        self.sync_revision(revision);
        let point = Point { line, byte: 0, next_row: true };
        self.selection = Some(Selection::Linear { anchor: point, head: point });
        self.ime_preedit = None;
    }

    pub(crate) fn preserve_after_append(&mut self, previous: u64, revision: u64) {
        if self.revision == previous {
            self.revision = revision;
            self.undo.clear();
            self.redo.clear();
        } else {
            self.sync_revision(revision);
        }
    }

    fn sync_revision(&mut self, revision: u64) {
        if self.revision != revision {
            self.selection = None;
            self.dragging = false;
            self.undo.clear();
            self.redo.clear();
            self.ime_preedit = None;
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

fn word_move(doc: &mut DocumentText, point: Point, right: bool) -> Point {
    use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
    let range = doc.line_range(point.line).expect("selection line exists");
    let (visible, truncated) = doc.preview_lines_from(point.line)
        .expect("selection line exists").next().expect("selection line exists");
    let byte = point.byte.min(visible.len());
    let cursor = egui::text::CCursor::new(char_at(visible, byte));
    if right {
        if byte < visible.len() {
            let next = ccursor_next_word(visible, cursor);
            return Point { byte: byte_at(visible, usize::from(next.index)), next_row: true, ..point };
        }
        if truncated || point.line + 1 >= doc.line_count() {
            return Point { byte, ..point };
        }
        let next_range = doc.line_range(point.line + 1).expect("next line exists");
        let (next, next_truncated) = doc.preview_lines_from(point.line + 1)
            .expect("next line exists").next().expect("next line exists");
        let end = next_range.start + next.len();
        let end = end + usize::from(!next_truncated && end < doc.len());
        let text = &doc[range.end..end];
        let next = ccursor_next_word(text, egui::text::CCursor::new(0));
        let absolute = range.end + byte_at(text, usize::from(next.index));
        let (line, byte) = doc.line_at_byte(absolute).expect("word boundary is valid");
        Point { line, byte, next_row: true }
    } else {
        if byte > 0 {
            let previous = ccursor_previous_word(visible, cursor);
            return Point { byte: byte_at(visible, usize::from(previous.index)), next_row: true, ..point };
        }
        if point.line == 0 {
            return point;
        }
        let previous_range = doc.line_range(point.line - 1).expect("previous line exists");
        let (_, previous_truncated) = doc.preview_lines_from(point.line - 1)
            .expect("previous line exists").next().expect("previous line exists");
        if previous_truncated {
            return point;
        }
        let text = &doc[previous_range.start..range.start];
        let previous = ccursor_previous_word(text, egui::text::CCursor::new(text.chars().count()));
        Point { line: point.line - 1, byte: byte_at(text, usize::from(previous.index)).min(previous_range.len()), next_row: true }
    }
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

fn move_selection(
    ui: &egui::Ui, doc: &mut DocumentText, state: &mut PreviewSelection, fallback: Option<Point>,
    font: &FontId, width: f32, key: Key, modifiers: Modifiers, highlights: &PreviewHighlights<'_>,
) -> Option<(Point, Point)> {
    let (anchor, head) = match &state.selection {
        Some(Selection::Linear { anchor, head }) => (*anchor, *head),
        Some(Selection::Rectangular { head, .. }) => (head.point, head.point),
        Some(Selection::Carets { points, primary }) => {
            let point = points.get(*primary)?.point;
            (point, point)
        }
        None => { let point = fallback?; (point, point) }
    };
    let ctrl = modifiers.ctrl || (modifiers.command && !modifiers.mac_cmd);
    let word = matches!(key, Key::ArrowLeft | Key::ArrowRight) && (ctrl || modifiers.alt);
    let document = (matches!(key, Key::Home | Key::End) && ctrl)
        || (matches!(key, Key::ArrowUp | Key::ArrowDown) && modifiers.command);
    let collapse = !modifiers.shift && !word && !modifiers.mac_cmd && (anchor.line, anchor.byte) != (head.line, head.byte)
        && matches!(key, Key::ArrowLeft | Key::ArrowRight);
    let new_head = if collapse {
        if key == Key::ArrowLeft { anchor.min(head) } else { anchor.max(head) }
    } else if document {
        if matches!(key, Key::Home | Key::ArrowUp) {
            Point { line: 0, byte: 0, next_row: true }
        } else {
            let line = doc.line_count() - 1;
            Point { line, byte: doc.line_range(line).expect("last line exists").len(), next_row: false }
        }
    } else if word {
        word_move(doc, head, key == Key::ArrowRight)
    } else if modifiers.mac_cmd && matches!(key, Key::ArrowLeft | Key::ArrowRight) {
        visual_move(ui, doc, head, font, width, if key == Key::ArrowLeft { Key::Home } else { Key::End }, highlights)
    } else if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
        move_horizontal(doc, head, key == Key::ArrowRight)
    } else {
        visual_move(ui, doc, head, font, width, key, highlights)
    };
    state.selection = Some(Selection::Linear { anchor: if modifiers.shift { anchor } else { new_head }, head: new_head });
    Some((head, new_head))
}

fn key_movement(
    ui: &mut egui::Ui, doc: &mut DocumentText, state: &mut PreviewSelection,
    lines: &[DisplayedLine], clip: egui::Rect, font: &FontId, width: f32, highlights: &PreviewHighlights<'_>,
) -> Option<usize> {
    let mut action = None;
    ui.input_mut(|input| {
        for (index, event) in input.events.iter().enumerate() {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = event {
                if matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End)
                    && (modifiers.shift || state.has_cursor())
                {
                    action = Some((index, *key, *modifiers));
                    break;
                }
            }
        }
        if let Some((index, _, _)) = action { input.events.remove(index); }
    });
    let (_, key, modifiers) = action?;
    let fallback = Point { line: lines.first()?.line, byte: 0, next_row: true };
    let (head, new_head) = move_selection(ui, doc, state, Some(fallback), font, width, key, modifiers, highlights)?;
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
        Selection::Carets { .. } => String::new(),
    }
}

fn rect_clipboard_id() -> egui::Id {
    egui::Id::unique("rectangular_clipboard")
}

// The system clipboard only holds plain text, so the text of the last rectangular copy is remembered
// to recognise a later paste of that block.
fn copy_text(ui: &egui::Ui, text: String, rectangular: bool) {
    ui.ctx().data_mut(|data| data.insert_temp(rect_clipboard_id(), rectangular.then(|| text.clone())));
    ui.ctx().copy_text(text);
}

fn is_rect_clipboard(ui: &egui::Ui, text: &str) -> bool {
    ui.ctx().data(|data| data.get_temp::<Option<String>>(rect_clipboard_id())).flatten().as_deref() == Some(text)
}

// Inserts each line of a rectangular block at the caret column of successive lines, padding short lines
// with spaces and appending lines at the end of the document when it runs out.
fn paste_block(tab: &mut Tab, state: &mut PreviewSelection, before: Selection, head: Point, text: &str) -> Result<(), String> {
    let pieces = text.split('\n').collect::<Vec<_>>();
    let head_range = tab.text.line_range(head.line).expect("caret line exists");
    let start = head_range.start + head.byte;
    let column = tab.text[head_range.start..start].chars().count();
    let last_line = tab.text.line_count() - 1;
    let existing = pieces.len().min(last_line - head.line + 1);
    let end = tab.text.line_range(head.line + existing - 1).expect("target line exists").end;
    let mut inserted = String::new();
    let mut previous = start;
    let mut caret = start;
    for (index, piece) in pieces.iter().take(existing).enumerate() {
        let line = head.line + index;
        let range = tab.text.line_range(line).expect("target line exists");
        let (visible, truncated) = tab.text.preview_lines_from(line)
            .expect("target line exists").next().expect("target line exists");
        let visible_len = visible.len();
        let line_text = &tab.text[range.clone()];
        let (at, padding) = match line_text.char_indices().nth(column) {
            Some((byte, _)) => (range.start + byte, 0),
            None => (range.end, column - line_text.chars().count()),
        };
        if truncated && !piece.is_empty() && (padding > 0 || at - range.start >= visible_len) {
            return Err("Cannot edit beyond the visible long-line preview.".to_owned());
        }
        inserted.push_str(&tab.text[previous..at]);
        if !piece.is_empty() {
            inserted.extend(std::iter::repeat_n(' ', padding));
            inserted.push_str(piece);
        }
        caret = start + inserted.len();
        previous = at;
    }
    inserted.push_str(&tab.text[previous..end]);
    for piece in &pieces[existing..] {
        inserted.push('\n');
        if !piece.is_empty() {
            inserted.extend(std::iter::repeat_n(' ', column));
            inserted.push_str(piece);
        }
        caret = start + inserted.len();
    }
    let removed = tab.text[start..end].to_owned();
    let changed = inserted != removed;
    let mut record = EditRecord {
        start, start_line: head.line, removed, inserted, before,
        after: Selection::Carets { points: Vec::new(), primary: 0 },
    };
    if changed {
        apply_record(tab, state, &record, true).map_err(str::to_owned)?;
    }
    let (line, byte) = tab.text.line_at_byte(caret).expect("pasted caret is a valid boundary");
    let point = Point { line, byte, next_row: true };
    record.after = Selection::Linear { anchor: point, head: point };
    state.selection = Some(record.after.clone());
    state.scroll_to_cursor = true;
    if changed {
        state.undo.push(record);
        state.redo.clear();
    }
    Ok(())
}

fn ordered(anchor: Point, head: Point) -> (Point, Point) {
    if (anchor.line, anchor.byte) <= (head.line, head.byte) { (anchor, head) } else { (head, anchor) }
}

fn granular_bounds(doc: &mut DocumentText, point: Point, granularity: SelectionGranularity) -> (Point, Point) {
    let (text, _) = doc.preview_lines_from(point.line)
        .expect("selection line exists").next().expect("selection line exists");
    let (start, end) = match granularity {
        SelectionGranularity::Line => (0, text.len()),
        SelectionGranularity::Word => {
            use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
            let cursor = egui::text::CCursor::new(char_at(text, point.byte.min(text.len())));
            let start = ccursor_previous_word(text, cursor);
            let end = ccursor_next_word(text, cursor);
            (byte_at(text, usize::from(start.index)), byte_at(text, usize::from(end.index)))
        }
    };
    (Point { byte: start, next_row: true, ..point }, Point { byte: end, next_row: false, ..point })
}

fn offset(doc: &mut DocumentText, point: Point) -> usize {
    let line = doc.line_range(point.line).expect("selection line exists");
    line.start + point.byte.min(line.len())
}

struct ColumnTarget {
    range: std::ops::Range<usize>,
    padding: usize,
    line_start: usize,
    line_end: usize,
    visible_end: usize,
    truncated: bool,
}

fn column_targets(
    ui: &egui::Ui, tab: &mut Tab, selection: &Selection, font: &FontId, width: f32, hidden: bool, light: bool,
) -> Vec<ColumnTarget> {
    match selection {
        Selection::Carets { points, .. } => points.iter().map(|caret| {
            let range = tab.text.line_range(caret.point.line).expect("caret line exists");
            let (visible, truncated) = tab.text.preview_lines_from(caret.point.line)
                .expect("caret line exists").next().expect("caret line exists");
            let at = range.start + caret.point.byte;
            ColumnTarget {
                range: at..at, padding: caret.padding, line_start: range.start, line_end: range.end,
                visible_end: range.start + visible.len(), truncated,
            }
        }).collect(),
        Selection::Rectangular { anchor, head } => {
            let highlights = PreviewHighlights::new(
                &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, light,
            );
            let a = (anchor.point.line, endpoint_row(ui, &mut tab.text, *anchor, font, width, hidden, &highlights));
            let b = (head.point.line, endpoint_row(ui, &mut tab.text, *head, font, width, hidden, &highlights));
            let (first, last) = (a.min(b), a.max(b));
            let (left, right) = (anchor.x.min(head.x), anchor.x.max(head.x));
            let space = ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '));
            let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(font, '¶'));
            let total = tab.text.line_count();
            let mut targets = Vec::new();
            for line in first.0..=last.0 {
                let range = tab.text.line_range(line).expect("selection line exists");
                let (text, truncated) = tab.text.preview_lines_from(line)
                    .expect("selection line exists").next().expect("selection line exists");
                let galley = highlights.layout(ui, line, text, truncated, font, width);
                let mut start_char = 0;
                for (row_index, row) in galley.rows.iter().enumerate() {
                    if (line, row_index) >= first && (line, row_index) <= last {
                        let start = byte_at(text, start_char + usize::from(row.char_at(left - row.pos.x)));
                        let end = byte_at(text, start_char + usize::from(row.char_at(right - row.pos.x)));
                        let padding = ((left - row.pos.x - row.size.x).max(0.0) / space).round() as usize;
                        targets.push(ColumnTarget {
                            range: range.start + start..range.start + end, padding,
                            line_start: range.start, line_end: range.end,
                            visible_end: range.start + text.len(), truncated,
                        });
                    }
                    start_char += usize::from(row.char_count_excluding_newline());
                }
                let marker = hidden && !truncated && line + 1 < total && width.is_finite()
                    && crate::virtual_preview::newline_wraps(&galley, width, marker_width);
                if marker && (line, galley.rows.len()) >= first && (line, galley.rows.len()) <= last {
                    targets.push(ColumnTarget {
                        range: range.end..range.end, padding: (left / space).round() as usize,
                        line_start: range.start, line_end: range.end,
                        visible_end: range.end, truncated: false,
                    });
                }
            }
            targets
        }
        Selection::Linear { .. } => unreachable!(),
    }
}

fn apply_column_edit(
    ui: &egui::Ui, tab: &mut Tab, state: &mut PreviewSelection, selection: Selection, action: InputAction,
    font: &FontId, width: f32, hidden: bool, light: bool,
) -> Result<bool, String> {
    let selected = matches!(&selection, Selection::Rectangular { anchor, head } if anchor.x != head.x);
    let mut targets = column_targets(ui, tab, &selection, font, width, hidden, light);
    let primary = match &selection {
        Selection::Rectangular { anchor, head } if (head.point.line, head.point.byte) < (anchor.point.line, anchor.point.byte) => 0,
        Selection::Rectangular { .. } => targets.len().saturating_sub(1),
        Selection::Carets { primary, .. } => *primary,
        Selection::Linear { .. } => unreachable!(),
    };
    let cut = matches!(&action, InputAction::Cut);
    if cut && !selected {
        return Ok(false);
    }
    let (texts, backspace, delete, word) = match action {
        InputAction::Insert(text) => (vec![text; targets.len()], false, false, false),
        InputAction::Paste(text) => {
            let lines = text.split('\n').collect::<Vec<_>>();
            if lines.len() > 1 && lines.len() != targets.len() {
                return Err(format!("Rectangular paste has {} lines, but the selection has {} rows.", lines.len(), targets.len()));
            }
            let texts = if lines.len() == 1 { vec![lines[0].to_owned(); targets.len()] }
                else { lines.into_iter().map(str::to_owned).collect() };
            (texts, false, false, false)
        }
        InputAction::Backspace(word) => (vec![String::new(); targets.len()], true, false, word),
        InputAction::Delete(word) => (vec![String::new(); targets.len()], false, true, word),
        InputAction::Cut => (vec![String::new(); targets.len()], false, true, false),
        InputAction::DeleteSurrounding(..) => return Err("IME surrounding deletion is not supported with column carets.".to_owned()),
        _ => unreachable!(),
    };
    for (target, text) in targets.iter_mut().zip(&texts) {
        if !selected && target.range.is_empty() {
            if backspace && target.padding > 0 {
                target.padding = if word { 0 } else { target.padding - 1 };
            } else if backspace && target.range.start > target.line_start {
                if word {
                    let (line, byte) = tab.text.line_at_byte(target.range.start).expect("caret is valid");
                    let point = word_move(&mut tab.text, Point { line, byte, next_row: true }, false);
                    target.range.start = offset(&mut tab.text, point).max(target.line_start);
                } else {
                    let ch = tab.text[target.line_start..target.range.start].chars().next_back().expect("previous character exists");
                    target.range.start -= ch.len_utf8();
                }
            } else if delete && target.padding == 0 && target.range.end < target.line_end {
                if word {
                    let (line, byte) = tab.text.line_at_byte(target.range.end).expect("caret is valid");
                    let point = word_move(&mut tab.text, Point { line, byte, next_row: true }, true);
                    target.range.end = offset(&mut tab.text, point).min(target.line_end);
                } else {
                    let ch = tab.text[target.range.end..target.line_end].chars().next().expect("next character exists");
                    target.range.end += ch.len_utf8();
                }
            }
            if word && delete && target.truncated && target.padding == 0 && target.range.end >= target.visible_end {
                return Err("Cannot edit beyond the visible long-line preview.".to_owned());
            }
        }
        if target.truncated && (target.range.end > target.visible_end
            || (!text.is_empty() && target.range.start >= target.visible_end))
        {
            return Err("Cannot edit beyond the visible long-line preview.".to_owned());
        }
    }
    if targets.windows(2).any(|pair| pair[0].range.end > pair[1].range.start
        || (pair[0].range.start == pair[1].range.start && pair[0].range.is_empty() && pair[1].range.is_empty()))
    {
        return Err("Rectangular carets overlap; adjust the selection before editing.".to_owned());
    }
    if cut {
        let highlights = PreviewHighlights::new(
            &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, light,
        );
        copy_text(ui, copy_selection(ui, &mut tab.text, &selection, font, width, hidden, &highlights), true);
    }
    let Some(first) = targets.first() else { return Ok(false) };
    let start = first.range.start;
    let end = targets.last().expect("targets exist").range.end;
    let start_line = tab.text.line_at_byte(start).expect("target is a valid boundary").0;
    let mut inserted = String::new();
    let mut positions = Vec::with_capacity(targets.len());
    let mut previous = start;
    for (target, text) in targets.iter().zip(&texts) {
        inserted.push_str(&tab.text[previous..target.range.start]);
        if !text.is_empty() {
            inserted.extend(std::iter::repeat_n(' ', target.padding));
            inserted.push_str(text);
        }
        positions.push((start + inserted.len(), if text.is_empty() { target.padding } else { 0 }));
        previous = target.range.end;
    }
    inserted.push_str(&tab.text[previous..end]);
    let removed = tab.text[start..end].to_owned();
    let changed = inserted != removed;
    let mut record = EditRecord {
        start, start_line, removed, inserted, before: selection,
        after: Selection::Carets { points: Vec::new(), primary: 0 },
    };
    if changed {
        apply_record(tab, state, &record, true).map_err(str::to_owned)?;
    }
    let carets = positions.into_iter().map(|(byte, padding)| {
        let (line, byte) = tab.text.line_at_byte(byte).expect("edited caret is a valid boundary");
        ColumnCaret { point: Point { line, byte, next_row: true }, padding }
    }).collect();
    record.after = Selection::Carets { points: carets, primary };
    state.selection = Some(record.after.clone());
    state.scroll_to_cursor = true;
    if changed {
        state.undo.push(record);
        state.redo.clear();
    }
    ui.ctx().request_repaint();
    Ok(true)
}

fn apply_record(tab: &mut Tab, state: &mut PreviewSelection, record: &EditRecord, forward: bool) -> Result<(), &'static str> {
    let (removed, inserted, selection) = if forward {
        (&record.removed, &record.inserted, &record.after)
    } else {
        (&record.inserted, &record.removed, &record.before)
    };
    let end = record.start.checked_add(removed.len()).ok_or("Cannot apply edit history: invalid range.")?;
    if tab.text.get(record.start..end) != Some(removed.as_str()) {
        return Err("Cannot apply edit history because the document changed.");
    }
    if record.start == 0 && end == tab.text.len() {
        tab.text = inserted.clone().into();
        if tab.search_highlights.active {
            tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
        }
        tab.search_highlights.set_revision(tab.text.revision());
        if tab.filter.applied.as_ref() == Some(&tab.applied) {
            tab.filter = crate::search::FilterState { applied: Some(tab.applied.clone()), ..Default::default() };
            tab.filter.scan(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
        }
    } else {
        let old_revision = tab.text.revision();
        let search_was_current = tab.search_highlights.is_current(old_revision);
        let old_last = record.start_line + removed.bytes().filter(|byte| *byte == b'\n').count();
        let inserted_lines = inserted.bytes().filter(|byte| *byte == b'\n').count();
        tab.text.replace_range(record.start..end, inserted);
        tab.search_highlights.virtual_edit(
            &mut tab.text, old_revision, record.start..end, inserted, record.start_line, old_last,
            &tab.applied.0, tab.applied.1, tab.applied.2,
        );
        if tab.filter.applied.as_ref() == Some(&tab.applied) {
            if !tab.applied.0.is_empty() && (!search_was_current || tab.filter.needs_rescan) {
                tab.filter = crate::search::FilterState { applied: Some(tab.applied.clone()), ..Default::default() };
                tab.filter.scan(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
            } else {
                tab.filter.virtual_edit(&mut tab.text, record.start_line, old_last, inserted_lines, &tab.applied.0, tab.applied.1, tab.applied.2);
            }
        }
    }
    tab.highlight = None;
    tab.dirty = tab.text != tab.saved_text;
    state.selection = Some(selection.clone());
    state.revision = tab.text.revision();
    state.scroll_to_cursor = true;
    Ok(())
}

pub(crate) fn replace_document(tab: &mut Tab, text: String) -> Result<(), &'static str> {
    let mut state = std::mem::take(&mut tab.preview.selection);
    state.sync_revision(tab.text.revision());
    let default = Point { line: 0, byte: 0, next_row: true };
    let before = state.selection.clone().unwrap_or(Selection::Linear { anchor: default, head: default });
    let head = match &before {
        Selection::Linear { head, .. } => *head,
        Selection::Rectangular { head, .. } => head.point,
        Selection::Carets { points, primary } => points.get(*primary).map_or(default, |caret| caret.point),
    };
    let cursor = offset(&mut tab.text, head);
    let char_index = tab.text[..cursor].chars().count();
    let byte = byte_at(&text, char_index);
    let prefix = &text[..byte];
    let point = Point {
        line: prefix.bytes().filter(|byte| *byte == b'\n').count(),
        byte: byte - prefix.rfind('\n').map_or(0, |index| index + 1),
        next_row: true,
    };
    let record = EditRecord {
        start: 0, start_line: 0, removed: tab.text.to_string(), inserted: text,
        before, after: Selection::Linear { anchor: point, head: point },
    };
    let result = apply_record(tab, &mut state, &record, true);
    if result.is_ok() {
        state.undo.push(record);
        state.redo.clear();
    }
    tab.preview.selection = state;
    result
}

pub(crate) fn apply_edits(
    ui: &egui::Ui, tab: &mut Tab, actions: Vec<InputAction>, message: &mut Option<String>,
    font: &FontId, width: f32, hidden: bool, light: bool,
) -> Option<usize> {
    if actions.is_empty() || tab.tail || !tab.file_ready() {
        return None;
    }
    let mut state = std::mem::take(&mut tab.preview.selection);
    let mut follow_cursor = false;
    for action in actions {
        match action {
            InputAction::SelectAll => {
                let line = tab.text.line_count() - 1;
                let last = tab.text.line_range(line).expect("last line exists");
                state.selection = Some(Selection::Linear {
                    anchor: Point { line: 0, byte: 0, next_row: true },
                    head: Point { line, byte: last.len(), next_row: false },
                });
                state.scroll_to_cursor = false;
                follow_cursor = false;
                ui.ctx().request_repaint();
            }
            InputAction::Copy => {
                if let Some(selection) = &state.selection {
                    if state.has_selection() {
                        let highlights = PreviewHighlights::new(
                            &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, light,
                        );
                        let text = copy_selection(ui, &mut tab.text, selection, font, width, hidden, &highlights);
                        copy_text(ui, text, matches!(selection, Selection::Rectangular { .. }));
                    }
                }
            }
            InputAction::Move { key, modifiers } => {
                let highlights = PreviewHighlights::new(
                    &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, light,
                );
                if move_selection(ui, &mut tab.text, &mut state, None, font, width, key, modifiers, &highlights).is_some() {
                    state.scroll_to_cursor = true;
                    follow_cursor = true;
                    ui.ctx().request_repaint();
                }
            }
            InputAction::Undo | InputAction::Redo => {
                let redo = matches!(action, InputAction::Redo);
                let record = if redo { state.redo.pop() } else { state.undo.pop() };
                if let Some(record) = record {
                    if let Err(error) = apply_record(tab, &mut state, &record, redo) {
                        state.undo.clear();
                        state.redo.clear();
                        *message = Some(error.to_owned());
                        break;
                    }
                    if redo { state.undo.push(record); } else { state.redo.push(record); }
                    follow_cursor = true;
                }
            }
            InputAction::DeleteLine => {
                let Some(selection) = state.selection.clone() else { continue };
                let head = match &selection {
                    Selection::Linear { head, .. } => *head,
                    Selection::Rectangular { head, .. } => head.point,
                    Selection::Carets { points, primary } => points[*primary].point,
                };
                let range = tab.text.line_range(head.line).expect("caret line exists");
                let (start, end, after) = if head.line + 1 < tab.text.line_count() {
                    (range.start, range.end + 1, Point { line: head.line, byte: 0, next_row: true })
                } else if head.line > 0 {
                    let previous = tab.text.line_range(head.line - 1).expect("previous line exists");
                    (range.start - 1, range.end, Point { line: head.line - 1, byte: previous.len(), next_row: true })
                } else {
                    (range.start, range.end, Point { line: 0, byte: 0, next_row: true })
                };
                if start == end {
                    continue;
                }
                let record = EditRecord {
                    start,
                    start_line: after.line,
                    removed: tab.text[start..end].to_owned(),
                    inserted: String::new(),
                    before: selection,
                    after: Selection::Linear { anchor: after, head: after },
                };
                if let Err(error) = apply_record(tab, &mut state, &record, true) {
                    *message = Some(error.to_owned());
                    break;
                }
                state.undo.push(record);
                state.redo.clear();
                follow_cursor = true;
            }
            action => {
                let cut = matches!(&action, InputAction::Cut);
                let backspace_word = matches!(&action, InputAction::Backspace(true));
                let delete_word = matches!(&action, InputAction::Delete(true));
                let Some(selection) = state.selection.clone() else { continue };
                let Selection::Linear { anchor, head } = selection else {
                    match apply_column_edit(ui, tab, &mut state, selection, action, font, width, hidden, light) {
                        Ok(changed) => follow_cursor |= changed,
                        Err(error) => *message = Some(error),
                    }
                    continue;
                };
                let (mut first, mut last) = ordered(anchor, head);
                let selected = (first.line, first.byte) != (last.line, last.byte);
                if !selected {
                    if let InputAction::Paste(text) = &action {
                        if text.contains('\n') && is_rect_clipboard(ui, text) {
                            match paste_block(tab, &mut state, selection, head, text) {
                                Ok(()) => follow_cursor = true,
                                Err(error) => *message = Some(error),
                            }
                            continue;
                        }
                    }
                }
                if !selected && backspace_word && head.byte == 0 && head.line > 0
                    && tab.text.preview_lines_from(head.line - 1)
                        .expect("previous line exists").next().expect("previous line exists").1
                {
                    *message = Some("Cannot edit beyond the visible long-line preview.".to_owned());
                    continue;
                }
                if selected && matches!(&action, InputAction::DeleteSurrounding(..)) {
                    *message = Some("IME surrounding deletion with a selection is not supported.".to_owned());
                    continue;
                }
                if selected {
                    let final_line = tab.text.line_count() - 1;
                    let full = first.line == 0 && first.byte == 0 && last.line == final_line
                        && last.byte == tab.text.line_range(final_line).expect("last line exists").len();
                    if !full && [first, last].into_iter().any(|point| {
                        let (visible, truncated) = tab.text.preview_lines_from(point.line)
                            .expect("selection line exists").next().expect("selection line exists");
                        truncated && point.byte > visible.len()
                    }) {
                        *message = Some("Cannot edit a selection ending beyond the visible long-line preview.".to_owned());
                        continue;
                    }
                }
                let mut inserted = String::new();
                match action {
                    InputAction::Insert(text) | InputAction::Paste(text) => inserted = text,
                    InputAction::Cut if selected => {}
                    InputAction::Backspace(word) if !selected => {
                        first = if word { word_move(&mut tab.text, head, false) } else { move_horizontal(&mut tab.text, head, false) };
                    }
                    InputAction::Delete(word) if !selected => {
                        last = if word { word_move(&mut tab.text, head, true) } else { move_horizontal(&mut tab.text, head, true) };
                    }
                    InputAction::DeleteSurrounding(before, after) => {
                        first = head;
                        last = head;
                        for _ in 0..before {
                            let next = move_horizontal(&mut tab.text, first, false);
                            if next == first { break; }
                            first = next;
                        }
                        for _ in 0..after {
                            let next = move_horizontal(&mut tab.text, last, true);
                            if next == last { break; }
                            last = next;
                        }
                    }
                    InputAction::Backspace(_) | InputAction::Delete(_) => {}
                    InputAction::Cut => continue,
                    InputAction::Undo | InputAction::Redo | InputAction::Move { .. }
                    | InputAction::SelectAll | InputAction::Copy | InputAction::DeleteLine => unreachable!(),
                }
                if !selected {
                    if delete_word {
                        let (visible, truncated) = tab.text.preview_lines_from(last.line)
                            .expect("cursor line exists").next().expect("cursor line exists");
                        if truncated && last.byte >= visible.len() {
                            *message = Some("Cannot edit beyond the visible long-line preview.".to_owned());
                            continue;
                        }
                    }
                    let (visible, truncated) = tab.text.preview_lines_from(head.line)
                        .expect("cursor line exists").next().expect("cursor line exists");
                    if truncated && (head.byte > visible.len() || (head.byte == visible.len()
                        && (!inserted.is_empty() || (last.line, last.byte) > (head.line, head.byte))))
                    {
                        *message = Some("Cannot edit beyond the visible long-line preview.".to_owned());
                        continue;
                    }
                }
                let start = offset(&mut tab.text, first);
                let end = offset(&mut tab.text, last);
                if start == end && inserted.is_empty() { continue; }
                let removed = tab.text[start..end].to_owned();
                if cut {
                    copy_text(ui, removed.clone(), false);
                }
                let added_lines = inserted.bytes().filter(|byte| *byte == b'\n').count();
                let after = Point {
                    line: first.line + added_lines,
                    byte: if added_lines == 0 { first.byte + inserted.len() }
                        else { inserted.len() - inserted.rfind('\n').expect("inserted newline") - 1 },
                    next_row: true,
                };
                let record = EditRecord {
                    start, start_line: first.line, removed, inserted, before: selection,
                    after: Selection::Linear { anchor: after, head: after },
                };
                if let Err(error) = apply_record(tab, &mut state, &record, true) {
                    *message = Some(error.to_owned());
                    break;
                }
                state.undo.push(record);
                state.redo.clear();
                follow_cursor = true;
            }
        }
    }
    let line = if follow_cursor {
        ui.ctx().request_repaint();
        match &state.selection {
            Some(Selection::Linear { head, .. }) => Some(head.line),
            Some(Selection::Carets { points, primary }) => points.get(*primary).map(|caret| caret.point.line),
            _ => None,
        }
    } else {
        None
    };
    tab.preview.selection = state;
    line
}

fn scroll_to_caret(ui: &egui::Ui, mut rect: egui::Rect, clip: egui::Rect) {
    if !clip.contains_rect(rect) {
        if rect.left() < clip.left() {
            // The scroll area includes the fixed gutter, but the text clip does not.
            rect = rect.translate(egui::vec2(ui.clip_rect().left() - clip.left(), 0.0));
        }
        ui.scroll_to_rect(rect, None);
    }
}

pub(crate) fn show(
    ui: &mut egui::Ui, doc: &mut DocumentText, state: &mut PreviewSelection,
    lines: &[DisplayedLine], clip: egui::Rect, font: &FontId, width: f32,
    focus_id: egui::Id, focus: bool, hidden: bool, editable: bool, highlights: &PreviewHighlights<'_>,
) -> (Option<usize>, Vec<InputAction>, bool) {
    state.sync_revision(doc.revision());
    let response = ui.interact(clip, focus_id, egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Text);
    let (pressed, down, pos, modifiers) = ui.input(|input| (
        input.pointer.primary_pressed(), input.pointer.primary_down(), input.pointer.latest_pos(), input.modifiers,
    ));
    let mut drag_scroll = false;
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
                    Some(Selection::Carets { .. }) => {}
                    None => {}
                }
            }
            let x = if width.is_finite() { 0.0 }
                else if pos.x < clip.left() { (clip.left() - pos.x).min(60.0) }
                else if pos.x > clip.right() { -(pos.x - clip.right()).min(60.0) } else { 0.0 };
            let y = if pos.y < clip.top() { (clip.top() - pos.y).min(60.0) }
                else if pos.y > clip.bottom() { -(pos.y - clip.bottom()).min(60.0) } else { 0.0 };
            let delta = egui::vec2(x, y);
            if delta != egui::Vec2::ZERO {
                ui.scroll_with_delta(delta);
                ui.ctx().request_repaint();
                drag_scroll = true;
            }
        }
    }
    if !down {
        state.dragging = false;
        if !modifiers.alt && !modifiers.shift {
            let granularity = if response.triple_clicked() {
                Some(SelectionGranularity::Line)
            } else if response.double_clicked() {
                Some(SelectionGranularity::Word)
            } else {
                None
            };
            if let Some((granularity, point)) = granularity.zip(pos.and_then(|pos| hit(lines, pos))) {
                let (anchor, head) = granular_bounds(doc, point.point, granularity);
                state.selection = Some(Selection::Linear { anchor, head });
            }
        }
    }
    let focused = ui.memory(|memory| memory.has_focus(focus_id));
    if focused && editable {
        ui.memory_mut(|memory| memory.set_focus_lock_filter(focus_id, egui::EventFilter {
            tab: true, horizontal_arrows: true, vertical_arrows: true, ..Default::default()
        }));
        if state.selection.is_none() {
            if let Some(line) = lines.first() {
                let point = Point { line: line.line, byte: 0, next_row: true };
                state.selection = Some(Selection::Linear { anchor: point, head: point });
            }
        }
    } else {
        state.ime_preedit = None;
    }
    if focused && !editable && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::A)) {
        let line = doc.line_count() - 1;
        let last = doc.line_range(line).expect("last line exists");
        state.selection = Some(Selection::Linear {
            anchor: Point { line: 0, byte: 0, next_row: true },
            head: Point { line, byte: last.len(), next_row: false },
        });
    }
    let scroll_to = if focused && !editable { key_movement(ui, doc, state, lines, clip, font, width, highlights) } else { None };
    let copy = focused && !editable && state.has_selection() && ui.input_mut(|input| {
        let mut copy = false;
        input.events.retain(|event| {
            if matches!(event, egui::Event::Copy) { copy = true; false } else { true }
        });
        copy
    });
    if (copy || std::mem::take(&mut state.copy_requested)) && state.has_selection() {
        let selection = state.selection.as_ref().expect("selection exists");
        let text = copy_selection(ui, doc, selection, font, width, hidden, highlights);
        copy_text(ui, text, matches!(selection, Selection::Rectangular { .. }));
    }
    let mut actions = Vec::new();
    if let Some(action) = state.pending.take() {
        match action {
            EditAction::Copy => {
                if let Some(selection) = &state.selection {
                    if state.has_selection() {
                        let text = copy_selection(ui, doc, selection, font, width, hidden, highlights);
                        copy_text(ui, text, matches!(selection, Selection::Rectangular { .. }));
                    }
                }
            }
            EditAction::Paste if editable => ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            EditAction::Cut if editable => actions.push(InputAction::Cut),
            EditAction::Undo if editable => actions.push(InputAction::Undo),
            EditAction::Redo if editable => actions.push(InputAction::Redo),
            EditAction::DeleteLine if editable => actions.push(InputAction::DeleteLine),
            _ => {}
        }
    }
    if focused && editable {
        let composing = state.ime_preedit.is_some() || ui.input(|input| input.events.iter().any(|event| matches!(
            event, egui::Event::Ime(egui::ImeEvent::Preedit { .. } | egui::ImeEvent::Commit(_))
        )));
        ui.input_mut(|input| input.events.retain(|event| {
            match event {
                egui::Event::Text(text) if !composing && !text.is_empty() && text != "\n" && text != "\r" => {
                    actions.push(InputAction::Insert(text.clone()));
                }
                egui::Event::Text(_) if composing => {}
                egui::Event::Paste(text) if !text.is_empty() => {
                    actions.push(InputAction::Paste(text.replace("\r\n", "\n")));
                }
                egui::Event::Cut => actions.push(InputAction::Cut),
                egui::Event::Copy => actions.push(InputAction::Copy),
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    state.ime_preedit = (!text.is_empty()).then(|| text.clone());
                }
                egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    state.ime_preedit = None;
                    if !text.is_empty() && text != "\n" && text != "\r" {
                        actions.push(InputAction::Insert(text.clone()));
                    }
                }
                egui::Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars, after_chars }) => {
                    actions.push(InputAction::DeleteSurrounding(*before_chars, *after_chars));
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.command && *key == Key::Z => {
                    actions.push(if modifiers.shift { InputAction::Redo } else { InputAction::Undo });
                }
                egui::Event::Key { key: Key::Y, pressed: true, modifiers, .. } if modifiers.command => {
                    actions.push(InputAction::Redo);
                }
                egui::Event::Key { key: Key::A, pressed: true, modifiers, .. } if modifiers.command => {
                    actions.push(InputAction::SelectAll);
                }
                egui::Event::Key { key: Key::K, pressed: true, modifiers, .. }
                    if modifiers.command && !modifiers.alt && !modifiers.shift && !composing => {
                    actions.push(InputAction::DeleteLine);
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !composing && matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End) => {
                    actions.push(InputAction::Move { key: *key, modifiers: *modifiers });
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !composing && (modifiers.ctrl || modifiers.alt || (modifiers.command && !modifiers.mac_cmd))
                        && matches!(key, Key::Backspace | Key::Delete) => {
                    actions.push(if *key == Key::Backspace { InputAction::Backspace(true) } else { InputAction::Delete(true) });
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if !modifiers.command && !modifiers.alt && !composing => {
                    match key {
                        Key::Backspace => actions.push(InputAction::Backspace(false)),
                        Key::Delete => actions.push(InputAction::Delete(false)),
                        Key::Enter => actions.push(InputAction::Insert("\n".to_owned())),
                        Key::Tab if !modifiers.shift => actions.push(InputAction::Insert("\t".to_owned())),
                        _ => return true,
                    }
                }
                _ => return true,
            }
            false
        }));
    }

    if focused && (focus || (pressed && response.is_pointer_button_down_on()) || !actions.is_empty()) {
        state.last_interaction_time = ui.input(|input| input.time);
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
                    if left == right && focused && editable && ui.input(|input| input.focused) {
                        let rect = egui::Rect::from_min_max(
                            egui::pos2(line.pos.x + left, y),
                            egui::pos2(line.pos.x + left, y + row.rect().height()),
                        );
                        egui::text_selection::visuals::paint_text_cursor(
                            ui, &painter, rect, ui.input(|input| input.time) - state.last_interaction_time,
                        );
                    } else {
                        painter.rect_filled(egui::Rect::from_min_max(
                            egui::pos2(line.pos.x + left, y),
                            egui::pos2(line.pos.x + right.max(left + 1.0), y + row.rect().height()),
                        ), 0.0, fill);
                    }
                }
            }
            row_start += count;
        }
        if line.newline_wraps {
            if let Some((first, last, left, right)) = rect_bounds {
                if (line.line, line.galley.rows.len()) >= first && (line.line, line.galley.rows.len()) <= last {
                    let y = line.pos.y + line.galley.size().y;
                    let bottom = y + line.galley.rows[0].rect().height();
                    if left == right && focused && editable && ui.input(|input| input.focused) {
                        egui::text_selection::visuals::paint_text_cursor(
                            ui, &painter, egui::Rect::from_min_max(
                                egui::pos2(line.pos.x + left, y), egui::pos2(line.pos.x + left, bottom),
                            ), ui.input(|input| input.time) - state.last_interaction_time,
                        );
                    } else {
                        painter.rect_filled(egui::Rect::from_min_max(
                            egui::pos2(line.pos.x + left, y),
                            egui::pos2(line.pos.x + right.max(left + 1.0), bottom),
                        ), 0.0, fill);
                    }
                }
            }
        }
        if focused {
            if let Some(Selection::Linear { head, .. }) = &state.selection {
                if head.line == line.line && head.byte <= line.text_len {
                    let rect = line.galley.pos_from_cursor(cursor(*head, text)).translate(line.pos.to_vec2());
                    if ui.input(|input| input.focused) {
                        egui::text_selection::visuals::paint_text_cursor(
                            ui, &painter, rect, ui.input(|input| input.time) - state.last_interaction_time,
                        );
                    }
                    if editable {
                        let transform = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
                        ui.output_mut(|output| output.ime = Some(egui::output::IMEOutput {
                            purpose: egui::IMEPurpose::Normal, rect: transform * clip,
                            cursor_rect: transform * rect, should_interrupt_composition: false,
                        }));
                        if state.scroll_to_cursor {
                            scroll_to_caret(ui, rect, clip);
                            state.scroll_to_cursor = false;
                        }
                    }
                }
            }
            if let Some(Selection::Carets { points, primary }) = &state.selection {
                let first = points.partition_point(|caret| caret.point.line < line.line);
                let last = points.partition_point(|caret| caret.point.line <= line.line);
                let space = ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '));
                for (index, caret) in points[first..last].iter().enumerate() {
                    if caret.point.byte > line.text_len { continue; }
                    let rect = line.galley.pos_from_cursor(cursor(caret.point, text))
                        .translate(line.pos.to_vec2() + egui::vec2(space * caret.padding as f32, 0.0));
                    if editable && ui.input(|input| input.focused) {
                        egui::text_selection::visuals::paint_text_cursor(
                            ui, &painter, rect, ui.input(|input| input.time) - state.last_interaction_time,
                        );
                    }
                    if editable && first + index == *primary {
                        let transform = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
                        ui.output_mut(|output| output.ime = Some(egui::output::IMEOutput {
                            purpose: egui::IMEPurpose::Normal, rect: transform * clip,
                            cursor_rect: transform * rect, should_interrupt_composition: false,
                        }));
                        if state.scroll_to_cursor {
                            scroll_to_caret(ui, rect, clip);
                            state.scroll_to_cursor = false;
                        }
                    }
                }
            }
            if editable {
                if let Some(Selection::Rectangular { head, .. }) = &state.selection {
                    if head.point.line == line.line && head.point.byte <= line.text_len {
                        let rect = line.galley.pos_from_cursor(cursor(head.point, text))
                            .translate(line.pos.to_vec2());
                        let transform = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
                        ui.output_mut(|output| output.ime = Some(egui::output::IMEOutput {
                            purpose: egui::IMEPurpose::Normal, rect: transform * clip,
                            cursor_rect: transform * rect, should_interrupt_composition: false,
                        }));
                    }
                }
            }
        }
    }
    (scroll_to, actions, drag_scroll)
}

pub(crate) fn paint_ime(ui: &egui::Ui, state: &PreviewSelection, lines: &[DisplayedLine], clip: egui::Rect, font: &FontId) {
    let Some(preedit) = &state.ime_preedit else { return };
    let painter = ui.painter().with_clip_rect(clip);
    let galley = ui.fonts_mut(|fonts| fonts.layout_no_wrap(preedit.clone(), font.clone(), ui.visuals().text_color()));
    let space = ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '));
    for line in lines {
        let points: Vec<_> = match &state.selection {
            Some(Selection::Linear { head, .. }) if head.line == line.line => vec![(*head, 0)],
            Some(Selection::Rectangular { head, .. }) if head.point.line == line.line => vec![(head.point, 0)],
            Some(Selection::Carets { points, .. }) => {
                let first = points.partition_point(|caret| caret.point.line < line.line);
                let last = points.partition_point(|caret| caret.point.line <= line.line);
                points[first..last].iter().map(|caret| (caret.point, caret.padding)).collect()
            }
            _ => Vec::new(),
        };
        for (point, padding) in points {
            if point.byte > line.text_len { continue; }
            let text = &line.galley.job.text[..line.text_len];
            let rect = line.galley.pos_from_cursor(cursor(point, text))
                .translate(line.pos.to_vec2() + egui::vec2(space * padding as f32, 0.0));
            painter.rect_filled(egui::Rect::from_min_size(rect.left_top(), galley.size()), 0.0, ui.visuals().extreme_bg_color);
            painter.galley(rect.left_top(), galley.clone(), ui.visuals().text_color());
        }
    }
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
