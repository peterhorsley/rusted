use crate::document::DocumentText;
use crate::search::*;
use crate::settings::*;
use crate::toolbar::*;
use crate::wrapped_preview::VirtualPreviewState;
use eframe::egui::{self, Color32, Key, Modifiers};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

pub(crate) const DEFAULT_FONT_SIZE: f32 = 14.0;

pub(crate) const APP_ICON: &[u8] = include_bytes!("assets/app.png");

pub(crate) const MAX_FILTER_HISTORY: usize = 10;

pub(crate) const TAIL_POLL: Duration = Duration::from_millis(400);
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
const SAVE_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(windows)]
const UP_TO_DATE_NOTICE: Duration = Duration::from_secs(5);

pub(crate) struct PendingSave {
    tab_id: u64,
    sequence: u64,
    path: PathBuf,
    text: String,
    receiver: Receiver<std::io::Result<u64>>,
    deadline: Instant,
    timed_out: bool,
    close_on_success: bool,
}
struct LoadedFile {
    text: DocumentText,
    saved_text: String,
    crlf: bool,
    disk_len: u64,
    // The file does not exist yet; it is created on the first save.
    new_file: bool,
}

enum FileState {
    Ready,
    Loading {
        receiver: Receiver<FileLoadEvent>,
        started: Instant,
        deadline: Instant,
        reading: bool,
        tail: bool,
        dots: usize,
    },
    Failed,
}

enum FileLoadEvent {
    ReadFinished(Instant),
    Finished(std::io::Result<LoadedFile>),
    Binary,
}

enum TailUpdate {
    Unchanged,
    Reload(LoadedFile),
    Append { text: String, bytes: u64 },
}

struct TailRead {
    receiver: Receiver<std::io::Result<TailUpdate>>,
    disk_len: u64,
    path: PathBuf,
}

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
    // Opened from a path that does not exist on disk yet; stays unsaved until it is written.
    pub(crate) new_file: bool,
    pub(crate) message: Option<String>,
    saved_sequence: u64,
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
    pub(crate) tail_error: Option<String>,
    pub(crate) scroll_to_end: bool,
    pub(crate) preview: VirtualPreviewState,
    file_state: FileState,
    tail_read: Option<TailRead>,
}

impl Tab {
    pub(crate) fn file_ready(&self) -> bool {
        matches!(self.file_state, FileState::Ready)
    }

    pub(crate) fn tail_requested(&self) -> bool {
        self.tail || matches!(self.file_state, FileState::Loading { tail: true, .. })
    }

    pub(crate) fn load_status_color(&self, light: bool) -> Option<Color32> {
        match self.file_state {
            FileState::Loading { .. } => Some(if light { Color32::from_rgb(0, 55, 160) } else { Color32::LIGHT_BLUE }),
            FileState::Failed => Some(if light { Color32::from_rgb(160, 0, 0) } else { Color32::LIGHT_RED }),
            FileState::Ready => None,
        }
    }

    fn fail_load(&mut self, error: impl std::fmt::Display) {
        let path = self.path.as_ref().expect("loading tab has a path");
        app_log!("Failed to load {}: {error}", path.display());
        self.text = format!("Failed to load {}, check the path is accessible.\n{error}", path.display()).into();
        self.saved_text = self.text.clone();
        self.file_state = FileState::Failed;
    }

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

pub(crate) struct NewFolderPrompt {
    pub(crate) parent: PathBuf,
    pub(crate) name: String,
    pub(crate) error: Option<String>,
    pub(crate) needs_focus: bool,
    pub(crate) creating: Option<(PathBuf, Receiver<std::io::Result<()>>)>,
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
    // Save mode edits one combined path; it is kept in step with `dir_input` and `name`.
    pub(crate) path_input: String,
    pub(crate) path_synced: (String, String),
    pub(crate) focus_path: u8,
    pub(crate) sort_column: SortColumn,
    pub(crate) sort_direction: SortDirection,
    pub(crate) sort_initialized: bool,
    pub(crate) selected_entry: Option<usize>,
    pub(crate) scroll_to_entry: bool,
    pub(crate) typeahead: String,
    pub(crate) typeahead_time: Option<f64>,
    pub(crate) new_folder: Option<NewFolderPrompt>,
    pub(crate) listing: Option<(Instant, Receiver<Browser>)>,
    pub(crate) dir_valid: bool,
    pub(crate) probe: Option<(PathBuf, Instant, Receiver<std::io::Result<std::fs::Metadata>>)>,
    pub(crate) probe_due: Option<Instant>,
    pub(crate) probe_retry: Option<Instant>,
    // An existing file confirmed by the background probe for the path typed in Open mode.
    pub(crate) file_target: Option<PathBuf>,
    // Set when Enter was pressed before the probe finished; opens the file once it is confirmed.
    pub(crate) open_on_probe: bool,
}

// Probing each drive letter with Path::exists can block for many seconds on disconnected network drives,
// so Windows reports the mounted drives as a bitmask instead.
#[cfg(windows)]
fn drive_roots() -> Vec<String> {
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8).filter(|bit| mask & (1 << bit) != 0).map(|bit| format!("{}:\\", (b'A' + bit) as char)).collect()
}

#[cfg(not(windows))]
fn drive_roots() -> Vec<String> {
    (b'A'..=b'Z').map(|c| format!("{}:\\", c as char)).filter(|d| Path::new(d).exists()).collect()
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
            focus_name: false,
            path_input: String::new(),
            path_synced: Default::default(),
            // Closing the File menu can restore its focus on the following frame.
            focus_path: 2,
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            sort_initialized: false,
            selected_entry: None,
            scroll_to_entry: false,
            typeahead: String::new(),
            typeahead_time: None,
            new_folder: None,
            listing: None,
            dir_valid: false,
            probe: None,
            probe_due: None,
            probe_retry: None,
            file_target: None,
            open_on_probe: false,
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
        self.refresh_with(true);
        self.scroll_to_entry = true;
    }

    pub(crate) fn refresh(&mut self) {
        self.refresh_with(self.mode == BrowserMode::SaveAs);
    }

    // Listing a slow or disconnected network location can block for a long time, so navigation lists in the background.
    fn refresh_with(&mut self, background: bool) {
        self.typeahead.clear();
        self.typeahead_time = None;
        self.entries.clear();
        self.selected_entry = None;
        self.error = None;
        self.dir_valid = false;
        if background && (self.mode == BrowserMode::SaveAs || !self.dir.as_os_str().is_empty()) {
            let dir = self.dir.clone();
            let (sender, receiver) = mpsc::channel();
            match std::thread::Builder::new().name("directory-list".into()).spawn(move || {
                let browser = Browser::new(BrowserMode::Open, dir, String::new());
                let _ = sender.send(browser);
            }) {
                Ok(_) => self.listing = Some((Instant::now() + SAVE_TIMEOUT, receiver)),
                Err(error) => {
                    self.listing = None;
                    self.error = Some(format!("Cannot start directory listing: {error}"));
                }
            }
            return;
        }
        if self.dir.as_os_str().is_empty() {
            self.dir_valid = true;
            for d in drive_roots() {
                self.entries.push(BrowserEntry {
                    name: d,
                    is_dir: true,
                    size: None,
                    modified: None,
                });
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
                self.dir_valid = true;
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

    pub(crate) fn path_changed(&mut self) {
        self.probe_retry = None;
        self.probe_due = Some(Instant::now() + Duration::from_millis(250));
    }

    pub(crate) fn poll_new_folder(&mut self) {
        let Some(prompt) = self.new_folder.as_mut() else { return };
        let Some((path, receiver)) = &prompt.creating else { return };
        match receiver.try_recv() {
            Ok(Ok(())) => {
                let path = path.clone();
                self.new_folder = None;
                self.go(path);
                self.focus_name = true;
            }
            Ok(Err(error)) => {
                prompt.error = Some(format!("Cannot create folder {}: {error}", path.display()));
                prompt.creating = None;
                self.refresh();
            }
            Err(TryRecvError::Disconnected) => {
                prompt.error = Some("Folder creation worker stopped unexpectedly".into());
                prompt.creating = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    pub(crate) fn poll_directory(&mut self, ctx: &egui::Context) {
        if let Some((deadline, receiver)) = &self.listing {
            match receiver.try_recv() {
                Ok(result) => {
                    self.entries = result.entries;
                    self.error = result.error;
                    self.dir_valid = result.dir_valid;
                    self.listing = None;
                    self.sort_entries();
                    if self.entries.is_empty() {
                        self.selected_entry = None;
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.listing = None;
                    self.error = Some("Directory listing stopped unexpectedly".into());
                }
                Err(TryRecvError::Empty) if Instant::now() >= *deadline => {
                    self.listing = None;
                    self.error = Some(format!("Directory listing for {} timed out", self.dir.display()));
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if let Some((path, deadline, receiver)) = &self.probe {
            match receiver.try_recv() {
                Ok(Ok(metadata)) => {
                    let path = path.clone();
                    self.probe = None;
                    if metadata.is_dir() && Path::new(&self.dir_input) == path {
                        self.go(path);
                        ctx.request_repaint_after(Duration::from_millis(100));
                    } else if Path::new(&self.dir_input) == path {
                        if self.mode == BrowserMode::Open && metadata.is_file() {
                            self.error = None;
                            self.file_target = Some(path);
                        } else {
                            self.open_on_probe = false;
                            self.probe_retry = Some(Instant::now() + Duration::from_secs(1));
                        }
                        ctx.request_repaint();
                    }
                }
                Ok(Err(error)) => {
                    if Path::new(&self.dir_input) == path {
                        self.error = Some(format!("Cannot access {}: {error}", path.display()));
                        self.open_on_probe = false;
                        if self.mode == BrowserMode::SaveAs {
                            self.probe_retry = Some(Instant::now() + Duration::from_secs(1));
                        }
                        ctx.request_repaint();
                    }
                    self.probe = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.probe = None;
                    self.open_on_probe = false;
                    self.error = Some("Directory check stopped unexpectedly".into());
                }
                Err(TryRecvError::Empty) if Instant::now() >= *deadline => {
                    if Path::new(&self.dir_input) == path {
                        self.error = Some(format!("Directory check for {} timed out", path.display()));
                    }
                    self.open_on_probe = false;
                    self.probe = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        if let Some(retry) = self.probe_retry {
            if Instant::now() >= retry {
                self.probe_retry = None;
                self.probe_due = Some(Instant::now());
            } else {
                ctx.request_repaint_after(retry.saturating_duration_since(Instant::now()));
            }
        }
        if let Some(due) = self.probe_due {
            if Instant::now() >= due {
                self.probe_due = None;
                let path = PathBuf::from(&self.dir_input);
                if !path.as_os_str().is_empty() && path != self.dir {
                    let worker_path = path.clone();
                    let (sender, receiver) = mpsc::channel();
                    match std::thread::Builder::new().name("directory-check".into()).spawn(move || {
                        let _ = sender.send(std::fs::metadata(worker_path));
                    }) {
                        Ok(_) => self.probe = Some((path, Instant::now() + SAVE_TIMEOUT, receiver)),
                        Err(error) => self.error = Some(format!("Cannot start directory check: {error}")),
                    }
                }
            } else {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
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
    Tail(u64),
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
    #[cfg(windows)]
    pub(crate) auto_update: bool,
    #[cfg(windows)]
    pub(crate) auto_update_path: Option<PathBuf>,
    #[cfg(windows)]
    pub(crate) shell_menu: bool,
    #[cfg(windows)]
    pub(crate) shell_menu_path: Option<PathBuf>,
    #[cfg(windows)]
    pub(crate) shell_menu_key: String,
    #[cfg(windows)]
    pub(crate) update_check: Option<Receiver<crate::update::CheckResult>>,
    #[cfg(windows)]
    pub(crate) available_update: Option<semver::Version>,
    #[cfg(windows)]
    pub(crate) update_download: Option<Receiver<Result<crate::update_download::StagedUpdate, String>>>,
    // Set when the user turns update checks on, so that a result of "no update" is acknowledged.
    #[cfg(windows)]
    pub(crate) report_up_to_date: bool,
    #[cfg(windows)]
    pub(crate) up_to_date_until: Option<Instant>,
    pub(crate) unsaved_prompt: Option<UnsavedPrompt>,
    pub(crate) pending_unsaved_action: Option<UnsavedPrompt>,
    pub(crate) prompt_needs_focus: bool,
    pub(crate) close_after_save: Option<u64>,
    pub(crate) quit_approved: bool,
    pub(crate) message: Option<String>,
    pub(crate) binary_files: Vec<PathBuf>,
    pub(crate) pending_saves: Vec<PendingSave>,
    pub(crate) next_save_sequence: u64,
    pub(crate) abandoned_folders: Vec<(PathBuf, Receiver<std::io::Result<()>>)>,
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
    pub(crate) error_icon: Option<Result<egui::TextureHandle, String>>,
    pub(crate) edit_menu_open: bool,
    pub(crate) clipboard_status: Result<bool, String>,
    #[cfg(windows)]
    pub(crate) launches: Option<std::sync::mpsc::Receiver<Result<crate::single_instance::Launch, String>>>,
    #[cfg(test)]
    pub(crate) clipboard_test_status: Option<Result<bool, String>>,
    pub(crate) window: WindowState,
    pub(crate) window_zoom: Option<f32>,
    pub(crate) last_poll: Instant,
    pub(crate) ctx: egui::Context,
}

fn load_file(path: &Path) -> std::io::Result<LoadedFile> {
    std::fs::read(path).map(decode_file)
}

fn is_binary(bytes: &[u8]) -> bool {
    if bytes.contains(&0) {
        return true;
    }
    let mut suspicious = bytes.iter().filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0c)).count();
    let mut remaining = bytes;
    while let Err(error) = std::str::from_utf8(remaining) {
        let invalid = error.error_len().unwrap_or(remaining.len() - error.valid_up_to());
        suspicious += invalid;
        remaining = &remaining[error.valid_up_to() + invalid..];
    }
    suspicious > bytes.len() / 5
}

fn decode_file(bytes: Vec<u8>) -> LoadedFile {
    let disk_len = bytes.len() as u64;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let crlf = text.contains("\r\n");
    let saved_text = if crlf { text.replace("\r\n", "\n") } else { text };
    LoadedFile { text: saved_text.clone().into(), saved_text, crlf, disk_len, new_file: false }
}

fn new_file() -> LoadedFile {
    LoadedFile { new_file: true, ..decode_file(Vec::new()) }
}

fn apply_loaded(tab: &mut Tab, file: LoadedFile) {
    tab.crlf = file.crlf;
    tab.text = file.text;
    tab.saved_text = file.saved_text;
    tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
    tab.search_highlights.set_revision(tab.text.revision());
    tab.disk_len = file.disk_len;
    tab.new_file = file.new_file;
    tab.dirty = file.new_file;
    tab.highlight = None;
    tab.filter.needs_rescan = true;
    tab.preview = VirtualPreviewState::default();
}

// Replaces the tab's contents with the file on disk, discarding unsaved edits.
#[cfg(test)]
pub(crate) fn reload_from_disk(tab: &mut Tab, path: &Path) -> bool {
    let Ok(file) = load_file(path) else { return false };
    apply_loaded(tab, file);
    true
}

fn load_tail(path: &Path, disk_len: u64, crlf: bool) -> std::io::Result<TailUpdate> {
    use std::io::{Read, Seek, SeekFrom};
    let meta = std::fs::metadata(path)?;
    let len = meta.len();
    if len == disk_len {
        return Ok(TailUpdate::Unchanged);
    }
    if len < disk_len {
        return load_file(path).map(TailUpdate::Reload);
    }
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(disk_len))?;
    let mut buf = Vec::new();
    f.take(len - disk_len).read_to_end(&mut buf)?;
    // Consume as much as can be decoded so far; a trailing partial line is shown and completed
    // by later reads. A trailing '\r' is held back so CRLF pairs are never split.
    if crlf && buf.last() == Some(&b'\r') {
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
        return Ok(TailUpdate::Unchanged);
    }
    let text = if crlf { s.replace("\r\n", "\n") } else { s };
    Ok(TailUpdate::Append { text, bytes: buf.len() as u64 })
}

fn apply_tail(tab: &mut Tab, update: TailUpdate) -> bool {
    let (text, bytes) = match update {
        TailUpdate::Unchanged => return false,
        TailUpdate::Reload(file) => {
            apply_loaded(tab, file);
            return true;
        }
        TailUpdate::Append { text, bytes } => (text, bytes),
    };
    let previous_revision = tab.text.revision();
    tab.text.push_str(&text);
    tab.preview.selection.preserve_after_append(previous_revision, tab.text.revision());
    tab.saved_text.push_str(&text);
    tab.disk_len += bytes;
    true
}

fn start_tail_read(
    tab: &mut Tab,
    ctx: &egui::Context,
    path: PathBuf,
    read: impl FnOnce(&Path, u64, bool) -> std::io::Result<TailUpdate> + Send + 'static,
) -> std::io::Result<()> {
    let (sender, receiver) = mpsc::channel();
    let disk_len = tab.disk_len;
    let crlf = tab.crlf;
    let ctx = ctx.clone();
    let worker_path = path.clone();
    std::thread::Builder::new().name("file-tail".into()).spawn(move || {
        let result = read(&worker_path, disk_len, crlf);
        let _ = sender.send(result);
        ctx.request_repaint();
    })?;
    tab.tail_read = Some(TailRead { receiver, disk_len, path });
    Ok(())
}

#[cfg(test)]
pub(crate) fn read_tail(tab: &mut Tab, path: &Path) -> bool {
    load_tail(path, tab.disk_len, tab.crlf).is_ok_and(|update| apply_tail(tab, update))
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
        if !dropped_files.is_empty() && !self.about_open && !self.new_folder_prompt_open()
            && !self.quit_approved && self.unsaved_prompt.is_none()
            && self.binary_files.is_empty()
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
        self.finish_file_loads();
        self.finish_file_saves();
        self.finish_abandoned_folders();
        #[cfg(windows)]
        self.finish_update_check(ctx);
        #[cfg(windows)]
        if !self.about_open && !self.new_folder_prompt_open() && !self.quit_approved && self.unsaved_prompt.is_none()
            && self.binary_files.is_empty()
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
        if !self.about_open && !self.new_folder_prompt_open() && self.binary_files.is_empty() && zoom != 1.0 {
            self.font_size = (self.font_size * zoom).clamp(6.0, 96.0);
        }
        if let Err(error) = self.zoom.update(ctx) {
            self.message = Some(format!("Cannot save UI zoom: {error}"));
        }
        let poll = self.last_poll.elapsed() >= TAIL_POLL;
        if poll {
            self.last_poll = Instant::now();
        }
        for index in 0..self.tabs.len() {
            if self.tabs[index].tail && (self.browser.is_some() || index != self.active) {
                if self.update_tail(index, poll) {
                    self.tabs[index].filter.needs_rescan = true;
                }
            }
        }
        if self.browser.is_none() {
            let tab_tail = self.tabs[self.active].tail;
            if self.tabs[self.active].filter_open || tab_tail {
                self.update_filter(poll);
            }
        }
        if self.tabs.iter().any(|t| t.tail) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show_ui(root);
        // After the editor has applied this frame's input, so the saved session includes it.
        #[cfg(windows)]
        self.finish_update_download(root.ctx());
    }
}

impl App {
    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.about_open || self.new_folder_prompt_open() || self.quit_approved || self.unsaved_prompt.is_some()
            || !self.binary_files.is_empty()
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
        if self.pending_unsaved_action.is_some() {
            ctx.request_repaint();
            return;
        }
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
        if self.about_open || self.new_folder_prompt_open() || self.quit_approved || self.unsaved_prompt.is_some() || !self.binary_files.is_empty() {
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
        if self.browser.is_none() {
            let mut frame = egui::Frame::central_panel(root.style());
            frame.inner_margin.left = 0;
            if self.view_opacity() < 255 {
                frame.fill = Color32::TRANSPARENT;
            }
            panel = panel.frame(frame);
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
        self.new_folder_ui(root.ctx());
        if !self.about_open && !self.new_folder_prompt_open() && self.unsaved_prompt.is_none()
            && self.pending_unsaved_action.is_none() && self.close_after_save.is_none() && !self.quit_approved
        {
            self.binary_file_ui(root.ctx());
        }
    }
}

impl App {
    fn virtual_status(&mut self) -> (usize, Option<(usize, usize)>, Option<usize>) {
        let tab = &mut self.tabs[self.active];
        let total = tab.text.line_count();
        let caret = tab.preview.selection.caret_position(&mut tab.text);
        let matches = (tab.file_ready() && tab.search_highlights.active
            && tab.search_highlights.is_current(tab.text.revision()))
            .then_some(tab.search_highlights.matching_lines);
        (total, caret, matches)
    }

    pub(crate) fn status_ui(&mut self, ui: &mut egui::Ui) -> (usize, Option<(usize, usize)>, Option<usize>) {
        let virtual_status = self.virtual_status();
        #[cfg(windows)]
        let reserve_update_space = self.available_update.is_some() || self.up_to_date_until.is_some();
        #[cfg(not(windows))]
        let reserve_update_space = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            #[cfg(windows)]
            if let Some(version) = &self.available_update {
                let install = ui.add_enabled(self.update_download.is_none(), egui::Button::new("Install"))
                    .on_disabled_hover_text("Update download in progress")
                    .clicked();
                ui.label(if self.update_download.is_some() { "Downloading update..." } else { "Update available" })
                    .on_hover_text(format!("Version {version}"));
                if install {
                    self.start_update_install();
                }
            }
            #[cfg(windows)]
            if let Some(until) = self.up_to_date_until {
                let remaining = until.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    self.up_to_date_until = None;
                } else {
                    ui.label("Up to date.");
                    ui.ctx().request_repaint_after(remaining);
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (total, caret, matches) = virtual_status;
                let (line, column) = caret.map_or(("-".to_owned(), "-".to_owned()), |(line, column)| {
                    (crate::toolbar::format_byte_count(line as u64), column.to_string())
                });
                let total = crate::toolbar::format_byte_count(total as u64);
                let status = format!("Lines: {total}    Ln: {line}    Col: {column}");
                if reserve_update_space {
                    ui.add(egui::Label::new(&status).truncate()).on_hover_text(&status);
                } else {
                    ui.label(status);
                }
                if let Some(matches) = matches {
                    let status = format!("Matching lines: {}", crate::toolbar::format_byte_count(matches as u64));
                    if reserve_update_space {
                        ui.add(egui::Label::new(&status).truncate()).on_hover_text(&status);
                    } else {
                        ui.label(status);
                    }
                }
                if let Some(m) = &self.message {
                    if reserve_update_space {
                        ui.add(egui::Label::new(egui::RichText::new(m).color(Color32::LIGHT_RED)).truncate())
                            .on_hover_text(m);
                    } else {
                        ui.colored_label(Color32::LIGHT_RED, m);
                    }
                }
                if let Some(m) = &self.tabs[self.active].message {
                    if reserve_update_space {
                        ui.add(egui::Label::new(egui::RichText::new(m).color(Color32::LIGHT_RED)).truncate())
                            .on_hover_text(m);
                    } else {
                        ui.colored_label(Color32::LIGHT_RED, m);
                    }
                }
            });
        });
        virtual_status
    }

    #[cfg(windows)]
    pub(crate) fn handle_launches(&mut self) {
        while let Some(result) = self.launches.as_ref().and_then(|receiver| receiver.try_recv().ok()) {
            match result {
                Ok(mut launch) => {
                    launch.activate();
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
            if self.pending_unsaved_action.is_some() || self.unsaved_prompt.is_some() {
                break;
            }
        }
    }

    pub(crate) fn toggle_tail(&mut self) {
        let tab = &mut self.tabs[self.active];
        if let FileState::Loading { tail, .. } = &mut tab.file_state {
            *tail = !*tail;
            return;
        }
        if !tab.file_ready() {
            return;
        }
        if tab.tail {
            tab.tail = false;
            tab.tail_error = None;
            tab.tail_read = None;
        } else {
            if tab.path.is_some() {
                self.request_tail(self.active);
            } else {
                tab.tail = true;
                tab.scroll_to_end = true;
            }
        }
    }

    fn request_tail(&mut self, index: usize) {
        if self.unsaved_edits == UnsavedEdits::PromptToSave {
            self.pending_unsaved_action = Some(UnsavedPrompt::Tail(self.tabs[index].id));
        } else {
            self.start_file_load(index, true);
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
        #[cfg(windows)]
        let mut message = message;
        #[cfg(windows)]
        let auto_update_path = recent_file().map(|path| path.with_file_name("auto-update.txt"));
        #[cfg(windows)]
        let auto_update = match auto_update_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_auto_update)
        {
            Ok(enabled) => enabled,
            Err(error) => {
                let error = format!("Cannot restore update check setting: {error}");
                app_log!("{error}");
                message = Some(match message {
                    Some(previous) => format!("{previous}; {error}"),
                    None => error,
                });
                false
            }
        };
        #[cfg(windows)]
        let shell_menu_path = recent_file().map(|path| path.with_file_name("shell-menu.txt"));
        #[cfg(windows)]
        let shell_menu_key = crate::shell_menu::DEFAULT_KEY.to_owned();
        #[cfg(windows)]
        let shell_menu = match shell_menu_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_shell_menu)
        {
            Ok(enabled) => enabled,
            Err(error) => {
                let error = format!("Cannot restore File Explorer menu setting: {error}");
                app_log!("{error}");
                message = Some(match message {
                    Some(previous) => format!("{previous}; {error}"),
                    None => error,
                });
                false
            }
        };
        // Registering again on every start keeps the entry pointing at the current executable.
        #[cfg(windows)]
        if shell_menu {
            let result = std::env::current_exe().and_then(|exe| crate::shell_menu::register(&shell_menu_key, &exe));
            if let Err(error) = result {
                let error = format!("Cannot add RustEd to the File Explorer menu: {error}");
                app_log!("{error}");
                message = Some(match message {
                    Some(previous) => format!("{previous}; {error}"),
                    None => error,
                });
            }
        }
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
            #[cfg(windows)]
            auto_update,
            #[cfg(windows)]
            auto_update_path,
            #[cfg(windows)]
            shell_menu,
            #[cfg(windows)]
            shell_menu_path,
            #[cfg(windows)]
            shell_menu_key,
            #[cfg(windows)]
            update_check: None,
            #[cfg(windows)]
            available_update: None,
            #[cfg(windows)]
            update_download: None,
            #[cfg(windows)]
            report_up_to_date: false,
            #[cfg(windows)]
            up_to_date_until: None,
            unsaved_prompt: None,
            pending_unsaved_action: None,
            prompt_needs_focus: false,
            close_after_save: None,
            quit_approved: false,
            message,
            binary_files: Vec::new(),
            pending_saves: Vec::new(),
            next_save_sequence: 0,
            abandoned_folders: Vec::new(),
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
            error_icon: None,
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
            ctx: cc.egui_ctx.clone(),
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
        #[cfg(windows)]
        app.start_update_check();
        app
    }

    pub(crate) fn open_startup_file(&mut self, path: PathBuf, tail: bool) {
        self.open_file(path, tail);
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
            new_file: false,
            message: None,
            saved_sequence: 0,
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
            tail_error: None,
            scroll_to_end: false,
            preview: VirtualPreviewState::default(),
            file_state: FileState::Ready,
            tail_read: None,
        });
        self.next_id += 1;
        self.active = self.tabs.len() - 1;
        self.focus_editor = true;
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        self.open_file(path, false);
    }

    fn open_file(&mut self, path: PathBuf, tail: bool) {
        let path = match std::path::absolute(&path) {
            Ok(path) => path,
            Err(error) => {
                self.message = Some(format!("Cannot resolve {}: {error}", path.display()));
                return;
            }
        };
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&path)) {
            self.active = i;
            self.focus_editor = true;
            self.add_recent(path);
            if matches!(self.tabs[i].file_state, FileState::Failed) {
                self.start_file_load(i, tail);
            } else if let FileState::Loading { tail: pending_tail, .. } = &mut self.tabs[i].file_state {
                *pending_tail |= tail;
            } else if tail && !self.tabs[i].tail {
                self.request_tail(i);
            }
            return;
        }
        if self.tabs.len() == 1 && self.tabs[0].path.is_none() && self.tabs[0].text.is_empty() {
            self.tabs.clear();
        }
        self.add_recent(path.clone());
        self.new_tab(Some(path), String::new(), false, 0);
        self.start_file_load(self.active, tail);
    }

    fn start_file_load(&mut self, index: usize, tail: bool) {
        self.start_file_load_with(index, tail, |path| std::fs::read(path));
    }

    fn start_file_load_with(
        &mut self,
        index: usize,
        tail: bool,
        read: impl FnOnce(&Path) -> std::io::Result<Vec<u8>> + Send + 'static,
    ) {
        let tab = &mut self.tabs[index];
        tab.message = None;
        let Some(path) = tab.path.clone() else { return };
        let placeholder = format!("Loading {}, please wait...", path.display());
        tab.text = placeholder.clone().into();
        tab.saved_text = placeholder;
        tab.dirty = false;
        tab.new_file = false;
        tab.tail = false;
        tab.tail_error = None;
        tab.tail_read = None;
        tab.preview = VirtualPreviewState::default();
        tab.filter.needs_rescan = true;
        let (sender, receiver) = mpsc::channel();
        let ctx = self.ctx.clone();
        let started = Instant::now();
        let deadline = started + LOAD_TIMEOUT;
        let spawn = std::thread::Builder::new().name("file-load".into()).spawn(move || {
            let mut missing = false;
            let mut result = read(&path);
            if result.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && path.parent().is_some_and(Path::is_dir)
                && !path.is_dir()
            {
                result = Ok(Vec::new());
                missing = true;
            }
            if sender.send(FileLoadEvent::ReadFinished(Instant::now())).is_err() {
                return;
            }
            let event = match result {
                Ok(_) if missing => FileLoadEvent::Finished(Ok(new_file())),
                Ok(bytes) if is_binary(&bytes) => FileLoadEvent::Binary,
                result => FileLoadEvent::Finished(result.map(decode_file)),
            };
            let _ = sender.send(event);
            ctx.request_repaint();
        });
        match spawn {
            Ok(_) => {
                tab.file_state = FileState::Loading { receiver, started, deadline, reading: true, tail, dots: 3 };
                self.ctx.request_repaint_after(Duration::from_secs(1));
            }
            Err(error) => {
                tab.fail_load(format!("Cannot start file loader: {error}"));
            }
        }
    }

    pub(crate) fn finish_file_loads(&mut self) {
        self.finish_file_loads_at(Instant::now());
    }

    fn finish_file_loads_at(&mut self, now: Instant) {
        let mut rejected = Vec::new();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let FileState::Loading { receiver, started, deadline, reading, tail, dots } = &mut tab.file_state else { continue };
            let tail = *tail;
            let outcome = loop {
                match receiver.try_recv() {
                    Ok(FileLoadEvent::ReadFinished(finished)) if finished <= *deadline => *reading = false,
                    Ok(FileLoadEvent::ReadFinished(_)) => {
                        break Some(Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "File load timed out")));
                    }
                    Ok(FileLoadEvent::Finished(result)) => break Some(result),
                    Ok(FileLoadEvent::Binary) => {
                        self.binary_files.push(tab.path.clone().expect("loading tab has a path"));
                        rejected.push(index);
                        break None;
                    }
                    Err(TryRecvError::Empty) if *reading && now >= *deadline => {
                        break Some(Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "File load timed out")));
                    }
                    Err(TryRecvError::Empty) => break None,
                    Err(TryRecvError::Disconnected) => {
                        break Some(Err(std::io::Error::other("File loader stopped unexpectedly")));
                    }
                }
            };
            if rejected.last() == Some(&index) {
                continue;
            }
            let Some(outcome) = outcome else {
                let elapsed = now.saturating_duration_since(*started);
                let next_dots = ((elapsed.as_secs() + 2) % 3 + 1) as usize;
                if *dots != next_dots {
                    *dots = next_dots;
                    let path = tab.path.as_ref().expect("loading tab has a path");
                    let text = format!("Loading {}, please wait{}", path.display(), ".".repeat(next_dots));
                    tab.text = text.clone().into();
                    tab.saved_text = text;
                    tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
                    tab.search_highlights.set_revision(tab.text.revision());
                    tab.filter.applied = None;
                    tab.filter.needs_rescan = true;
                }
                self.ctx.request_repaint_after(Duration::from_secs(1) - Duration::from_nanos(u64::from(elapsed.subsec_nanos())));
                continue;
            };
            match outcome {
                Ok(file) => {
                    apply_loaded(tab, file);
                    tab.tail = tail && !tab.new_file;
                    tab.scroll_to_end = tab.tail;
                    tab.file_state = FileState::Ready;
                }
                Err(error) => {
                    tab.fail_load(error);
                }
            }
        }
        for index in rejected.into_iter().rev() {
            self.tabs.remove(index);
            if index < self.active || self.active >= self.tabs.len() {
                self.active = self.active.saturating_sub(1);
            }
        }
        if self.tabs.is_empty() {
            self.new_tab(None, String::new(), false, 0);
        }
    }

    fn binary_file_ui(&mut self, ctx: &egui::Context) {
        let Some(path) = self.binary_files.first() else { return };
        let icon = self.error_icon.get_or_insert_with(|| load_icon(ctx, "error", include_bytes!("assets/error.png")));
        let mut close = false;
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(0);
        egui::Modal::new(egui::Id::unique("binary_file_dialog")).frame(frame).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 32.0).clamp(0.0, 360.0));
            egui::Frame::NONE.fill(ui.visuals().widgets.open.weak_bg_fill)
                .inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.heading("Cannot open file");
                });
            egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                ui.horizontal(|ui| {
                    match &*icon {
                        Ok(icon) => {
                            let native = icon.size_vec2();
                            ui.image((icon.id(), native * (32.0 / native.x.max(native.y))));
                        }
                        Err(error) => { ui.colored_label(Color32::LIGHT_RED, error); }
                    }
                    ui.add(egui::Label::new(format!("{} is a binary file, not currently supported.", path.display())).wrap());
                });
                ui.add_space(8.0);
                close = ui.button("OK").clicked();
            });
        });
        if close || ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.binary_files.remove(0);
            self.focus_editor = self.browser.is_none();
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_for_file_io(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.finish_file_loads();
            self.finish_file_saves();
            self.finish_abandoned_folders();
            if let Some(browser) = self.browser.as_mut() {
                browser.poll_directory(&self.ctx);
                browser.poll_new_folder();
            }
            if self.tabs.get(self.active).is_some_and(|tab| tab.tail_read.is_some()) {
                self.update_filter(false);
            }
            if !self.tabs.iter().any(|tab| matches!(tab.file_state, FileState::Loading { .. }))
                && !self.tabs.get(self.active).is_some_and(|tab| tab.tail_read.is_some())
                && self.pending_saves.is_empty()
                && self.abandoned_folders.is_empty()
                && !self.browser.as_ref().is_some_and(|browser| browser.listing.is_some() || browser.probe.is_some() || browser.probe_due.is_some())
                && !self.browser.as_ref().and_then(|browser| browser.new_folder.as_ref()).is_some_and(|prompt| prompt.creating.is_some())
            {
                break;
            }
            assert!(Instant::now() < deadline, "file I/O did not finish in the test");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(crate) fn open_dropped_files(&mut self, files: Vec<egui::DroppedFileHandle>) {
        let mut errors = Vec::new();
        let previous_message = self.message.take();
        for file in files {
            let path = file.path();
            if path.as_os_str().is_empty() {
                errors.push("Dropped file has no local path".to_owned());
                continue;
            }
            self.browser = None;
            self.open_path(path.to_path_buf());
            if let Some(error) = self.message.take() {
                errors.push(error);
            }
        }
        self.message = match (previous_message, errors.is_empty()) {
            (previous, true) => previous,
            (Some(previous), false) => Some(format!("{previous}; {}", errors.join("; "))),
            (None, false) => Some(errors.join("; ")),
        };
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
        self.start_save(idx, path, false)
    }

    pub(crate) fn start_save(&mut self, idx: usize, path: PathBuf, close_on_success: bool) -> bool {
        self.start_save_with(idx, path, close_on_success, |path, data| std::fs::write(path, data))
    }

    fn start_save_with(
        &mut self,
        idx: usize,
        path: PathBuf,
        close_on_success: bool,
        write: impl FnOnce(&Path, &[u8]) -> std::io::Result<()> + Send + 'static,
    ) -> bool {
        if !self.tabs[idx].file_ready() {
            self.tabs[idx].message = Some("Cannot save a file that has not loaded".to_owned());
            return false;
        }
        let path = match std::path::absolute(&path) {
            Ok(path) => path,
            Err(error) => {
                self.tabs[idx].message = Some(format!("Cannot resolve {}: {error}", path.display()));
                return false;
            }
        };
        if self.pending_saves.iter().any(|save| {
            if cfg!(windows) {
                save.path.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase()
            } else {
                save.path == path
            }
        }) {
            self.tabs[idx].message = Some(format!("Cannot save {}: a previous save is still running", path.display()));
            return false;
        }
        let tab = &mut self.tabs[idx];
        let text = tab.text.to_string();
        let worker_text = text.clone();
        let crlf = tab.crlf;
        let (sender, receiver) = mpsc::channel();
        let worker_path = path.clone();
        let ctx = self.ctx.clone();
        match std::thread::Builder::new().name("file-save".into()).spawn(move || {
            let data = if crlf { worker_text.replace('\n', "\r\n") } else { worker_text };
            let result = write(&worker_path, data.as_bytes()).map(|()| data.len() as u64);
            let _ = sender.send(result);
            ctx.request_repaint();
        }) {
            Ok(_) => {
                self.next_save_sequence += 1;
                self.pending_saves.push(PendingSave {
                    tab_id: tab.id,
                    sequence: self.next_save_sequence,
                    path,
                    text,
                    receiver,
                    deadline: Instant::now() + SAVE_TIMEOUT,
                    timed_out: false,
                    close_on_success,
                });
                tab.message = None;
                self.ctx.request_repaint_after(SAVE_TIMEOUT);
                true
            }
            Err(error) => {
                tab.message = Some(format!("Cannot start file save: {error}"));
                false
            }
        }
    }

    pub(crate) fn finish_file_saves(&mut self) {
        self.finish_file_saves_at(Instant::now());
    }

    fn finish_file_saves_at(&mut self, now: Instant) {
        let mut i = 0;
        while i < self.pending_saves.len() {
            let save = &mut self.pending_saves[i];
            let result = match save.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(Err(std::io::Error::other("File save worker stopped unexpectedly"))),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let save = self.pending_saves.remove(i);
                if save.timed_out {
                    let timeout_message = format!("Save {} timed out; the write is still running", save.path.display());
                    let final_message = match &result {
                        Ok(_) => format!("Save {} completed after timing out", save.path.display()),
                        Err(error) => format!("Cannot save {}: {error}", save.path.display()),
                    };
                    if let Some(browser) = self.browser.as_mut() {
                        if browser.error.as_deref() == Some(timeout_message.as_str()) {
                            browser.error = Some(final_message.clone());
                        }
                    }
                    if let Some(message) = self.message.as_mut() {
                        if message.contains(&timeout_message) {
                            *message = message.replacen(&timeout_message, &final_message, 1);
                        }
                    }
                }
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == save.tab_id) {
                    match result {
                        Ok(disk_len) => {
                            let tab = &mut self.tabs[index];
                            let matches_snapshot = tab.text == save.text;
                            if save.sequence >= tab.saved_sequence && tab.file_ready() {
                                tab.saved_sequence = save.sequence;
                                tab.path = Some(save.path.clone());
                                tab.saved_text = save.text;
                                tab.new_file = false;
                                tab.dirty = tab.text != tab.saved_text;
                                tab.disk_len = disk_len;
                                tab.filter.needs_rescan = true;
                                tab.message = if save.timed_out {
                                    Some(format!("Save {} completed after timing out", save.path.display()))
                                } else {
                                    None
                                };
                            }
                            self.add_recent(save.path);
                            if save.close_on_success {
                                if self.close_after_save == Some(save.tab_id) {
                                    self.close_browser();
                                }
                                if self.tabs[index].file_ready() && !self.tabs[index].dirty
                                    && matches_snapshot && self.tabs[index].saved_sequence == save.sequence
                                    && !self.pending_saves.iter().any(|other| other.tab_id == save.tab_id)
                                {
                                    self.close_tab_now(index);
                                } else {
                                    self.tabs[index].message = Some("File remains open because it changed or another save is running".into());
                                }
                            }
                        }
                        Err(error) => {
                            let message = format!("Cannot save {}: {error}", save.path.display());
                            app_log!("{message}");
                            self.tabs[index].message = Some(message.clone());
                            if save.close_on_success && self.close_after_save == Some(save.tab_id) {
                                if let Some(browser) = self.browser.as_mut() {
                                    browser.error = Some(message);
                                }
                            }
                        }
                    }
                } else if let Err(error) = result {
                    let message = format!("Cannot save {}: {error}", save.path.display());
                    app_log!("{message}");
                    if !self.message.as_deref().is_some_and(|previous| previous.contains(&message)) {
                        self.message = Some(match self.message.take() {
                            Some(previous) => format!("{previous}; {message}"),
                            None => message,
                        });
                    }
                }
            } else {
                if !save.timed_out && now >= save.deadline {
                    save.timed_out = true;
                    save.close_on_success = false;
                    let message = format!("Save {} timed out; the write is still running", save.path.display());
                    app_log!("{message}");
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == save.tab_id) {
                        tab.message = Some(message.clone());
                    } else {
                        self.message = Some(match self.message.take() {
                            Some(previous) => format!("{previous}; {message}"),
                            None => message.clone(),
                        });
                    }
                    if self.close_after_save == Some(save.tab_id) {
                        if let Some(browser) = self.browser.as_mut() {
                            browser.error = Some(message);
                        }
                        self.close_after_save = None;
                    }
                }
                if !save.timed_out {
                    self.ctx.request_repaint_after(save.deadline.saturating_duration_since(now));
                }
                i += 1;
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
            .or_else(std::env::home_dir)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    pub(crate) fn open_browser(&mut self) {
        self.browser = Some(Browser::new(BrowserMode::Open, self.start_dir(), String::new()));
    }

    pub(crate) fn save_as(&mut self) {
        if !self.tabs[self.active].file_ready() {
            self.tabs[self.active].message = Some("Cannot save a file that has not loaded".to_owned());
            return;
        }
        let name = self.tabs[self.active].title();
        self.browser = Some(Browser::new(BrowserMode::SaveAs, self.start_dir(), name));
    }

    pub(crate) fn close_browser(&mut self) {
        self.cancel_new_folder();
        if let Some(id) = self.close_after_save {
            for save in &mut self.pending_saves {
                if save.tab_id == id {
                    save.close_on_success = false;
                }
            }
        }
        self.browser = None;
        self.close_after_save = None;
        self.focus_editor = true;
    }

    pub(crate) fn cancel_new_folder(&mut self) {
        if let Some(browser) = self.browser.as_mut() {
            if let Some(mut prompt) = browser.new_folder.take() {
                if let Some(creation) = prompt.creating.take() {
                    self.abandoned_folders.push(creation);
                }
            }
            browser.focus_name = true;
        }
    }

    fn finish_abandoned_folders(&mut self) {
        let mut i = 0;
        while i < self.abandoned_folders.len() {
            let (path, receiver) = &self.abandoned_folders[i];
            let message = match receiver.try_recv() {
                Ok(Ok(())) => Some(format!("Folder {} was created after the dialog closed", path.display())),
                Ok(Err(error)) => Some(format!("Cannot create folder {}: {error}", path.display())),
                Err(TryRecvError::Disconnected) => Some(format!("Folder creation for {} stopped unexpectedly", path.display())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(message) = message {
                self.abandoned_folders.remove(i);
                self.message = Some(match self.message.take() {
                    Some(previous) => format!("{previous}; {message}"),
                    None => message,
                });
            } else {
                i += 1;
            }
        }
    }

    pub(crate) fn new_folder_prompt_open(&self) -> bool {
        self.browser.as_ref().is_some_and(|browser| browser.new_folder.is_some())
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
        let tail = self.tabs[index].tail;
        if self.tabs[index].path.is_none() { return; }
        self.focus_editor = true;
        self.start_file_load(index, tail);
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
        if !tab.file_ready() { return; }
        if text == tab.text {
            return;
        }
        if let Err(error) = crate::preview_selection::replace_document(tab, text) {
            tab.message = Some(error.to_owned());
            return;
        }
        self.focus_editor = true;
    }

    pub(crate) fn replace_all(&mut self) {
        let tab = &self.tabs[self.active];
        if tab.tail || !tab.file_ready() {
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
        if tab.tail || !tab.file_ready() || self.browser.is_some() {
            return;
        }
        match format_json(&tab.text) {
            Ok(formatted) => {
                self.tabs[self.active].message = None;
                self.replace_tab_text(formatted);
            }
            Err(error) => self.tabs[self.active].message = Some(format!("Cannot format JSON: {error}")),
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

    fn update_tail(&mut self, index: usize, poll_disk: bool) -> bool {
        let tab = &mut self.tabs[index];
        let mut disk_changed = false;
        if tab.tail {
            if let Some(read) = &tab.tail_read {
                match read.receiver.try_recv() {
                    Ok(result) => {
                        let current = tab.disk_len == read.disk_len && tab.path.as_ref() == Some(&read.path);
                        tab.tail_read = None;
                        if current {
                            match result {
                                Ok(update) => {
                                    tab.tail_error = None;
                                    disk_changed = apply_tail(tab, update);
                                }
                                Err(error) => tab.tail_error = Some(error.to_string()),
                            }
                        }
                    }
                    Err(TryRecvError::Disconnected) => {
                        let current = tab.disk_len == read.disk_len && tab.path.as_ref() == Some(&read.path);
                        tab.tail_read = None;
                        if current {
                            tab.tail_error = Some("File reader stopped unexpectedly".to_owned());
                        }
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if poll_disk && tab.tail_read.is_none() {
                if let Some(path) = tab.path.clone() {
                    if let Err(error) = start_tail_read(tab, &self.ctx, path, load_tail) {
                        tab.tail_error = Some(format!("Cannot start file tail reader: {error}"));
                    }
                }
            }
        } else {
            tab.tail_read = None;
        }
        if disk_changed {
            tab.scroll_to_end = true;
            tab.search_highlights.tailed(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
            tab.search_highlights.set_revision(tab.text.revision());
        }
        disk_changed
    }

    // Keeps the active tab's filter results current; with `poll_disk` it also tails the file.
    pub(crate) fn update_filter(&mut self, poll_disk: bool) {
        let disk_changed = self.update_tail(self.active, poll_disk);
        let tab = &mut self.tabs[self.active];
        let filter_open = tab.filter_open;
        let applied = tab.applied.clone();
        let tailing = tab.tail;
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

    #[cfg(windows)]
    pub(crate) fn set_shell_menu(&mut self, enabled: bool) {
        let result = self.shell_menu_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(|path| save_shell_menu(path, enabled))
            .and_then(|()| if enabled {
                std::env::current_exe().and_then(|exe| crate::shell_menu::register(&self.shell_menu_key, &exe))
            } else {
                crate::shell_menu::unregister(&self.shell_menu_key)
            });
        match result {
            Ok(()) => {
                app_log!("File Explorer menu {}", if enabled { "enabled" } else { "disabled" });
                self.shell_menu = enabled;
                self.message = None;
            }
            Err(error) => {
                app_log!("Cannot change the File Explorer menu: {error}");
                self.message = Some(format!("Cannot change File Explorer menu: {error}"));
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn set_auto_update(&mut self, enabled: bool) {
        let result = self.auto_update_path.as_deref()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))
            .and_then(|path| save_auto_update(path, enabled));
        match result {
            Ok(()) => {
                app_log!("Update checking {}", if enabled { "enabled" } else { "disabled" });
                self.auto_update = enabled;
                self.message = None;
                if enabled {
                    self.start_update_check();
                    self.report_up_to_date = self.update_check.is_some();
                } else {
                    self.update_check = None;
                    self.report_up_to_date = false;
                    self.up_to_date_until = None;
                    self.available_update = None;
                    self.update_download = None;
                }
            }
            Err(error) => {
                app_log!("Cannot save the update check setting: {error}");
                self.message = Some(format!("Cannot save update check setting: {error}"));
            }
        }
    }

    // Update checks run in the background and must never get in the way, so failures (for
    // example when offline) are only logged.
    #[cfg(windows)]
    fn start_update_check(&mut self) {
        if self.update_check.is_some() {
            return;
        }
        if !self.auto_update {
            app_log!("Update check skipped: checking for updates is disabled");
            return;
        }
        if !cfg!(target_arch = "x86_64") {
            app_log!("Update check skipped: no release is available for this architecture");
            return;
        }
        match crate::update::start(self.ctx.clone()) {
            Ok(receiver) => self.update_check = Some(receiver),
            Err(error) => app_log!("Cannot start the update check: {error}"),
        }
    }

    #[cfg(windows)]
    pub(crate) fn finish_update_check(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.update_check else { return };
        match receiver.try_recv() {
            Ok(result) => {
                self.update_check = None;
                let report = std::mem::take(&mut self.report_up_to_date);
                // A failed check has already been logged by the worker.
                if let Ok(version) = result {
                    if version.is_none() && report {
                        self.up_to_date_until = Some(Instant::now() + UP_TO_DATE_NOTICE);
                        ctx.request_repaint();
                    }
                    self.available_update = version;
                }
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_secs(1)),
            Err(TryRecvError::Disconnected) => {
                self.update_check = None;
                self.report_up_to_date = false;
                app_log!("The update check worker stopped unexpectedly");
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn start_update_install(&mut self) {
        if self.update_download.is_some() {
            return;
        }
        let Some(version) = self.available_update.clone() else {
            self.message = Some("Cannot install an update without an available release".into());
            return;
        };
        app_log!("Update install requested for version {version}");
        if let Err(error) = crate::restart_session::ensure_restartable(self) {
            app_log!("Update not started: {error}");
            self.message = Some(format!("Cannot install update: {error}"));
            return;
        }
        match crate::update_download::start(version, self.ctx.clone()) {
            Ok(receiver) => self.update_download = Some(receiver),
            Err(error) => {
                app_log!("Cannot start the update download: {error}");
                self.message = Some(format!("Cannot start update download: {error}"));
            }
        }
    }

    // Once downloaded, the update is installed and RustEd restarts without confirmation. The
    // session, including unsaved text, is saved first and restored by the restarted process.
    #[cfg(windows)]
    fn finish_update_download(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.update_download else { return };
        if ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        let staged = match receiver.try_recv() {
            Ok(Ok(staged)) => staged,
            Ok(Err(error)) => {
                self.update_download = None;
                self.message = Some(format!("Cannot download update: {error}"));
                return;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(500));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.update_download = None;
                app_log!("The update download worker stopped unexpectedly");
                self.message = Some("Update download worker stopped unexpectedly".into());
                return;
            }
        };
        self.update_download = None;
        match self.install_update(&staged) {
            Ok(()) => {
                app_log!("Update installed; closing so the updated RustEd can take over");
                self.quit_approved = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => {
                app_log!("Update not installed: {error}");
                self.message = Some(format!("Cannot install update: {error}"));
            }
        }
    }

    #[cfg(windows)]
    fn install_update(&self, staged: &crate::update_download::StagedUpdate) -> std::io::Result<()> {
        let session = crate::restart_session::path()
            .ok_or_else(|| std::io::Error::other("Cannot determine the application settings directory"))?;
        let installed = std::env::current_exe()?;
        self.install_update_with(&session, || crate::update_replace::replace_and_restart(staged.path(), &installed))
    }

    #[cfg(windows)]
    fn install_update_with(
        &self,
        session: &Path,
        replace_and_restart: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        crate::restart_session::save(self, session)?;
        replace_and_restart().map_err(|error| match std::fs::remove_file(session) {
            Ok(()) => error,
            // A stale session must not be restored over later edits.
            Err(cleanup) => std::io::Error::other(format!("{error}; cannot remove {}: {cleanup}", session.display())),
        })
    }

    fn start_unsaved_prompt(&mut self, prompt: UnsavedPrompt) {
        self.unsaved_prompt = Some(prompt);
        self.prompt_needs_focus = true;
        self.focus_editor = false;
    }

    pub(crate) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested()) && self.new_folder_prompt_open() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.cancel_new_folder();
            return;
        }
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
            UnsavedPrompt::Tail(id) => {
                if let Some(index) = self.unsaved_tab_index(id) {
                    if self.tabs[index].dirty {
                        self.start_unsaved_prompt(UnsavedPrompt::Tail(id));
                    } else {
                        self.start_file_load(index, true);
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
            UnsavedPrompt::Reload(_) | UnsavedPrompt::Tail(_) => "This file has unsaved changes, discard or cancel?".to_owned(),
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
                        if !self.start_save(index, path, true) {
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
                UnsavedPrompt::Tail(id) => {
                    if let Some(index) = self.unsaved_tab_index(id) {
                        self.start_file_load(index, true);
                    }
                }
                UnsavedPrompt::Quit => {
                    self.quit_approved = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

}

#[cfg(all(test, windows))]
mod update_install_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "rusted-install-test-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn session_is_saved_before_the_update_replaces_the_executable() {
        let directory = directory();
        let session = directory.join("session-restore.json");
        let mut app = crate::tests::test_app();
        app.tabs[0].text = "latest unsaved edit".into();
        app.tabs[0].saved_text = "saved version".into();
        app.tabs[0].dirty = true;
        app.install_update_with(&session, || {
            assert!(session.is_file());
            Ok(())
        }).unwrap();
        let mut restored = crate::tests::test_app();
        restored.tabs[0].text = String::new().into();
        restored.tabs[0].saved_text.clear();
        crate::restart_session::restore_file(&mut restored, &session).unwrap();
        assert_eq!(restored.tabs[0].text, "latest unsaved edit");
        assert_eq!(restored.tabs[0].saved_text, "saved version");
        assert!(!session.exists());
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn failed_replacement_removes_the_saved_session() {
        let directory = directory();
        let session = directory.join("session-restore.json");
        let app = crate::tests::test_app();
        let error = app.install_update_with(&session, || Err(std::io::Error::other("cannot start"))).unwrap_err();
        assert!(error.to_string().contains("cannot start"));
        assert!(!session.exists());
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn busy_editor_is_not_replaced() {
        let directory = directory();
        let session = directory.join("session-restore.json");
        let mut app = crate::tests::test_app();
        app.open_browser();
        let error = app.install_update_with(&session, || panic!("must not replace")).unwrap_err();
        assert!(error.to_string().contains("dialog"));
        assert!(!session.exists());
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn download_results_are_reported_and_clear_the_download() {
        let ctx = egui::Context::default();
        let mut app = crate::tests::test_app();
        let (sender, receiver) = mpsc::channel();
        app.update_download = Some(receiver);
        app.finish_update_download(&ctx);
        assert!(app.update_download.is_some());
        sender.send(Err("offline".into())).unwrap();
        app.finish_update_download(&ctx);
        assert!(app.update_download.is_none());
        assert_eq!(app.message.as_deref(), Some("Cannot download update: offline"));

        let (sender, receiver) = mpsc::channel();
        app.update_download = Some(receiver);
        drop(sender);
        app.finish_update_download(&ctx);
        assert!(app.update_download.is_none());
        assert!(app.message.as_deref().unwrap().contains("stopped unexpectedly"));
    }
}

#[cfg(test)]
mod file_saving_tests {
    use super::*;

    #[test]
    fn timeout_tracks_the_write_and_preserves_later_edits() {
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join("rusted-blocked-save-test.txt");
        app.tabs[0].path = Some(path.clone());
        app.tabs[0].text = "snapshot".into();
        app.tabs[0].dirty = true;
        let id = app.tabs[0].id;
        let (release, blocked) = mpsc::channel();
        let started = Instant::now();
        assert!(app.start_save_with(0, path.clone(), true, move |_, data| {
            assert_eq!(data, b"snapshot");
            blocked.recv().unwrap();
            Ok(())
        }));
        let deadline = app.pending_saves[0].deadline;
        assert!(deadline >= started + Duration::from_secs(10));
        app.finish_file_saves_at(deadline - Duration::from_millis(1));
        assert!(app.tabs[0].message.is_none());
        app.finish_file_saves_at(deadline);
        assert!(app.tabs[0].message.as_deref().unwrap().contains("timed out"));
        assert!(!app.start_save_with(0, path.clone(), false, |_, _| Ok(())));

        app.tabs[0].text = "new edits".into();
        app.new_tab(None, "other".into(), false, 0);
        assert!(!app.start_save_with(1, path, false, |_, _| Ok(())));
        assert!(app.start_save_with(1, std::env::temp_dir().join("rusted-other-save-test.txt"), false, |_, _| Ok(())));
        release.send(()).unwrap();
        app.wait_for_file_io();
        let tab = app.tabs.iter().find(|tab| tab.id == id).unwrap();
        assert_eq!(tab.saved_text, "snapshot");
        assert_eq!(tab.text, "new edits");
        assert!(tab.dirty);
        assert!(tab.message.as_deref().unwrap().contains("completed after timing out"));
    }

    #[test]
    fn cancelling_save_as_does_not_close_the_tab_after_a_late_success() {
        let mut app = crate::tests::test_app();
        app.tabs[0].dirty = true;
        let id = app.tabs[0].id;
        app.browser = Some(Browser::new(BrowserMode::SaveAs, std::env::temp_dir(), "test".into()));
        app.close_after_save = Some(id);
        let (release, blocked) = mpsc::channel();
        assert!(app.start_save_with(0, std::env::temp_dir().join("rusted-cancel-save-test.txt"), true, move |_, _| {
            blocked.recv().unwrap();
            Ok(())
        }));
        app.close_browser();
        release.send(()).unwrap();
        app.wait_for_file_io();
        assert_eq!(app.tabs[0].id, id);
        assert!(!app.tabs[0].dirty);
    }

    #[test]
    fn older_save_cannot_replace_newer_save_state_or_close_an_edited_tab() {
        let mut app = crate::tests::test_app();
        let id = app.tabs[0].id;
        app.tabs[0].text = "first".into();
        app.tabs[0].dirty = true;
        let first = std::env::temp_dir().join("rusted-first-save-test.txt");
        let second = std::env::temp_dir().join("rusted-second-save-test.txt");
        let (release_first, blocked_first) = mpsc::channel();
        let (release_second, blocked_second) = mpsc::channel();
        assert!(app.start_save_with(0, first, true, move |_, _| {
            blocked_first.recv().unwrap();
            Ok(())
        }));
        app.tabs[0].text = "second".into();
        assert!(app.start_save_with(0, second.clone(), false, move |_, _| {
            blocked_second.recv().unwrap();
            Ok(())
        }));
        release_second.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.pending_saves.len() == 2 {
            app.finish_file_saves();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        release_first.send(()).unwrap();
        app.wait_for_file_io();
        assert_eq!(app.tabs[0].id, id);
        assert_eq!(app.tabs[0].path.as_ref(), Some(&second));
        assert_eq!(app.tabs[0].saved_text, "second");
        assert!(!app.tabs[0].dirty);
    }

    #[test]
    fn failure_after_tab_is_closed_is_still_reported() {
        let mut app = crate::tests::test_app();
        app.message = Some("Application error".into());
        let path = std::env::temp_dir().join("rusted-closed-save-test.txt");
        let (release, blocked) = mpsc::channel();
        assert!(app.start_save_with(0, path, false, move |_, _| {
            blocked.recv().unwrap();
            Err(std::io::Error::other("write failed"))
        }));
        app.close_tab_now(0);
        release.send(()).unwrap();
        app.wait_for_file_io();
        assert!(app.message.as_deref().unwrap().contains("Application error"));
        assert!(app.message.as_deref().unwrap().contains("write failed"));
    }

    #[test]
    fn save_as_timeout_is_replaced_by_the_late_error() {
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join("rusted-save-as-error-test.txt");
        app.tabs[0].dirty = true;
        app.browser = Some(Browser::new(BrowserMode::SaveAs, std::env::temp_dir(), String::new()));
        app.wait_for_file_io();
        app.close_after_save = Some(app.tabs[0].id);
        let (release, blocked) = mpsc::channel();
        assert!(app.start_save_with(0, path, true, move |_, _| {
            blocked.recv().unwrap();
            Err(std::io::Error::other("late error"))
        }));
        let deadline = app.pending_saves[0].deadline;
        app.finish_file_saves_at(deadline);
        assert!(app.browser.as_ref().unwrap().error.as_deref().unwrap().contains("still running"));
        assert!(app.close_after_save.is_none());
        release.send(()).unwrap();
        app.wait_for_file_io();
        assert!(app.browser.as_ref().unwrap().error.as_deref().unwrap().contains("late error"));
        assert!(app.tabs[0].dirty);
    }

    #[test]
    fn save_browser_reports_stalled_listing_and_path_check() {
        let mut browser = Browser::new(BrowserMode::SaveAs, std::env::temp_dir(), String::new());
        let (listing_sender, listing_receiver) = mpsc::channel();
        browser.listing = Some((Instant::now(), listing_receiver));
        browser.poll_directory(&egui::Context::default());
        assert!(!browser.dir_valid);
        assert!(browser.error.as_deref().unwrap().contains("listing"));
        assert!(listing_sender.send(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new())).is_err());
        let path = std::env::temp_dir().join("rusted-inaccessible-directory");
        browser.dir_input = path.to_string_lossy().into_owned();
        let (_sender, receiver) = mpsc::channel();
        browser.probe = Some((path, Instant::now(), receiver));
        browser.poll_directory(&egui::Context::default());
        assert!(browser.error.as_deref().unwrap().contains("check"));
        assert!(browser.probe.is_none());
    }

    #[test]
    fn cancelled_folder_creation_reports_its_late_failure() {
        let mut app = crate::tests::test_app();
        let mut browser = Browser::new(BrowserMode::SaveAs, std::env::temp_dir(), String::new());
        let (sender, receiver) = mpsc::channel();
        browser.new_folder = Some(NewFolderPrompt {
            parent: std::env::temp_dir(),
            name: "test".into(),
            error: None,
            needs_focus: false,
            creating: Some((std::env::temp_dir().join("test"), receiver)),
        });
        app.browser = Some(browser);
        app.cancel_new_folder();
        sender.send(Err(std::io::Error::other("folder failed"))).unwrap();
        app.finish_abandoned_folders();
        assert!(app.message.as_deref().unwrap().contains("folder failed"));
    }
}

#[cfg(test)]
mod file_loading_tests {
    use super::*;

    #[test]
    fn binary_detection_keeps_text_and_finds_binary_data() {
        for bytes in [
            &b""[..],
            &b"hello\tworld\r\n"[..],
            "Unicode: \u{1f600}".as_bytes(),
            &b"legacy text \xff"[..],
        ] {
            assert!(!is_binary(bytes), "{bytes:?}");
        }
        for bytes in [&b"text\0data"[..], &b"\x89PNG\r\n\x1a\n"[..], &b"\xff\xfe\xfd\xfc"[..]] {
            assert!(is_binary(bytes), "{bytes:?}");
        }
        let mut bytes = vec![b'a'; 10_000];
        bytes.push(0);
        assert!(is_binary(&bytes));
    }

    #[test]
    fn blocked_load_times_out_and_late_result_cannot_replace_retry() {
        let path = std::env::temp_dir().join(format!(
            "rusted-blocked-load-{}-{}.txt", std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::write(&path, "on disk\r\n").unwrap();
        let mut app = crate::tests::test_app();
        app.tabs.clear();
        app.new_tab(Some(path.clone()), String::new(), false, 0);
        let (release, blocked) = mpsc::channel();
        let (finished, completion) = mpsc::channel();
        let (repaint_sender, repaint_receiver) = mpsc::channel();
        app.ctx.set_repaint_observer(move |info| {
            let _ = repaint_sender.send(info.delay);
        });
        let before_start = Instant::now();
        app.start_file_load_with(0, true, move |_| {
            blocked.recv().unwrap();
            finished.send(()).unwrap();
            Ok(b"late result".to_vec())
        });
        let (started, deadline) = match &app.tabs[0].file_state {
            FileState::Loading { started, deadline, .. } => (*started, *deadline),
            _ => panic!("file is not loading"),
        };
        assert!(deadline >= before_start + Duration::from_secs(15));
        assert!(repaint_receiver.try_iter().any(|delay| delay == Duration::from_secs(1)));
        assert_eq!(app.tabs[0].text, format!("Loading {}, please wait...", path.display()));
        for (elapsed, dots, delay) in [
            (Duration::ZERO, "...", Duration::from_secs(1)),
            (Duration::from_millis(999), "...", Duration::from_millis(1)),
            (Duration::from_secs(1), ".", Duration::from_secs(1)),
            (Duration::from_secs(2), "..", Duration::from_secs(1)),
            (Duration::from_secs(3), "...", Duration::from_secs(1)),
        ] {
            app.finish_file_loads_at(started + elapsed);
            assert_eq!(app.tabs[0].text, format!("Loading {}, please wait{dots}", path.display()));
            assert!(repaint_receiver.try_iter().any(|requested| requested == delay));
        }
        assert!(!app.tabs[0].file_ready());
        assert!(app.tabs[0].tail_requested());
        app.toggle_tail();
        assert!(!app.tabs[0].tail_requested());
        app.toggle_tail();
        assert!(app.tabs[0].tail_requested());
        let ctx = app.ctx.clone();
        app.tabs[0].filter_text = "Loading".into();
        app.apply_search();
        app.tabs[0].highlight = Some(0);
        let mut theme_colors = Vec::new();
        for light in [false, true] {
            app.light_theme = light;
            let mut color = None;
            for wrap in [false, true] {
                app.tabs[0].word_wrap = wrap;
                app.focus_editor = true;
                for events in [vec![], vec![egui::Event::Text("x".into())]] {
                    let input = egui::RawInput { events, ..Default::default() };
                    let mut output = ctx.run_ui(input, |ui| {
                        egui::CentralPanel::default().show(ui, |ui| app.editor_ui(ui));
                    });
                    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == app.tabs[0].text.as_str() => Some(text),
                        _ => None,
                    }).expect("loading text is visible");
                    for section in &text.galley.job.sections {
                        let actual = section.format.color;
                        assert!(actual.b() > actual.r() && actual.b() > actual.g());
                        assert_eq!(*color.get_or_insert(actual), actual);
                    }
                    output.textures_delta.clear();
                }
                assert_eq!(app.tabs[0].text, format!("Loading {}, please wait...", path.display()));
            }
            theme_colors.push(color.unwrap());
        }
        let brightness = |color: Color32| u16::from(color.r()) + u16::from(color.g()) + u16::from(color.b());
        assert!(brightness(theme_colors[1]) < brightness(theme_colors[0]));
        app.save();
        assert_eq!(std::fs::read(&path).unwrap(), b"on disk\r\n");

        app.finish_file_loads_at(deadline - Duration::from_millis(1));
        assert!(matches!(app.tabs[0].file_state, FileState::Loading { .. }));
        app.message = Some("Unrelated status".into());
        app.finish_file_loads_at(deadline);
        assert_eq!(app.tabs[0].text, format!("Failed to load {}, check the path is accessible.\nFile load timed out", path.display()));
        assert_eq!(app.message.as_deref(), Some("Unrelated status"));
        assert!(!app.tabs[0].tail);
        app.finish_file_loads_at(deadline + Duration::from_secs(1));
        assert!(app.tabs[0].text.starts_with("Failed to load "));

        app.open_startup_file(path.clone(), true);
        app.wait_for_file_io();
        assert_eq!(app.tabs[0].text, "on disk\n");
        assert!(app.tabs[0].tail && app.tabs[0].crlf);
        release.send(()).unwrap();
        completion.recv_timeout(Duration::from_secs(2)).unwrap();
        app.finish_file_loads();
        assert_eq!(app.tabs[0].text, "on disk\n");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn missing_file_fails_without_waiting_for_timeout() {
        let path = std::env::temp_dir().join(format!(
            "rusted-missing-load-{}-{}", std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        )).join("file.txt");
        let mut app = crate::tests::test_app();
        let error = std::fs::read(&path).unwrap_err().to_string();
        app.open_startup_file(path.clone(), false);
        app.wait_for_file_io();
        assert_eq!(app.tabs[app.active].text, format!("Failed to load {}, check the path is accessible.\n{error}", path.display()));
        assert!(app.message.is_none());
        assert!(!app.tabs[app.active].file_ready());
    }

    #[test]
    fn completed_read_is_not_timed_out_during_processing() {
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join("rusted-processing-test.txt");
        app.tabs.clear();
        app.new_tab(Some(path), "Loading".into(), false, 0);
        let (sender, receiver) = mpsc::channel();
        let deadline = Instant::now() + LOAD_TIMEOUT;
        app.tabs[0].file_state = FileState::Loading {
            receiver, started: deadline - LOAD_TIMEOUT, deadline, reading: true, tail: false, dots: 3,
        };
        sender.send(FileLoadEvent::ReadFinished(deadline - Duration::from_millis(1))).unwrap();
        app.finish_file_loads_at(deadline + Duration::from_secs(1));
        assert!(matches!(app.tabs[0].file_state, FileState::Loading { reading: false, .. }));
        sender.send(FileLoadEvent::Finished(Ok(decode_file(b"loaded".to_vec())))).unwrap();
        app.finish_file_loads_at(deadline + Duration::from_secs(2));
        assert_eq!(app.tabs[0].text, "loaded");
        assert!(app.tabs[0].file_ready());
    }

    #[test]
    fn blocked_tail_read_does_not_block_ui_or_apply_after_stopping() {
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join("rusted-blocked-tail.txt");
        app.tabs[0].path = Some(path.clone());
        app.tabs[0].tail = true;
        let original = app.tabs[0].text.clone();
        let (release, blocked) = mpsc::channel();
        let (finished, completion) = mpsc::channel();
        start_tail_read(&mut app.tabs[0], &app.ctx, path, move |_, _, _| {
            blocked.recv().unwrap();
            finished.send(()).unwrap();
            Ok(TailUpdate::Append { text: "late".into(), bytes: 4 })
        }).unwrap();
        app.new_tab(None, "another tab".into(), false, 0);
        assert_eq!(app.tabs[1].text, "another tab");
        app.active = 0;
        app.toggle_tail();
        release.send(()).unwrap();
        completion.recv_timeout(Duration::from_secs(2)).unwrap();
        app.update_filter(false);
        assert_eq!(app.tabs[0].text, original);
        assert!(!app.tabs[0].tail);
    }

    #[test]
    fn inactive_tail_indicator_tracks_failure_and_recovery() {
        let path = std::env::temp_dir().join(format!(
            "rusted-tail-connection-{}-{}.txt", std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let other_path = path.with_extension("other");
        std::fs::write(&path, "content").unwrap();
        std::fs::write(&other_path, "other").unwrap();
        let mut app = crate::tests::test_app();
        app.tabs.clear();
        app.new_tab(Some(path.clone()), "content".into(), false, 7);
        app.tabs[0].tail = true;
        app.new_tab(Some(other_path.clone()), "other".into(), false, 5);
        app.tabs[1].tail = true;
        app.message = Some("Unrelated status".into());
        std::fs::remove_file(&path).unwrap();
        let ctx = app.ctx.clone();
        let mut frame = eframe::Frame::_new_kittest();
        let run_logic = |app: &mut App, frame: &mut eframe::Frame| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                eframe::App::logic(app, ui.ctx(), frame);
            });
            output.textures_delta.clear();
        };
        let wait_for = |app: &mut App, frame: &mut eframe::Frame, failed: bool| {
            app.last_poll = Instant::now() - TAIL_POLL;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                run_logic(app, frame);
                if app.tabs[0].tail_error.is_some() == failed && app.tabs[0].tail_read.is_none() {
                    break;
                }
                assert!(Instant::now() < deadline, "tail poll did not complete");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        wait_for(&mut app, &mut frame, true);
        assert!(app.tabs[0].tail);
        assert!(app.tabs[0].tail_error.as_deref().is_some_and(|error| !error.is_empty()));
        assert!(app.tabs[1].tail_error.is_none());
        assert_eq!(app.message.as_deref(), Some("Unrelated status"));

        std::fs::write(&path, "content").unwrap();
        wait_for(&mut app, &mut frame, false);
        assert_eq!(app.tabs[0].text, "content");
        assert_eq!(app.message.as_deref(), Some("Unrelated status"));
        app.wait_for_file_io();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(other_path).unwrap();
    }

    #[test]
    fn stale_tail_failure_does_not_mark_a_changed_path() {
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join("rusted-old-tail.txt");
        app.tabs[0].path = Some(path.clone());
        app.tabs[0].tail = true;
        let (release, blocked) = mpsc::channel();
        start_tail_read(&mut app.tabs[0], &app.ctx, path, move |_, _, _| {
            blocked.recv().unwrap();
            Err(std::io::Error::other("old path unavailable"))
        }).unwrap();
        app.tabs[0].path = Some(std::env::temp_dir().join("rusted-new-tail.txt"));
        release.send(()).unwrap();
        app.wait_for_file_io();
        assert!(app.tabs[0].tail_error.is_none());
        assert!(app.message.is_none());
    }
}
