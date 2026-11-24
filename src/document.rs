use eframe::egui::{self, TextBuffer};
use std::ops::{Deref, DerefMut, Range};
use std::sync::atomic::{AtomicU64, Ordering};

const LINES_PER_CHECKPOINT: usize = 256;
pub(crate) const MAX_PREVIEW_LINE_BYTES: usize = 10 * 1024;
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

struct Checkpoint {
    // Line numbers can shift after edits without reindexing the following text.
    line: usize,
    byte: usize,
    chars: usize,
}

struct LongLine {
    line: usize,
    end: usize,
    chars: usize,
}

struct LineIndex {
    checkpoints: Vec<Checkpoint>,
    lines: usize,
    long_lines: Vec<LongLine>,
}

fn char_count(text: &str) -> usize {
    if text.is_ascii() { text.len() } else { text.chars().count() }
}

impl LineIndex {
    fn new(text: &str) -> Self {
        let mut checkpoints = vec![Checkpoint { line: 0, byte: 0, chars: 0 }];
        let mut long_lines = Vec::new();
        let (mut lines, mut byte, mut chars) = (1, 0, 0);
        for segment in text.split_inclusive('\n') {
            let content_len = segment.len() - usize::from(segment.ends_with('\n'));
            if content_len > MAX_PREVIEW_LINE_BYTES {
                long_lines.push(LongLine {
                    line: lines - 1,
                    end: byte + content_len,
                    chars: char_count(segment),
                });
            }
            if !segment.ends_with('\n') {
                break;
            }
            byte += segment.len();
            chars += long_lines.last()
                .filter(|long| long.line == lines - 1)
                .map_or_else(|| char_count(segment), |long| long.chars);
            if lines % LINES_PER_CHECKPOINT == 0 {
                checkpoints.push(Checkpoint { line: lines, byte, chars });
            }
            lines += 1;
        }
        Self { checkpoints, lines, long_lines }
    }

    fn line_start_char(&self, text: &str, line: usize) -> Option<usize> {
        if line >= self.lines {
            return None;
        }
        let checkpoint = &self.checkpoints[self.checkpoints.partition_point(|entry| entry.line <= line) - 1];
        let mut byte = checkpoint.byte;
        let mut chars = checkpoint.chars;
        for current in checkpoint.line..line {
            match self.long_lines.binary_search_by_key(&current, |long| long.line) {
                Ok(index) => {
                    let long = &self.long_lines[index];
                    byte = long.end + 1;
                    chars += long.chars;
                }
                Err(_) => {
                    let end = byte + text[byte..].find('\n').expect("indexed line has a newline") + 1;
                    chars += char_count(&text[byte..end]);
                    byte = end;
                }
            }
        }
        Some(chars)
    }

    fn line_start_byte(&self, text: &str, line: usize) -> Option<usize> {
        if line >= self.lines {
            return None;
        }
        let checkpoint = &self.checkpoints[self.checkpoints.partition_point(|entry| entry.line <= line) - 1];
        let mut byte = checkpoint.byte;
        for current in checkpoint.line..line {
            byte = match self.long_lines.binary_search_by_key(&current, |long| long.line) {
                Ok(index) => self.long_lines[index].end + 1,
                Err(_) => byte + text[byte..].find('\n').expect("indexed line has a newline") + 1,
            };
        }
        Some(byte)
    }

    fn byte_at_char(&self, text: &str, char_index: usize) -> usize {
        let checkpoint = &self.checkpoints[self.checkpoints.partition_point(|entry| entry.chars <= char_index) - 1];
        text[checkpoint.byte..].char_indices().nth(char_index - checkpoint.chars)
            .map_or(text.len(), |(offset, _)| checkpoint.byte + offset)
    }

    fn line_at_byte(&self, text: &str, byte: usize) -> Checkpoint {
        let checkpoint = &self.checkpoints[self.checkpoints.partition_point(|entry| entry.byte <= byte) - 1];
        let (mut line, mut start, mut chars) = (checkpoint.line, checkpoint.byte, checkpoint.chars);
        while line + 1 < self.lines {
            let long = self.long_lines.binary_search_by_key(&line, |entry| entry.line).ok()
                .map(|index| &self.long_lines[index]);
            let end = long.map_or_else(
                || start + text[start..].find('\n').expect("indexed line has a newline"),
                |entry| entry.end,
            );
            if byte <= end {
                break;
            }
            chars += long.map_or_else(|| char_count(&text[start..end + 1]), |entry| entry.chars);
            start = end + 1;
            line += 1;
        }
        Checkpoint { line, byte: start, chars }
    }

    fn replace_range(&mut self, text: &mut String, range: Range<usize>, replacement: &str) {
        let removed = &text[range.clone()];
        let removed_chars = char_count(removed);
        let removed_lines = removed.bytes().filter(|byte| *byte == b'\n').count();
        let added_chars = char_count(replacement);
        let added_lines = replacement.bytes().filter(|byte| *byte == b'\n').count();
        let first = self.line_at_byte(text, range.start);
        let last = self.line_at_byte(text, range.end);
        let region_end = self.line_start_byte(text, last.line + 1).unwrap_or(text.len());
        let has_suffix = last.line + 1 < self.lines;
        let cp_start = self.checkpoints.partition_point(|entry| entry.line <= first.line);
        let cp_end = self.checkpoints.partition_point(|entry| entry.line <= last.line);
        let long_start = self.long_lines.partition_point(|entry| entry.line < first.line);
        let long_end = self.long_lines.partition_point(|entry| entry.line <= last.line);
        let removed_bytes = range.end - range.start;
        let new_region_end = region_end - removed_bytes + replacement.len();
        text.replace_range(range, replacement);

        // Rescan affected logical lines and shift the unaffected sparse suffix.
        let mut checkpoints = Vec::new();
        let mut long_lines = Vec::new();
        let mut previous = self.checkpoints[cp_start - 1].line;
        let (mut line, mut byte, mut chars) = (first.line, first.byte, first.chars);
        let mut last_start = Checkpoint { line, byte, chars };
        for segment in text[first.byte..new_region_end].split_inclusive('\n') {
            last_start = Checkpoint { line, byte, chars };
            if line - previous >= LINES_PER_CHECKPOINT {
                checkpoints.push(Checkpoint { line, byte, chars });
                previous = line;
            }
            let terminated = segment.ends_with('\n');
            let content_len = segment.len() - usize::from(terminated);
            let count = char_count(segment);
            if content_len > MAX_PREVIEW_LINE_BYTES {
                long_lines.push(LongLine { line, end: byte + content_len, chars: count });
            }
            byte += segment.len();
            chars += count;
            line += usize::from(terminated);
        }
        if !has_suffix && byte == text.len() && text.ends_with('\n') {
            last_start = Checkpoint { line, byte, chars };
            if line - previous >= LINES_PER_CHECKPOINT {
                checkpoints.push(Checkpoint { line, byte, chars });
                previous = line;
            }
        }
        if let Some(next) = self.checkpoints.get(cp_end) {
            let next_line = next.line - removed_lines + added_lines;
            if next_line - previous > 2 * LINES_PER_CHECKPOINT && last_start.line > previous {
                checkpoints.push(last_start);
            }
        }
        let cp_suffix = cp_start + checkpoints.len();
        self.checkpoints.splice(cp_start..cp_end, checkpoints);
        for entry in &mut self.checkpoints[cp_suffix..] {
            entry.line = entry.line - removed_lines + added_lines;
            entry.byte = entry.byte - removed_bytes + replacement.len();
            entry.chars = entry.chars - removed_chars + added_chars;
        }
        let long_suffix = long_start + long_lines.len();
        self.long_lines.splice(long_start..long_end, long_lines);
        for entry in &mut self.long_lines[long_suffix..] {
            entry.line = entry.line - removed_lines + added_lines;
            entry.end = entry.end - removed_bytes + replacement.len();
        }
        self.lines = self.lines - removed_lines + added_lines;
    }
}

pub(crate) struct DocumentText {
    text: String,
    index: Option<LineIndex>,
    revision: u64,
}

impl Default for DocumentText {
    fn default() -> Self {
        Self { text: String::new(), index: None, revision: next_revision() }
    }
}

impl DocumentText {
    fn invalidate(&mut self) {
        self.index = None;
        self.revision = next_revision();
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn replace_range(&mut self, range: Range<usize>, replacement: &str) {
        if range.start == range.end && replacement.is_empty() {
            assert!(range.start <= self.text.len() && self.text.is_char_boundary(range.start));
            return;
        }
        if let Some(index) = &mut self.index {
            index.replace_range(&mut self.text, range, replacement);
        } else {
            self.text.replace_range(range, replacement);
        }
        self.revision = next_revision();
    }

    pub(crate) fn push_str(&mut self, text: &str) {
        self.replace_range(self.text.len()..self.text.len(), text);
    }

    fn index(&mut self) -> &LineIndex {
        self.index.get_or_insert_with(|| LineIndex::new(&self.text))
    }

    pub(crate) fn line_count(&mut self) -> usize {
        self.index().lines
    }

    pub(crate) fn has_truncated_preview_lines(&mut self) -> bool {
        !self.index().long_lines.is_empty()
    }

    pub(crate) fn line_start_char(&mut self, line: usize) -> Option<usize> {
        let (text, index) = (&self.text, &mut self.index);
        index.get_or_insert_with(|| LineIndex::new(text)).line_start_char(text, line)
    }

    pub(crate) fn line_range(&mut self, line: usize) -> Option<Range<usize>> {
        let (text, index) = (&self.text, &mut self.index);
        let index = index.get_or_insert_with(|| LineIndex::new(text));
        let start = index.line_start_byte(text, line)?;
        let end = match index.long_lines.binary_search_by_key(&line, |long| long.line) {
            Ok(i) => index.long_lines[i].end,
            Err(_) => start + text[start..].find('\n').unwrap_or(text.len() - start),
        };
        Some(start..end)
    }

    pub(crate) fn line_at_byte(&mut self, byte: usize) -> Option<(usize, usize)> {
        if byte > self.text.len() || !self.text.is_char_boundary(byte) {
            return None;
        }
        let (text, index) = (&self.text, &mut self.index);
        let line = index.get_or_insert_with(|| LineIndex::new(text)).line_at_byte(text, byte);
        Some((line.line, byte - line.byte))
    }

    pub(crate) fn preview_lines_from(&mut self, line: usize) -> Option<PreviewLines<'_>> {
        let (text, index) = (&self.text, &mut self.index);
        let index = index.get_or_insert_with(|| LineIndex::new(text));
        let byte = index.line_start_byte(text, line)?;
        Some(PreviewLines { text, index, line, byte })
    }
}

pub(crate) struct PreviewLines<'a> {
    text: &'a str,
    index: &'a LineIndex,
    line: usize,
    byte: usize,
}

impl<'a> Iterator for PreviewLines<'a> {
    type Item = (&'a str, bool);

    fn next(&mut self) -> Option<Self::Item> {
        if self.line >= self.index.lines {
            return None;
        }
        let long = self.index.long_lines.binary_search_by_key(&self.line, |long| long.line);
        let end = match long {
            Ok(index) => self.index.long_lines[index].end,
            Err(_) => self.byte + self.text[self.byte..].find('\n').unwrap_or(self.text.len() - self.byte),
        };
        let truncated = long.is_ok();
        let mut preview_end = end.min(self.byte + MAX_PREVIEW_LINE_BYTES);
        while !self.text.is_char_boundary(preview_end) {
            preview_end -= 1;
        }
        let result = &self.text[self.byte..preview_end];
        self.byte = if end < self.text.len() { end + 1 } else { end };
        self.line += 1;
        Some((result, truncated))
    }
}

impl From<String> for DocumentText {
    fn from(text: String) -> Self {
        Self { text, index: None, revision: next_revision() }
    }
}

impl From<&str> for DocumentText {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl Deref for DocumentText {
    type Target = String;

    fn deref(&self) -> &Self::Target {
        &self.text
    }
}

impl DerefMut for DocumentText {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.invalidate();
        &mut self.text
    }
}

impl std::fmt::Debug for DocumentText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

impl<T: AsRef<str>> PartialEq<T> for DocumentText {
    fn eq(&self, other: &T) -> bool {
        self.text == other.as_ref()
    }
}

impl PartialEq<DocumentText> for String {
    fn eq(&self, other: &DocumentText) -> bool {
        self == &other.text
    }
}

impl TextBuffer for DocumentText {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }

    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, char_index: egui::text::CharIndex) -> usize {
        let index = self.index.get_or_insert_with(|| LineIndex::new(&self.text));
        let byte = index.byte_at_char(&self.text, char_index.0);
        self.replace_range(byte..byte, text);
        text.chars().count()
    }

    fn delete_char_range(&mut self, char_range: Range<egui::text::CharIndex>) {
        assert!(char_range.start <= char_range.end, "start must be <= end, but got {char_range:?}");
        let index = self.index.get_or_insert_with(|| LineIndex::new(&self.text));
        let start = index.byte_at_char(&self.text, char_range.start.0);
        let end = index.byte_at_char(&self.text, char_range.end.0);
        self.replace_range(start..end, "");
    }

    fn clear(&mut self) {
        self.invalidate();
        self.text.clear();
    }

    fn replace_with(&mut self, text: &str) {
        self.invalidate();
        text.clone_into(&mut self.text);
    }

    fn take(&mut self) -> String {
        self.invalidate();
        std::mem::take(&mut self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn assert_index_matches(doc: &mut DocumentText) {
        let expected = LineIndex::new(&doc.text);
        assert_eq!(doc.line_count(), expected.lines);
        let actual = doc.index.as_ref().unwrap();
        let long = |index: &LineIndex| index.long_lines.iter()
            .map(|entry| (entry.line, entry.end, entry.chars)).collect::<Vec<_>>();
        assert_eq!(long(actual), long(&expected));
        assert!(actual.checkpoints.windows(2).all(|pair| pair[1].line - pair[0].line <= 2 * LINES_PER_CHECKPOINT));
        assert!(actual.lines - 1 - actual.checkpoints.last().unwrap().line <= 2 * LINES_PER_CHECKPOINT);
        for line in 0..expected.lines {
            assert_eq!(actual.line_start_byte(&doc.text, line), expected.line_start_byte(&doc.text, line), "line {line}");
            assert_eq!(actual.line_start_char(&doc.text, line), expected.line_start_char(&doc.text, line), "line {line}");
        }
        assert_eq!(actual.line_start_byte(&doc.text, expected.lines), None);
        assert_eq!(actual.line_start_char(&doc.text, expected.lines), None);
    }

    #[test]
    fn incremental_index_tracks_utf8_line_splits_merges_and_long_lines() {
        let long = format!("{}😀", "x".repeat(MAX_PREVIEW_LINE_BYTES - 1));
        let text = format!("{}{}é\n{}", "one é\n".repeat(600), long, "last\n".repeat(600));
        let mut doc = DocumentText::from(text.clone());
        let mut expected = text;
        doc.line_count();
        fn edit(doc: &mut DocumentText, expected: &mut String, range: Range<usize>, replacement: &str) {
            expected.replace_range(range.clone(), replacement);
            doc.replace_range(range, replacement);
            assert_eq!(&doc.text, expected);
            assert_index_matches(doc);
        }
        edit(&mut doc, &mut expected, 0..0, "Ω\n\n");
        let long_start = expected.find(&long).unwrap();
        edit(&mut doc, &mut expected, long_start..long_start, "\n");
        let split = expected.find(&long).unwrap() + MAX_PREVIEW_LINE_BYTES - 1;
        edit(&mut doc, &mut expected, split..split, "\n");
        edit(&mut doc, &mut expected, split..split + 1, "");
        let start = expected.find("one é\n").unwrap();
        let end = start + "one é\n".len() * 520;
        edit(&mut doc, &mut expected, start..end, "replacement 😀\n");
        edit(&mut doc, &mut expected, 0..0, &"追加\n".repeat(777));
        let end = expected.len();
        edit(&mut doc, &mut expected, end..end, "\n尾");
        let end = expected.len();
        edit(&mut doc, &mut expected, 0..end, "");
        edit(&mut doc, &mut expected, 0..0, "é\n\n");
    }

    #[test]
    fn incremental_index_matches_rebuild_after_repeated_edits() {
        let mut doc: DocumentText = (0..1000).map(|i| format!("{i} é😀 text\n")).collect::<String>().into();
        doc.line_count();
        let mut expected = doc.text.clone();
        let mut seed = 0x9876_5432_u64;
        for step in 0..500 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let mut start = (seed as usize) % (expected.len() + 1);
            while !expected.is_char_boundary(start) { start -= 1; }
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let mut end = (start + (seed as usize % 80)).min(expected.len());
            while !expected.is_char_boundary(end) { end -= 1; }
            let replacement = ["", "x", "\n", "😀é\nnext\n", "a\tb"][step % 5];
            expected.replace_range(start..end, replacement);
            doc.replace_range(start..end, replacement);
            assert_eq!(doc.text, expected, "edit {step}");
            assert_eq!(doc.line_count(), expected.bytes().filter(|byte| *byte == b'\n').count() + 1);
            if step % 25 == 0 {
                assert_index_matches(&mut doc);
            }
        }
        assert_index_matches(&mut doc);
        for character in [0, 1, expected.chars().count() / 2, expected.chars().count(), usize::MAX] {
            let expected_byte = expected.char_indices().nth(character).map_or(expected.len(), |(byte, _)| byte);
            assert_eq!(doc.index.as_ref().unwrap().byte_at_char(&doc.text, character), expected_byte);
        }
    }

    #[test]
    fn character_edits_and_appends_preserve_index_and_text_buffer_semantics() {
        let mut expected = "α\n😀\nlast".to_owned();
        let mut doc = DocumentText::from(expected.clone());
        doc.replace_range(0..0, "start ");
        expected.insert_str(0, "start ");
        assert!(doc.index.is_none());
        doc.line_count();
        for (at, inserted) in [(0, "é"), (5, "\n😀"), (usize::MAX, "終")] {
            let revision = doc.revision();
            assert_eq!(doc.insert_text(inserted, egui::text::CharIndex(at)),
                expected.insert_text(inserted, egui::text::CharIndex(at)));
            assert_ne!(doc.revision(), revision);
            assert!(doc.index.is_some());
            assert_eq!(doc.text, expected);
            assert_index_matches(&mut doc);
        }
        for (start, end) in [(1, 4), (2, 8), (usize::MAX - 1, usize::MAX)] {
            doc.delete_char_range(egui::text::CharIndex(start)..egui::text::CharIndex(end));
            expected.delete_char_range(egui::text::CharIndex(start)..egui::text::CharIndex(end));
            assert!(doc.index.is_some());
            assert_eq!(doc.text, expected);
            assert_index_matches(&mut doc);
        }
        doc.push_str("\nnew é\n");
        expected.push_str("\nnew é\n");
        assert!(doc.index.is_some());
        assert_eq!(doc.text, expected);
        assert_index_matches(&mut doc);
        let revision = doc.revision();
        doc.replace_range(0..0, "");
        assert_eq!(doc.revision(), revision);
        doc.make_ascii_uppercase();
        assert!(doc.index.is_none(), "unrestricted mutable access must invalidate the index");
        assert_index_matches(&mut doc);
    }

    #[test]
    #[ignore = "manual release-mode document-edit profile using test-large-file.txt"]
    fn profile_document_edits() {
        let path = std::env::var_os("RUSTED_PROFILE_FILE")
            .map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("test-large-file.txt"));
        let sample = std::fs::read_to_string(path).expect("profile file must be valid UTF-8").replace("\r\n", "\n");
        assert!(sample.is_ascii(), "profile positions assume an ASCII sample");
        let paste = "paste α\nmore\n".repeat(100);
        for copies in [1, 10] {
            let original = sample.repeat(copies);
            for position in [0, original.len() / 2, original.len()] {
                for byte_range in [false, true] {
                    for (kind, inserted) in [("character", "x"), ("newline", "\n"), ("paste", paste.as_str())] {
                        let mut doc = DocumentText::from(original.clone());
                        let lines = doc.line_count();
                        let mut edit = Vec::new();
                        let mut indexed = Vec::new();
                        let mut delete = Vec::new();
                        let added_lines = inserted.bytes().filter(|byte| *byte == b'\n').count();
                        let added_chars = inserted.chars().count();
                        for _ in 0..7 {
                            let start = Instant::now();
                            if byte_range {
                                doc.replace_range(position..position, inserted);
                            } else {
                                doc.insert_text(inserted, egui::text::CharIndex(position));
                            }
                            edit.push(start.elapsed());
                            let start = Instant::now();
                            assert_eq!(doc.line_count(), lines + added_lines);
                            indexed.push(start.elapsed());
                            let start = Instant::now();
                            if byte_range {
                                doc.replace_range(position..position + inserted.len(), "");
                            } else {
                                doc.delete_char_range(egui::text::CharIndex(position)..egui::text::CharIndex(position + added_chars));
                            }
                            delete.push(start.elapsed());
                            assert_eq!(doc.line_count(), lines);
                        }
                        assert!(doc.text == original, "deleting the inserted text must restore the document");
                        let first = edit[0];
                        edit.sort();
                        indexed.sort();
                        delete.sort();
                        eprintln!("bytes={} position={position} byte_range={byte_range} kind={kind}: first={first:?}, edit median={:?}, delete median={:?}, index median={:?}",
                            original.len(), edit[3], delete[3], indexed[3]);
                    }
                }
            }
        }
        for line_bytes in [10_000, 100_000, 10_000_000] {
            let original = format!("{}\nend", "x".repeat(line_bytes));
            let mut doc = DocumentText::from(original.clone());
            doc.line_count();
            let mut edits = Vec::new();
            for _ in 0..7 {
                let start = Instant::now();
                doc.replace_range(5_000..5_000, "x");
                edits.push(start.elapsed());
                doc.replace_range(5_000..5_001, "");
            }
            assert!(doc.text == original);
            edits.sort();
            eprintln!("single_line_bytes={line_bytes} byte_range=true: edit median={:?}", edits[3]);
        }
    }
}
