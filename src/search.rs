use eframe::egui::{self, Color32, FontId};
use crate::virtual_filter::PreviewFilterWrapCache;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum HighlightColor {
    DarkGray,
    DarkRed,
    #[default]
    DarkGreen,
    DarkBlue,
    DarkPurple,
}

impl HighlightColor {
    pub(crate) const ALL: [Self; 5] = [Self::DarkGray, Self::DarkRed, Self::DarkGreen, Self::DarkBlue, Self::DarkPurple];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::DarkGray => "Dark Gray",
            Self::DarkRed => "Dark Red",
            Self::DarkGreen => "Dark Green",
            Self::DarkBlue => "Dark Blue",
            Self::DarkPurple => "Dark Purple",
        }
    }

    pub(crate) fn label(self, light: bool) -> &'static str {
        match (self, light) {
            (Self::DarkGray, true) => "White",
            (Self::DarkRed, true) => "Light Red",
            (Self::DarkGreen, true) => "Light Green",
            (Self::DarkBlue, true) => "Light Blue",
            (Self::DarkPurple, true) => "Light Purple",
            _ => self.name(),
        }
    }

    pub(crate) fn themed(self, light: bool) -> Color32 {
        match (self, light) {
            (Self::DarkGray, true) => Color32::WHITE,
            (Self::DarkRed, true) => Color32::from_rgb(255, 205, 205),
            (Self::DarkGreen, true) => Color32::from_rgb(200, 240, 205),
            (Self::DarkBlue, true) => Color32::from_rgb(200, 220, 255),
            (Self::DarkPurple, true) => Color32::from_rgb(232, 210, 245),
            _ => self.color(),
        }
    }

    pub(crate) fn color(self) -> Color32 {
        match self {
            Self::DarkGray => Color32::from_rgb(27, 27, 27),
            Self::DarkRed => Color32::from_rgb(85, 30, 30),
            Self::DarkGreen => Color32::from_rgb(25, 70, 40),
            Self::DarkBlue => Color32::from_rgb(25, 45, 80),
            Self::DarkPurple => Color32::from_rgb(65, 35, 75),
        }
    }
}

pub(crate) fn match_ranges(line: &str, pattern: &str, case: bool) -> Vec<std::ops::Range<usize>> {
    if pattern.is_empty() {
        return Vec::new();
    }
    if case {
        return line.match_indices(pattern).map(|(start, s)| start..start + s.len()).collect();
    }
    let lower = line.to_lowercase();
    let needle = pattern.to_lowercase();
    if line.is_ascii() {
        return lower.match_indices(&needle).map(|(start, s)| start..start + s.len()).collect();
    }
    let mut boundaries = Vec::new();
    let mut offset = 0;
    for (index, ch) in line.char_indices() {
        let next = offset + ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        boundaries.push((offset, next, index, index + ch.len_utf8()));
        offset = next;
    }
    lower.match_indices(&needle).filter_map(|(start, s)| {
        let end = start + s.len();
        let first = boundaries.get(boundaries.partition_point(|(_, to, _, _)| *to <= start))?;
        let last = boundaries.get(boundaries.partition_point(|(_, to, _, _)| *to < end))?;
        Some(first.2..last.3)
    }).collect()
}

pub(crate) fn replace_matches(text: &str, pattern: &str, replacement: &str, case: bool) -> Option<String> {
    if pattern.is_empty() {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut changed = false;
    for line in text.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        let mut start = 0;
        for range in match_ranges(content, pattern, case) {
            if range.start < start {
                continue;
            }
            output.push_str(&content[start..range.start]);
            output.push_str(replacement);
            changed |= &content[range.clone()] != replacement;
            start = range.end;
        }
        output.push_str(&line[start..]);
    }
    changed.then_some(output)
}

fn search_colors(light: bool) -> (Color32, Color32, Color32) {
    if light {
        (Color32::from_gray(50), Color32::BLACK, Color32::from_rgb(0, 38, 255))
    } else {
        (Color32::from_gray(212), Color32::WHITE, Color32::from_rgb(0, 255, 255))
    }
}

pub(crate) fn search_layout(text: &str, highlights: &SearchHighlights, selected_line: Option<usize>, hidden: bool, font: &FontId, width: f32, light: bool) -> egui::text::LayoutJob {
    let (normal, hit, selected) = search_colors(light);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let append = |job: &mut egui::text::LayoutJob, s: &str, color| {
        let shown = if hidden { std::borrow::Cow::Owned(s.replace(' ', "·")) } else { std::borrow::Cow::Borrowed(s) };
        job.append(&shown, 0.0, egui::TextFormat { font_id: font.clone(), color, ..Default::default() });
    };
    let matches_current_text = highlights.active && text == highlights.snapshot;
    if !matches_current_text && selected_line.is_none() {
        append(&mut job, text, normal);
        return job;
    }
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if selected_line == Some(i) {
            append(&mut job, line, selected);
            continue;
        }
        let content = line.strip_suffix('\n').unwrap_or(line);
        let mut start = 0;
        if let Some(ranges) = matches_current_text.then(|| highlights.lines.get(i)).flatten() {
            for range in ranges {
                if range.start < start {
                    continue;
                }
                append(&mut job, &content[start..range.start], normal);
                append(&mut job, &content[range.clone()], hit);
                start = range.end;
            }
        }
        append(&mut job, &line[start..], normal);
    }
    if text.is_empty() {
        append(&mut job, "", normal);
    }
    job
}

fn preview_line_layout(
    text: &str, truncated: bool, matches: &[std::ops::Range<usize>], selected_line: bool,
    font: &FontId, width: f32, light: bool,
) -> egui::text::LayoutJob {
    let (normal, hit, selected) = search_colors(light);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut append = |text: &str, color| {
        job.append(text, 0.0, egui::TextFormat { font_id: font.clone(), color, ..Default::default() });
    };
    if selected_line {
        append(text, selected);
    } else {
        let mut start = 0;
        for range in matches {
            if range.start >= text.len() {
                break;
            }
            if range.start < start {
                continue;
            }
            let end = range.end.min(text.len());
            append(&text[start..range.start], normal);
            append(&text[range.start..end], hit);
            start = end;
        }
        append(&text[start..], normal);
    }
    if truncated {
        append("…", if selected_line { selected } else { normal });
    }
    job
}

pub(crate) struct PreviewHighlights<'a> {
    highlights: &'a SearchHighlights,
    selected_line: Option<usize>,
    current: bool,
    light: bool,
    background: Option<Color32>,
}

impl<'a> PreviewHighlights<'a> {
    pub(crate) fn new(
        highlights: &'a SearchHighlights, revision: u64, selected_line: Option<usize>,
        color: HighlightColor, light: bool,
    ) -> Self {
        let current = !highlights.active || highlights.is_current(revision);
        let background = (highlights.active && current && color != HighlightColor::DarkGray)
            .then(|| color.themed(light));
        Self { highlights, selected_line, current, light, background }
    }

    fn matches(&self, line: usize) -> &[std::ops::Range<usize>] {
        if self.highlights.active && self.current {
            self.highlights.lines.get(line).map_or(&[], Vec::as_slice)
        } else {
            &[]
        }
    }

    pub(crate) fn layout(
        &self, ui: &egui::Ui, line: usize, text: &str, truncated: bool, font: &FontId, width: f32,
    ) -> Arc<egui::Galley> {
        let job = preview_line_layout(
            text, truncated, self.matches(line), self.current && self.selected_line == Some(line),
            font, width, self.light,
        );
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    pub(crate) fn paint_background(
        &self, ui: &egui::Ui, lines: &[crate::preview_selection::DisplayedLine], clip: egui::Rect,
    ) {
        let Some(color) = self.background else { return };
        let painter = ui.painter().with_clip_rect(clip);
        for line in lines {
            if self.matches(line.line).is_empty() {
                continue;
            }
            let first = line.galley.rows.partition_point(|row| line.pos.y + row.rect().bottom() < clip.top());
            for row in &line.galley.rows[first..] {
                let y = line.pos.y + row.rect().top();
                if y > clip.bottom() { break; }
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(clip.left(), y), egui::pos2(clip.right(), y + row.rect().height())),
                    0.0, color,
                );
            }
            if line.newline_wraps {
                let y = line.pos.y + line.galley.size().y;
                let height = line.galley.rows[0].rect().height();
                if y <= clip.bottom() && y + height >= clip.top() {
                    painter.rect_filled(
                        egui::Rect::from_min_max(egui::pos2(clip.left(), y), egui::pos2(clip.right(), y + height)),
                        0.0, color,
                    );
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct SearchHighlights {
    pub(crate) snapshot: String,
    pub(crate) lines: Vec<Vec<std::ops::Range<usize>>>,
    pub(crate) active: bool,
    revision: Option<u64>,
}

impl SearchHighlights {
    pub(crate) fn set_revision(&mut self, revision: u64) {
        self.revision = Some(revision);
    }

    pub(crate) fn is_current(&self, revision: u64) -> bool {
        self.revision == Some(revision)
    }

    pub(crate) fn search(&mut self, text: &str, pattern: &str, case: bool) {
        self.revision = None;
        self.active = !pattern.is_empty();
        if self.active {
            self.snapshot = text.to_owned();
            self.lines = text.split('\n').map(|line| match_ranges(line, pattern, case)).collect();
        } else {
            self.snapshot.clear();
            self.lines.clear();
        }
    }

    pub(crate) fn edited(&mut self, text: &str) {
        self.revision = None;
        if !self.active || self.snapshot == text {
            return;
        }

        let old: Vec<_> = self.snapshot.split('\n').collect();
        let new: Vec<_> = text.split('\n').collect();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b).count();
        let end = self.lines.len().saturating_sub(suffix);
        self.lines.splice(prefix..end, std::iter::repeat_with(Vec::new).take(new.len() - prefix - suffix));
        self.snapshot = text.to_owned();
    }

    pub(crate) fn virtual_edit(
        &mut self, doc: &mut crate::document::DocumentText, old_revision: u64,
        range: std::ops::Range<usize>, replacement: &str, first: usize, old_last: usize,
        pattern: &str, case: bool,
    ) {
        if !self.active {
            self.set_revision(doc.revision());
            return;
        }
        if !self.is_current(old_revision) {
            self.search(doc, pattern, case);
            self.set_revision(doc.revision());
            return;
        }
        self.snapshot.replace_range(range, replacement);
        let last = first + replacement.bytes().filter(|byte| *byte == b'\n').count();
        let mut lines = Vec::new();
        for line in first..=last {
            let range = doc.line_range(line).expect("edited line exists");
            lines.push(match_ranges(&doc[range], pattern, case));
        }
        self.lines.splice(first..old_last + 1, lines);
        self.set_revision(doc.revision());
    }

    pub(crate) fn tailed(&mut self, text: &str, pattern: &str, case: bool) {
        self.revision = None;
        if !self.active {
            return;
        }
        if !text.starts_with(&self.snapshot) {
            self.search(text, pattern, case);
            return;
        }
        let start = self.snapshot.rfind('\n').map_or(0, |i| i + 1);
        let line = self.snapshot[..start].bytes().filter(|b| *b == b'\n').count();
        self.lines.truncate(line);
        self.lines.extend(text[start..].split('\n').map(|s| match_ranges(s, pattern, case)));
        self.snapshot = text.to_owned();
    }
}

#[derive(Default)]
pub(crate) struct FilterState {
    // (0-based line number, line text, terminated by a newline)
    pub(crate) results: Vec<(usize, String, bool)>,
    // Byte offset and line number of the first line not yet fully scanned.
    pub(crate) offset: usize,
    pub(crate) line: usize,
    pub(crate) applied: Option<(String, bool)>,
    pub(crate) selected: Option<usize>,
    pub(crate) needs_rescan: bool,
    pub(crate) wrap_cache: Option<FilterWrapCache>,
    pub(crate) preview_wrap_cache: Option<PreviewFilterWrapCache>,
}

pub(crate) struct FilterWrapCache {
    pub(crate) width: f32,
    pub(crate) font: FontId,
    pub(crate) hidden: bool,
    pub(crate) padding: egui::Vec2,
    pub(crate) spacing: f32,
    pub(crate) min_height: f32,
    pub(crate) pixels_per_point: f32,
    pub(crate) offsets: Vec<f32>,
}

impl FilterState {
    pub(crate) fn virtual_edit(
        &mut self, doc: &mut crate::document::DocumentText, first: usize, old_last: usize,
        inserted_lines: usize, pattern: &str, case: bool,
    ) {
        self.preview_wrap_cache = None;
        self.wrap_cache = None;
        self.selected = None;
        let start = self.results.partition_point(|entry| entry.0 < first);
        let end = self.results.partition_point(|entry| entry.0 <= old_last);
        let total = doc.line_count();
        let mut matches = Vec::new();
        let needle = if case { pattern.to_owned() } else { pattern.to_lowercase() };
        for line in first..=first + inserted_lines {
            let range = doc.line_range(line).expect("edited line exists");
            let text = &doc[range];
            if !needle.is_empty() && if case { text.contains(&needle) } else { text.to_lowercase().contains(&needle) } {
                matches.push((line, text.to_owned(), line + 1 < total));
            }
        }
        let suffix = start + matches.len();
        self.results.splice(start..end, matches);
        for entry in &mut self.results[suffix..] {
            entry.0 = entry.0 - (old_last - first) + inserted_lines;
        }
        self.line = total - 1;
        self.offset = doc.line_range(self.line).expect("last line exists").start;
        self.needs_rescan = false;
    }

    pub(crate) fn scan(&mut self, text: &str, pat: &str, case: bool) {
        self.preview_wrap_cache = None;
        let keep = self.line;
        let retained = self.results.partition_point(|r| r.0 < keep);
        self.results.truncate(retained);
        if let Some(cache) = &mut self.wrap_cache {
            cache.offsets.truncate(retained + 1);
        }
        if self.offset > text.len() || !text.is_char_boundary(self.offset) {
            self.results.clear();
            self.wrap_cache = None;
            self.offset = 0;
            self.line = 0;
        }
        let needle = if case { pat.to_owned() } else { pat.to_lowercase() };
        let (mut off, mut line) = (self.offset, self.line);
        while off < text.len() {
            let rest = &text[off..];
            let (l, terminated) = match rest.find('\n') {
                Some(i) => (&rest[..i], true),
                None => (rest, false),
            };
            let hit = !needle.is_empty()
                && if case { l.contains(&needle) } else { l.to_lowercase().contains(&needle) };
            if hit {
                self.results.push((line, l.to_owned(), terminated));
            }
            if !terminated {
                break;
            }
            off += l.len() + 1;
            line += 1;
        }
        self.offset = off;
        self.line = line;
    }
}
