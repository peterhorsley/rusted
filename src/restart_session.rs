use crate::app::App;
use crate::preview_selection::SelectionSnapshot;
use crate::search::HighlightColor;
use crate::wrapped_preview::ViewSnapshot;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Session<T> {
    format: u32,
    active: usize,
    font_size: f32,
    filter_history: Vec<T>,
    replace_history: Vec<T>,
    tabs: Vec<Tab<T>>,
}

#[derive(Serialize, Deserialize)]
struct Tab<T> {
    path: Option<Vec<u16>>,
    text: T,
    saved_text: T,
    crlf: bool,
    disk_len: u64,
    filter_open: bool,
    filter_text: T,
    replace_text: T,
    case_sensitive: bool,
    special_chars: bool,
    applied: (T, bool, bool),
    highlight_color: HighlightColor,
    highlight: Option<usize>,
    goto_open: bool,
    goto_text: T,
    goto_line: Option<usize>,
    word_wrap: bool,
    hidden_chars: bool,
    tail: bool,
    #[serde(default)]
    new_file: bool,
    view: ViewSnapshot,
    selection: Option<SelectionSnapshot>,
}

// The session carried across an update restart, stored in the settings directory.
pub(crate) fn path() -> Option<PathBuf> {
    crate::settings::recent_file().map(|path| path.with_file_name("session-restore.json"))
}

pub(crate) fn ensure_restartable(app: &App) -> io::Result<()> {
    if !app.pending_saves.is_empty() || !app.abandoned_folders.is_empty() {
        return Err(io::Error::other("Wait for pending file operations to finish before updating"));
    }
    if app.tabs.iter().any(|tab| !tab.file_ready()) {
        return Err(io::Error::other("Close or resolve tabs that are still loading or failed before updating"));
    }
    if app.browser.is_some() || app.unsaved_prompt.is_some() || app.pending_unsaved_action.is_some()
        || app.close_after_save.is_some() || app.quit_approved || app.about_open
        || app.new_folder_prompt_open() || !app.binary_files.is_empty() || app.transparency.dialog.is_some()
    {
        return Err(io::Error::other("Close the current dialog before updating"));
    }
    Ok(())
}

pub(crate) fn save(app: &App, path: &Path) -> io::Result<()> {
    let result = (|| {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let mut file = std::fs::File::create(path)?;
        write(app, &mut file)?;
        file.sync_all()
    })();
    match &result {
        Ok(()) => app_log!("Saved the session for restart: {} ({} tab(s))", path.display(), app.tabs.len()),
        Err(error) => {
            app_log!("Cannot save the session to {}: {error}", path.display());
            let _ = std::fs::remove_file(path);
        }
    }
    result
}

// Removes the file once restored. A file that cannot be restored is set aside so that it does not
// fail again on every launch.
pub(crate) fn restore_file(app: &mut App, path: &Path) -> io::Result<()> {
    let result = std::fs::File::open(path).and_then(|file| restore(app, file));
    match result {
        Ok(()) => {
            app_log!("Restored the saved session from {} ({} tab(s))", path.display(), app.tabs.len());
            std::fs::remove_file(path).map_err(|error| {
                let error = io::Error::other(format!("restored, but cannot remove {}: {error}", path.display()));
                app_log!("{error}");
                error
            })
        }
        Err(error) => {
            let kept = path.with_extension("json.failed");
            let error = io::Error::other(match std::fs::rename(path, &kept) {
                Ok(()) => format!("{error}; the saved session was kept as {}", kept.display()),
                Err(_) => format!("{error}; the saved session is at {}", path.display()),
            });
            app_log!("Cannot restore the saved session: {error}");
            Err(error)
        }
    }
}

pub(crate) fn write(app: &App, writer: impl Write) -> io::Result<()> {
    ensure_restartable(app)?;
    let session = Session {
        format: FORMAT,
        active: app.active,
        font_size: app.font_size,
        filter_history: app.filter_history.iter().map(String::as_str).collect(),
        replace_history: app.replace_history.iter().map(String::as_str).collect(),
        tabs: app.tabs.iter().map(|tab| Tab {
            path: tab.path.as_ref().map(|path| path.as_os_str().encode_wide().collect()),
            text: tab.text.as_str(),
            saved_text: tab.saved_text.as_str(),
            crlf: tab.crlf,
            disk_len: tab.disk_len,
            filter_open: tab.filter_open,
            filter_text: tab.filter_text.as_str(),
            replace_text: tab.replace_text.as_str(),
            case_sensitive: tab.case_sensitive,
            special_chars: tab.special_chars,
            applied: (tab.applied.0.as_str(), tab.applied.1, tab.applied.2),
            highlight_color: tab.highlight_color,
            highlight: tab.highlight,
            goto_open: tab.goto_open,
            goto_text: tab.goto_text.as_str(),
            goto_line: tab.goto_line,
            word_wrap: tab.word_wrap,
            hidden_chars: tab.hidden_chars,
            tail: tab.tail,
            new_file: tab.new_file,
            view: tab.preview.snapshot(),
            selection: tab.preview.selection.snapshot(tab.text.revision()),
        }).collect(),
    };
    validate(&session)?;
    let mut writer = io::BufWriter::new(writer);
    serde_json::to_writer(&mut writer, &session).map_err(json_error)?;
    writer.flush()
}

pub(crate) fn restore(app: &mut App, reader: impl Read) -> io::Result<()> {
    let session: Session<String> = serde_json::from_reader(io::BufReader::new(reader)).map_err(json_error)?;
    validate(&session)?;
    if app.tabs.len() != 1 || !app.tabs[0].file_ready() || app.tabs[0].path.is_some() || !app.tabs[0].text.is_empty()
        || app.tabs[0].dirty || !app.pending_saves.is_empty()
    {
        return Err(io::Error::other("Cannot restore a restart session into an existing editor session"));
    }
    app.tabs.clear();
    app.next_id = 0;
    app.font_size = session.font_size;
    app.filter_history = session.filter_history;
    app.replace_history = session.replace_history;
    for saved in session.tabs {
        let path = saved.path.map(|wide| PathBuf::from(std::ffi::OsString::from_wide(&wide)));
        app.new_tab(path, saved.text, saved.crlf, saved.disk_len);
        let tab = app.tabs.last_mut().expect("new_tab added a tab");
        tab.saved_text = saved.saved_text;
        tab.new_file = saved.new_file;
        tab.dirty = tab.new_file || tab.text != tab.saved_text;
        tab.filter_open = saved.filter_open;
        tab.filter_text = saved.filter_text;
        tab.replace_text = saved.replace_text;
        tab.case_sensitive = saved.case_sensitive;
        tab.special_chars = saved.special_chars;
        tab.applied = saved.applied;
        tab.highlight_color = saved.highlight_color;
        tab.highlight = saved.highlight;
        tab.goto_open = saved.goto_open;
        tab.goto_text = saved.goto_text;
        tab.goto_line = saved.goto_line;
        tab.word_wrap = saved.word_wrap;
        tab.hidden_chars = saved.hidden_chars;
        tab.tail = saved.tail;
        tab.filter.needs_rescan = true;
        tab.search_highlights.search(&tab.text, &tab.applied.0, tab.applied.1, tab.applied.2);
        tab.search_highlights.set_revision(tab.text.revision());
        tab.preview.restore_snapshot(saved.view);
        tab.preview.selection.restore_snapshot(saved.selection, tab.text.revision());
    }
    app.active = session.active;
    app.browser = None;
    app.focus_editor = true;
    Ok(())
}

fn json_error(error: serde_json::Error) -> io::Error {
    io::Error::new(error.io_error_kind().unwrap_or(io::ErrorKind::InvalidData), error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::test_app;
    use std::fs::OpenOptions;

    fn empty_app() -> App {
        let mut app = test_app();
        app.tabs[0].text = String::new().into();
        app.tabs[0].saved_text.clear();
        app
    }

    #[test]
    fn restart_session_roundtrips_tabs_unsaved_text_and_editor_state() {
        let mut app = test_app();
        let original_path = PathBuf::from(std::ffi::OsString::from_wide(&[b'C' as u16, b':' as u16, b'\\' as u16, 0xd800]));
        app.tabs[0].path = Some(original_path.clone());
        app.tabs[0].text = "first\nedited é\nlast".into();
        app.tabs[0].saved_text = "first\noriginal\nlast".into();
        app.tabs[0].dirty = true;
        app.tabs[0].crlf = true;
        app.tabs[0].disk_len = 21;
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "é".into();
        app.tabs[0].replace_text = "x".into();
        app.tabs[0].case_sensitive = true;
        app.tabs[0].applied = ("edited".into(), false, false);
        app.tabs[0].highlight_color = HighlightColor::DarkBlue;
        app.tabs[0].word_wrap = true;
        app.tabs[0].hidden_chars = true;
        app.tabs[0].preview.restore_snapshot(ViewSnapshot {
            anchor: 1, anchor_row: 2, anchor_fraction: 3.0, scroll_x: 0.0, scroll_y: 120.0,
        });
        let revision = app.tabs[0].text.revision();
        app.tabs[0].preview.selection.move_to_line(revision, 1);
        app.new_tab(None, "untitled content".into(), false, 0);
        app.tabs[1].saved_text.clear();
        app.tabs[1].dirty = true;
        app.tabs[1].tail = true;
        app.active = 0;
        app.font_size = 19.0;
        app.filter_history.push("find".into());
        app.replace_history.push("replace".into());

        let path = std::env::temp_dir().join(format!(
            "rusted-session-test-{}-{}.json", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let file = OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
        write(&app, file).unwrap();
        let mut restored = empty_app();
        restore(&mut restored, std::fs::File::open(&path).unwrap()).unwrap();
        std::fs::remove_file(path).unwrap();

        assert_eq!(restored.tabs.len(), 2);
        assert_eq!(restored.active, 0);
        assert_eq!(restored.font_size, 19.0);
        assert_eq!(restored.filter_history, ["find"]);
        assert_eq!(restored.replace_history, ["replace"]);
        let tab = &mut restored.tabs[0];
        assert_eq!(tab.path.as_ref(), Some(&original_path));
        assert_eq!(tab.text, "first\nedited é\nlast");
        assert_eq!(tab.saved_text, "first\noriginal\nlast");
        assert!(tab.dirty && tab.crlf && tab.filter_open && tab.case_sensitive && tab.word_wrap && tab.hidden_chars);
        assert_eq!(tab.disk_len, 21);
        assert_eq!(tab.filter_text, "é");
        assert_eq!(tab.replace_text, "x");
        assert_eq!(tab.applied.0, "edited");
        assert_eq!(tab.highlight_color, HighlightColor::DarkBlue);
        assert_eq!(tab.preview.anchor, 1);
        assert_eq!(tab.preview.selection.caret_position(&mut tab.text), Some((2, 1)));
        assert_eq!(tab.preview.selection.history_availability(tab.text.revision()), (false, false));
        assert_eq!(restored.tabs[1].text, "untitled content");
        assert!(restored.tabs[1].path.is_none() && restored.tabs[1].dirty && restored.tabs[1].tail);
    }

    #[test]
    fn saved_session_file_is_restored_once_and_failures_are_set_aside() {
        let directory = std::env::temp_dir().join(format!(
            "rusted-session-file-test-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let path = directory.join("session-restore.json");
        let mut app = test_app();
        app.tabs[0].text = "unsaved edit".into();
        app.tabs[0].dirty = true;
        save(&app, &path).unwrap();
        let mut restored = empty_app();
        restore_file(&mut restored, &path).unwrap();
        assert_eq!(restored.tabs[0].text, "unsaved edit");
        assert!(!path.exists());

        std::fs::write(&path, b"not a session").unwrap();
        let mut restored = empty_app();
        let error = restore_file(&mut restored, &path).unwrap_err().to_string();
        assert!(error.contains("session-restore.json.failed"), "{error}");
        assert!(!path.exists());
        assert_eq!(std::fs::read(directory.join("session-restore.json.failed")).unwrap(), b"not a session");

        app.open_browser();
        assert!(save(&app, &path).is_err());
        assert!(!path.exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn restart_session_rejects_invalid_data_without_replacing_editor() {
        let mut source = test_app();
        source.tabs[0].text = "aé\nlast".into();
        let revision = source.tabs[0].text.revision();
        source.tabs[0].preview.selection.move_to_line(revision, 0);
        let mut bytes = Vec::new();
        write(&source, &mut bytes).unwrap();
        let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let mut variants = Vec::new();
        let mut invalid = original.clone();
        invalid["format"] = serde_json::json!(2);
        variants.push(invalid);
        let mut invalid = original.clone();
        invalid["active"] = serde_json::json!(1);
        variants.push(invalid);
        let mut invalid = original.clone();
        invalid["tabs"][0]["view"]["anchor"] = serde_json::json!(99);
        variants.push(invalid);
        let mut invalid = original;
        invalid["tabs"][0]["selection"]["Linear"]["head"]["byte"] = serde_json::json!(2);
        variants.push(invalid);
        for invalid in variants {
            let mut target = empty_app();
            let bytes = serde_json::to_vec(&invalid).unwrap();
            assert!(restore(&mut target, bytes.as_slice()).is_err());
            assert_eq!(target.tabs.len(), 1);
            assert!(target.tabs[0].text.is_empty());
        }
        let mut existing = test_app();
        assert!(restore(&mut existing, bytes.as_slice()).is_err());
        assert_eq!(existing.tabs[0].text, "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
    }

    #[test]
    fn restart_session_refuses_unfinished_file_loads_and_dialogs() {
        let mut app = test_app();
        app.open_startup_file(PathBuf::from("nonexistent-restart-test.txt"), false);
        assert!(write(&app, Vec::new()).is_err());
        app.wait_for_file_io();
        let mut app = test_app();
        app.open_browser();
        assert!(write(&app, Vec::new()).is_err());
    }

    #[test]
    fn restart_session_propagates_io_failures() {
        struct FailedWriter;
        impl Write for FailedWriter {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "write denied"))
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        assert_eq!(write(&test_app(), FailedWriter).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn restart_session_restores_position_within_a_wrapped_line() {
        use eframe::egui;
        let frame = |ctx: &egui::Context, app: &mut App, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            }, |ui| app.editor_ui(ui));
            output.textures_delta.clear();
        };
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut original = test_app();
        original.tabs[0].word_wrap = true;
        original.tabs[0].text = format!("{}\nend", "wide ".repeat(1200)).into();
        frame(&ctx, &mut original, vec![]);
        frame(&ctx, &mut original, vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
                phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -300.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        for _ in 0..5 { frame(&ctx, &mut original, vec![]); }
        let before = original.tabs[0].preview.snapshot();
        assert_eq!(before.anchor, 0);
        assert!(before.anchor_row > 0);
        let mut snapshot = Vec::new();
        write(&original, &mut snapshot).unwrap();
        let mut restored = empty_app();
        restore(&mut restored, snapshot.as_slice()).unwrap();
        let restored_ctx = egui::Context::default();
        restored_ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        for _ in 0..5 { frame(&restored_ctx, &mut restored, vec![]); }
        let after = restored.tabs[0].preview.snapshot();
        assert_eq!((after.anchor, after.anchor_row), (before.anchor, before.anchor_row));
        assert!((after.anchor_fraction - before.anchor_fraction).abs() < 1.0);
    }
}

fn validate<T: AsRef<str>>(session: &Session<T>) -> io::Result<()> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidData, message);
    if session.format != FORMAT {
        return Err(invalid("Unsupported restart session format"));
    }
    if session.tabs.is_empty() || session.active >= session.tabs.len() {
        return Err(invalid("Invalid restart session tabs"));
    }
    if !session.font_size.is_finite() || !(6.0..=96.0).contains(&session.font_size) {
        return Err(invalid("Invalid restart session font size"));
    }
    for tab in &session.tabs {
        let view = &tab.view;
        let text = tab.text.as_ref();
        if text.bytes().filter(|byte| *byte == b'\n').take(view.anchor).count() < view.anchor
            || !view.anchor_fraction.is_finite() || !view.scroll_x.is_finite() || !view.scroll_y.is_finite()
        {
            return Err(invalid("Invalid restart session view position"));
        }
        if tab.selection.as_ref().is_some_and(|selection| !selection.validate(text)) {
            return Err(invalid("Invalid restart session selection"));
        }
    }
    Ok(())
}
