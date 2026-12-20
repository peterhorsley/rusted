use crate::app::App;
use crate::document::MAX_PREVIEW_LINE_BYTES;
use crate::preview_selection::{self, DisplayedLine};
use crate::search::PreviewHighlights;
use eframe::egui::{self, Color32, FontId, Key, Modifiers};

pub(crate) fn newline_wraps(galley: &egui::Galley, width: f32, marker_width: f32) -> bool {
    galley.rows.last().is_some_and(|row| row.rect().right() + marker_width > width)
}

pub(crate) fn paint_hidden_markers(ui: &egui::Ui, lines: &[DisplayedLine], clip: egui::Rect, font: &FontId) {
    // Keep the galley's original UTF-8 text for selection and copying.
    let painter = ui.painter().with_clip_rect(clip);
    let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(font, '¶'));
    for line in lines {
        let first = line.galley.rows.partition_point(|row| line.pos.y + row.rect().bottom() < clip.top());
        for row in &line.galley.rows[first..] {
            let rect = row.rect().translate(line.pos.to_vec2());
            if rect.top() > clip.bottom() { break; }
            for glyph in &row.glyphs {
                if glyph.chr != ' ' && glyph.chr != '\t' { continue; }
                let x = line.pos.x + row.pos.x + glyph.pos.x;
                if x + glyph.advance_width < clip.left() || x > clip.right() { continue; }
                if glyph.chr == ' ' {
                    painter.circle_filled(
                        egui::pos2(x + glyph.advance_width / 2.0, rect.center().y),
                        (font.size * 0.06).max(0.7),
                        Color32::from_gray(140),
                    );
                } else {
                    crate::editor::paint_tab_marker(&painter, x, rect.center().y, glyph.advance_width);
                }
            }
        }
        if line.terminated {
            let last = line.galley.rows.last().expect("galley has a row");
            let pos = if line.newline_wraps {
                egui::pos2(line.pos.x, line.pos.y + line.galley.size().y)
            } else {
                egui::pos2(line.pos.x + last.rect().right(), line.pos.y + last.rect().top())
            };
            if pos.y <= clip.bottom() && pos.y + last.rect().height() >= clip.top()
                && pos.x <= clip.right() && pos.x + marker_width >= clip.left()
            {
                painter.text(pos, egui::Align2::LEFT_TOP, "¶", font.clone(), Color32::from_gray(90));
            }
        }
    }
}

impl App {
    pub(crate) fn editor_ui(&mut self, ui: &mut egui::Ui) {
        let opacity = self.view_opacity();
        let surround = crate::background::begin_view(ui, opacity);
        if self.tabs[self.active].text.has_truncated_preview_lines() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("Warning: lines over {} KiB are truncated in the preview and wrapped Find results; the full text is retained.", MAX_PREVIEW_LINE_BYTES / 1024),
            );
        }
        self.background.paint(ui, opacity, surround, egui::vec2(8.0, 8.0));
        if self.tabs[self.active].word_wrap {
            self.wrapped_preview_ui(ui);
            return;
        }

        let tab = &mut self.tabs[self.active];
        let focus_id = egui::Id::unique(("virtual_preview", tab.id));
        crate::editor::stop_tail_on_editor_scroll(ui, tab, focus_id);
        let total = tab.text.line_count();
        let font = FontId::monospace(self.font_size);
        let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let char_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
        let marker_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '¶'));
        let gutter_width = char_width * (total.to_string().len().max(3) as f32 + 1.0);
        let area_height = ui.available_height();
        let bottom_padding = if tab.tail { 0.0 } else { row_height * crate::editor::BOTTOM_PADDING_ROWS };
        let content_height = total as f32 * row_height + bottom_padding;
        let bottom = (content_height - area_height).max(0.0);
        let focused = ui.memory(|memory| memory.has_focus(focus_id));
        let mut delta = 0.0;
        let mut target_offset = None;
        if tab.preview.was_wrapped {
            target_offset = Some(tab.preview.anchor.min(total - 1) as f32 * row_height);
        }
        tab.preview.was_wrapped = false;
        if focused {
            ui.input_mut(|input| {
                let selecting = input.events.iter().any(|event| matches!(
                    event, egui::Event::Key { pressed: true, modifiers, key: Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End, .. } if modifiers.shift
                ));
                if !tab.preview.selection.has_cursor() && !selecting {
                    if input.consume_key(Modifiers::NONE, Key::ArrowUp) { delta += row_height; }
                    if input.consume_key(Modifiers::NONE, Key::ArrowDown) { delta -= row_height; }
                    if input.consume_key(Modifiers::COMMAND, Key::Home) { target_offset = Some(0.0); }
                    if input.consume_key(Modifiers::COMMAND, Key::End) {
                        target_offset = Some(bottom);
                    }
                }
                if input.consume_key(Modifiers::NONE, Key::PageUp) { delta += area_height; }
                if input.consume_key(Modifiers::NONE, Key::PageDown) { delta -= area_height; }
            });
        }
        let scroll_end = std::mem::take(&mut tab.scroll_to_end);
        if std::mem::take(&mut tab.scroll_to_highlight) {
            if let Some(line) = tab.highlight {
                target_offset = Some((line as f32 * row_height - area_height / 2.0).clamp(0.0, bottom));
            }
        }
        if let Some(line) = tab.scroll_to_goto.take() {
            target_offset = Some((line as f32 * row_height - area_height / 2.0).clamp(0.0, bottom));
        }
        let mut scroll = egui::ScrollArea::both()
            .id_salt(("virtual_scroll", tab.id))
            .content_margin(0)
            .auto_shrink([false, false])
            .stick_to_bottom(tab.tail && target_offset.is_none())
            .animated(false);
        if let Some(offset) = target_offset {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        #[cfg(windows)]
        if let Some(offset) = tab.preview.restore_offset.take() {
            tab.preview.restore_anchor = false;
            scroll = scroll.scroll_offset(offset);
        }
        let focus = std::mem::take(&mut self.focus_editor);
        let width_id = egui::Id::unique(("virtual_width", tab.id));
        let color = if self.light_theme { Color32::from_gray(50) } else { Color32::from_gray(212) };
        let hidden = tab.hidden_chars;
        let editable = !tab.tail && tab.file_ready();
        let highlights = PreviewHighlights::new(
            &tab.search_highlights, tab.text.revision(), tab.highlight, tab.highlight_color, self.light_theme,
        ).with_text_color(tab.load_status_color(self.light_theme));
        let mut first_visible = 0;
        let mut last_visible = 0;
        let mut actions = Vec::new();
        let scroll_output = scroll.show_viewport(ui, |ui, viewport| {
            let first = ((viewport.min.y / row_height).floor() as usize).min(total - 1);
            let visible_end = (viewport.max.y / row_height).ceil() as usize + 1;
            let end = visible_end.min(total);
            first_visible = first;
            last_visible = visible_end;
            let mut max_width = ui.ctx().data_mut(|data| data.get_temp::<f32>(width_id).unwrap_or(0.0));
            let mut rows = Vec::new();
            if let Some(lines) = tab.text.preview_lines_from(first) {
                for (line, (text, truncated)) in lines.take(end.saturating_sub(first)).enumerate() {
                    let galley = highlights.layout(ui, first + line, text, truncated, &font, f32::INFINITY);
                    let terminated = !truncated && first + line + 1 < total;
                    max_width = max_width.max(galley.size().x + if hidden && terminated { marker_width } else { 0.0 });
                    rows.push((first + line, galley, text.len(), terminated));
                }
            }
            ui.ctx().data_mut(|data| data.insert_temp(width_id, max_width));
            ui.set_min_size(egui::vec2(
                (gutter_width + max_width).max(ui.available_width()),
                content_height,
            ));
            let origin = ui.min_rect().min;
            let clip = ui.clip_rect();
            let text_clip = egui::Rect::from_min_max(
                egui::pos2((clip.left() + gutter_width).min(clip.right()), clip.top()), clip.max,
            );
            let rows = rows.into_iter().map(|(line, galley, text_len, terminated)| DisplayedLine {
                line, pos: egui::pos2(origin.x + gutter_width, origin.y + line as f32 * row_height),
                galley, text_len, terminated, newline_wraps: false,
            }).collect::<Vec<_>>();
            highlights.paint_background(ui, &rows, text_clip);
            let (scroll_to, input, drag_scroll) = preview_selection::show(ui, &mut tab.text, &mut tab.preview.selection, &rows, text_clip, &font, f32::INFINITY, focus_id, focus, hidden, editable, &highlights);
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
            for line in first..end {
                let y = origin.y + line as f32 * row_height;
                let target = tab.goto_line == Some(line);
                if target {
                    painter.rect_filled(
                        egui::Rect::from_min_size(egui::pos2(gutter.left(), y), egui::vec2(gutter.width(), row_height)),
                        0.0, Color32::from_gray(70),
                    );
                }
                painter.text(
                    egui::pos2(gutter.right() - char_width, y),
                    egui::Align2::RIGHT_TOP,
                    (line + 1).to_string(),
                    font.clone(),
                    if target { Color32::WHITE } else { Color32::from_gray(110) },
                );
            }
            if scroll_end && !drag_scroll {
                let bottom = origin.y + content_height;
                // Apply the jump after layout so egui uses the new content bounds.
                ui.scroll_with_delta(egui::vec2(viewport.min.x, clip.bottom() - bottom - ui.spacing().item_spacing.y));
            } else if delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, delta));
            }
        });
        crate::editor::stop_tail_on_scrollbar(ui, tab, scroll_output.id);
        #[cfg(windows)]
        { tab.preview.scroll_offset = scroll_output.state.clamped_offset(); }
        tab.preview.anchor = first_visible;
        let mut message = tab.message.take();
        if let Some(line) = preview_selection::apply_edits(ui, tab, actions, &mut message, &font, f32::INFINITY, hidden, self.light_theme) {
            if line < first_visible || line >= last_visible {
                tab.scroll_to_goto = Some(line);
            }
        }
        tab.message = message;
    }
}
