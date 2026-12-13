use crate::document::DocumentText;
use crate::search::*;
use crate::settings::*;
use crate::toolbar::*;
use crate::wrapped_preview::VirtualPreviewState;
use eframe::egui::{self, Color32, Key, Modifiers};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub(crate) const DEFAULT_FONT_SIZE: f32 = 14.0;

pub(crate) const APP_ICON: &[u8] = include_bytes!("assets/app.png");

pub(crate) const MAX_FILTER_HISTORY: usize = 10;

pub(crate) const TAIL_POLL: Duration = Duration::from_millis(400);

pub(crate) fn remember_history(history: &mut Vec<String>, value: &str) {
    if !value.is_empty() {
        history.retain(|entry| entry != value);
        history.insert(0, value.to_owned());
        history.truncate(MAX_FILTER_HISTORY);
    }
}

pub(crate) struct Tab {
    pub(crate) id: u64,
    pub(crate) path: Option<PathBuf>,
    pub(crate) text: DocumentText,
    pub(crate) saved_text: String,
    pub(crate) crlf: bool,
    // Bytes of the file on disk that are reflected in `text`.
    pub(crate) disk_len: u64,
    pub(crate) dirty: bool,
    pub(crate) filter: FilterState,
    pub(crate) search_highlights: SearchHighlights,
    pub(crate) highlight_color: HighlightColor,
    pub(crate) highlight: Option<usize>,
    pub(crate) scroll_to_highlight: bool,
    pub(crate) goto_open: bool,
    pub(crate) goto_text: String,
    pub(crate) focus_goto: bool,
    pub(crate) goto_line: Option<usize>,
    pub(crate) scroll_to_goto: Option<usize>,
    pub(crate) filter_open: bool,
    pub(crate) filter_text: String,
    pub(crate) replace_text: String,
    pub(crate) case_sensitive: bool,
    pub(crate) special_chars: bool,
    pub(crate) applied: (String, bool, bool),
    pub(crate) focus_filter: bool,
    pub(crate) word_wrap: bool,
    pub(crate) hidden_chars: bool,
    pub(crate) tail: bool,
    pub(crate) scroll_to_end: bool,
    pub(crate) preview: VirtualPreviewState,
}

impl Tab {
    pub(crate) fn title(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
            None => "Untitled".to_owned(),
        }
    }

    pub(crate) fn tab_title(&self) -> String {
        let title = self.title();
        if self.path.is_some() && self.dirty { format!("{title}*") } else { title }
    }

    pub(crate) fn tooltip(&self) -> String {
        let name = self.path.as_ref().map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.title());
        let prefix = if self.tail { "Tailing " } else { "" };
        let suffix = if self.dirty { " (unsaved)" } else { "" };
        format!("{prefix}{name}{suffix}")
    }
}

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum BrowserMode {
    Open,
    SaveAs,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SortColumn {
    Name,
    Size,
    Date,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SortDirection {
    Ascending,
    Descending,
}

pub(crate) struct BrowserEntry {
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: Option<u64>,
    pub(crate) modified: Option<SystemTime>,
}

pub(crate) struct Browser {
    pub(crate) mode: BrowserMode,
    // Empty path means the list of drives (Windows only).
    pub(crate) dir: PathBuf,
    pub(crate) dir_input: String,
    pub(crate) entries: Vec<BrowserEntry>,
    pub(crate) name: String,
    pub(crate) error: Option<String>,
    pub(crate) focus_name: bool,
    pub(crate) focus_path: u8,
    pub(crate) sort_column: SortColumn,
    pub(crate) sort_direction: SortDirection,
    pub(crate) sort_initialized: bool,
    pub(crate) selected_entry: Option<usize>,
    pub(crate) scroll_to_entry: bool,
    pub(crate) typeahead: String,
    pub(crate) typeahead_time: Option<f64>,
}

impl Browser {
    pub(crate) fn new(mode: BrowserMode, dir: PathBuf, name: String) -> Self {
        let dir_input = if dir.as_os_str().is_empty() {
            String::new()
        } else {
            dir.to_string_lossy().into_owned()
        };
        let mut b = Browser {
            mode,
            dir,
            dir_input,
            entries: Vec::new(),
            name,
            error: None,
            focus_name: true,
            // Closing the File menu can restore its focus on the following frame.
            focus_path: if mode == BrowserMode::Open { 2 } else { 0 },
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            sort_initialized: false,
            selected_entry: None,
            scroll_to_entry: false,
            typeahead: String::new(),
            typeahead_time: None,
        };
        b.refresh();
        b
    }

    pub(crate) fn go(&mut self, dir: PathBuf) {
        self.dir = dir.clone();
        self.dir_input = if dir.as_os_str().is_empty() {
            String::new()
        } else {
            dir.to_string_lossy().into_owned()
        };
        self.refresh();
        self.scroll_to_entry = true;
    }

    pub(crate) fn refresh(&mut self) {
        self.typeahead.clear();
        self.typeahead_time = None;
        self.entries.clear();
        self.selected_entry = None;
        self.error = None;
        if self.dir.as_os_str().is_empty() {
            for c in b'A'..=b'Z' {
                let d = format!("{}:\\", c as char);
                if Path::new(&d).exists() {
                    self.entries.push(BrowserEntry {
                        name: d,
                        is_dir: true,
                        size: None,
                        modified: None,
                    });
                }
            }
            self.sort_entries();
            return;
        }
        if cfg!(windows) || self.dir.parent().is_some_and(|parent| !parent.as_os_str().is_empty()) {
            self.entries.push(BrowserEntry {
                name: "..".to_owned(),
                is_dir: true,
                size: None,
                modified: None,
            });
        }
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for result in rd {
                    let e = match result {
                        Ok(entry) => entry,
                        Err(error) => {
                            self.error = Some(format!("Cannot read some directory entries: {error}"));
                            continue;
                        }
                    };
                    let metadata = match std::fs::metadata(e.path()) {
                        Ok(metadata) => Some(metadata),
                        Err(error) => {
                            self.error = Some(format!("Cannot read metadata for {}: {error}", e.path().display()));
                            None
                        }
                    };
                    let is_dir = metadata.as_ref().is_some_and(|metadata| metadata.is_dir());
                    let modified = metadata.as_ref().and_then(|metadata| match metadata.modified() {
                        Ok(time) => Some(time),
                        Err(error) => {
                            self.error = Some(format!("Cannot read modification date for {}: {error}", e.path().display()));
                            None
                        }
                    });
                    self.entries.push(BrowserEntry {
                        name: e.file_name().to_string_lossy().into_owned(),
                        is_dir,
                        size: metadata.as_ref().filter(|_| !is_dir).map(|metadata| metadata.len()),
                        modified,
                    });
                }
                self.sort_entries();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(crate) fn sort_entries(&mut self) {
        self.entries.sort_by(|a, b| {
            match (a.name == "..", b.name == "..", a.is_dir, b.is_dir) {
                (true, false, _, _) => std::cmp::Ordering::Less,
                (false, true, _, _) => std::cmp::Ordering::Greater,
                (_, _, true, false) => std::cmp::Ordering::Less,
                (_, _, false, true) => std::cmp::Ordering::Greater,
                _ => {
                    let col_cmp = match self.sort_column {
                        SortColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                        SortColumn::Size => a.size.cmp(&b.size),
                        SortColumn::Date => a.modified.cmp(&b.modified),
                    };
                    let col_cmp = if self.sort_direction == SortDirection::Descending {
                        col_cmp.reverse()
                    } else {
                        col_cmp
                    };
                    col_cmp.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                }
            }
        });
    }

    pub(crate) fn up(&mut self) {
        match self.dir.parent() {
            Some(p) if !p.as_os_str().is_empty() => {
                let p = p.to_path_buf();
                self.go(p)
            }
            _ => {
                if cfg!(windows) {
                    self.go(PathBuf::new())
                }
            }
        }
    }

    pub(crate) fn top(&mut self) {
        if cfg!(windows) {
            self.go(PathBuf::new());
        } else {
            self.go(PathBuf::from(std::path::MAIN_SEPARATOR.to_string()));
        }
    }

    pub(crate) fn set_sort(&mut self, column: SortColumn) {
        let selected = self.selected_entry.and_then(|index| self.entries.get(index)).map(|entry| entry.name.clone());
        if self.sort_column == column {
            self.sort_direction = if self.sort_direction == SortDirection::Ascending {
                SortDirection::Descending
            } else {
                SortDirection::Ascending
            };
        } else {
            self.sort_column = column;
            self.sort_direction = SortDirection::Ascending;
        }
        self.sort_entries();
        self.selected_entry = selected.and_then(|name| self.entries.iter().position(|entry| entry.name == name));
        self.scroll_to_entry = self.selected_entry.is_some();
    }
}

pub(crate) fn format_json(text: &str) -> Result<String, serde_json::Error> {
    let _: &serde_json::value::RawValue = serde_json::from_str(text)?;
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            output.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                output.push(c);
            }
            '{' | '[' => {
                output.push(c);
                depth += 1;
                if !chars.clone().find(|c| !c.is_ascii_whitespace())
                    .is_some_and(|next| matches!((c, next), ('{', '}') | ('[', ']')))
                {
                    output.push('\n');
                    output.push_str(&"  ".repeat(depth));
                }
            }
            '}' | ']' => {
                depth -= 1;
                if !matches!(output.chars().last(), Some('{') | Some('[')) {
                    output.push('\n');
                    output.push_str(&"  ".repeat(depth));
                }
                output.push(c);
            }
            ',' => {
                output.push_str(",\n");
                output.push_str(&"  ".repeat(depth));
            }
            ':' => output.push_str(": "),
            ' ' | '\n' | '\r' | '\t' => {}
            _ => output.push(c),
        }
    }
    Ok(output)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnsavedPrompt {
    Close(u64),
    CloseOthers(u64),
    Reload(u64),
    Quit,
}

pub(crate) struct App {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
    pub(crate) next_id: u64,
    pub(crate) recent: Vec<PathBuf>,
    pub(crate) font_size: f32,
    pub(crate) zoom: ZoomState,
    pub(crate) browser: Option<Browser>,
    pub(crate) unsaved_edits: UnsavedEdits,
    pub(crate) unsaved_edits_path: Option<PathBuf>,
    pub(crate) unsaved_prompt: Option<UnsavedPrompt>,
    pub(crate) pending_unsaved_action: Option<UnsavedPrompt>,
    pub(crate) prompt_needs_focus: bool,
    pub(crate) close_after_save: Option<u64>,
    pub(crate) quit_approved: bool,
    pub(crate) message: Option<String>,
    pub(crate) focus_editor: bool,
    pub(crate) filter_history: Vec<String>,
    pub(crate) replace_history: Vec<String>,
    pub(crate) toolbar_icons: Option<Result<ToolbarIcons, String>>,
    pub(crate) background: crate::background::Background,
    pub(crate) about_open: bool,
    #[cfg(windows)]
    pub(crate) transparency: crate::transparency::Transparency,
    pub(crate) light_theme: bool,
    pub(crate) about_icon: Option<Result<egui::TextureHandle, String>>,
    pub(crate) warning_icon: Option<Result<egui::TextureHandle, String>>,
    pub(crate) question_icon: Option<Result<egui::TextureHandle, String>>,
    pub(crate) edit_menu_open: bool,
    pub(crate) clipboard_status: Result<bool, String>,
    #[cfg(windows)]
    pub(crate) launches: Option<std::sync::mpsc::Receiver<Result<crate::single_instance::Launch, String>>>,
    #[cfg(test)]
    pub(crate) clipboard_test_status: Option<Result<bool, String>>,
    pub(crate) window: WindowState,
    pub(crate) window_zoom: Option<f32>,
    pub(crate) last_poll: Instant,
}

// Replaces the tab's contents with the file on disk, discarding unsaved edits.
pub(crate) fn reload_from_disk(tab: &mut Tab, path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let s = String::from_utf8_lossy(&bytes).into_owned();
    tab.crlf = s.contains("\r\n");
    tab.text = (if tab.crlf { s.replace("\r\n", "\n") } else { s }).into();
    tab.saved_text = tab.text.clone();
    tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
    tab.search_highlights.set_revision(tab.text.revision());
    tab.disk_len = bytes.len() as u64;
    tab.dirty = false;
    tab.highlight = None;
    tab.filter.needs_rescan = true;
    true
}

// Appends any complete lines added to the file on disk since the last read.
// Returns true when `text` changed.
pub(crate) fn read_tail(tab: &mut Tab, path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(meta) = std::fs::metadata(path) else { return false };
    let len = meta.len();
    if len == tab.disk_len {
        return false;
    }
    if len < tab.disk_len {
        // File was truncated or replaced: reload from scratch.
        return reload_from_disk(tab, path);
    }
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    if f.seek(SeekFrom::Start(tab.disk_len)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if f.take(len - tab.disk_len).read_to_end(&mut buf).is_err() {
        return false;
    }
    // Consume as much as can be decoded so far; a trailing partial line is shown and completed
    // by later reads. A trailing '\r' is held back so CRLF pairs are never split.
    if tab.crlf && buf.last() == Some(&b'\r') {
        buf.pop();
    }
    let s: String = match std::str::from_utf8(&buf) {
        Ok(s) => s.to_owned(),
        Err(e) if e.error_len().is_none() => {
            buf.truncate(e.valid_up_to());
            String::from_utf8_lossy(&buf).into_owned()
        }
        Err(_) => String::from_utf8_lossy(&buf).into_owned(),
    };
    if buf.is_empty() {
        return false;
    }
    let s = if tab.crlf { s.replace("\r\n", "\n") } else { s };
    let previous_revision = tab.text.revision();
    tab.text.push_str(&s);
    tab.preview.selection.preserve_after_append(previous_revision, tab.text.revision());
    tab.saved_text.push_str(&s);
    tab.disk_len += buf.len() as u64;
    true
}

impl eframe::App for App {
    #[cfg(windows)]
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    // egui low-pass filters discrete wheel notches over several frames. Preceding each wheel
    // event with a Start phase makes egui treat it as direct (unsmoothed) input.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let dropped_files = std::mem::take(&mut raw_input.dropped_files);
        if !dropped_files.is_empty() && !self.about_open && !self.quit_approved && self.unsaved_prompt.is_none()
            && self.pending_unsaved_action.is_none() && self.close_after_save.is_none()
        {
            self.open_dropped_files(dropped_files);
        }
        if !raw_input.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. })) {
            return;
        }
        let events = std::mem::take(&mut raw_input.events);
        for e in events {
            if let egui::Event::MouseWheel { unit, source, modifiers, phase: egui::TouchPhase::Move, .. } = &e {
                raw_input.events.push(egui::Event::MouseWheel {
                    unit: *unit,
                    delta: egui::Vec2::ZERO,
                    phase: egui::TouchPhase::Start,
                    source: *source,
                    modifiers: *modifiers,
                });
            }
            raw_input.events.push(e);
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        save_window(&self.window);
    }
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_close_request(ctx);
        #[cfg(windows)]
        if !self.about_open && !self.quit_approved && self.unsaved_prompt.is_none()
            && self.pending_unsaved_action.is_none() && self.close_after_save.is_none()
        {
            self.handle_launches();
        }
        self.handle_shortcuts(ctx);
        let zoom = ctx.input(|i| i.zoom_delta());
        let ui_zoom = ctx.zoom_factor();
        if ctx.input(|i| update_window_state(&mut self.window, i.viewport(), ui_zoom, &mut self.window_zoom)) {
            ctx.request_repaint();
        }
        if !self.about_open && zoom != 1.0 {
            self.font_size = (self.font_size * zoom).clamp(6.0, 96.0);
        }
        if let Err(error) = self.zoom.update(ctx) {
            self.message = Some(format!("Cannot save UI zoom: {error}"));
        }
        if self.browser.is_none() {
            let tab_tail = self.tabs[self.active].tail;
            let poll = self.last_poll.elapsed() >= TAIL_POLL;
            if poll {
                self.last_poll = Instant::now();
            }
            if self.tabs[self.active].filter_open || tab_tail {
                self.update_filter(poll);
            }
            if tab_tail {
                ctx.request_repaint_after(TAIL_POLL);
            }
            if self.tabs.iter().any(|t| t.tail) {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show_ui(root);
    }
}

impl App {
    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.about_open || self.quit_approved || self.unsaved_prompt.is_some()
            || self.pending_unsaved_action.is_some() || self.close_after_save.is_some()
        {
            return;
        }
        self.tab_shortcuts(ctx);
        self.close_shortcut(ctx);
        if self.unsaved_prompt.is_some() || self.pending_unsaved_action.is_some() {
            ctx.request_repaint();
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
            self.browser = None;
            self.new_tab(None, String::new(), false, 0);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.open_browser();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save();
        }
        self.view_shortcuts(ctx);
        self.goto_shortcut(ctx);
        if ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::F5) | i.consume_key(Modifiers::COMMAND, Key::R)
        }) {
            self.request_reload();
            if self.pending_unsaved_action.is_some() {
                ctx.request_repaint();
            }
        }
        if self.unsaved_prompt.is_none() && self.pending_unsaved_action.is_none() && ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::F4) | i.consume_key(Modifiers::COMMAND, Key::F)
        }) {
            self.toggle_filter();
        }
    }

    pub(crate) fn view_opacity(&self) -> u8 {
        #[cfg(windows)]
        { self.transparency.opacity() }
        #[cfg(not(windows))]
        { 255 }
    }

    pub(crate) fn show_ui(&mut self, root: &mut egui::Ui) {
        if self.about_open || self.quit_approved || self.unsaved_prompt.is_some() {
            if self.unsaved_prompt.is_some() {
                self.prepare_unsaved_prompt(root.ctx());
            }
            // The modal backdrop dims the UI; disabling it must not fade the window itself.
            let opacity = root.opacity();
            root.disable();
            root.set_opacity(opacity);
        }
        #[cfg(windows)]
        let seam_underlay = root.painter().add(egui::Shape::Noop);
        let menu = egui::Panel::top("menu").show(root, |ui| {
            if self.close_after_save.is_some() {
                let opacity = ui.opacity();
                ui.disable();
                ui.set_opacity(opacity);
            }
            self.menu_bar(ui);
        });
        #[cfg(windows)]
        let mut seams = vec![menu.response.rect.bottom()];
        #[cfg(not(windows))]
        let _ = menu;
        let browser_visible = self.browser.is_some();
        if !browser_visible {
            let tabs = egui::Panel::top("tabs").show(root, |ui| self.tab_bar(ui));
            let toolbar = egui::Panel::top("view_toolbar").show(root, |ui| self.view_toolbar(ui));
            #[cfg(windows)]
            seams.extend([tabs.response.rect.bottom(), toolbar.response.rect.bottom()]);
            #[cfg(not(windows))]
            let _ = (tabs, toolbar);
        }
        let status = egui::Panel::bottom("status").show(root, |ui| self.status_ui(ui));
        #[cfg(windows)]
        seams.push(status.response.rect.top());
        let shown_status = status.inner;
        #[cfg(windows)]
        {
            let bounds = root.ctx().content_rect().intersect(root.clip_rect());
            let margin = 1.0 + 2.0 / root.ctx().pixels_per_point();
            root.painter().set(seam_underlay, egui::Shape::Vec(seams.into_iter().map(|y| {
                egui::Shape::rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(bounds.left(), y - margin),
                        egui::pos2(bounds.right(), y + margin),
                    ),
                    0.0,
                    root.visuals().panel_fill,
                )
            }).collect()));
        }
        if self.tabs[self.active].goto_open && self.browser.is_none() {
            egui::Panel::bottom(("goto", self.tabs[self.active].id)).show(root, |ui| self.goto_ui(ui));
        }
        if self.tabs[self.active].filter_open && self.browser.is_none() {
            let mut panel = egui::Panel::bottom(("filter", self.tabs[self.active].id))
                .resizable(true)
                .default_size(260.0)
                .min_size(60.0);
            if self.view_opacity() < 255 {
                panel = panel.frame(egui::Frame::side_top_panel(root.style()).fill(Color32::TRANSPARENT));
            }
            panel.show(root, |ui| self.filter_ui(ui));
        }
        let mut panel = egui::CentralPanel::default();
        if self.browser.is_none() && self.view_opacity() < 255 {
            panel = panel.frame(egui::Frame::central_panel(root.style()).fill(Color32::TRANSPARENT));
        }
        panel.show(root, |ui| {
            if self.browser.is_some() {
                self.browser_ui(ui);
            } else {
                self.editor_ui(ui);
            }
        });
        if browser_visible && self.browser.is_none() {
            root.ctx().request_repaint();
        }
        if self.browser.is_none() && self.virtual_status() != shown_status {
            root.ctx().request_repaint();
        }
        self.finish_pending_unsaved_action(root.ctx());
        if !self.quit_approved && self.unsaved_prompt.is_none() && self.close_after_save.is_none() {
            #[cfg(windows)]
            if !self.about_open {
                self.transparency_ui(root.ctx());
            }
            self.about_ui(root.ctx());
        }
        self.unsaved_prompt_ui(root.ctx());
    }
}

impl App {
    fn virtual_status(&mut self) -> (usize, Option<(usize, usize)>) {
        let tab = &mut self.tabs[self.active];
        let total = tab.text.line_count();
        let caret = tab.preview.selection.caret_position(&mut tab.text);
        (total, caret)
    }

    pub(crate) fn status_ui(&mut self, ui: &mut egui::Ui) -> (usize, Option<(usize, usize)>) {
        let virtual_status = self.virtual_status();
        ui.horizontal(|ui| {
            let (total, caret) = virtual_status;
            let (line, column) = caret.map_or(("-".to_owned(), "-".to_owned()), |(line, column)| {
                (line.to_string(), column.to_string())
            });
            ui.label(format!("Lines: {total}    Ln: {line}    Col: {column}"));
            if let Some(m) = &self.message {
                ui.colored_label(Color32::LIGHT_RED, m);
            }
        });
        virtual_status
    }

    #[cfg(windows)]
    pub(crate) fn handle_launches(&mut self) {
        while let Some(result) = self.launches.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
            match result {
                Ok(launch) => {
                    if let Some(error) = launch.error {
                        self.message = Some(error);
                    } else if let Some(path) = launch.file {
                        self.browser = None;
                        self.open_startup_file(path, launch.tail);
                    }
                    if let Some(error) = launch.focus_error {
                        self.message = Some(match self.message.take() {
                            Some(message) => format!("{message}; {error}"),
                            None => error,
                        });
                    }
                }
                Err(error) => self.message = Some(error),
            }
        }
    }

    pub(crate) fn toggle_tail(&mut self) {
        let tab = &mut self.tabs[self.active];
        if tab.tail {
            tab.tail = false;
        } else {
            if let Some(path) = tab.path.clone() {
                if !reload_from_disk(tab, &path) {
                    self.message = Some(format!("Cannot reload {}", path.display()));
                    return;
                }
            }
            tab.tail = true;
            tab.scroll_to_end = true;
        }
    }

    pub(crate) fn view_shortcuts(&mut self, ctx: &egui::Context) {
        if self.browser.is_none() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::D)) {
                let tab = &mut self.tabs[self.active];
                tab.word_wrap = !tab.word_wrap;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)) {
                let tab = &mut self.tabs[self.active];
                tab.hidden_chars = !tab.hidden_chars;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
                self.toggle_tail();
            }
        }
    }

    pub(crate) fn close_shortcut(&mut self, ctx: &egui::Context) {
        if self.browser.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) {
            self.request_close_tab(self.active);
        }
    }

    pub(crate) fn goto_shortcut(&mut self, ctx: &egui::Context) {
        if self.browser.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G)) {
            self.open_goto();
        }
    }

    pub(crate) fn open_goto(&mut self) {
        let tab = &mut self.tabs[self.active];
        tab.goto_open = true;
        tab.goto_text.clear();
        tab.focus_goto = true;
        self.focus_editor = false;
    }

    pub(crate) fn tab_shortcuts(&mut self, ctx: &egui::Context) {
        let steps = ctx.input_mut(|input| {
            let mut steps = Vec::new();
            input.events.retain(|event| {
                if let egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } = event {
                    if modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd {
                        steps.push(modifiers.shift);
                        return false;
                    }
                }
                true
            });
            steps
        });
        if self.tabs.len() < 2 {
            return;
        }
        for backwards in steps {
            let next = if backwards {
                if self.active == 0 { self.tabs.len() - 1 } else { self.active - 1 }
            } else {
                (self.active + 1) % self.tabs.len()
            };
            self.select_tab(next);
        }
    }

    pub(crate) fn select_tab(&mut self, index: usize) {
        self.active = index;
        self.browser = None;
        self.focus_editor = true;
    }

    pub(crate) fn new(cc: &eframe::CreationContext<'_>, file: Option<PathBuf>, tail: bool) -> Self {
        #[cfg(windows)]
        let font_error = crate::editor::configure_font(&cc.egui_ctx).err();
        let light_theme = load_light_theme();
        cc.egui_ctx.set_visuals(theme_visuals(light_theme));
        cc.egui_ctx.all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
        let (zoom, zoom_error) = ZoomState::load(&cc.egui_ctx, recent_file().map(|path| path.with_file_name("zoom.txt")));
        let unsaved_edits_path = recent_file().map(|path| path.with_file_name("unsaved-edits.txt"));
        let unsaved_setting = unsaved_edits_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_unsaved_edits);
        let (unsaved_edits, unsaved_error) = match unsaved_setting {
            Ok(choice) => (choice, None),
            Err(error) => (UnsavedEdits::PromptToSave, Some(format!("Cannot restore unsaved edits setting: {error}"))),
        };
        let message = match (zoom_error, unsaved_error) {
            (Some(a), Some(b)) => Some(format!("{a}; {b}")),
            (a, b) => a.or(b),
        };
        let mut app = App {
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            recent: load_recent(),
            font_size: DEFAULT_FONT_SIZE,
            zoom,
            browser: None,
            unsaved_edits,
            unsaved_edits_path,
            unsaved_prompt: None,
            pending_unsaved_action: None,
            prompt_needs_focus: false,
            close_after_save: None,
            quit_approved: false,
            message,
            focus_editor: true,
            filter_history: Vec::new(),
            replace_history: Vec::new(),
            toolbar_icons: None,
            background: crate::background::Background::default(),
            about_open: false,
            #[cfg(windows)]
            transparency: crate::transparency::Transparency::new(),
            light_theme: light_theme,
            about_icon: None,
            warning_icon: None,
            question_icon: None,
            edit_menu_open: false,
            clipboard_status: Ok(false),
            #[cfg(windows)]
            launches: None,
            #[cfg(test)]
            clipboard_test_status: None,
            window: load_window().unwrap_or(WindowState {
                pos: None,
                size: egui::vec2(1000.0, 700.0),
                maximized: false,
            }),
            window_zoom: None,
            last_poll: Instant::now(),
        };
        if let Some(p) = file {
            app.open_startup_file(p, tail);
        }
        if app.tabs.is_empty() {
            app.new_tab(None, String::new(), false, 0);
        }
        #[cfg(windows)]
        if let Some(error) = font_error {
            let error = format!("Cannot load Consolas; using the default font: {error}");
            app.message = Some(match app.message.take() {
                Some(message) => format!("{message}; {error}"),
                None => error,
            });
        }
        if let Err(error) = app.background.restore(&cc.egui_ctx) {
            let error = format!("Cannot restore background: {error}");
            app.message = Some(match app.message.take() {
                Some(message) => format!("{message}; {error}"),
                None => error,
            });
        }
        app
    }

    pub(crate) fn open_startup_file(&mut self, path: PathBuf, tail: bool) {
        self.message = None;
        self.open_path(path);
        if tail && self.message.is_none() && !self.tabs.is_empty() && !self.tabs[self.active].tail {
            self.toggle_tail();
        }
    }

    pub(crate) fn new_tab(&mut self, path: Option<PathBuf>, text: String, crlf: bool, disk_len: u64) {
        self.tabs.push(Tab {
            id: self.next_id,
            path,
            saved_text: text.clone(),
            text: text.into(),
            crlf,
            disk_len,
            dirty: false,
            filter: FilterState::default(),
            search_highlights: SearchHighlights::default(),
            highlight_color: HighlightColor::default(),
            highlight: None,
            scroll_to_highlight: false,
            goto_open: false,
            goto_text: String::new(),
            focus_goto: false,
            goto_line: None,
            scroll_to_goto: None,
            filter_open: false,
            filter_text: String::new(),
            replace_text: String::new(),
            case_sensitive: false,
            special_chars: false,
            applied: (String::new(), false, false),
            focus_filter: false,
            word_wrap: false,
            hidden_chars: false,
            tail: false,
            scroll_to_end: false,
            preview: VirtualPreviewState::default(),
        });
        self.next_id += 1;
        self.active = self.tabs.len() - 1;
        self.focus_editor = true;
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&path)) {
            self.active = i;
            self.focus_editor = true;
            self.add_recent(path);
            return;
        }
        let (text, crlf, len) = if path.exists() {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let len = bytes.len() as u64;
                    let s = String::from_utf8_lossy(&bytes).into_owned();
                    if s.contains("\r\n") {
                        (s.replace("\r\n", "\n"), true, len)
                    } else {
                        (s, false, len)
                    }
                }
                Err(e) => {
                    self.message = Some(format!("Cannot open {}: {e}", path.display()));
                    return;
                }
            }
        } else {
            (String::new(), false, 0)
        };
        // Replace a pristine empty untitled tab instead of stacking on it.
        if self.tabs.len() == 1 && self.tabs[0].path.is_none() && self.tabs[0].text.is_empty() {
            self.tabs.clear();
        }
        self.add_recent(path.clone());
        self.new_tab(Some(path), text, crlf, len);
        self.message = None;
    }

    pub(crate) fn open_dropped_files(&mut self, files: Vec<egui::DroppedFileHandle>) {
        let mut errors = Vec::new();
        for file in files {
            let path = file.path();
            if path.as_os_str().is_empty() {
                errors.push("Dropped file has no local path".to_owned());
                continue;
            }
            match std::fs::metadata(path) {
                Ok(metadata) if metadata.is_file() => {
                    self.browser = None;
                    self.message = None;
                    self.open_path(path.to_path_buf());
                    if let Some(error) = self.message.take() {
                        errors.push(error);
                    }
                }
                Ok(_) => errors.push(format!("Cannot open {}: not a regular file", path.display())),
                Err(error) => errors.push(format!("Cannot open {}: {error}", path.display())),
            }
        }
        if !errors.is_empty() {
            self.message = Some(errors.join("; "));
        }
    }

    pub(crate) fn add_recent(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
        #[cfg(not(test))]
        if let Some(f) = recent_file() {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let s: Vec<String> = self.recent.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let _ = std::fs::write(f, s.join("\n"));
        }
    }

    pub(crate) fn write_tab(&mut self, idx: usize, path: PathBuf) -> bool {
        let path = std::path::absolute(&path).unwrap_or(path);
        let tab = &mut self.tabs[idx];
        let data = if tab.crlf { tab.text.replace('\n', "\r\n") } else { tab.text.clone() };
        match std::fs::write(&path, &data) {
            Ok(()) => {
                tab.path = Some(path.clone());
                tab.dirty = false;
                tab.saved_text = tab.text.clone();
                tab.disk_len = data.len() as u64;
                tab.filter.needs_rescan = true;
                self.message = None;
                self.add_recent(path);
                true
            }
            Err(e) => {
                self.message = Some(format!("Cannot save {}: {e}", path.display()));
                false
            }
        }
    }

    pub(crate) fn save(&mut self) {
        match self.tabs[self.active].path.clone() {
            Some(p) => { self.write_tab(self.active, p); }
            None => self.save_as(),
        }
    }

    pub(crate) fn start_dir(&self) -> PathBuf {
        self.tabs
            .get(self.active)
            .and_then(|t| t.path.as_ref())
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    pub(crate) fn open_browser(&mut self) {
        self.browser = Some(Browser::new(BrowserMode::Open, self.start_dir(), String::new()));
    }

    pub(crate) fn save_as(&mut self) {
        let name = self.tabs[self.active].title();
        self.browser = Some(Browser::new(BrowserMode::SaveAs, self.start_dir(), name));
    }

    pub(crate) fn close_browser(&mut self) {
        self.browser = None;
        self.close_after_save = None;
        self.focus_editor = true;
    }

    pub(crate) fn reload(&mut self) {
        let tab = &self.tabs[self.active];
        if tab.path.is_none() {
            return;
        }

        if self.unsaved_edits == UnsavedEdits::PromptToSave && tab.dirty {
            self.start_unsaved_prompt(UnsavedPrompt::Reload(tab.id));
            return;
        }
        self.reload_tab(self.active);
    }

    pub(crate) fn request_reload(&mut self) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave && self.tabs[self.active].path.is_some() {
            self.pending_unsaved_action = Some(UnsavedPrompt::Reload(self.tabs[self.active].id));
        } else {
            self.reload();
        }
    }

    fn reload_tab(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        let Some(path) = tab.path.clone() else { return };
        if !reload_from_disk(tab, &path) {
            self.message = Some(format!("Cannot reload {}", path.display()));
        } else {
            self.message = None;
            self.focus_editor = true;
        }
    }

    pub(crate) fn toggle_filter(&mut self) {
        let tab = &mut self.tabs[self.active];
        tab.filter_open = !tab.filter_open;
        if tab.filter_open {
            tab.focus_filter = true;
        } else {
            self.focus_editor = true;
        }
    }

    pub(crate) fn replace_tab_text(&mut self, text: String) {
        let tab = &mut self.tabs[self.active];
        if text == tab.text {
            return;
        }
        if let Err(error) = crate::preview_selection::replace_document(tab, text) {
            self.message = Some(error.to_owned());
            return;
        }
        self.focus_editor = true;
    }

    pub(crate) fn replace_all(&mut self) {
        let tab = &self.tabs[self.active];
        if tab.tail {
            return;
        }
        if !tab.filter_text.is_empty() {
            remember_history(&mut self.replace_history, &tab.replace_text);
        }
        if let Some(text) = replace_matches(&tab.text, &tab.filter_text, &tab.replace_text, tab.case_sensitive, tab.special_chars) {
            self.replace_tab_text(text);
            self.update_filter(false);
        }
    }

    pub(crate) fn format_current_json(&mut self) {
        let tab = &self.tabs[self.active];
        if tab.tail || self.browser.is_some() {
            return;
        }
        match format_json(&tab.text) {
            Ok(formatted) => {
                self.message = None;
                self.replace_tab_text(formatted);
            }
            Err(error) => self.message = Some(format!("Cannot format JSON: {error}")),
        }
    }

    pub(crate) fn apply_search(&mut self) {
        let tab = &mut self.tabs[self.active];
        let text = tab.filter_text.clone();
        remember_history(&mut self.filter_history, &text);
        tab.applied = (text, tab.case_sensitive, tab.special_chars);
        tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
        tab.search_highlights.set_revision(tab.text.revision());
        tab.filter.applied = None;
        self.update_filter(false);
    }

    // Keeps the active tab's filter results current; with `poll_disk` it also tails the file.
    pub(crate) fn update_filter(&mut self, poll_disk: bool) {
        let tab = &mut self.tabs[self.active];
        let filter_open = tab.filter_open;
        let applied = tab.applied.clone();
        let tailing = tab.tail;

        let mut disk_changed = false;
        if poll_disk && tailing {
            if let Some(path) = tab.path.clone() {
                disk_changed = read_tail(tab, &path);
            }
        }
        if disk_changed {
            tab.scroll_to_end = true;
            tab.search_highlights.tailed(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
            tab.search_highlights.set_revision(tab.text.revision());
        }
        if !filter_open {
            return;
        }

        let mut full = tab.filter.applied.as_ref() != Some(&applied);
        if tailing && tab.filter.needs_rescan {
            full = true;
        }
        tab.filter.needs_rescan = false;
        if full {
            tab.filter = FilterState { applied: Some(applied.clone()), ..Default::default() };
            tab.filter.scan(&tab.text, &applied.0, applied.1, applied.2);
        } else if disk_changed {
            tab.filter.scan(&tab.text, &applied.0, applied.1, applied.2);
        }
    }

    pub(crate) fn close_tab(&mut self, i: usize) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave && self.tabs[i].dirty {
            self.start_unsaved_prompt(UnsavedPrompt::Close(self.tabs[i].id));
            return;
        }
        self.close_tab_now(i);
    }

    pub(crate) fn request_close_tab(&mut self, i: usize) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave {
            self.pending_unsaved_action = Some(UnsavedPrompt::Close(self.tabs[i].id));
        } else {
            self.close_tab(i);
        }
    }

    fn close_tab_now(&mut self, i: usize) {
        self.tabs.remove(i);
        self.browser = None;
        if self.tabs.is_empty() {
            self.new_tab(None, String::new(), false, 0);
        } else if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus_editor = true;
    }

    pub(crate) fn close_other_tabs(&mut self, keep: usize) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave
            && self.tabs.iter().enumerate().any(|(i, tab)| i != keep && tab.dirty)
        {
            self.start_unsaved_prompt(UnsavedPrompt::CloseOthers(self.tabs[keep].id));
            return;
        }
        self.close_other_tabs_now(keep);
    }

    pub(crate) fn request_close_other_tabs(&mut self, keep: usize) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave {
            self.pending_unsaved_action = Some(UnsavedPrompt::CloseOthers(self.tabs[keep].id));
        } else {
            self.close_other_tabs(keep);
        }
    }

    fn close_other_tabs_now(&mut self, keep: usize) {
        let tab = self.tabs.remove(keep);
        self.tabs.clear();
        self.tabs.push(tab);
        self.active = 0;
        self.browser = None;
        self.focus_editor = true;
    }

    pub(crate) fn set_unsaved_edits(&mut self, choice: UnsavedEdits) {
        let result = self.unsaved_edits_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(|path| save_unsaved_edits(path, choice));
        match result {
            Ok(()) => {
                self.unsaved_edits = choice;
                self.message = None;
            }
            Err(error) => self.message = Some(format!("Cannot save unsaved edits setting: {error}")),
        }
    }

    fn start_unsaved_prompt(&mut self, prompt: UnsavedPrompt) {
        self.unsaved_prompt = Some(prompt);
        self.prompt_needs_focus = true;
        self.focus_editor = false;
    }

    pub(crate) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested())
            && !self.quit_approved
            && self.unsaved_edits == UnsavedEdits::PromptToSave
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.unsaved_prompt != Some(UnsavedPrompt::Quit) {
                self.pending_unsaved_action = Some(UnsavedPrompt::Quit);
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn finish_pending_unsaved_action(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_unsaved_action.take() else { return };
        // Resolve after the editor has applied input from the same frame.
        ctx.request_repaint();
        match action {
            UnsavedPrompt::Close(id) => {
                if let Some(index) = self.unsaved_tab_index(id) {
                    self.close_tab(index);
                }
            }
            UnsavedPrompt::CloseOthers(id) => {
                if let Some(index) = self.unsaved_tab_index(id) {
                    self.close_other_tabs(index);
                }
            }
            UnsavedPrompt::Reload(id) => {
                if let Some(index) = self.unsaved_tab_index(id) {
                    if self.tabs[index].dirty {
                        self.start_unsaved_prompt(UnsavedPrompt::Reload(id));
                    } else {
                        self.reload_tab(index);
                    }
                }
            }
            UnsavedPrompt::Quit => {
                if self.tabs.iter().any(|tab| tab.dirty) {
                    self.start_unsaved_prompt(UnsavedPrompt::Quit);
                } else {
                    self.quit_approved = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn unsaved_tab_index(&mut self, id: u64) -> Option<usize> {
        let index = self.tabs.iter().position(|tab| tab.id == id);
        if index.is_none() {
            self.message = Some("Cannot complete the unsaved edits action: file is no longer open".into());
        }
        index
    }

    fn prepare_unsaved_prompt(&self, ctx: &egui::Context) {
        if self.prompt_needs_focus {
            egui::Popup::close_all(ctx);
            ctx.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
    }

    pub(crate) fn unsaved_prompt_ui(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.unsaved_prompt else { return };
        let message = match prompt {
            UnsavedPrompt::Close(id) => {
                let Some(index) = self.unsaved_tab_index(id) else {
                    self.unsaved_prompt = None;
                    return;
                };
                format!("Save changes to {}?", self.tabs[index].title())
            }
            UnsavedPrompt::Reload(_) => "This file has unsaved changes, discard or cancel?".to_owned(),
            UnsavedPrompt::CloseOthers(_) | UnsavedPrompt::Quit => {
                let count = self.tabs.iter().filter(|tab| {
                    tab.dirty && !matches!(prompt, UnsavedPrompt::CloseOthers(id) if tab.id == id)
                }).count();
                format!("{count} file(s) have unsaved changes, discard or cancel?")
            }
        };
        self.prepare_unsaved_prompt(ctx);
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;
        let icon = self.question_icon.get_or_insert_with(|| {
            load_icon(ctx, "question", include_bytes!("assets/question.png"))
        });
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(0);
        egui::Modal::new(egui::Id::unique("unsaved_edits_prompt")).frame(frame).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 32.0).clamp(0.0, 360.0));
            egui::Frame::NONE
                .fill(ui.visuals().widgets.open.weak_bg_fill)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    let size = egui::TextStyle::Heading.resolve(ui.style()).size * 1.3;
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), size + 4.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.heading("Unsaved changes");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let button = egui::Button::new(egui::RichText::new("×").size(size))
                                    .frame(false).min_size(egui::vec2(size + 4.0, size + 4.0));
                                cancel |= ui.add(button).on_hover_text("Close").clicked();
                            });
                        },
                    );
                });
            egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Ok(icon) = &*icon {
                        let native = icon.size_vec2();
                        ui.image((icon.id(), native * (32.0 / native.x.max(native.y))));
                    }
                    let text = egui::RichText::new(message).color(ui.visuals().strong_text_color());
                    ui.add(egui::Label::new(text).wrap());
                });
                if let Err(error) = &*icon {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if matches!(prompt, UnsavedPrompt::Close(_)) && ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Discard changes").clicked() {
                        discard = true;
                    }
                    let response = ui.button("Cancel");
                    if self.prompt_needs_focus {
                        response.request_focus();
                    }
                    cancel |= response.clicked();
                });
            });
        });
        self.prompt_needs_focus = false;
        if cancel || ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.unsaved_prompt = None;
            self.focus_editor = self.browser.is_none();
        } else if save {
            self.unsaved_prompt = None;
            if let UnsavedPrompt::Close(id) = prompt {
                if let Some(index) = self.unsaved_tab_index(id) {
                    if let Some(path) = self.tabs[index].path.clone() {
                        if self.write_tab(index, path) {
                            self.close_tab_now(index);
                        } else {
                            self.focus_editor = true;
                        }
                    } else {
                        self.select_tab(index);
                        self.save_as();
                        self.close_after_save = Some(id);
                    }
                }
            }
        } else if discard {
            self.unsaved_prompt = None;
            match prompt {
                UnsavedPrompt::Close(id) => {
                    if let Some(index) = self.unsaved_tab_index(id) {
                        self.close_tab_now(index);
                    }
                }
                UnsavedPrompt::CloseOthers(id) => {
                    if let Some(index) = self.unsaved_tab_index(id) {
                        self.close_other_tabs_now(index);
                    }
                }
                UnsavedPrompt::Reload(id) => {
                    if let Some(index) = self.unsaved_tab_index(id) {
                        self.reload_tab(index);
                    }
                }
                UnsavedPrompt::Quit => {
                    self.quit_approved = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    pub(crate) fn close_saved_tab(&mut self, id: u64) {
        if let Some(index) = self.unsaved_tab_index(id) {
            self.close_tab_now(index);
        }
    }
}
