use eframe::egui::{self, Color32, FontId};
use crate::virtual_filter::PreviewFilterWrapCache;
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[cfg_attr(windows, derive(serde::Serialize, serde::Deserialize))]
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

struct LineMatcher<'a> {
    needle: Cow<'a, str>,
    case: bool,
    start: bool,
    end: bool,
    active: bool,
    impossible: bool,
}

impl<'a> LineMatcher<'a> {
    fn new(pattern: &'a str, case: bool, special: bool) -> Self {
        let mut start = false;
        let mut end = false;
        let mut impossible = false;
        let mut literal = pattern;
        if special {
            let first = pattern.char_indices().find(|(_, ch)| !matches!(ch, '^' | '$'));
            if let Some((first, _)) = first {
                let (last, ch) = pattern.char_indices().rfind(|(_, ch)| !matches!(ch, '^' | '$'))
                    .expect("a literal character exists");
                let prefix = &pattern[..first];
                let suffix = &pattern[last + ch.len_utf8()..];
                literal = &pattern[first..last + ch.len_utf8()];
                start = prefix.contains('^');
                end = suffix.contains('$');
                impossible = prefix.contains('$') || suffix.contains('^') || literal.contains(['^', '$']);
            } else {
                literal = "";
                start = pattern.contains('^');
                end = pattern.contains('$');
            }
        }
        let needle = if case { Cow::Borrowed(literal) } else { Cow::Owned(literal.to_lowercase()) };
        Self { needle, case, start, end, active: !pattern.is_empty(), impossible }
    }

    fn normalized_matches(&self, line: &str) -> bool {
        if !self.active || self.impossible {
            return false;
        }
        match (self.start, self.end) {
            (true, true) => line == self.needle,
            (true, false) => line.starts_with(self.needle.as_ref()),
            (false, true) => line.ends_with(self.needle.as_ref()),
            (false, false) => line.contains(self.needle.as_ref()),
        }
    }

    fn matches(&self, line: &str) -> bool {
        if !self.active || self.impossible {
            return false;
        }
        if self.case {
            self.normalized_matches(line)
        } else {
            self.normalized_matches(&line.to_lowercase())
        }
    }

    fn ranges(&self, line: &str) -> Vec<std::ops::Range<usize>> {
        if !self.active || self.impossible {
            return Vec::new();
        }
        let normalized = if self.case { Cow::Borrowed(line) } else { Cow::Owned(line.to_lowercase()) };
        if !self.normalized_matches(&normalized) {
            return Vec::new();
        }
        let positions = if self.start {
            vec![0..self.needle.len()]
        } else if self.end {
            vec![normalized.len() - self.needle.len()..normalized.len()]
        } else {
            normalized.match_indices(self.needle.as_ref()).map(|(start, text)| start..start + text.len()).collect()
        };
        if self.case || line.is_ascii() {
            return positions;
        }
        if self.needle.is_empty() {
            let position = if self.start { 0 } else { line.len() };
            return vec![position..position];
        }
        let mut boundaries = Vec::new();
        let mut offset = 0;
        for (index, ch) in line.char_indices() {
            let next = offset + ch.to_lowercase().map(char::len_utf8).sum::<usize>();
            boundaries.push((offset, next, index, index + ch.len_utf8()));
            offset = next;
        }
        positions.into_iter().filter_map(|range| {
            let first = boundaries.get(boundaries.partition_point(|(_, to, _, _)| *to <= range.start))?;
            let last = boundaries.get(boundaries.partition_point(|(_, to, _, _)| *to < range.end))?;
            Some(first.2..last.3)
        }).collect()
    }
}

#[cfg(test)]
pub(crate) fn match_ranges(line: &str, pattern: &str, case: bool, special: bool) -> Vec<std::ops::Range<usize>> {
    LineMatcher::new(pattern, case, special).ranges(line)
}

pub(crate) fn replace_matches(text: &str, pattern: &str, replacement: &str, case: bool, special: bool) -> Option<String> {
    let matcher = LineMatcher::new(pattern, case, special);
    if !matcher.active || matcher.impossible {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut changed = false;
    for (index, content) in text.split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
        }
        let mut start = 0;
        for range in matcher.ranges(content) {
            if range.start < start {
                continue;
            }
            output.push_str(&content[start..range.start]);
            output.push_str(replacement);
            changed |= &content[range.clone()] != replacement;
            start = range.end;
        }
        output.push_str(&content[start..]);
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
    text_color: Option<Color32>,
}

impl<'a> PreviewHighlights<'a> {
    pub(crate) fn new(
        highlights: &'a SearchHighlights, revision: u64, selected_line: Option<usize>,
        color: HighlightColor, light: bool,
    ) -> Self {
        let current = !highlights.active || highlights.is_current(revision);
        let background = (highlights.active && current && color != HighlightColor::DarkGray)
            .then(|| color.themed(light));
        Self { highlights, selected_line, current, light, background, text_color: None }
    }

    pub(crate) fn with_text_color(mut self, color: Option<Color32>) -> Self {
        self.text_color = color;
        self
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
        let mut job = preview_line_layout(
            text, truncated, self.matches(line), self.current && self.selected_line == Some(line),
            font, width, self.light,
        );
        if let Some(color) = self.text_color {
            for section in &mut job.sections {
                section.format.color = color;
            }
        }
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    pub(crate) fn paint_background(
        &self, ui: &egui::Ui, lines: &[crate::preview_selection::DisplayedLine], clip: egui::Rect,
    ) {
        let painter = ui.painter().with_clip_rect(clip);
        for line in lines {
            let matches = self.matches(line.line);
            if matches.is_empty() {
                continue;
            }
            if let Some(color) = self.background {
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
            for range in matches.iter().filter(|range| range.is_empty() && range.start <= line.text_len) {
                let text = &line.galley.job.text;
                let index = text[..range.start].chars().count();
                let cursor = egui::text::CCursor { index: index.into(), prefer_next_row: false };
                let rect = line.galley.pos_from_cursor(cursor).translate(line.pos.to_vec2());
                painter.line_segment([rect.left_top(), rect.left_bottom()], egui::Stroke::new(1.0, search_colors(self.light).1));
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct SearchHighlights {
    pub(crate) snapshot: String,
    pub(crate) lines: Vec<Vec<std::ops::Range<usize>>>,
    pub(crate) active: bool,
    pub(crate) matching_lines: usize,
    revision: Option<u64>,
}

impl SearchHighlights {
    pub(crate) fn set_revision(&mut self, revision: u64) {
        self.revision = Some(revision);
    }

    pub(crate) fn is_current(&self, revision: u64) -> bool {
        self.revision == Some(revision)
    }

    pub(crate) fn search(&mut self, text: &str, pattern: &str, case: bool, special: bool) {
        self.revision = None;
        self.active = !pattern.is_empty();
        if self.active {
            let matcher = LineMatcher::new(pattern, case, special);
            self.snapshot = text.to_owned();
            self.lines = text.split('\n').map(|line| matcher.ranges(line)).collect();
            self.matching_lines = self.lines.iter().filter(|ranges| !ranges.is_empty()).count();
        } else {
            self.snapshot.clear();
            self.lines.clear();
            self.matching_lines = 0;
        }
    }

    pub(crate) fn virtual_edit(
        &mut self, doc: &mut crate::document::DocumentText, old_revision: u64,
        range: std::ops::Range<usize>, replacement: &str, first: usize, old_last: usize,
        pattern: &str, case: bool, special: bool,
    ) {
        if !self.active {
            self.set_revision(doc.revision());
            return;
        }
        if !self.is_current(old_revision) {
            self.search(doc, pattern, case, special);
            self.set_revision(doc.revision());
            return;
        }
        self.snapshot.replace_range(range, replacement);
        let last = first + replacement.bytes().filter(|byte| *byte == b'\n').count();
        let mut lines = Vec::new();
        let matcher = LineMatcher::new(pattern, case, special);
        for line in first..=last {
            let range = doc.line_range(line).expect("edited line exists");
            lines.push(matcher.ranges(&doc[range]));
        }
        self.matching_lines -= self.lines[first..=old_last].iter().filter(|ranges| !ranges.is_empty()).count();
        self.matching_lines += lines.iter().filter(|ranges| !ranges.is_empty()).count();
        self.lines.splice(first..old_last + 1, lines);
        self.set_revision(doc.revision());
    }

    pub(crate) fn tailed(&mut self, text: &str, pattern: &str, case: bool, special: bool) {
        self.revision = None;
        if !self.active {
            return;
        }
        if !text.starts_with(&self.snapshot) {
            self.search(text, pattern, case, special);
            return;
        }
        let start = self.snapshot.rfind('\n').map_or(0, |i| i + 1);
        let line = self.snapshot[..start].bytes().filter(|b| *b == b'\n').count();
        self.matching_lines -= self.lines[line..].iter().filter(|ranges| !ranges.is_empty()).count();
        self.lines.truncate(line);
        let matcher = LineMatcher::new(pattern, case, special);
        for ranges in text[start..].split('\n').map(|s| matcher.ranges(s)) {
            self.matching_lines += usize::from(!ranges.is_empty());
            self.lines.push(ranges);
        }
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
    pub(crate) applied: Option<(String, bool, bool)>,
    pub(crate) selected: Option<usize>,
    pub(crate) needs_rescan: bool,
    pub(crate) preview_wrap_cache: Option<PreviewFilterWrapCache>,
}

impl FilterState {
    pub(crate) fn virtual_edit(
        &mut self, doc: &mut crate::document::DocumentText, first: usize, old_last: usize,
        inserted_lines: usize, pattern: &str, case: bool, special: bool,
    ) {
        self.preview_wrap_cache = None;
        self.selected = None;
        let start = self.results.partition_point(|entry| entry.0 < first);
        let end = self.results.partition_point(|entry| entry.0 <= old_last);
        let total = doc.line_count();
        let mut matches = Vec::new();
        let matcher = LineMatcher::new(pattern, case, special);
        for line in first..=first + inserted_lines {
            let range = doc.line_range(line).expect("edited line exists");
            let text = &doc[range];
            if matcher.matches(text) {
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

    pub(crate) fn scan(&mut self, text: &str, pat: &str, case: bool, special: bool) {
        self.preview_wrap_cache = None;
        let keep = self.line;
        let retained = self.results.partition_point(|r| r.0 < keep);
        self.results.truncate(retained);
        if self.offset > text.len() || !text.is_char_boundary(self.offset) {
            self.results.clear();
            self.offset = 0;
            self.line = 0;
        }
        let matcher = LineMatcher::new(pat, case, special);
        let (mut off, mut line) = (self.offset, self.line);
        while off <= text.len() {
            let rest = &text[off..];
            let (l, terminated) = match rest.find('\n') {
                Some(i) => (&rest[..i], true),
                None => (rest, false),
            };
            if matcher.matches(l) {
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
