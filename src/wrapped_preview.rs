use crate::app::App;
use crate::document::DocumentText;
use crate::preview_selection::PreviewSelection;
use crate::preview_selection::{self, DisplayedLine};
use crate::search::PreviewHighlights;
use crate::sparse_heights::SparseHeights;
use crate::virtual_preview::{newline_wraps, paint_hidden_markers};
use eframe::egui::{self, Color32, FontId, Key, Modifiers};

#[derive(Default)]
pub(crate) struct VirtualPreviewState {
    pub(crate) anchor: usize,
    anchor_row: usize,
    anchor_fraction: f32,
    pub(crate) was_wrapped: bool,
    wrap: Option<WrapIndex>,
    pub(crate) selection: PreviewSelection,
    #[cfg(windows)]
    pub(crate) scroll_offset: egui::Vec2,
    #[cfg(windows)]
    pub(crate) restore_offset: Option<egui::Vec2>,
    #[cfg(windows)]
    pub(crate) restore_anchor: bool,
}

#[cfg(windows)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ViewSnapshot {
    pub(crate) anchor: usize,
    pub(crate) anchor_row: usize,
    pub(crate) anchor_fraction: f32,
    pub(crate) scroll_x: f32,
    pub(crate) scroll_y: f32,
}

#[cfg(windows)]
impl VirtualPreviewState {
    pub(crate) fn snapshot(&self) -> ViewSnapshot {
        ViewSnapshot {
            anchor: self.anchor,
            anchor_row: self.anchor_row,
            anchor_fraction: self.anchor_fraction,
            scroll_x: self.scroll_offset.x,
            scroll_y: self.scroll_offset.y,
        }
    }

    pub(crate) fn restore_snapshot(&mut self, snapshot: ViewSnapshot) {
        self.anchor = snapshot.anchor;
        self.anchor_row = snapshot.anchor_row;
        self.anchor_fraction = snapshot.anchor_fraction;
        self.scroll_offset = egui::vec2(snapshot.scroll_x, snapshot.scroll_y);
        self.restore_offset = Some(self.scroll_offset);
        self.restore_anchor = true;
    }
}

#[derive(PartialEq)]
struct WrapKey {
    revision: u64,
    lines: usize,
    width: f32,
    font: FontId,
    pixels_per_point: f32,
    hidden: bool,
}

struct WrapIndex {
    key: WrapKey,
    heights: SparseHeights,
}

impl WrapIndex {
    fn new(key: WrapKey) -> Self {
        let heights = SparseHeights::new(key.lines, 1.0);
        Self { key, heights }
    }

    fn set_rows(&mut self, line: usize, rows: usize) {
        self.heights.set(line, rows.max(1) as f64);
    }

    fn prefix(&self, lines: usize) -> usize {
        self.heights.prefix(lines) as usize
    }

    fn line_at(&self, row: usize) -> usize {
        self.heights.index_at(row as f64).expect("document has at least one line")
    }
}

fn measure_last_page(
    ui: &mut egui::Ui, text: &mut DocumentText, index: &mut WrapIndex,
    font: &FontId, width: f32, marker_width: f32, highlights: &PreviewHighlights<'_>, rows_needed: usize,
) {
    let mut measured_rows = 0;
    for line in (0..index.key.lines).rev() {
        let (text, truncated) = text.preview_lines_from(line).expect("indexed line").next().expect("indexed line");
        let galley = highlights.layout(ui, line, text, truncated, font, width);
        let terminated = !truncated && line + 1 < index.key.lines;
        let extra = index.key.hidden && terminated && newline_wraps(&galley, width, marker_width);
        let rows = galley.rows.len() + usize::from(extra);
        index.set_rows(line, rows);
        measured_rows += rows;
        if measured_rows >= rows_needed {
            break;
        }
    }
}

impl App {
    pub(crate) fn wrapped_preview_ui(&mut self, ui: &mut egui::Ui) {
        let opacity = self.view_opacity();
        let tab = &mut self.tabs[self.active];
        let focus_id = egui::Id::unique(("virtual_preview", tab.id));
        crate::editor::stop_tail_on_editor_scroll(ui, tab, focus_id);
        let total = tab.text.line_count();
        let font = FontId::monospace(self.font_size);
        // Galleys round row heights to device pixels; the raw font metric does not.
        let row_height = ui.fonts_mut(|fonts| fonts.layout_no_wrap(" ".to_owned(), font.clone(), Color32::TRANSPARENT).size().y);
        let char_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '¶'));
        let gutter_width = char_width * (total.to_string().len().max(3) as f32 + 1.0);
        let area_height = ui.available_height();
        let bottom_padding = if tab.tail { 0.0 } else { row_height * crate::editor::BOTTOM_PADDING_ROWS };
        let width = (ui.available_width() - gutter_width - ui.spacing().scroll.allocated_width()).max(1.0);
        let color = if self.light_theme { Color32::from_gray(50) } else { Color32::from_gray(212) };
        let hidden = tab.hidden_chars;
        let editable = !tab.tail && tab.file_ready();
        let highlights = PreviewHighlights::new(
            &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, self.light_theme,
        ).with_text_color(tab.load_status_color(self.light_theme));
        let key = WrapKey {
            revision: tab.text.revision(), lines: total, width, font: font.clone(),
            pixels_per_point: ui.ctx().pixels_per_point(), hidden,
        };
        let preserve_row = tab.preview.was_wrapped && tab.preview.wrap.as_ref().is_some_and(|index| {
            (index.key.hidden != hidden || index.key.revision != key.revision)
                && index.key.width == key.width && index.key.font == key.font
                && index.key.pixels_per_point == key.pixels_per_point
        });
        #[cfg(windows)]
        let preserve_row = preserve_row || std::mem::take(&mut tab.preview.restore_anchor);
        #[cfg(windows)]
        { tab.preview.restore_offset = None; }
        let changed = !tab.preview.was_wrapped || tab.preview.wrap.as_ref().is_none_or(|index| index.key != key);
        if changed {
            tab.preview.wrap = Some(WrapIndex::new(key));
        }

        tab.preview.was_wrapped = true;
        let index = tab.preview.wrap.as_mut().expect("wrap index was initialized");
        let anchor = tab.preview.anchor.min(total - 1);
        let anchor_row = if preserve_row {
            let (text, truncated) = tab.text.preview_lines_from(anchor).expect("anchor line").next().expect("anchor line");
            let galley = highlights.layout(ui, anchor, text, truncated, &font, width);
            let extra = hidden && !truncated && anchor + 1 < total && newline_wraps(&galley, width, marker_width);
            let rows = galley.rows.len() + usize::from(extra);
            index.set_rows(anchor, rows);
            tab.preview.anchor_row.min(rows - 1)
        } else {
            0
        };
        let mut target_offset = if changed {
            Some((index.prefix(anchor) + anchor_row) as f32 * row_height
                + if preserve_row { tab.preview.anchor_fraction } else { 0.0 })
        } else {
            None
        };
        let focused = ui.memory(|memory| memory.has_focus(focus_id));
        let mut delta = 0.0;
        let mut end = std::mem::take(&mut tab.scroll_to_end);
        if focused {
            ui.input_mut(|input| {
                let selecting = input.events.iter().any(|event| matches!(
                    event, egui::Event::Key { pressed: true, modifiers, key: Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End, .. } if modifiers.shift
                ));
                if !tab.preview.selection.has_cursor() && !selecting {
                    if input.consume_key(Modifiers::NONE, Key::ArrowUp) { delta += row_height; }
                    if input.consume_key(Modifiers::NONE, Key::ArrowDown) { delta -= row_height; }
                    if input.consume_key(Modifiers::COMMAND, Key::Home) { target_offset = Some(0.0); }
                    if input.consume_key(Modifiers::COMMAND, Key::End) { end = true; }
                }
                if input.consume_key(Modifiers::NONE, Key::PageUp) { delta += area_height; }
                if input.consume_key(Modifiers::NONE, Key::PageDown) { delta -= area_height; }
            });
        }
        let mut jump = None;
        if std::mem::take(&mut tab.scroll_to_highlight) {
            jump = tab.highlight;
        }
        if let Some(line) = tab.scroll_to_goto.take() {
            jump = Some(line);
        }
        let page_rows = (area_height / row_height).ceil() as usize + 1;
        if end || jump.is_some_and(|line| line >= total.saturating_sub(page_rows)) {
            measure_last_page(ui, &mut tab.text, index, &font, width, marker_width, &highlights, page_rows);
        }
        if end {
            target_offset = None;
        }
        if let Some(line) = jump {
            let bottom = (index.prefix(total) as f32 * row_height + bottom_padding - area_height).max(0.0);
            target_offset = Some((index.prefix(line.min(total - 1)) as f32 * row_height).min(bottom));
        }
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("wrapped_virtual_scroll", tab.id))
            .content_margin(0)
            .auto_shrink([false, false])
            .stick_to_bottom(tab.tail && target_offset.is_none())
            .animated(false);
        if let Some(offset) = target_offset {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let focus = std::mem::take(&mut self.focus_editor);
        let mut first_visible = 0;
        let mut first_visible_row = 0;
        let mut first_visible_fraction = 0.0;
        let mut last_visible = 0;
        let mut actions = Vec::new();
        let rubber_band = ui.spacing().scroll.kinetic.rubber_band;
        if target_offset.is_some() {
            // egui's previous content bounds may be stale after remeasuring wrapped lines.
            ui.style_mut().spacing.scroll.kinetic.rubber_band = false;
        }
        let scroll_output = scroll.show_viewport(ui, |ui, viewport| {
            let row = (viewport.min.y / row_height).max(0.0).floor() as usize;
            let first = index.line_at(row);
            first_visible = first;
            first_visible_row = row.saturating_sub(index.prefix(first));
            first_visible_fraction = viewport.min.y - row as f32 * row_height;
            let mut rows = Vec::new();
            if let Some(lines) = tab.text.preview_lines_from(first) {
                for (offset, (text, truncated)) in lines.enumerate() {
                    let line = first + offset;
                    let y = index.prefix(line) as f32 * row_height;
                    if y > viewport.max.y + row_height {
                        break;
                    }
                    let galley = highlights.layout(ui, line, text, truncated, &font, width);
                    let terminated = !truncated && line + 1 < total;
                    let extra = hidden && terminated && newline_wraps(&galley, width, marker_width);
                    index.set_rows(line, galley.rows.len() + usize::from(extra));
                    rows.push((line, y, galley, text.len(), terminated, extra));
                    last_visible = line + 1;
                }
            }
            if last_visible == total && (index.prefix(total) + 1) as f32 * row_height <= viewport.max.y {
                last_visible += 1;
            }
            ui.set_min_size(egui::vec2(ui.available_width(), index.prefix(total) as f32 * row_height + bottom_padding));
            let origin = ui.min_rect().min;
            let clip = ui.clip_rect();
            let text_clip = egui::Rect::from_min_max(
                egui::pos2((clip.left() + gutter_width).min(clip.right()), clip.top()), clip.max,
            );
            let rows = rows.into_iter().map(|(line, y, galley, text_len, terminated, newline_wraps)| DisplayedLine {
                line, pos: egui::pos2(origin.x + gutter_width, origin.y + y), galley, text_len, terminated, newline_wraps,
            }).collect::<Vec<_>>();
            highlights.paint_background(ui, &rows, text_clip);
            let (scroll_to, input, drag_scroll) = preview_selection::show(ui, &mut tab.text, &mut tab.preview.selection, &rows, text_clip, &font, width, focus_id, focus, hidden, editable, &highlights);
            actions = input;
            if drag_scroll && tab.tail {
                tab.tail = false;
                tab.scroll_to_end = false;
            }
            if let Some(line) = scroll_to {
                tab.scroll_to_goto = Some(line);
                ui.ctx().request_repaint();
            }
            let painter = ui.painter();
            let text_painter = painter.with_clip_rect(text_clip);
            for row in &rows {
                text_painter.galley(row.pos, row.galley.clone(), color);
            }
            if hidden {
                paint_hidden_markers(ui, &rows, text_clip, &font);
            }
            preview_selection::paint_ime(ui, &tab.preview.selection, &rows, text_clip, &font);
            let gutter = egui::Rect::from_min_max(
                clip.min, egui::pos2((clip.left() + gutter_width).min(clip.right()), clip.bottom()),
            );
            if opacity == 255 {
                painter.rect_filled(gutter, 0.0, ui.visuals().extreme_bg_color);
            }
            for row in rows {
                let target = tab.goto_line == Some(row.line);
                if target {
                    painter.rect_filled(
                        egui::Rect::from_min_size(egui::pos2(gutter.left(), row.pos.y), egui::vec2(gutter.width(), row_height)),
                        0.0, Color32::from_gray(70),
                    );
                }
                painter.text(
                    egui::pos2(gutter.right() - char_width, row.pos.y),
                    egui::Align2::RIGHT_TOP, (row.line + 1).to_string(), font.clone(),
                    if target { Color32::WHITE } else { Color32::from_gray(110) },
                );
            }
            if end && jump.is_none() && !drag_scroll {
                let bottom = origin.y + index.prefix(total) as f32 * row_height + bottom_padding;
                // Apply the jump after layout so egui uses the new content bounds.
                ui.scroll_with_delta(egui::vec2(0.0, clip.bottom() - bottom - ui.spacing().item_spacing.y));
            } else if delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, delta));
            }
        });
        ui.style_mut().spacing.scroll.kinetic.rubber_band = rubber_band;
        crate::editor::stop_tail_on_scrollbar(ui, tab, scroll_output.id);
        #[cfg(windows)]
        { tab.preview.scroll_offset = scroll_output.state.clamped_offset(); }
        tab.preview.anchor = first_visible;
        tab.preview.anchor_row = first_visible_row;
        tab.preview.anchor_fraction = first_visible_fraction;
        let mut message = tab.message.take();
        if let Some(line) = preview_selection::apply_edits(ui, tab, actions, &mut message, &font, width, hidden, self.light_theme) {
            if line < first_visible || line >= last_visible {
                tab.scroll_to_goto = Some(line);
            }
        }
        tab.message = message;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_wrap_index_maps_rows_after_height_changes() {
        let mut index = WrapIndex::new(WrapKey {
            revision: 1, lines: 257, width: 100.0,
            font: FontId::monospace(14.0), pixels_per_point: 1.0, hidden: false,
        });
        let mut heights = vec![1; 257];
        for (line, height) in [(0, 4), (12, 8), (255, 3), (12, 2), (256, 6)] {
            heights[line] = height;
            index.set_rows(line, height);
            let mut row = 0;
            for (line, height) in heights.iter().copied().enumerate() {
                assert_eq!(index.prefix(line), row);
                for current in row..row + height {
                    assert_eq!(index.line_at(current), line);
                }
                row += height;
            }
            assert_eq!(index.prefix(heights.len()), row);
        }
    }
}
