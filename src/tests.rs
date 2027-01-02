use crate::app::*;
use crate::document::DocumentText;
use crate::search::*;
use crate::settings::*;
use eframe::egui::{self, Color32, FontId, Key, Modifiers};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(crate) fn test_app() -> App {
    let mut app = App {
        tabs: Vec::new(),
        active: 0,
        next_id: 0,
        recent: Vec::new(),
        font_size: DEFAULT_FONT_SIZE,
        zoom: ZoomState::load(&egui::Context::default(), None).0,
        browser: None,
        unsaved_edits: UnsavedEdits::default(),
        unsaved_edits_path: None,
        #[cfg(windows)]
        auto_update: true,
        #[cfg(windows)]
        auto_update_path: None,
        #[cfg(windows)]
        shell_menu: true,
        #[cfg(windows)]
        shell_menu_path: None,
        #[cfg(windows)]
        shell_menu_key: crate::shell_menu::test_key(),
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
        message: None,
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
        light_theme: false,
        about_icon: None,
        warning_icon: None,
        question_icon: None,
        error_icon: None,
        edit_menu_open: false,
        clipboard_status: Ok(false),
        #[cfg(windows)]
        launches: None,
        clipboard_test_status: Some(Ok(true)),
        window: WindowState {
            pos: None,
            size: egui::vec2(800.0, 600.0),
            maximized: false,
        },
        window_zoom: None,
        last_poll: Instant::now(),
        ctx: egui::Context::default(),
    };
    app.new_tab(None, "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij".into(), false, 0);
    app
}

fn browser_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    browser_frame_at(ctx, app, events, None)
}

fn browser_frame_at(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>, time: Option<f64>) -> egui::FullOutput {
    app.wait_for_file_io();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        time,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.show_ui(ui));
    app.wait_for_file_io();
    output.textures_delta.clear();
    output
}

fn browser_click(ctx: &egui::Context, app: &mut App, pos: egui::Pos2) -> egui::FullOutput {
    let event = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    browser_frame(ctx, app, vec![egui::Event::PointerMoved(pos), event(true)]);
    browser_frame(ctx, app, vec![event(false)]);
    browser_frame(ctx, app, vec![])
}

#[test]
fn browser_open_from_menu_selects_path() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "File"));
    browser_click(&ctx, &mut app, find_label(&output, "Open"));
    assert!(app.browser.is_some());
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("replacement".into())]);
    assert_eq!(app.browser.as_ref().unwrap().dir_input, "replacement");
}

#[test]
fn binary_files_are_rejected_with_a_modal_dialog() {
    let root = std::env::temp_dir().join(format!(
        "rusted-binary-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let first = root.join("first.bin");
    let second = root.join("second.bin");
    std::fs::write(&first, b"binary\0data").unwrap();
    std::fs::write(&second, b"\xff\xfe\xfd\xfc").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    let original = app.tabs[0].text.clone();
    app.open_startup_file(first.clone(), true);
    app.open_path(second.clone());
    app.wait_for_file_io();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, original);
    assert_eq!(app.binary_files.len(), 2);

    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Cannot open file");
    let message = format!("{} is a binary file, not currently supported.", app.binary_files[0].display());
    find_label(&output, &message);
    assert!(app.error_icon.as_ref().unwrap().is_ok());
    assert!(ctx.memory(|memory| memory.area_rect(egui::Id::unique("binary_file_dialog"))).is_some());
    let original_count = app.tabs.len();
    ctx.run_ui(egui::RawInput { events: vec![key_event(Key::N, Modifiers::COMMAND)], ..Default::default() }, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert_eq!(app.tabs.len(), original_count);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "OK"));
    assert_eq!(app.binary_files.len(), 1);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(app.binary_files.is_empty());
    assert_eq!(app.tabs[0].text, original);
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(second).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn binary_startup_file_leaves_an_empty_tab() {
    let path = std::env::temp_dir().join(format!(
        "rusted-binary-startup-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, b"\0").unwrap();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), false);
    app.wait_for_file_io();
    assert_eq!(app.tabs.len(), 1);
    assert!(app.tabs[0].path.is_none());
    assert!(app.tabs[0].text.is_empty());
    assert_eq!(app.binary_files, vec![path.clone()]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn browser_hides_and_restores_editor_bars() {
    for mode in [BrowserMode::Open, BrowserMode::SaveAs] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        let editor = browser_frame(&ctx, &mut app, vec![]);
        for label in ["Untitled", "Find", "Word wrap", "Hidden characters", "Tail"] {
            find_label(&editor, label);
        }
        app.browser = Some(Browser::new(mode, std::env::temp_dir(), String::new()));
        let browser = browser_frame(&ctx, &mut app, vec![]);
        find_label(&browser, "File");
        find_label(&browser, "Path:");
        for label in ["Untitled", "Find", "Word wrap", "Hidden characters", "Tail"] {
            assert!(!browser.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(text) if text.galley.job.text == label
            )), "{label} must be hidden in the browser");
        }
        let editor = browser_click(&ctx, &mut app, find_label(&browser, "Cancel"));
        assert!(app.browser.is_none());
        for label in ["Untitled", "Find", "Word wrap", "Hidden characters", "Tail"] {
            find_label(&editor, label);
        }
    }
}

#[test]
fn browser_path_selection_paste_and_live_navigation() {
    let root = std::env::temp_dir().join(format!(
        "rusted-browser-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let first = root.join("first");
    let second = root.join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(second.join("hello.txt"), "hello").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, first.clone(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(second.to_string_lossy().into_owned())]);
    let browser = app.browser.as_ref().unwrap();
    assert_eq!(browser.dir, second);
    assert_eq!(browser.dir_input, second.to_string_lossy());
    assert!(browser.entries.iter().any(|entry| entry.name == "hello.txt" && entry.size == Some(5)));
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("-missing".into())]);
    let browser = app.browser.as_ref().unwrap();
    assert_eq!(browser.dir, second);
    assert!(browser.dir_input.ends_with("-missing"));
    browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Text(first.to_string_lossy().into_owned())]);
    assert_eq!(app.browser.as_ref().unwrap().dir, first);
    std::fs::remove_file(second.join("hello.txt")).unwrap();
    std::fs::remove_dir(&first).unwrap();
    std::fs::remove_dir(&second).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn browser_enter_opens_existing_file_path_without_editing_it() {
    let path = std::env::temp_dir().join(format!(
        "rusted open path-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "first\nsecond").unwrap();
    for (already_open, same_frame) in [(false, false), (false, true), (true, false)] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        if already_open {
            app.open_path(path.clone());
            app.wait_for_file_io();
        }
        let tab_count = app.tabs.len();
        app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
        browser_frame(&ctx, &mut app, vec![]);
        let mut events = vec![egui::Event::Paste(path.to_string_lossy().into_owned())];
        if same_frame {
            events.push(key_event(Key::Enter, Modifiers::NONE));
        }
        browser_frame(&ctx, &mut app, events);
        if same_frame {
            browser_frame(&ctx, &mut app, vec![]);
        } else {
            browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
        }
        assert!(app.browser.is_none(), "already_open={already_open}, same_frame={same_frame}");
        let tab = &app.tabs[app.active];
        assert_eq!(tab.path.as_deref(), Some(path.as_path()));
        assert_eq!(tab.text.as_str(), "first\nsecond");
        assert!(!tab.dirty);
        assert_eq!(app.tabs.len(), tab_count + usize::from(!already_open));
        browser_frame(&ctx, &mut app, vec![]);
        browser_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
        assert_eq!(app.tabs[app.active].text.as_str(), "xfirst\nsecond");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn browser_path_tab_missing_path_and_save_as_keep_listing_behavior() {
    let path = std::env::temp_dir().join(format!(
        "rusted-path-behavior-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "existing").unwrap();
    for (mode, exists, key) in [
        (BrowserMode::Open, true, Key::Tab),
        (BrowserMode::Open, false, Key::Enter),
    ] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.browser = Some(Browser::new(mode, std::env::temp_dir(), "save.txt".into()));
        browser_frame(&ctx, &mut app, vec![]);
        browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
        let input = if exists { path.clone() } else { path.with_extension("missing") };
        browser_frame(&ctx, &mut app, vec![egui::Event::Paste(input.to_string_lossy().into_owned())]);
        browser_frame(&ctx, &mut app, vec![key_event(key, Modifiers::NONE)]);
        assert!(app.browser.is_some());
        assert_eq!(app.browser.as_ref().unwrap().dir_input, input.to_string_lossy());
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_table"))));
        assert_eq!(app.tabs.len(), 1);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn save_browser_requires_the_displayed_path_to_be_an_existing_directory() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-save-path-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let destination = dir.join("destination");
    let file = dir.join("not-a-directory");
    let untitled = dir.join("Untitled");
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::write(&file, "file").unwrap();
    std::fs::write(&untitled, "original").unwrap();
    for path in [dir.join("missing").to_string_lossy().into_owned(), file.to_string_lossy().into_owned()] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "Untitled".into()));
        browser_frame(&ctx, &mut app, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
        browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
        let typed = format!("{path}{}Untitled", std::path::MAIN_SEPARATOR);
        browser_frame(&ctx, &mut app, vec![egui::Event::Paste(typed)]);
        assert_eq!(app.browser.as_ref().unwrap().dir_input, path);
        assert_eq!(app.browser.as_ref().unwrap().name, "Untitled");
        assert_eq!(app.browser.as_ref().unwrap().dir, dir);
        browser_frame(&ctx, &mut app, vec![]);
        browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
        assert!(app.browser.is_some(), "Enter must not save with path {path:?}");
        let output = browser_frame(&ctx, &mut app, vec![]);
        browser_click(&ctx, &mut app, find_label(&output, "Save"));
        assert!(app.browser.is_some(), "Save must be disabled with path {path:?}");
        assert_eq!(std::fs::read_to_string(&untitled).unwrap(), "original");
        assert!(app.tabs[0].path.is_none());

        ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
        browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
        browser_frame(&ctx, &mut app, vec![egui::Event::Paste(destination.join("Untitled").to_string_lossy().into_owned())]);
        let output = browser_frame(&ctx, &mut app, vec![]);
        browser_click(&ctx, &mut app, find_label(&output, "Save"));
        assert!(app.browser.is_none());
        let saved = destination.join("Untitled");
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
        std::fs::remove_file(saved).unwrap();
    }
    let later = dir.join("created-after-typing");
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "Untitled".into()));
    browser_frame(&ctx, &mut app, vec![]);
    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
    browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(later.join("Untitled").to_string_lossy().into_owned())]);
    std::fs::create_dir(&later).unwrap();
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    app.browser.as_mut().unwrap().path_changed();
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert!(app.browser.is_none());
    assert_eq!(std::fs::read_to_string(later.join("Untitled")).unwrap(), "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
    assert_eq!(std::fs::read_to_string(&untitled).unwrap(), "original");
    std::fs::remove_file(later.join("Untitled")).unwrap();
    std::fs::remove_dir(later).unwrap();
    std::fs::remove_file(untitled).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(destination).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn save_browser_new_folder_creates_and_enters_directory() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-new-folder-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "saved.txt".into()));
    let output = browser_frame(&ctx, &mut app, vec![]);
    let new_folder = find_label(&output, "New folder");
    assert!(find_label(&output, "Up").x < new_folder.x);
    assert!(new_folder.x < find_label(&output, "Cancel").x);
    browser_click(&ctx, &mut app, new_folder);
    assert!(app.new_folder_prompt_open());
    assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("new_folder_name"))));

    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events: vec![key_event(Key::N, Modifiers::COMMAND)],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert_eq!(app.tabs.len(), 1);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Up"));
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    assert!(app.new_folder_prompt_open());
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(!app.new_folder_prompt_open());
    assert!(app.browser.is_some());

    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "New folder"));
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(!app.new_folder_prompt_open());
    assert!(app.unsaved_prompt.is_none());
    assert!(app.browser.is_some());

    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "New folder"));
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("new directory".into())]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    let child = dir.join("new directory");
    assert!(child.is_dir());
    let browser = app.browser.as_ref().unwrap();
    assert!(browser.new_folder.is_none());
    assert_eq!(browser.dir, child);
    assert_eq!(browser.dir_input, child.to_string_lossy());
    assert_eq!(browser.name, "saved.txt");
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert!(app.browser.is_none());
    let saved = child.join("saved.txt");
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
    std::fs::remove_file(saved).unwrap();
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn save_browser_new_folder_validates_path_and_name_and_reports_errors() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-new-folder-errors-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let existing = dir.join("existing");
    let file = dir.join("file.txt");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(&file, "file").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, dir.clone(), String::new()));
    let output = browser_frame(&ctx, &mut app, vec![]);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "New folder"
    )));
    app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "saved.txt".into()));
    for path in [dir.join("missing").to_string_lossy().into_owned(), file.to_string_lossy().into_owned(), String::new()] {
        app.browser.as_mut().unwrap().dir_input = path;
        let output = browser_frame(&ctx, &mut app, vec![]);
        browser_click(&ctx, &mut app, find_label(&output, "New folder"));
        assert!(!app.new_folder_prompt_open());
        assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    }
    app.browser.as_mut().unwrap().dir_input = dir.to_string_lossy().into_owned();
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "New folder"));
    for name in ["", "../escape", "nested/child", "existing"] {
        let prompt = app.browser.as_mut().unwrap().new_folder.as_mut().unwrap();
        prompt.name = name.into();
        let output = browser_frame(&ctx, &mut app, vec![]);
        browser_click(&ctx, &mut app, find_label(&output, "Create"));
        let prompt = app.browser.as_ref().unwrap().new_folder.as_ref().unwrap();
        let error = prompt.error.as_deref().unwrap();
        if name == "existing" {
            assert!(error.starts_with("Cannot create folder"), "{error}");
        } else {
            assert_eq!(error, "Enter a single folder name.");
        }
        assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    }
    let output = browser_frame(&ctx, &mut app, vec![]);
    let modal = ctx.memory(|memory| memory.area_rect(egui::Id::unique("new_folder_prompt"))).unwrap();
    let cancel = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Cancel" => {
            let pos = text.pos + text.galley.rect.center().to_vec2();
            modal.contains(pos).then_some(pos)
        }
        _ => None,
    }).unwrap();
    browser_click(&ctx, &mut app, cancel);
    assert!(!app.new_folder_prompt_open());
    assert!(app.browser.is_some());
    assert!(!dir.join("nested").exists());
    let removed = dir.join("removed");
    std::fs::create_dir(&removed).unwrap();
    app.browser.as_mut().unwrap().go(removed.clone());
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "New folder"));
    std::fs::remove_dir(&removed).unwrap();
    app.browser.as_mut().unwrap().new_folder.as_mut().unwrap().name = "child".into();
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Create"));
    assert!(app.browser.as_ref().unwrap().new_folder.as_ref().unwrap().error.as_deref().unwrap()
        .starts_with("Cannot create folder"));
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "New folder"));
    assert!(!app.new_folder_prompt_open());
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(existing).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_sort_and_format_metadata() {
    use std::time::{Duration, UNIX_EPOCH};
    use chrono::TimeZone;
    let mut browser = Browser::new(BrowserMode::Open, PathBuf::new(), String::new());
    browser.entries = vec![
        BrowserEntry { name: "large".into(), is_dir: false, size: Some(4096), modified: Some(UNIX_EPOCH + Duration::from_secs(10)) },
        BrowserEntry { name: "folder".into(), is_dir: true, size: None, modified: None },
        BrowserEntry { name: "small".into(), is_dir: false, size: Some(4), modified: Some(UNIX_EPOCH + Duration::from_secs(20)) },
        BrowserEntry { name: "..".into(), is_dir: true, size: None, modified: None },
    ];
    let names = |b: &Browser| b.entries.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>();
    browser.set_sort(SortColumn::Size);
    assert_eq!(names(&browser), ["..", "folder", "small", "large"]);
    browser.set_sort(SortColumn::Size);
    assert_eq!(names(&browser), ["..", "folder", "large", "small"]);
    browser.set_sort(SortColumn::Date);
    assert_eq!(names(&browser), ["..", "folder", "large", "small"]);
    browser.set_sort(SortColumn::Date);
    assert_eq!(names(&browser), ["..", "folder", "small", "large"]);
    browser.set_sort(SortColumn::Name);
    browser.set_sort(SortColumn::Name);
    assert_eq!(names(&browser), ["..", "folder", "small", "large"]);
    assert_eq!(crate::toolbar::format_size(0), "0.0 B");
    assert_eq!(crate::toolbar::format_size(1536), "1.5 K");
    assert_eq!(crate::toolbar::format_size(1_048_576), "1.0 M");
    let local = chrono::Local.with_ymd_and_hms(2024, 2, 29, 13, 7, 0).single().unwrap();
    assert_eq!(crate::toolbar::format_date(local.into()), "2024-02-29 13:07");
}

#[test]
fn browser_header_sort_is_remembered_on_reopen() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let triangle = browser_sort_triangle(&output, "Name");
    assert!(triangle[2].y < triangle[0].y);
    let pos = find_label(&output, "Size");
    let event = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), event(true)]);
    browser_frame(&ctx, &mut app, vec![event(false)]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let triangle = browser_sort_triangle(&output, "Size");
    assert!(triangle[2].y < triangle[0].y);
    let pos = find_label(&output, "Size");
    let event = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), event(true)]);
    browser_frame(&ctx, &mut app, vec![event(false)]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let triangle = browser_sort_triangle(&output, "Size");
    assert!(triangle[2].y > triangle[0].y);
    app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
    let output = browser_frame(&ctx, &mut app, vec![]);
    let triangle = browser_sort_triangle(&output, "Size");
    assert!(triangle[2].y > triangle[0].y);
}

fn browser_sort_triangle(output: &egui::FullOutput, header: &str) -> Vec<egui::Pos2> {
    let label = find_label(output, header);
    output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Path(path) if path.closed && path.points.len() == 3
            && path.points.iter().all(|p| p.x > label.x && p.x < label.x + 80.0 && (p.y - label.y).abs() < 12.0) =>
        {
            Some(path.points.clone())
        }
        _ => None,
    }).unwrap_or_else(|| panic!("missing sort triangle after {header}"))
}

#[test]
fn browser_columns_resize_and_stay_aligned() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-browser-columns-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("entry.txt"), "hello").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, dir.clone(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let name = find_label(&output, "Name");
    let size = find_label(&output, "Size");
    let divider = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::LineSegment { points, .. }
            if points[0].x == points[1].x && points[0].x > name.x && points[0].x < size.x
                && points[0].y <= name.y && points[1].y >= name.y =>
        {
            Some(egui::pos2(points[0].x, name.y))
        }
        _ => None,
    }).expect("name/size divider");
    let size_value = find_label(&output, "5.0 B");
    assert!(size_value.x > divider.x, "size={size_value:?}, divider={divider:?}, header={size:?}");
    let text_left = |text: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(galley) if galley.galley.job.text == text => Some(galley.pos.x),
        _ => None,
    }).unwrap();
    assert!((text_left("Name") - text_left("entry.txt")).abs() < 2.0);
    assert!((text_left("Size") - text_left("5.0 B")).abs() < 10.0);
    let modified = app.browser.as_ref().unwrap().entries.iter().find(|entry| entry.name == "entry.txt").unwrap().modified.unwrap();
    assert!((text_left("Date") - text_left(&crate::toolbar::format_date(modified))).abs() < 10.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(divider), button(divider, true)]);
    let moved = divider + egui::vec2(40.0, 0.0);
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(moved)]);
    browser_frame(&ctx, &mut app, vec![button(moved, false)]);
    let fractions = ctx.data(|data| data.get_temp::<[f32; 2]>(egui::Id::unique("browser_column_widths"))).unwrap();
    assert!(fractions[0] > 0.55);
    let output = browser_frame(&ctx, &mut app, vec![]);
    assert!(find_label(&output, "Size").x > size.x);
    assert!(find_label(&output, "5.0 B").x > size_value.x);
    std::fs::remove_file(dir.join("entry.txt")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_keyboard_opens_directory_and_file() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-browser-keyboard-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let child = dir.join("child");
    let file = child.join("file.txt");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(&file, "keyboard opened").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, dir.clone(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::ArrowDown, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.browser.as_ref().unwrap().dir, child);
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(0));
    browser_frame(&ctx, &mut app, vec![key_event(Key::ArrowDown, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert!(app.browser.is_none());
    assert_eq!(app.tabs[app.active].text, "keyboard opened");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_parent_entry_navigates_by_keyboard_and_mouse() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-browser-parent-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let child = dir.join("child");
    std::fs::create_dir_all(&child).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, child.clone(), String::new()));
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "[..]");
    browser_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    app.browser.as_mut().unwrap().go(child.clone());
    let output = browser_frame(&ctx, &mut app, vec![]);
    let parent = find_label(&output, "[..]");
    browser_click(&ctx, &mut app, parent);
    assert_eq!(app.browser.as_ref().unwrap().dir, child);
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(0));
    browser_click(&ctx, &mut app, parent);
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    app.browser.as_mut().unwrap().top();
    assert!(!app.browser.as_ref().unwrap().entries.iter().any(|entry| entry.name == ".."));
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_mouse_selects_then_opens_entries() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-browser-click-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let child = dir.join("child");
    let file = child.join("example.txt");
    std::fs::create_dir_all(&child).unwrap();
    std::fs::write(&file, "mouse opened").unwrap();

    for mode in [BrowserMode::Open, BrowserMode::SaveAs] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.browser = Some(Browser::new(mode, dir.clone(), "original.txt".into()));
        browser_frame(&ctx, &mut app, vec![]);
        let output = browser_frame(&ctx, &mut app, vec![]);
        let child_pos = find_label(&output, "[child]");
        browser_click(&ctx, &mut app, child_pos);
        let browser = app.browser.as_ref().unwrap();
        assert_eq!(browser.dir, dir);
        assert_eq!(browser.entries[browser.selected_entry.unwrap()].name, "child");
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_table"))),
            "mode={}, focused={:?}", if mode == BrowserMode::Open { "open" } else { "save" },
            ctx.memory(|memory| memory.focused()));
        browser_frame(&ctx, &mut app, vec![egui::Event::Text("c".into())]);
        assert_eq!(app.browser.as_ref().unwrap().typeahead, "c");
        browser_click(&ctx, &mut app, child_pos);
        assert_eq!(app.browser.as_ref().unwrap().dir, child);

        let output = browser_frame_at(&ctx, &mut app, vec![], Some(1.0));
        let file_pos = find_label(&output, "12.0 B");
        browser_click(&ctx, &mut app, file_pos);
        let browser = app.browser.as_ref().unwrap();
        assert_eq!(browser.entries[browser.selected_entry.unwrap()].name, "example.txt");
        assert_eq!(browser.name, "original.txt");
        browser_click(&ctx, &mut app, file_pos);
        if mode == BrowserMode::Open {
            assert!(app.browser.is_none());
            assert_eq!(app.tabs[app.active].text, "mouse opened");
        } else {
            assert_eq!(app.browser.as_ref().unwrap().name, "example.txt");
        }
    }
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_backspace_navigates_up_from_listing() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-browser-backspace-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let child = dir.join("child");
    std::fs::create_dir_all(&child).unwrap();
    for mode in [BrowserMode::Open, BrowserMode::SaveAs] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.browser = Some(Browser::new(mode, child.clone(), "name.txt".into()));
        browser_frame(&ctx, &mut app, vec![]);
        if mode == BrowserMode::SaveAs {
            browser_frame(&ctx, &mut app, vec![]);
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_table")));
            browser_frame(&ctx, &mut app, vec![]);
        } else {
            browser_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
        }
        browser_frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)]);
        let browser = app.browser.as_ref().unwrap();
        assert_eq!(browser.dir, dir);
        assert_eq!(browser.dir_input, dir.to_string_lossy());
        assert_eq!(browser.selected_entry, Some(0));
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_table"))));
        app.browser.as_mut().unwrap().top();
        let top = app.browser.as_ref().unwrap().dir.clone();
        browser_frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)]);
        assert_eq!(app.browser.as_ref().unwrap().dir, top);
    }
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_backspace_edits_path_and_save_name() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let dir = std::env::temp_dir();
    app.browser = Some(Browser::new(BrowserMode::Open, dir.clone(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("not-existing-path".into())]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)]);
    assert_eq!(app.browser.as_ref().unwrap().dir_input, "not-existing-pat");
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);

    let ctx = egui::Context::default();
    app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "sample.txt".into()));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)]);
    assert_eq!(app.browser.as_ref().unwrap().name, "sample.tx");
    assert_eq!(app.browser.as_ref().unwrap().dir, dir);
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("9".into())]);
    assert_eq!(app.browser.as_ref().unwrap().name, "sample.tx9");
}

#[cfg(windows)]
#[test]
fn save_browser_top_lists_drives_without_probing_each_letter() {
    let mut browser = Browser::new(BrowserMode::SaveAs, std::env::temp_dir(), String::new());
    browser.top();
    let ctx = egui::Context::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while browser.listing.is_some() {
        assert!(std::time::Instant::now() < deadline, "drive listing did not finish");
        browser.poll_directory(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(browser.error, None);
    assert!(browser.dir_valid);
    assert!(browser.entries.iter().any(|entry| entry.is_dir && entry.name.len() == 3 && entry.name.ends_with(":\\")));
}

#[test]
fn open_browser_has_path_field_below_the_listing_with_open_and_cancel_buttons() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-open-bottom-path-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let child = dir.join("child");
    std::fs::create_dir_all(&child).unwrap();
    let file = dir.join("opened.txt");
    std::fs::write(&file, "from disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, dir.clone(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let (path, open, cancel, header, up) = (
        find_label(&output, "Path:"), find_label(&output, "Open"), find_label(&output, "Cancel"),
        find_label(&output, "Date"), find_label(&output, "Up"),
    );
    assert!(path.y > header.y && path.y > up.y, "path field must be below the listing");
    assert!((path.y - open.y).abs() < 2.0 && (open.y - cancel.y).abs() < 2.0);
    assert!(path.x < open.x && open.x < cancel.x);
    assert!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.job.text == "Cancel")).count() == 1);
    assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_path"))));

    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
    browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(child.to_string_lossy().into_owned())]);
    assert_eq!(app.browser.as_ref().unwrap().dir, child);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Open"));
    assert!(app.browser.is_some(), "Open on a directory keeps the browser open");

    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
    browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(dir.join("missing.txt").to_string_lossy().into_owned())]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    assert!(app.browser.as_ref().unwrap().error.as_deref().is_some_and(|error| error.starts_with("Cannot access")));
    assert!(app.browser.as_ref().unwrap().file_target.is_none());
    browser_click(&ctx, &mut app, find_label(&output, "Open"));
    assert!(app.browser.is_some(), "Open is disabled for an inaccessible path");
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert!(app.browser.is_some());

    ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
    browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(file.to_string_lossy().into_owned())]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Open"));
    assert!(app.browser.is_none());
    assert_eq!(app.tabs[app.active].path.as_deref(), Some(file.as_path()));
    assert_eq!(app.tabs[app.active].text.as_str(), "from disk");
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(child).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn browser_without_a_file_starts_in_the_home_directory() {
    let mut app = test_app();
    let home = std::env::home_dir().expect("home directory");
    assert_eq!(app.start_dir(), home);
    app.open_browser();
    assert_eq!(app.browser.as_ref().unwrap().dir, home);
    app.close_browser();
    app.save_as();
    assert_eq!(app.browser.as_ref().unwrap().dir, home);
    let dir = std::env::temp_dir();
    app.tabs[0].path = Some(dir.join("existing.txt"));
    assert_eq!(app.start_dir(), dir, "a file's own folder still wins");
}

#[test]
fn save_browser_uses_one_path_field_below_the_listing_with_selected_text() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-save-single-path-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::SaveAs, dir.clone(), "saved.txt".into()));
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let full = dir.join("saved.txt").to_string_lossy().into_owned();
    assert_eq!(app.browser.as_ref().unwrap().path_input, full);
    let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
        _ => None,
    }).collect::<Vec<_>>();
    assert!(!texts.iter().any(|text| text == "Name:"), "{texts:?}");
    assert_eq!(texts.iter().filter(|text| *text == "Path:").count(), 1);
    assert!(texts.contains(&full));
    let (path, save, cancel, header) = (
        find_label(&output, "Path:"), find_label(&output, "Save"), find_label(&output, "Cancel"), find_label(&output, "Date"),
    );
    assert!(path.y > header.y, "path field must be below the listing");
    assert!((path.y - save.y).abs() < 2.0 && (save.y - cancel.y).abs() < 2.0);
    assert!(path.x < save.x && save.x < cancel.x);
    assert!(output.shapes.iter().all(|shape| !matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.job.text == "Cancel" && (text.pos.y - cancel.y).abs() > 20.0)), "Cancel is only shown beside the path");
    let path_id = egui::Id::unique("browser_path");
    assert!(ctx.memory(|memory| memory.has_focus(path_id)));
    let range = egui::text_edit::TextEditState::load(&ctx, path_id).unwrap().cursor.char_range().unwrap();
    let (low, high) = (range.primary.index.min(range.secondary.index), range.primary.index.max(range.secondary.index));
    assert_eq!((usize::from(low), usize::from(high)), (0, full.chars().count()));

    let renamed = dir.join("renamed.txt");
    browser_frame(&ctx, &mut app, vec![egui::Event::Paste(renamed.to_string_lossy().into_owned())]);
    assert_eq!(app.browser.as_ref().unwrap().name, "renamed.txt");
    assert_eq!(app.browser.as_ref().unwrap().dir_input, dir.to_string_lossy());
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert!(app.browser.is_none());
    assert_eq!(std::fs::read_to_string(&renamed).unwrap(), "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
    std::fs::remove_file(renamed).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn save_path_split_and_join_round_trip() {
    use crate::toolbar::{join_save_path, split_save_path};
    let sep = std::path::MAIN_SEPARATOR;
    assert_eq!(join_save_path("C:\\a", "b.txt"), format!("C:\\a{sep}b.txt"));
    assert_eq!(join_save_path("C:\\", "b.txt"), "C:\\b.txt");
    assert_eq!(join_save_path("", "b.txt"), "b.txt");
    assert_eq!(split_save_path("C:\\a\\b.txt", "x"), ("C:\\a".to_owned(), "b.txt".to_owned()));
    assert_eq!(split_save_path("C:\\a\\", "x"), ("C:\\a".to_owned(), String::new()));
    assert_eq!(split_save_path("C:\\b.txt", "x"), ("C:\\".to_owned(), "b.txt".to_owned()));
    assert_eq!(split_save_path("b.txt", "x"), ("x".to_owned(), "b.txt".to_owned()));
}

#[test]
fn browser_typeahead_matches_and_expires() {
    for mode in [BrowserMode::Open, BrowserMode::SaveAs] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        let mut browser = Browser::new(mode, std::env::temp_dir(), String::new());
        browser.entries = (0..80).map(|i| BrowserEntry {
            name: format!("item{i:03}.txt"), is_dir: false, size: Some(0), modified: None,
        }).collect();
        browser.entries.extend(["Alpha", "Alpine", "zebra2"].into_iter().map(|name| BrowserEntry {
            name: name.into(), is_dir: true, size: None, modified: None,
        }));
        browser.listing = None;
        app.browser = Some(browser);
        browser_frame_at(&ctx, &mut app, vec![], Some(0.0));
        if mode == BrowserMode::SaveAs {
            browser_frame_at(&ctx, &mut app, vec![], Some(0.005));
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_table")));
            browser_frame_at(&ctx, &mut app, vec![], Some(0.01));
        } else {
            browser_frame_at(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)], Some(0.01));
        }
        let typed = |text: &str| vec![egui::Event::Text(text.into())];
        browser_frame_at(&ctx, &mut app, typed("A"), Some(0.1));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(80));
        browser_frame_at(&ctx, &mut app, typed("lP"), Some(0.59));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(80));
        browser_frame_at(&ctx, &mut app, typed("i"), Some(0.6));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(81));
        browser_frame_at(&ctx, &mut app, typed("9"), Some(0.7));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(81));
        browser_frame_at(&ctx, &mut app, vec![], Some(1.21));
        assert!(app.browser.as_ref().unwrap().typeahead.is_empty());
        browser_frame_at(&ctx, &mut app, typed("Z"), Some(1.22));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(82));
        browser_frame_at(&ctx, &mut app, vec![], Some(1.23));
        let output = browser_frame_at(&ctx, &mut app, vec![], Some(1.24));
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "[zebra2]" =>
                shape.clip_rect.contains(text.pos + text.galley.rect.center().to_vec2()),
            _ => false,
        }), "typeahead selection should scroll into view");
        browser_frame_at(&ctx, &mut app, typed("\n"), Some(1.25));
        assert_eq!(app.browser.as_ref().unwrap().typeahead, "z");
        browser_frame_at(&ctx, &mut app, typed("a"), Some(2.0));
        browser_frame_at(&ctx, &mut app, typed("z"), Some(2.5));
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(82));
        assert_eq!(app.browser.as_ref().unwrap().typeahead, "z");
        if mode == BrowserMode::SaveAs {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique("browser_path")));
            browser_frame_at(&ctx, &mut app, vec![], Some(2.51));
        } else {
            browser_frame_at(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::SHIFT)], Some(2.51));
        }
        browser_frame_at(&ctx, &mut app, typed("new-path"), Some(2.52));
        let browser = app.browser.as_ref().unwrap();
        assert!(browser.dir_input.contains("new-path") || browser.path_input.contains("new-path"));
        assert!(browser.typeahead.is_empty());
    }
}

#[test]
fn browser_typeahead_matches_filename_punctuation_and_spaces() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let mut browser = Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new());
    browser.entries = [".config", ".git", "_file", "my file.txt", "my-file.txt", "éclair"]
        .into_iter().map(|name| BrowserEntry {
            name: name.into(), is_dir: false, size: None, modified: None,
        }).collect();
    app.browser = Some(browser);
    browser_frame_at(&ctx, &mut app, vec![], Some(0.0));
    browser_frame_at(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)], Some(0.01));
    let typed = |text: &str| vec![egui::Event::Text(text.into())];
    browser_frame_at(&ctx, &mut app, typed("."), Some(0.1));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(0));
    browser_frame_at(&ctx, &mut app, typed("g"), Some(0.2));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(1));
    browser_frame_at(&ctx, &mut app, typed("_"), Some(1.0));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(2));
    browser_frame_at(&ctx, &mut app, typed("my"), Some(2.0));
    browser_frame_at(&ctx, &mut app, typed(" "), Some(2.1));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(3));
    browser_frame_at(&ctx, &mut app, typed("my-"), Some(3.0));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(4));
    browser_frame_at(&ctx, &mut app, typed("É"), Some(4.0));
    assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(5));
}

#[test]
fn browser_typeahead_resets_after_directory_change() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let mut browser = Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new());
    browser.entries = vec![BrowserEntry { name: "test".into(), is_dir: false, size: None, modified: None }];
    app.browser = Some(browser);
    browser_frame_at(&ctx, &mut app, vec![], Some(0.0));
    browser_frame_at(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)], Some(0.01));
    browser_frame_at(&ctx, &mut app, vec![egui::Event::Text("t".into())], Some(0.02));
    assert_eq!(app.browser.as_ref().unwrap().typeahead, "t");
    browser_frame_at(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], Some(0.03));
    assert!(app.browser.as_ref().unwrap().typeahead.is_empty());
}

#[test]
fn browser_shift_tab_returns_to_path() {
    for idle_frames in [0, 2] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
        browser_frame(&ctx, &mut app, vec![]);
        browser_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
        for _ in 0..idle_frames {
            browser_frame(&ctx, &mut app, vec![]);
        }
        browser_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::SHIFT)]);
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_path"))));
        browser_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
        browser_frame(&ctx, &mut app, vec![egui::Event::Text("typed-path".into())]);
        assert_eq!(app.browser.as_ref().unwrap().dir_input, "typed-path");
    }
}

#[test]
fn browser_entries_do_not_show_hover_tooltips() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    let mut app = test_app();
    let mut browser = Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new());
    browser.entries = vec![BrowserEntry {
        name: "hover-test.txt".into(), is_dir: false, size: None, modified: None,
    }];
    app.browser = Some(browser);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let pos = find_label(&output, "hover-test.txt");
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    assert_eq!(output.shapes.iter().filter(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "hover-test.txt"
    )).count(), 1);
}

#[test]
fn browser_keyboard_focus_and_scroll_follow_selected_row() {
    for key in [Key::Tab, Key::Enter] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        let mut browser = Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new());
        browser.entries = (0..80).map(|i| BrowserEntry {
            name: format!("item-{i:03}.txt"), is_dir: false, size: Some(0), modified: None,
        }).collect();
        app.browser = Some(browser);
        browser_frame(&ctx, &mut app, vec![]);
        browser_frame(&ctx, &mut app, vec![key_event(key, Modifiers::NONE)]);
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(0));
        assert!(ctx.memory(|memory| memory.has_focus(egui::Id::unique("browser_table"))),
            "key={key:?}, focus={:?}", ctx.memory(|memory| memory.focused()));
        for _ in 0..40 {
            browser_frame(&ctx, &mut app, vec![key_event(Key::ArrowDown, Modifiers::NONE)]);
        }
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(40));
        browser_frame(&ctx, &mut app, vec![]);
        let output = browser_frame(&ctx, &mut app, vec![]);
        let visible = output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "item-040.txt" => {
                shape.clip_rect.contains(text.pos + text.galley.rect.center().to_vec2())
            }
            _ => false,
        });
        assert!(visible, "selected row should scroll into view: {:?}", output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("item-") => Some((text.galley.job.text.clone(), text.pos.y, shape.clip_rect)),
            _ => None,
        }).collect::<Vec<_>>());
        for _ in 0..40 {
            browser_frame(&ctx, &mut app, vec![key_event(Key::ArrowUp, Modifiers::NONE)]);
        }
        assert_eq!(app.browser.as_ref().unwrap().selected_entry, Some(0));
        browser_frame(&ctx, &mut app, vec![]);
        let output = browser_frame(&ctx, &mut app, vec![]);
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "item-000.txt" =>
                shape.clip_rect.contains(text.pos + text.galley.rect.center().to_vec2()),
            _ => false,
        }));
    }
}

#[test]
fn browser_top_button_goes_to_top() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
    let output = browser_frame(&ctx, &mut app, vec![]);
    assert!(find_label(&output, "Top").x < find_label(&output, "Up").x);
    browser_click(&ctx, &mut app, find_label(&output, "Top"));
    let dir = &app.browser.as_ref().unwrap().dir;
    if cfg!(windows) {
        assert!(dir.as_os_str().is_empty());
    } else {
        assert_eq!(dir, Path::new(std::path::MAIN_SEPARATOR_STR));
    }
}

#[test]
fn startup_arguments_support_tail_and_literal_switch_filename() {
    let parse = |args: &[&str]| crate::parse_args(args.iter().map(std::ffi::OsString::from));
    assert_eq!(parse(&[]), Ok((None, false)));
    assert_eq!(parse(&["file.txt"]), Ok((Some(PathBuf::from("file.txt")), false)));
    assert_eq!(parse(&["-t", "file.txt"]), Ok((Some(PathBuf::from("file.txt")), true)));
    assert_eq!(parse(&["file.txt", "-t"]), Ok((Some(PathBuf::from("file.txt")), true)));
    assert_eq!(parse(&[r".\-t"]), Ok((Some(PathBuf::from(r".\-t")), false)));
    assert_eq!(parse(&["-t", r".\-t"]), Ok((Some(PathBuf::from(r".\-t")), true)));
    assert_eq!(parse(&["--"]), Ok((Some(PathBuf::from("--")), false)));
    assert_eq!(parse(&["--", "-t"]), Ok((Some(PathBuf::from("--")), true)));
    assert!(parse(&["--", "file.txt"]).is_err());
    assert!(parse(&["-t"]).is_err());
    assert!(parse(&["first", "second"]).is_err());
}

#[test]
fn startup_tail_opens_file_and_tracks_appends() {
    let path = std::env::temp_dir().join(format!(
        "rusted-startup-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "first\n").unwrap();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), false);
    app.wait_for_file_io();
    assert!(!app.tabs[0].tail);
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].text, "first\n");
    assert!(app.tabs[0].tail);
    assert!(app.tabs[0].scroll_to_end);
    std::fs::write(&path, "first\nsecond\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].text, "first\nsecond\n");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn missing_file_opens_as_unsaved_and_is_created_on_save() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-missing-file-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("new.txt");
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), false);
    app.wait_for_file_io();
    assert!(app.tabs[0].file_ready() && app.tabs[0].dirty && app.tabs[0].text.is_empty());
    assert_eq!(app.tabs[0].tab_title(), "new.txt*");
    assert!(!path.exists());
    app.save();
    app.wait_for_file_io();
    assert!(path.exists() && !app.tabs[0].dirty && !app.tabs[0].new_file);

    app.open_startup_file(dir.join("no-such-dir").join("x.txt"), false);
    app.wait_for_file_io();
    assert!(!app.tabs[app.active].file_ready());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tail_accepts_file_with_active_writer() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-active-writer-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "first\n").unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    assert!(app.tabs[0].tail);
    writer.write_all(b"second\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].text, "first\nsecond\n");
    drop(writer);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn startup_tail_reports_missing_file_without_enabling_tail() {
    let path = std::env::temp_dir().join(format!(
        "rusted-startup-missing-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    )).join("file.txt");
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path, true);
    app.wait_for_file_io();
    assert!(!app.tabs[0].tail);
    assert!(app.tabs[0].text.contains('\n'));
    assert!(app.message.is_none());
    app.tabs.clear();
    app.open_startup_file(std::env::temp_dir(), true);
    app.wait_for_file_io();
    assert!(!app.tabs[0].file_ready());
    assert!(app.tabs[0].text.contains('\n'));
    assert!(app.message.is_none());
}

#[cfg(windows)]
#[test]
fn forwarded_launch_tails_existing_file() {
    let path = std::env::temp_dir().join(format!(
        "rusted-forward-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "on disk").unwrap();
    let mut app = test_app();
    app.open_path(path.clone());
    app.wait_for_file_io();
    app.tabs[app.active].text = "unsaved".into();
    app.tabs[app.active].dirty = true;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.launches = Some(receiver);
    let launch = || crate::single_instance::Launch {
        file: Some(path.clone()), tail: true, error: None, focus_error: None, window: None,
    };
    sender.send(Ok(launch())).unwrap();
    app.handle_launches();
    app.wait_for_file_io();
    assert_eq!(app.tabs[app.active].text, "on disk");
    assert!(app.tabs[app.active].tail);
    sender.send(Ok(launch())).unwrap();
    app.handle_launches();
    app.wait_for_file_io();
    assert!(app.tabs[app.active].tail);
    let active = app.active;
    let count = app.tabs.len();
    sender.send(Ok(crate::single_instance::Launch {
        file: None, tail: false, error: Some("-t requires a file path".into()), focus_error: None, window: None,
    })).unwrap();
    app.handle_launches();
    app.wait_for_file_io();
    assert_eq!(app.tabs.len(), count);
    assert_eq!(app.active, active);
    assert_eq!(app.message.as_deref(), Some("-t requires a file path"));
    std::fs::remove_file(path).unwrap();
}

#[derive(Debug)]
struct TestDrop(PathBuf);

impl egui::DroppedFile for TestDrop {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

#[test]
fn dropped_files_open_once_in_tabs_and_preserve_existing_edits() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "unsaved".into();
    app.tabs[0].dirty = true;
    app.browser = Some(Browser {
        mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
        name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    let dir = std::env::temp_dir();
    let id = format!("rusted-drop-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    let first = dir.join(format!("{id}-1.txt"));
    let second = dir.join(format!("{id}-2.txt"));
    std::fs::write(&first, "first\r\nline").unwrap();
    std::fs::write(&second, "second").unwrap();
    let mut input = egui::RawInput::default();
    input.dropped_files = vec![std::sync::Arc::new(TestDrop(first.clone())), std::sync::Arc::new(TestDrop(second.clone()))];
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    app.wait_for_file_io();
    assert!(input.dropped_files.is_empty());
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.tabs[0].text, "unsaved");
    assert_eq!(app.tabs[1].text, "first\nline");
    assert_eq!(app.tabs[2].text, "second");
    assert_eq!(app.active, 2);
    assert!(app.browser.is_none());
    assert_eq!(app.recent[0], second);
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    assert_eq!(app.tabs.len(), 3);
    app.tabs[1].text.push_str(" modified");
    app.tabs[1].dirty = true;
    #[cfg(windows)]
    app.transparency.open();
    input.dropped_files.push(std::sync::Arc::new(TestDrop(first.clone())));
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.active, 1);
    assert_eq!(app.tabs[1].text, "first\nline modified");
    #[cfg(windows)]
    assert!(app.transparency.dialog.is_some());
    std::fs::remove_file(first).unwrap();
    std::fs::remove_file(second).unwrap();
}

#[test]
fn dropped_invalid_paths_are_reported_without_hiding_successes() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let valid = std::env::temp_dir().join(format!(
        "rusted-drop-valid-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let missing = valid.with_extension("").join("file.txt");
    std::fs::write(&valid, "valid").unwrap();
    let mut input = egui::RawInput::default();
    input.dropped_files = vec![
        std::sync::Arc::new(TestDrop(missing.clone())),
        std::sync::Arc::new(TestDrop(std::env::temp_dir())),
        std::sync::Arc::new(TestDrop(PathBuf::new())),
        std::sync::Arc::new(TestDrop(valid.clone())),
    ];
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    app.wait_for_file_io();
    assert_eq!(app.tabs[app.active].text, "valid");
    let message = app.message.as_deref().unwrap();
    assert!(message.contains("no local path"));
    for path in [&missing, &std::env::temp_dir()] {
        let tab = app.tabs.iter().find(|tab| tab.path.as_ref() == Some(path)).unwrap();
        assert_eq!(tab.text.split_once('\n').unwrap().1, std::fs::read(path).unwrap_err().to_string());
    }
    std::fs::remove_file(valid).unwrap();
}

#[test]
fn dropped_file_replaces_empty_untitled_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text.clear();
    let path = std::env::temp_dir().join(format!(
        "rusted-drop-empty-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "content").unwrap();
    let mut input = egui::RawInput::default();
    input.dropped_files.push(std::sync::Arc::new(TestDrop(path.clone())));
    eframe::App::raw_input_hook(&mut app, &ctx, &mut input);
    app.wait_for_file_io();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, "content");
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn browser_escape_does_not_cancel_nonmodal_transparency() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser {
        mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
        name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    app.transparency.open();
    let run = |app: &mut App, events| {
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        }, |ui| app.show_ui(ui));
        output.textures_delta.clear();
    };
    run(&mut app, vec![]);
    run(&mut app, vec![egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(app.browser.is_none());
    assert!(app.transparency.dialog.is_some());
}

fn frame(ctx: &egui::Context, app: &mut App, mut events: Vec<egui::Event>, alt: bool) -> egui::FullOutput {
    events.insert(0, egui::Event::ModifiersChanged(egui::Modifiers { alt, ..Default::default() }));
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.editor_ui(ui));
    output.textures_delta.clear();
    output
}

#[cfg(windows)]
#[test]
fn restart_session_restores_scrolled_editor_and_caret() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut original = test_app();
        original.tabs[0].text = (0..1000)
            .map(|line| format!("row {line:04} é {}\n", "wide text ".repeat(80)))
            .collect::<String>().into();
        original.tabs[0].saved_text = "before editing".into();
        original.tabs[0].dirty = true;
        original.tabs[0].word_wrap = wrap;
        frame(&ctx, &mut original, vec![], false);
        for _ in 0..8 {
            frame(&ctx, &mut original, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
        }
        let tab = &mut original.tabs[0];
        let caret = tab.preview.selection.caret_position(&mut tab.text).unwrap();
        frame(&ctx, &mut original, vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::Vec2::ZERO,
                phase: egui::TouchPhase::Start,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(if wrap { 0.0 } else { -250.0 }, -1800.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
        for _ in 0..5 { frame(&ctx, &mut original, vec![], false); }
        let anchor = original.tabs[0].preview.anchor;
        let x = original.tabs[0].preview.scroll_offset.x;
        assert!(anchor > 0, "wrap={wrap}");
        if !wrap { assert!(x > 0.0); }
        let mut snapshot = Vec::new();
        crate::restart_session::write(&original, &mut snapshot).unwrap();

        let restored_ctx = egui::Context::default();
        restored_ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut restored = test_app();
        restored.tabs[0].text = String::new().into();
        restored.tabs[0].saved_text.clear();
        crate::restart_session::restore(&mut restored, snapshot.as_slice()).unwrap();
        for _ in 0..5 { frame(&restored_ctx, &mut restored, vec![], false); }
        let tab = &mut restored.tabs[0];
        assert_eq!(tab.preview.selection.caret_position(&mut tab.text), Some(caret), "wrap={wrap}");
        assert_eq!(tab.preview.anchor, anchor, "wrap={wrap}");
        if !wrap { assert!((tab.preview.scroll_offset.x - x).abs() < 1.0); }
    }
}

#[cfg(windows)]
#[test]
fn restart_session_restores_linear_and_rectangular_selection() {
    for wrap in [false, true] {
        for rectangular in [false, true] {
            let ctx = egui::Context::default();
            let mut original = test_app();
            original.tabs[0].word_wrap = wrap;
            original.tabs[0].text = "row 00000 sample\nsecond".into();
            let output = frame(&ctx, &mut original, vec![], false);
            let line = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == "row 00000 sample" => Some(row),
                _ => None,
            }).unwrap();
            let start = line.pos + egui::vec2(line.galley.rows[0].glyphs[0].pos.x, line.galley.rows[0].rect().center().y);
            let end = line.pos + egui::vec2(line.galley.rows[0].glyphs[3].pos.x, line.galley.rows[0].rect().center().y);
            let modifiers = Modifiers { alt: rectangular, ..Modifiers::NONE };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers,
            };
            frame(&ctx, &mut original, vec![egui::Event::PointerMoved(start), button(start, true)], rectangular);
            frame(&ctx, &mut original, vec![egui::Event::PointerMoved(end)], rectangular);
            frame(&ctx, &mut original, vec![button(end, false)], rectangular);
            assert!(original.tabs[0].preview.selection.has_selection());
            let mut snapshot = Vec::new();
            crate::restart_session::write(&original, &mut snapshot).unwrap();
            let mut restored = test_app();
            restored.tabs[0].text = String::new().into();
            restored.tabs[0].saved_text.clear();
            crate::restart_session::restore(&mut restored, snapshot.as_slice()).unwrap();
            restored.tabs[0].preview.selection.request_copy();
            let output = frame(&egui::Context::default(), &mut restored, vec![], false);
            assert!(output.platform_output.commands.iter().any(|command| matches!(
                command, egui::OutputCommand::CopyText(text) if text == "row"
            )), "wrap={wrap}, rectangular={rectangular}");
        }
    }
}

#[test]
fn failed_load_shows_reason_in_red_for_both_themes_and_wrap_modes() {
    let path = std::env::temp_dir().join(format!(
        "rusted-error-color-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    )).join("file.txt");
    let reason = std::fs::read(&path).unwrap_err().to_string();
    let first_line = format!("Failed to load {}, check the path is accessible.", path.display());
    let mut app = test_app();
    app.open_path(path.clone());
    app.message = Some("Unrelated status".into());
    app.wait_for_file_io();
    assert_eq!(app.tabs[app.active].text, format!("{first_line}\n{reason}"));
    assert_eq!(app.message.as_deref(), Some("Unrelated status"));
    app.tabs[app.active].filter_text = "load".into();
    app.apply_search();
    app.tabs[app.active].highlight = Some(0);

    let mut theme_colors = Vec::new();
    for light in [false, true] {
        app.light_theme = light;
        let mut color = None;
        for wrap in [false, true] {
            app.tabs[app.active].word_wrap = wrap;
            let ctx = egui::Context::default();
            let output = frame(&ctx, &mut app, vec![], false);
            for line in [&first_line, &reason] {
                let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == *line => Some(text),
                    _ => None,
                }).expect("error line is visible");
                for section in &text.galley.job.sections {
                    let actual = section.format.color;
                    assert!(actual.r() > actual.g() && actual.r() > actual.b());
                    assert_eq!(*color.get_or_insert(actual), actual);
                }
            }
        }
        theme_colors.push(color.unwrap());
    }
    let brightness = |color: Color32| u16::from(color.r()) + u16::from(color.g()) + u16::from(color.b());
    assert!(brightness(theme_colors[1]) < brightness(theme_colors[0]));

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "recovered").unwrap();
    app.open_path(path.clone());
    app.wait_for_file_io();
    assert_eq!(app.tabs[app.active].text, "recovered");
    let ctx = egui::Context::default();
    let output = frame(&ctx, &mut app, vec![], false);
    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "recovered" => Some(text),
        _ => None,
    }).unwrap();
    assert!(text.galley.job.sections.iter().all(|section| {
        let color = section.format.color;
        color.r() == color.g() && color.g() == color.b()
    }));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn line_number_gutter_stays_flush_when_word_wrap_is_toggled() {
    for scale in [1.0, 1.25, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let mut app = test_app();
        app.tabs[0].text = (0..100).map(|line| format!("row-{line:03}\n")).collect::<String>().into();
        let mut positions = Vec::new();
        for wrap in [false, true, false] {
            app.tabs[0].word_wrap = wrap;
            browser_frame(&ctx, &mut app, vec![]);
            let output = browser_frame(&ctx, &mut app, vec![]);
            let x = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.x),
                _ => None,
            }).unwrap_or_else(|| panic!("missing {label}, scale={scale}, wrap={wrap}"));
            positions.push((x("1"), x("row-000")));
        }
        let char_width = ctx.fonts_mut(|fonts| fonts.glyph_width(&FontId::monospace(app.font_size), '0'));
        for &(number_x, text_x) in &positions {
            assert!((number_x - 2.0 * char_width).abs() <= 0.6, "scale={scale}, number_x={number_x}");
            assert!((text_x - 4.0 * char_width).abs() <= 0.6, "scale={scale}, text_x={text_x}");
            assert!((text_x - positions[0].1).abs() <= 0.6, "scale={scale}, positions={positions:?}");
        }
    }
}

#[test]
fn document_wide_selection_copy_paste_and_undo_with_view_options() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        let original = (0..100)
            .map(|line| format!("{line:03} hit café \t{}\n", "long text ".repeat(10)))
            .collect::<String>();
        app.tabs[0].text = original.clone().into();
        app.tabs[0].saved_text = original.clone();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = true;
        app.tabs[0].filter_text = "hit".into();
        app.apply_search();
        frame(&ctx, &mut app, vec![], false);

        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        frame(&ctx, &mut app, vec![key_event(Key::Home, ctrl)], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, ctrl | Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| {
            matches!(command, egui::OutputCommand::CopyText(text) if text == &original)
        }), "copy must include off-screen lines, wrap={wrap}: {:?}", output.platform_output.commands);

        frame(&ctx, &mut app, vec![egui::Event::Paste("replacement 😀\n".into())], false);
        assert_eq!(app.tabs[0].text, "replacement 😀\n", "wrap={wrap}");
        assert!(app.tabs[0].dirty);
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, original, "undo must restore the whole document, wrap={wrap}");
        assert!(!app.tabs[0].dirty);
    }
}

#[test]
fn document_line_index_tracks_unicode_and_edits() {
    let text = (0..770).map(|i| format!("{i} é😀\n")).collect::<String>();
    let mut document = DocumentText::from(text);
    let verify = |document: &mut DocumentText| {
        let expected = document.split('\n').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(document.line_count(), expected.len());
        let mut byte = 0;
        for (line, content) in expected.iter().enumerate() {
            assert_eq!(document.line_range(line), Some(byte..byte + content.len()), "line {line}");
            byte += content.len() + 1;
        }
        assert_eq!(document.line_range(expected.len()), None);
    };
    verify(&mut document);
    let at = egui::text::CharIndex(0);
    egui::TextBuffer::insert_text(&mut document, "Ω\n", at);
    verify(&mut document);
    egui::TextBuffer::delete_char_range(
        &mut document, egui::text::CharIndex(0)..egui::text::CharIndex(2),
    );
    verify(&mut document);
    document.push_str("tail\n");
    verify(&mut document);
    *document = "😀\nlast".to_owned();
    verify(&mut document);
    *document = "a\nb".to_owned();
    assert_eq!(document.line_range(1), Some(2..3));
    *document = "ab\n".to_owned();
    assert_eq!(document.line_range(1), Some(3..3));
    egui::TextBuffer::replace_with(&mut document, "x\n");
    assert_eq!(document.line_range(1), Some(2..2));
    assert_eq!(egui::TextBuffer::take(&mut document), "x\n");
    verify(&mut document);
}

#[test]
fn virtual_preview_line_index_handles_long_unicode_lines_and_mutation() {
    let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
    let long = format!("{}😀end", "x".repeat(limit - 1));
    let text = format!("{}\n{long}\nafter\n", "short\n".repeat(260));
    let mut document = DocumentText::from(text);
    let rows = document.preview_lines_from(259).unwrap().collect::<Vec<_>>();
    assert_eq!(rows, vec![("short", false), ("", false), (&long[..limit - 1], true), ("after", false), ("", false)]);
    assert_eq!(document.line_range(261).unwrap().start, 260 * 6 + 1);
    assert_eq!(document.line_range(262).unwrap().start, 260 * 6 + 1 + long.len() + 1);
    assert_eq!(document.line_range(263).unwrap().start, 260 * 6 + 1 + long.len() + 1 + "after\n".len());
    assert!(document.preview_lines_from(264).is_none());
    document.push_str("tail");
    assert_eq!(document.preview_lines_from(263).unwrap().collect::<Vec<_>>(), vec![("tail", false)]);
    *document = "changed\n".to_owned();
    assert_eq!(document.preview_lines_from(0).unwrap().collect::<Vec<_>>(), vec![("changed", false), ("", false)]);
}

fn virtual_rows(output: &egui::FullOutput) -> Vec<String> {
    output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("row ") => Some(text.galley.job.text.clone()),
        _ => None,
    }).collect()
}

#[test]
fn viewport_editor_is_default_and_has_no_mode_switch() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
    let output = goto_frame(&ctx, &mut app, vec![]);
    let visible = virtual_rows(&output);
    assert_eq!(visible.first().map(String::as_str), Some("row 0000"));
    assert!(visible.len() < 100, "only viewport rows should be laid out");
    let output = goto_click(&ctx, &mut app, find_label(&output, "Program"));
    find_label(&output, "About");
    #[cfg(windows)]
    {
        let transparency = find_label(&output, "Transparency");
        goto_click(&ctx, &mut app, transparency);
        assert!(app.transparency.dialog.is_some());
    }
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("virtual preview")
    )));
}

#[test]
fn virtual_preview_layouts_only_viewport_and_navigates() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].text = (0..10000).map(|i| format!("row {i:05}\n")).collect::<String>().into();
    frame(&ctx, &mut app, vec![], false);
    let rows = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert!(rows.contains(&"row 00000".to_owned()), "{rows:?}");
    assert!(rows.len() < 100, "viewport laid out {} rows", rows.len());
    frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ], false);
    let wheel = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert_ne!(rows[0], wheel[0], "wheel must advance the viewport");
    app.tabs[0].scroll_to_goto = Some(9000);
    frame(&ctx, &mut app, vec![], false);
    let deep = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert!(deep.contains(&"row 09000".to_owned()), "{deep:?}");
    assert!(deep.len() < 100);
    frame(&ctx, &mut app, vec![key_event(Key::PageDown, Modifiers::NONE)], false);
    let paged = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert!(paged[0] > deep[0], "keyboard PageDown: {deep:?} -> {paged:?}");
    frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
    let end = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert!(end.contains(&"row 09999".to_owned()), "{end:?}");
    frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
    let home = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert_eq!(home[0], "row 00000");
    let original = app.tabs[0].text.to_string();
    frame(&ctx, &mut app, vec![egui::Event::Text("edited".into()), egui::Event::Paste("paste".into())], false);
    assert_eq!(app.tabs[0].text, format!("editedpaste{original}"));
}

#[test]
fn virtual_editing_unicode_selection_history_and_search() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "aé\nhit\nlast".into();
        app.tabs[0].saved_text = app.tabs[0].text.to_string();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "hit".into();
        app.apply_search();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::NONE)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], false);
        assert_eq!(app.tabs[0].text, "a\nhit\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::NONE)], false);
        assert_eq!(app.tabs[0].text, "ahit\nlast");
        assert_eq!(app.tabs[0].filter.results[0].0, 0);
        assert_eq!(app.tabs[0].search_highlights.lines[0], vec![1..4]);
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "a\nhit\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "aé\nhit\nlast");
        assert!(!app.tabs[0].dirty);
        frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "a\nhit\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![egui::Event::Paste("hit\r\n😀".into())], false);
        assert_eq!(app.tabs[0].text, "hit\n😀");
        assert_eq!(app.tabs[0].filter.results, vec![(0, "hit".to_owned(), true)]);
        assert_eq!(app.tabs[0].search_highlights.snapshot, "hit\n😀");
        assert_eq!(app.tabs[0].search_highlights.lines, vec![vec![0..3], vec![]]);
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "a\nhit\nlast");
        frame(&ctx, &mut app, vec![egui::Event::Text("new".into())], false);
        frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "new");
    }
}

#[test]
fn virtual_editing_enter_tab_and_delete_join_lines() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "ab".into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE), key_event(Key::Tab, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "a\n\tb");
    frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "ab");
}

#[test]
fn home_reveals_caret_past_fixed_gutter() {
    for (modifiers, font_size) in [
        (Modifiers::NONE, 14.0), (Modifiers::SHIFT, 14.0), (Modifiers::COMMAND, 14.0),
        (Modifiers::NONE, 30.0),
    ] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.font_size = font_size;
        app.tabs[0].text = format!("{}\nsecond", "abcdefghij".repeat(150)).into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::NONE)], false);
        frame(&ctx, &mut app, vec![], false);
        let end = frame(&ctx, &mut app, vec![], false);
        let end_ime = end.platform_output.ime.expect("caret must be rendered");
        assert!(end_ime.cursor_rect.left() <= end_ime.rect.right() + 1.0);
        frame(&ctx, &mut app, vec![key_event(Key::Home, modifiers)], false);
        frame(&ctx, &mut app, vec![], false);
        let output = frame(&ctx, &mut app, vec![], false);
        let ime = output.platform_output.ime.expect("caret must be rendered");
        assert!((ime.cursor_rect.left() - ime.rect.left()).abs() <= 1.0,
            "caret is hidden behind the gutter: modifiers={modifiers:?}, font_size={font_size}, {ime:?}");
        let tab = &mut app.tabs[0];
        assert_eq!(tab.preview.selection.caret_position(&mut tab.text), Some((1, 1)));
    }
}

#[cfg(windows)]
#[test]
fn consolas_editor_navigation_and_editing() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        if let Err(error) = crate::editor::configure_font(&ctx) {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
            eprintln!("Consolas unavailable: {error}");
            return;
        }
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        let text = "abcdefghij".repeat(150);
        app.tabs[0].text = text.clone().into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![], false);
        }
        frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![], false);
        let output = frame(&ctx, &mut app, vec![], false);
        let ime = output.platform_output.ime.expect("caret must be rendered");
        assert!(ime.rect.contains_rect(ime.cursor_rect), "wrap={wrap}: {ime:?}");
        frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
        assert_eq!(app.tabs[0].text, format!("x{text}"));
    }
}

#[test]
fn enter_at_end_keeps_viewport_stable() {
    for (wrap, long, scroll_end) in [
        (false, false, false), (false, false, true), (false, true, false), (false, true, true),
        (true, false, false), (true, false, true), (true, true, false), (true, true, true),
    ] {
        for before_last_char in [false, true] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            let suffix = if long { " long text".repeat(20) } else { String::new() };
            app.tabs[0].text = (0..100).map(|i| format!("row {i:05}{suffix}\n"))
                .collect::<String>().trim_end_matches('\n').to_owned().into();
            frame(&ctx, &mut app, vec![], false);
            let tab = &mut app.tabs[0];
            tab.preview.selection.move_to_line(tab.text.revision(), if scroll_end { 99 } else { 0 });
            tab.scroll_to_end = scroll_end;
            frame(&ctx, &mut app, vec![], false);
            frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
            for _ in 0..3 {
                frame(&ctx, &mut app, vec![], false);
            }
            if before_last_char {
                frame(&ctx, &mut app, vec![key_event(Key::ArrowLeft, Modifiers::NONE)], false);
            }
            let position = |output: &egui::FullOutput| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text.starts_with("row 00098") => Some(text.pos.y),
                    _ => None,
                }).expect("preceding line should remain rendered")
            };
            let before_output = frame(&ctx, &mut app, vec![], false);
            let before = position(&before_output);
            let ime = before_output.platform_output.ime.expect("caret must be rendered");
            assert!(ime.rect.bottom() - ime.cursor_rect.bottom() >= ime.cursor_rect.height(),
                "missing room below caret: wrap={wrap}, long={long}, scroll_end={scroll_end}: {ime:?}");
            frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)], false);
            if before_last_char {
                assert!(app.tabs[0].text.ends_with(if long { "tex\nt" } else { "0009\n9" }));
            } else {
                assert!(app.tabs[0].text.ends_with('\n'));
            }
            for step in 0..5 {
                let output = frame(&ctx, &mut app, vec![], false);
                let current = position(&output);
                assert!((current - before).abs() <= 1.0,
                    "viewport jumped: wrap={wrap}, long={long}, scroll_end={scroll_end}, before_last_char={before_last_char}, {before} -> {current}");
                if step == 4 {
                    let ime = output.platform_output.ime.expect("caret must be rendered");
                    assert!(ime.cursor_rect.top() >= ime.rect.top() - 2.0
                        && ime.cursor_rect.bottom() <= ime.rect.bottom() + 2.0,
                        "caret outside viewport: wrap={wrap}, long={long}, before_last_char={before_last_char}: {ime:?}");
                }
            }
        }
    }
}

#[test]
fn virtual_goto_last_line_remains_visible() {
    for long in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.focus_editor = false;
        let suffix = if long { "x".repeat(200) } else { String::new() };
        app.tabs[0].text = (0..100).map(|i| format!("row {i:05}{suffix}\n"))
            .collect::<String>().trim_end_matches('\n').to_owned().into();
        frame(&ctx, &mut app, vec![], false);
        app.tabs[0].scroll_to_goto = Some(99);
        let output = frame(&ctx, &mut app, vec![], false);
        let (bottom, clip) = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("row 00099") =>
                Some((text.pos.y + text.galley.rect.bottom(), shape.clip_rect)),
            _ => None,
        }).expect("last line should be rendered");
        assert!(bottom <= clip.bottom() + 2.0, "last line clipped: long={long}, bottom={bottom}, clip={clip:?}");
    }
}

#[test]
fn delete_line_shortcut_handles_boundaries_and_history() {
    for wrap in [false, true] {
        for (original, line, expected) in [
            ("first\nsecond\nthird", 0, "second\nthird"),
            ("first\nsecond\nthird", 1, "first\nthird"),
            ("first\nsecond\nthird", 2, "first\nsecond"),
            ("first\n\nthird", 1, "first\nthird"),
            ("first\n", 1, "first"),
            ("only", 0, ""),
            ("", 0, ""),
        ] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = original.into();
            app.tabs[0].saved_text = original.into();
            frame(&ctx, &mut app, vec![], false);
            let tab = &mut app.tabs[0];
            tab.preview.selection.move_to_line(tab.text.revision(), line);
            frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)], false);
            assert_eq!(app.tabs[0].text, expected, "wrap={wrap}, line={line}");
            assert_eq!(app.tabs[0].dirty, original != expected);
            if original != expected {
                frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
                assert_eq!(app.tabs[0].text, original);
                assert!(!app.tabs[0].dirty);
                frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)], false);
                assert_eq!(app.tabs[0].text, expected);
            }
        }
    }
}

#[test]
fn delete_line_uses_primary_caret_and_updates_search() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let long = format!("hit{}", "x".repeat(crate::document::MAX_PREVIEW_LINE_BYTES));
    let original = format!("hit\n{long}\nlast");
    app.tabs[0].text = original.clone().into();
    app.tabs[0].saved_text = original.clone();
    app.tabs[0].filter_open = true;
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    frame(&ctx, &mut app, vec![], false);
    let tab = &mut app.tabs[0];
    tab.preview.selection.move_to_line(tab.text.revision(), 1);
    frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "hit\nlast");
    assert_eq!(app.tabs[0].filter.results.len(), 1);
    assert_eq!(app.tabs[0].search_highlights.lines, vec![vec![0..3], vec![]]);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, original);
    assert_eq!(app.tabs[0].filter.results.len(), 2);

    frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, format!("hit\n{long}"));
}

#[test]
fn delete_line_uses_rectangular_selection_head() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "abcdef\nuvwxyz\nlast".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let pos = |text: &str| {
            let row = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
                _ => None,
            }).unwrap();
            row.pos + egui::vec2(row.galley.rows[0].glyphs[1].pos.x, row.galley.rows[0].rect().center().y)
        };
        select_virtual_rectangle(&ctx, &mut app, pos("abcdef"), pos("uvwxyz"));
        frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "abcdef\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "abcdef\nuvwxyz\nlast");
    }
}

#[test]
fn delete_line_menu_and_focus_gating() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "first\nsecond".into();
    toolbar_frame(&ctx, &mut app, vec![]);
    let tab = &mut app.tabs[0];
    tab.preview.selection.move_to_line(tab.text.revision(), 1);
    click_edit(&ctx, &mut app, "Delete line");
    assert_eq!(app.tabs[0].text, "first");
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "first\nsecond");
    app.tabs[0].tail = true;
    click_edit(&ctx, &mut app, "Delete line");
    toolbar_frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)]);
    assert_eq!(app.tabs[0].text, "first\nsecond");

    app.tabs[0].tail = false;
    app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::K, Modifiers::COMMAND)]);
    assert_eq!(app.tabs[0].text, "first\nsecond");
}

#[test]
fn delete_line_shortcut_is_listed_in_about() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.about_open = true;
    let mut output = egui::FullOutput::default();
    for _ in 0..3 {
        output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 1000.0))),
            ..Default::default()
        }, |ui| app.about_ui(ui.ctx()));
        output.textures_delta.clear();
    }
    let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique("about_dialog"))).unwrap();
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 1000.0))),
        events: vec![
            egui::Event::PointerMoved(rect.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ],
        ..Default::default()
    };
    for _ in 0..6 {
        output = ctx.run_ui(input, |ui| app.about_ui(ui.ctx()));
        output.textures_delta.clear();
        input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 1000.0))),
            ..Default::default()
        };
    }
    let keys = find_label(&output, "Ctrl+K");
    let description = find_label(&output, "Delete current line");
    assert!(description.x > keys.x && (description.y - keys.y).abs() < 1.0);
}

#[test]
fn virtual_editing_preserves_input_order_within_a_frame() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "end".into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![
            egui::Event::Text("a".into()),
            key_event(Key::ArrowLeft, Modifiers::NONE),
            egui::Event::Text("b".into()),
        ], false);
        assert_eq!(app.tabs[0].text, "baend");
        frame(&ctx, &mut app, vec![
            egui::Event::Text("x".into()),
            key_event(Key::A, Modifiers::COMMAND),
            egui::Event::Text("replacement".into()),
        ], false);
        assert_eq!(app.tabs[0].text, "replacement");
    }
}

#[test]
fn virtual_editing_rejects_hidden_remainder_and_tail_mutations() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        let long = "x".repeat(crate::document::MAX_PREVIEW_LINE_BYTES + 5);
        app.tabs[0].text = long.clone().into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], false);
        assert_eq!(app.tabs[0].text, long);
        assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.contains("visible")));
        frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("replacement".into())], false);
        assert_eq!(app.tabs[0].text, "replacement");
        app.tabs[0].tail = true;
        frame(&ctx, &mut app, vec![egui::Event::Text("blocked".into()), egui::Event::Paste("blocked".into())], false);
        assert_eq!(app.tabs[0].text, "replacement");
    }
}

#[test]
fn virtual_editing_ime_commit_does_not_duplicate_composition_keys() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abc".into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![
        egui::Event::Ime(egui::ImeEvent::Preedit { text: "é".into(), active_range_chars: None }),
    ], false);
    assert_eq!(app.tabs[0].text, "abc");
    frame(&ctx, &mut app, vec![
        key_event(Key::Enter, Modifiers::NONE),
        egui::Event::Ime(egui::ImeEvent::Commit("é".into())),
    ], false);
    assert_eq!(app.tabs[0].text, "éabc");
}

fn select_virtual_rectangle(ctx: &egui::Context, app: &mut App, start: egui::Pos2, end: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::ALT,
    };
    frame(ctx, app, vec![egui::Event::PointerMoved(start), button(start, true)], true);
    frame(ctx, app, vec![egui::Event::PointerMoved(end)], true);
    frame(ctx, app, vec![button(end, false)], true);
}

#[test]
fn virtual_editing_rectangle_pads_short_lines_and_retains_carets() {
    for (wrap, hidden) in [(false, false), (true, false), (false, true), (true, true)] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = hidden;
        app.tabs[0].text = "abcdef\nx\nabcdef".into();
        app.tabs[0].saved_text = app.tabs[0].text.to_string();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "def".into();
        app.apply_search();
        let output = frame(&ctx, &mut app, vec![], false);
        let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
            _ => None,
        }).collect::<Vec<_>>();
        let point = |line: usize, glyph: usize| {
            let row = &rows[line].galley.rows[0];
            rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
        };
        select_virtual_rectangle(&ctx, &mut app, point(0, 3), point(1, 5));
        frame(&ctx, &mut app, vec![egui::Event::Text("Z".into())], false);
        assert_eq!(app.tabs[0].text, "abcZf\nx  Z\nabcZf", "wrap={wrap} hidden={hidden}");
        assert!(app.tabs[0].filter.results.is_empty());
        let output = frame(&ctx, &mut app, vec![], false);
        let color = ctx.style_of(ctx.theme()).visuals.text_cursor.stroke.color;
        assert_eq!(output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == color
        )).count(), 3, "column carets must be visible");
        assert!(output.platform_output.ime.is_some(), "column editing must expose an IME cursor");
        frame(&ctx, &mut app, vec![egui::Event::Text("Q".into())], false);
        assert_eq!(app.tabs[0].text, "abcZQf\nx  ZQ\nabcZQf");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "abcZf\nx  Z\nabcZf");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "abcdef\nx\nabcdef");
        assert!(!app.tabs[0].dirty);
        assert_eq!(app.tabs[0].filter.results.len(), 2);
        frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "abcZf\nx  Z\nabcZf");
    }
}

#[test]
fn virtual_editing_rectangle_multiline_paste_is_atomic() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef\nabcdef".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 1), point(2, 4));
    frame(&ctx, &mut app, vec![egui::Event::Paste("one\ntwo".into())], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nabcdef");
    assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.contains("2 lines")));
    frame(&ctx, &mut app, vec![egui::Event::Paste("1\r\n2\r\n3".into())], false);
    assert_eq!(app.tabs[0].text, "a1ef\na2ef\na3ef");
    frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
    assert_eq!(app.tabs[0].text, "a1!ef\na2!ef\na3!ef");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nabcdef");
}

#[test]
fn virtual_editing_rectangle_copy_pastes_as_a_block() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef\nxy".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 1), point(1, 4));
    let copy = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(copy.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "bcd\nbcd"
    )));
    frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![egui::Event::Paste("bcd\r\nbcd".into())], false);
    assert_eq!(app.tabs[0].text, "bcdabcdef\nbcdabcdef\nxy");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nxy");
    frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![egui::Event::Paste("bcd\nbcd".into())], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nxybcd\n  bcd");
    frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nxybcd\n  bcd!");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nxy");
    frame(&ctx, &mut app, vec![egui::Event::Paste("1\n2".into())], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef\nxy1\n2", "text not from a rectangular copy pastes normally");
}

#[test]
fn virtual_editing_rectangle_cut_and_repeated_delete() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 1), point(1, 4));
    let cut = frame(&ctx, &mut app, vec![egui::Event::Cut], false);
    assert!(cut.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "bcd\nbcd"
    )));
    assert_eq!(app.tabs[0].text, "aef\naef");
    frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "af\naf");
    frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "f\nf");
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    }
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef");
}

#[test]
fn virtual_editing_rectangle_cut_is_available_in_edit_menu() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    let (start, end) = (point(0, 1), point(1, 4));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::ALT,
    };
    toolbar_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(Modifiers::ALT), egui::Event::PointerMoved(start), button(start, true),
    ]);
    toolbar_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(Modifiers::ALT), egui::Event::PointerMoved(end),
    ]);
    toolbar_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(Modifiers::ALT), button(end, false),
    ]);
    click_edit(&ctx, &mut app, "Cut");
    assert_eq!(app.tabs[0].text, "aef\naef");
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef");
}

#[test]
fn virtual_editing_rectangle_targets_wrapped_visual_rows() {
    for hidden in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = true;
        app.tabs[0].hidden_chars = hidden;
        let original = "0123456789".repeat(30);
        app.tabs[0].text = original.clone().into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == original => Some(row),
            _ => None,
        }).unwrap();
        assert!(line.galley.rows.len() >= 3);
        let point = |index: usize, glyph: usize| {
            let row = &line.galley.rows[index];
            line.pos + egui::vec2(row.pos.x + row.glyphs[glyph].pos.x, row.rect().center().y)
        };
        let mut ranges = Vec::new();
        let mut start = 0;
        for row in &line.galley.rows[..3] {
            ranges.push(start + 2..start + 5);
            start += usize::from(row.char_count_excluding_newline());
        }
        let mut expected = original.clone();
        for (range, text) in ranges.iter().zip(["x", "y", "z"]).rev() {
            expected.replace_range(range.clone(), text);
        }
        select_virtual_rectangle(&ctx, &mut app, point(0, 2), point(2, 5));
        frame(&ctx, &mut app, vec![egui::Event::Paste("x\ny\nz".into())], false);
        assert_eq!(app.tabs[0].text, expected, "hidden={hidden}");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, original);
    }
}

#[test]
fn virtual_editing_rectangle_enter_splits_lines_and_is_undoable() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 2), point(1, 4));
    frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "ab\nef\nab\nef");
    frame(&ctx, &mut app, vec![egui::Event::Text("X".into())], false);
    assert_eq!(app.tabs[0].text, "ab\nXef\nab\nXef");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef");
}

#[test]
fn virtual_editing_reverse_rectangle_keeps_primary_caret_at_drag_end() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(1, 4), point(0, 1));
    frame(&ctx, &mut app, vec![egui::Event::Text("Z".into())], false);
    frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
    frame(&ctx, &mut app, vec![egui::Event::Text("Q".into())], false);
    assert_eq!(app.tabs[0].text, "aZeQf\naZef");
}

#[test]
fn virtual_editing_rectangle_respects_tabs_and_unicode() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].hidden_chars = true;
    let original = "prefix\tAé😀XYZ\nprefix\tAé😀XYZ";
    app.tabs[0].text = original.into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "prefix\tAé😀XYZ" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 8), point(1, 10));
    frame(&ctx, &mut app, vec![egui::Event::Text("Ω".into())], false);
    assert_eq!(app.tabs[0].text, "prefix\tAΩXYZ\nprefix\tAΩXYZ");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, original);
}

#[test]
fn virtual_editing_rectangle_remains_read_only_in_tail_mode() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    app.tabs[0].tail = true;
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(0, 1), point(1, 4));
    frame(&ctx, &mut app, vec![egui::Event::Cut, egui::Event::Text("x".into()),
        egui::Event::Paste("x\ny".into()), key_event(Key::Delete, Modifiers::NONE)], false);
    assert_eq!(app.tabs[0].text, "abcdef\nabcdef");
    assert!(app.tabs[0].tail);
}

#[test]
fn virtual_editing_rectangle_does_not_modify_hidden_long_line_remainders() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();

    let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
    let original = format!("{}\n{}", "x".repeat(limit + 20), "x".repeat(limit + 20));
    app.tabs[0].text = original.clone().into();
    frame(&ctx, &mut app, vec![], false);
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(-100000.0, 0.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
    }
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("xxxx") && row.galley.job.text.ends_with('…') => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    let point = |line: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[limit].pos.x, row.rect().center().y)
    };
    let (start, end) = (point(0), point(1));
    assert!(start.x >= 40.0 && start.x <= 800.0, "hidden boundary must be visible: {start:?}");
    select_virtual_rectangle(&ctx, &mut app, start, end);
    frame(&ctx, &mut app, vec![egui::Event::Text("z".into())], false);
    assert_eq!(app.tabs[0].text, original);
    assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.contains("visible")));
}

#[test]
fn virtual_editing_cursor_blinks_and_uses_ibeam_only_over_text() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
        let draw = |app: &mut App, time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                time: Some(time), events, ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.editor_ui(ui));
            output.textures_delta.clear();
            output
        };
        draw(&mut app, 0.0, vec![]);
        let visible = draw(&mut app, 0.1, vec![egui::Event::PointerMoved(egui::pos2(200.0, 200.0))]);
        let color = ctx.style_of(ctx.theme()).visuals.text_cursor.stroke.color;
        let count = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == color
        )).count();
        assert!(count(&visible) > 0, "wrap={wrap}");
        assert_eq!(visible.platform_output.cursor_icon, egui::CursorIcon::Text);
        let hidden = draw(&mut app, 0.8, vec![]);
        assert_eq!(count(&hidden), 0, "wrap={wrap}");
        let reset = draw(&mut app, 0.85, vec![egui::Event::Text("x".into())]);
        assert!(count(&reset) > 0, "typing should restart the blink");
        let scrollbar = draw(&mut app, 0.9, vec![egui::Event::PointerMoved(egui::pos2(794.0, 200.0))]);
        assert_ne!(scrollbar.platform_output.cursor_icon, egui::CursorIcon::Text);
    }
}

#[test]
#[ignore = "manual release-mode rectangular editing profile"]
fn profile_virtual_rectangular_editing() {
    let chunk = format!("{}needle\n", "abcdef 0123456789\n".repeat(900));
    for copies in [600, 6000] {
        for wrap in [false, true] {
            for search in [false, true] {
                let ctx = egui::Context::default();
                ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
                let mut app = test_app();
                app.tabs[0].word_wrap = wrap;
                app.tabs[0].text = chunk.repeat(copies).into();
                app.tabs[0].saved_text = app.tabs[0].text.to_string();
                if search {
                    app.tabs[0].filter_open = true;
                    app.tabs[0].filter_text = "needle".into();
                    app.apply_search();
                }
                let output = frame(&ctx, &mut app, vec![], false);
                let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(row) if row.galley.job.text == "abcdef 0123456789" => Some(row),
                    _ => None,
                }).take(3).collect::<Vec<_>>();
                assert_eq!(rows.len(), 3);
                let point = |line: usize, glyph: usize| {
                    let row = &rows[line].galley.rows[0];
                    rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
                };
                select_virtual_rectangle(&ctx, &mut app, point(0, 1), point(2, 4));
                let mut edits = Vec::new();
                for _ in 0..5 {
                    let start = Instant::now();
                    frame(&ctx, &mut app, vec![egui::Event::Text("Z".into())], false);
                    edits.push(start.elapsed());
                    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
                }
                assert_eq!(app.tabs[0].text, app.tabs[0].saved_text);
                frame(&ctx, &mut app, vec![], false);
                frame(&ctx, &mut app, vec![], false);
                let before = app.tabs[app.active].preview.anchor + 1;
                let start = Instant::now();
                frame(&ctx, &mut app, vec![
                    egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                        phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ], false);
                frame(&ctx, &mut app, vec![], false);
                let after = app.tabs[app.active].preview.anchor + 1;
                let scroll = start.elapsed();
                assert!(after > before, "wheel must advance after editing");
                edits.sort();
                eprintln!("bytes={} wrap={wrap} search={search}: rectangle edit median {:?}, max {:?}, wheel and redraw {:?}",
                    chunk.len() * copies, edits[2], edits[4], scroll);
            }
        }
    }
}

#[test]
#[ignore = "manual release-mode tailing profile"]
fn profile_virtual_tailing() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-tail-profile-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let chunk = format!("{}needle\n", "abcdef 0123456789\n".repeat(900));
    for copies in [600, 6000] {
        std::fs::write(&path, chunk.repeat(copies)).unwrap();
        for wrap in [false, true] {
            for search in [false, true] {
                let ctx = egui::Context::default();
                ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
                let mut app = test_app();
                app.tabs.clear();

                app.open_startup_file(path.clone(), true);

                app.wait_for_file_io();
                app.tabs[0].word_wrap = wrap;
                if search {
                    app.tabs[0].filter_open = true;
                    app.tabs[0].filter_text = "needle".into();
                    app.apply_search();
                }
                frame(&ctx, &mut app, vec![], false);
                let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
                let mut samples = Vec::new();
                let mut polls = Vec::new();
                let mut redraws = Vec::new();
                for _ in 0..5 {
                    writer.write_all(b"needle tail\n").unwrap();
                    let start = Instant::now();
                    app.update_filter(true);
                    app.wait_for_file_io();
                    polls.push(start.elapsed());
                    let redraw_start = Instant::now();
                    frame(&ctx, &mut app, vec![], false);
                    let output = frame(&ctx, &mut app, vec![], false);
                    redraws.push(redraw_start.elapsed());
                    samples.push(start.elapsed());
                    assert!(app.tabs[0].text.ends_with("needle tail\n"));
                    let (bottom, clip) = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(row) if row.galley.job.text == "needle tail" => {
                            Some((row.pos.y + row.galley.rect.bottom(), shape.clip_rect))
                        }
                        _ => None,
                    }).max_by(|a, b| a.0.total_cmp(&b.0)).expect("new tail line must be rendered");
                    assert!(bottom <= clip.bottom() + 1.0 && clip.bottom() - bottom <= 32.0,
                        "tail line must be at the bottom: bytes={} wrap={wrap} search={search} bottom={bottom} clip={clip:?}",
                        chunk.len() * copies);
                    if search {
                        assert!(app.tabs[0].filter.results.iter().any(|(_, text, _)| text == "needle tail"));
                    }
                }
                samples.sort();
                polls.sort();
                redraws.sort();
                eprintln!("bytes={} wrap={wrap} search={search}: tail poll median {:?}, redraw median {:?}, combined median {:?}, max {:?}",
                    chunk.len() * copies, polls[2], redraws[2], samples[2], samples[4]);
            }
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn virtual_editing_menu_undo_redo_and_clipboard() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "original".into();
    toolbar_frame(&ctx, &mut app, vec![]);
    toolbar_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "original");
    click_edit(&ctx, &mut app, "Redo");
    assert_eq!(app.tabs[0].text, "xoriginal");
    toolbar_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    click_edit(&ctx, &mut app, "Cut");
    assert_eq!(app.tabs[0].text, "");
    let menu = open_edit(&ctx, &mut app);
    let pos = find_label(&menu, "Paste");
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    toolbar_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
    let output = toolbar_frame(&ctx, &mut app, vec![button(false)]);
    assert!(output.viewport_output.values().any(|viewport| viewport.commands.iter()
        .any(|command| matches!(command, egui::ViewportCommand::RequestPaste))));
    toolbar_frame(&ctx, &mut app, vec![egui::Event::Paste("pasted".into())]);
    assert_eq!(app.tabs[0].text, "pasted");
}

#[test]
fn virtual_editing_goto_moves_caret_to_target() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = (0..100).map(|i| format!("line {i}\n")).collect::<String>().into();
        goto_frame(&ctx, &mut app, vec![]);
        app.open_goto();
        app.tabs[0].goto_text = "80".into();
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Go"));
        goto_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
        assert!(app.tabs[0].text.contains("\nxline 79\n"));
        assert!(app.tabs[0].text.starts_with("line 0\n"));
    }
}

#[test]
fn virtual_editing_keeps_wheel_scrolling_responsive() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = (0..10000).map(|i| format!("row {i:05}\n")).collect::<String>().into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
        let before = virtual_rows(&frame(&ctx, &mut app, vec![], false));
        frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
        let after = virtual_rows(&frame(&ctx, &mut app, vec![], false));
        assert_ne!(before[0], after[0], "wrap={wrap}");
    }
}

#[test]
fn virtual_editing_save_preserves_crlf_and_undo_tracks_saved_state() {
    let path = std::env::temp_dir().join(format!(
        "rusted-virtual-save-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "first\r\nsecond\r\n").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_path(path.clone());
    app.wait_for_file_io();

    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
    app.save();
    app.wait_for_file_io();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xfirst\r\nsecond\r\n");
    assert!(!app.tabs[0].dirty);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert!(app.tabs[0].dirty);
    frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)], false);
    assert!(!app.tabs[0].dirty);
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore = "manual release-mode interactive editing profile"]
fn profile_virtual_editing() {
    let path = std::env::var_os("RUSTED_PROFILE_FILE").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("test-large-file.txt"));
    let sample = std::fs::read_to_string(path).expect("profile input must exist").replace("\r\n", "\n");
    assert!(sample.is_ascii(), "same-length replacement profile requires ASCII input");
    for copies in [1, 10] {
        for search in [false, true] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].text = sample.repeat(copies).into();
            app.tabs[0].saved_text = app.tabs[0].text.to_string();
            if search {
                app.tabs[0].filter_open = true;
                app.tabs[0].filter_text = "response".into();
                app.apply_search();
            }
            frame(&ctx, &mut app, vec![], false);
            let total = app.tabs[0].text.line_count();
            for (name, line) in [("start", 0), ("middle", total / 2), ("end", total.saturating_sub(2))] {
                for replace in [false, true] {
                    let revision = app.tabs[0].text.revision();
                    app.tabs[0].preview.selection.move_to_line(revision, line);
                    app.tabs[0].scroll_to_goto = Some(line);
                    frame(&ctx, &mut app, vec![], false);
                    frame(&ctx, &mut app, vec![], false);
                    if replace {
                        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
                    }
                    let mut samples = Vec::new();
                    for _ in 0..5 {
                        let start = Instant::now();
                        frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
                        samples.push(start.elapsed());
                        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
                    }
                    samples.sort();
                    eprintln!("{} bytes search={search} {name} replace={replace} edit median {:?}, max {:?}", sample.len() * copies, samples[2], samples[4]);
                    assert_eq!(app.tabs[0].text, app.tabs[0].saved_text);
                }
            }
        }
    }
}

#[test]
fn virtual_preview_linear_mouse_selection_copies_across_unicode_lines() {
    for (wrap, hidden) in [(false, false), (true, false), (false, true), (true, true)] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = hidden;
        app.tabs[0].text = "aé 😀z\nsecond\nthird".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let find = |text: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
            _ => None,
        }).unwrap();
        let first = find("aé 😀z");
        let last = find("third");
        let start = first.pos + egui::vec2(first.galley.rows[0].glyphs[1].pos.x, first.galley.rows[0].rect().center().y);
        let end = last.pos + egui::vec2(last.galley.rows[0].glyphs[2].pos.x, last.galley.rows[0].rect().center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
        let selected = frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
        assert!(selected.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == ctx.style_of(ctx.theme()).visuals.selection.bg_fill
        )), "selection was not painted, wrap={wrap}");
        frame(&ctx, &mut app, vec![button(end, false)], false);
        app.tabs[0].hidden_chars = !hidden;
        let copied = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(copied.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "é 😀z\nsecond\nth"
        )), "wrap={wrap}: {:?}", copied.platform_output.commands);
    }
}

#[test]
fn virtual_preview_hidden_markers_preserve_text_and_show_real_endings() {
    for wrap in [false, true] {
        for (scale, font_size) in [(1.0, 14.0), (1.25, 32.0), (2.0, 60.0)] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let mut app = test_app();
            app.font_size = font_size;

            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = "a é\tz\n\nfinal".into();
            app.tabs[0].filter_text = "é".into();
            app.apply_search();
            let markers = |output: &egui::FullOutput| {
                let dots = output.shapes.iter().filter(|shape| matches!(
                    &shape.shape, egui::Shape::Circle(circle) if circle.fill == Color32::from_gray(140)
                )).count();
                let tabs = output.shapes.iter().filter(|shape| matches!(
                    &shape.shape, egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::from_gray(140) && points[0].x != points[1].x
                )).count();
                let endings = output.shapes.iter().filter(|shape| matches!(
                    &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "¶"
                )).count();
                (dots, tabs, endings)
            };
            let normal = frame(&ctx, &mut app, vec![], false);
            assert_eq!(markers(&normal), (0, 0, 0));
            app.tabs[0].hidden_chars = true;
            let hidden = frame(&ctx, &mut app, vec![], false);
            assert_eq!(markers(&hidden), (1, 6, 2), "wrap={wrap}, scale={scale}");
            let line = hidden.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "a é\tz" => Some(text),
                _ => None,
            }).unwrap();
            assert!(line.galley.job.sections.iter().any(|section| {
                section.format.color == Color32::WHITE
                    && &line.galley.job.text[usize::from(section.byte_range.start)..usize::from(section.byte_range.end)] == "é"
            }));
            assert_eq!(app.tabs[0].text, "a é\tz\n\nfinal");
            app.tabs[0].hidden_chars = false;
            assert_eq!(markers(&frame(&ctx, &mut app, vec![], false)), (0, 0, 0));
        }
    }
}

#[test]
fn virtual_preview_hidden_markers_respect_truncation_and_tail_append() {
    use std::io::Write;
    for wrap in [false, true] {
        let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
        let path = std::env::temp_dir().join(format!(
            "rusted-preview-hidden-tail-{}-{}.txt", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::write(&path, format!("{}\n{}é\nlast", "x".repeat(limit), "x".repeat(limit - 1))).unwrap();
        let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs.clear();
        app.open_startup_file(path.clone(), true);
        app.wait_for_file_io();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = true;
        app.tabs[0].scroll_to_end = false;
        let size = egui::vec2(200_000.0, 600.0);
        let endings = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "¶"
        )).count();
        let output = wrapped_frame(&ctx, &mut app, size, vec![]);
        assert_eq!(endings(&output), 1, "only the complete line has a visible ending, wrap={wrap}");
        writer.write_all(b" more\n").unwrap();
        app.update_filter(true);
        app.wait_for_file_io();
        let output = wrapped_frame(&ctx, &mut app, size, vec![]);
        assert_eq!(endings(&output), 2, "tail adds an ending, wrap={wrap}");
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "last more"
        )));
        drop(writer);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn virtual_preview_highlights_search_matches_and_selected_line() {
    for wrap in [false, true] {
        for light in [false, true] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.light_theme = light;
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = format!("İx first\nother İX {}\nplain", "words ".repeat(30)).into();
            app.tabs[0].filter_text = "i\u{307}x".into();
            app.apply_search();
            app.tabs[0].highlight = Some(1);
            app.tabs[0].highlight_color = HighlightColor::DarkRed;
            let output = frame(&ctx, &mut app, vec![], false);
            let line = |prefix: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with(prefix) => Some(text),
                _ => None,
            }).unwrap();
            let first = line("İx first");
            let hit_color = if light { Color32::BLACK } else { Color32::WHITE };
            assert!(first.galley.job.sections.iter().any(|section| {
                section.format.color == hit_color
                    && &first.galley.job.text[usize::from(section.byte_range.start)..usize::from(section.byte_range.end)] == "İx"
            }), "wrap={wrap}, light={light}");
            let selected = line("other İX");
            let selected_color = if light { Color32::from_rgb(0, 38, 255) } else { Color32::from_rgb(0, 255, 255) };
            assert!(selected.galley.job.sections.iter().all(|section| section.format.color != selected_color));
            let background = HighlightColor::DarkRed.themed(light);
            assert!(output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Rect(rect) if rect.fill == background
                    && rect.rect.top() <= first.pos.y && rect.rect.bottom() > first.pos.y
            )), "missing match background: wrap={wrap}, light={light}");
            app.tabs[0].highlight_color = HighlightColor::DarkGray;
            let output = frame(&ctx, &mut app, vec![], false);
            assert!(!output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Rect(rect) if rect.fill == background
            )));
            let selected = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("other İX") => Some(text),
                _ => None,
            }).unwrap();
            assert!(selected.galley.job.sections.iter().all(|section| section.format.color != selected_color));
        }
    }
}

#[test]
fn virtual_preview_search_highlighting_handles_truncation_and_stale_text() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
        app.tabs[0].text = format!("{}needle", "x".repeat(limit - 2)).into();
        app.tabs[0].filter_text = "needle".into();
        app.apply_search();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("xxxx") => Some(text),
            _ => None,
        }).unwrap();
        assert!(line.galley.job.text.ends_with("ne…"));
        assert!(line.galley.job.sections.iter().any(|section| {
            section.format.color == Color32::WHITE
                && &line.galley.job.text[usize::from(section.byte_range.start)..usize::from(section.byte_range.end)] == "ne"
        }), "visible part of match should be highlighted");
        app.tabs[0].text = "different content".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "different content" => Some(text),
            _ => None,
        }).unwrap();
        assert!(line.galley.job.sections.iter().all(|section| section.format.color == Color32::from_gray(212)));
    }
}

#[test]
fn virtual_preview_search_background_stays_behind_text_selection() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = true;
        app.tabs[0].text = "abc needle def".into();
        app.tabs[0].filter_text = "needle".into();
        app.apply_search();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "abc needle def" => Some(text),
            _ => None,
        }).unwrap();
        let row = &line.galley.rows[0];
        let start = line.pos + egui::vec2(row.glyphs[4].pos.x, row.rect().center().y);
        let end = line.pos + egui::vec2(row.glyphs[10].pos.x, row.rect().center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
        let position = |color| output.shapes.iter().position(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == color
        )).unwrap();
        let background = position(HighlightColor::DarkGreen.color());
        let selection = position(ctx.style_of(ctx.theme()).visuals.selection.bg_fill);
        let text = output.shapes.iter().position(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "abc needle def"
        )).unwrap();
        assert!(background < selection && selection < text, "wrap={wrap}");
        let marker = output.shapes.iter().position(|shape| matches!(
            &shape.shape, egui::Shape::Circle(circle) if circle.fill == Color32::from_gray(140)
        )).unwrap();
        assert!(text < marker, "markers must remain visible over search and selection");
    }
}

#[test]
fn virtual_preview_highlights_search_matches_added_by_tail() {
    use std::io::Write;
    for wrap in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "rusted-preview-highlight-tail-{}-{}.txt", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::write(&path, "hit first\n").unwrap();
        let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs.clear();
        app.open_startup_file(path.clone(), true);
        app.wait_for_file_io();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "hit".into();
        app.apply_search();
        frame(&ctx, &mut app, vec![], false);
        writer.write_all(b"HIT second\n").unwrap();
        app.update_filter(true);
        app.wait_for_file_io();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "HIT second" => Some(text),
            _ => None,
        }).unwrap();
        assert!(line.galley.job.sections.iter().any(|section| {
            section.format.color == Color32::WHITE
                && &line.galley.job.text[usize::from(section.byte_range.start)..usize::from(section.byte_range.end)] == "HIT"
        }), "wrap={wrap}");
        drop(writer);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn virtual_preview_select_all_copies_complete_document_including_long_lines() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        let text = format!("head\n{}😀\ntail", "long".repeat(crate::document::MAX_PREVIEW_LINE_BYTES / 4 + 1));
        app.tabs[0].text = text.clone().into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(copied) if copied == &text
        )), "wrap={wrap}");
    }
}

#[test]
fn virtual_word_navigation_matches_egui_and_preserves_selection() {
    use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
    for wrap in [false, true] {
        for text in [
            "alpha café_beta, end\nnext word\nlast", "one\n\n two...\n終",
            "  punctuation! é😀", "a\n\n\n\nb", "a\n   \n b", "a\u{301}👨‍👩‍👧‍👦b",
        ] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = text.into();
            frame(&ctx, &mut app, vec![], false);
            let mut cursor = egui::text::CCursor::new(0);
            for _ in 0..5 {
                let next = ccursor_next_word(text, cursor);
                frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::COMMAND | Modifiers::SHIFT)], false);
                let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
                let expected: String = text.chars().take(usize::from(next.index)).collect();
                if !expected.is_empty() {
                    assert!(output.platform_output.commands.iter().any(|command| matches!(
                        command, egui::OutputCommand::CopyText(copied) if copied == &expected
                    )), "right wrap={wrap}, text={text:?}, expected={expected:?}, output={:?}", output.platform_output.commands);
                }
                cursor = next;
            }
            frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
            cursor = egui::text::CCursor::new(text.chars().count());
            for _ in 0..5 {
                let previous = ccursor_previous_word(text, cursor);
                frame(&ctx, &mut app, vec![key_event(Key::ArrowLeft, Modifiers::COMMAND | Modifiers::SHIFT)], false);
                let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
                let expected: String = text.chars().skip(usize::from(previous.index)).collect();
                if !expected.is_empty() {
                    assert!(output.platform_output.commands.iter().any(|command| matches!(
                        command, egui::OutputCommand::CopyText(copied) if copied == &expected
                    )), "left wrap={wrap}, text={text:?}, expected={expected:?}, output={:?}", output.platform_output.commands);
                }
                cursor = previous;
            }
        }
    }
}

#[test]
fn virtual_navigation_home_end_and_control_arrows_work_with_selection_and_editing() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "first word\nsecond line\nlast".into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::NONE)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "first word"
        )), "wrap={wrap}");
        frame(&ctx, &mut app, vec![key_event(Key::ArrowDown, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowUp, Modifiers::COMMAND | Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "first word\nsecond line\nlast"
        )), "wrap={wrap}");
        frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
        assert_eq!(app.tabs[0].text, "first! word\nsecond line\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "first word\nsecond line\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::COMMAND | Modifiers::SHIFT)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::CTRL)], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
        assert_eq!(app.tabs[0].text, "first word!\nsecond line\nlast");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND | Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "first word\nsecond line\nlast"
        )), "wrap={wrap}");
    }
}

#[test]
fn virtual_multi_click_selects_word_and_line() {
    for (wrap, hidden, tail) in [
        (false, false, false), (true, false, false), (false, true, false), (true, true, false),
        (false, false, true), (true, true, true),
    ] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].hidden_chars = hidden;
        app.tabs[0].tail = tail;
        app.tabs[0].text = "first café_beta and more\nsecond line".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text.starts_with("first") => Some(row),
            _ => None,
        }).unwrap();
        let row = &line.galley.rows[0];
        let pos = line.pos + egui::vec2(row.glyphs[8].pos.x, row.rect().center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
            frame(&ctx, &mut app, vec![button(false)], false);
        }
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "café_beta"
        )), "word wrap={wrap}, hidden={hidden}, tail={tail}: {:?}", output.platform_output.commands);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
        frame(&ctx, &mut app, vec![button(false)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "first café_beta and more"
        )), "line wrap={wrap}, hidden={hidden}, tail={tail}: {:?}", output.platform_output.commands);
        frame(&ctx, &mut app, vec![egui::Event::Text("X".into())], false);
        if tail {
            assert!(app.tabs[0].tail);
            assert_eq!(app.tabs[0].text, "first café_beta and more\nsecond line");
        } else {
            assert_eq!(app.tabs[0].text, "X\nsecond line");
            frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
            assert_eq!(app.tabs[0].text, "first café_beta and more\nsecond line");
        }
    }
}

#[test]
fn virtual_wrapped_home_end_and_multiclick_target_the_correct_rows() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    let text = "abcdefghijklmnopqrstuvwxyz".repeat(4);
    app.tabs[0].text = format!("{text}\nlast").into();
    let size = egui::vec2(180.0, 600.0);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
        _ => None,
    }).unwrap();
    assert!(line.galley.rows.len() > 2);
    let row = &line.galley.rows[1];
    let start = usize::from(line.galley.rows[0].char_count_including_newline());
    let count = usize::from(row.char_count_excluding_newline());
    let expected: String = text.chars().skip(start).take(count).collect();
    let pos = line.pos + egui::vec2(row.glyphs[2].pos.x, row.rect().center().y);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::PointerMoved(pos), button(true)]);
    wrapped_frame(&ctx, &mut app, size, vec![button(false)]);
    wrapped_frame(&ctx, &mut app, size, vec![key_event(Key::Home, Modifiers::NONE)]);
    wrapped_frame(&ctx, &mut app, size, vec![key_event(Key::End, Modifiers::SHIFT)]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(copied) if copied == &expected
    )), "expected={expected:?}, output={:?}", output.platform_output.commands);
    // Click three times on a wrapped continuation row; the entire logical line is selected.
    for _ in 0..3 {
        wrapped_frame(&ctx, &mut app, size, vec![egui::Event::PointerMoved(pos), button(true)]);
        wrapped_frame(&ctx, &mut app, size, vec![button(false)]);
    }
    let output = wrapped_frame(&ctx, &mut app, size, vec![egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(copied) if copied == &text
    )));
}

#[test]
fn virtual_word_selection_and_navigation_respect_the_long_line_limit() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = format!("{}\nnext", "x".repeat(20_000)).into();
    let output = frame(&ctx, &mut app, vec![], false);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("xxxx") => Some(row),
        _ => None,
    }).unwrap();
    let row = &line.galley.rows[0];
    let pos = line.pos + egui::vec2(row.glyphs[4].pos.x, row.rect().center().y);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    for _ in 0..2 {
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
        frame(&ctx, &mut app, vec![button(false)], false);
    }
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    let visible = "x".repeat(crate::document::MAX_PREVIEW_LINE_BYTES);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == &visible
    )));
    frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::COMMAND | Modifiers::SHIFT)], false);
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == &visible
    )));
    frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text.len(), 20_005);
    assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.contains("visible long-line")));
    app.tabs[0].message = None;
    let revision = app.tabs[0].text.revision();
    app.tabs[0].preview.selection.move_to_line(revision, 1);
    frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text.len(), 20_005);
    assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.contains("visible long-line")));
}

#[test]
fn virtual_word_deletion_supports_undo_and_column_carets() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "one two\nthree".into();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, " two\nthree");
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, " two\nthree");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one two\nthree");
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one two\n");
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one ");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one two\nthree");

        app.tabs[0].text = "one two\none two".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "one two" => Some(row),
            _ => None,
        }).collect::<Vec<_>>();
        let point = |line: usize| {
            let row = &rows[line].galley.rows[0];
            rows[line].pos + egui::vec2(row.glyphs[4].pos.x, row.rect().center().y)
        };
        select_virtual_rectangle(&ctx, &mut app, point(0), point(1));
        frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one \none ");
        frame(&ctx, &mut app, vec![key_event(Key::Backspace, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "\n");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].text, "one two\none two");
    }
}

#[test]
fn virtual_word_shortcuts_keep_tailing_read_only() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].tail = true;
    app.tabs[0].text = "first second".into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::COMMAND | Modifiers::SHIFT)], false);
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "first"
    )));
    frame(&ctx, &mut app, vec![key_event(Key::Delete, Modifiers::COMMAND)], false);
    assert!(app.tabs[0].tail);
    assert_eq!(app.tabs[0].text, "first second");
}

#[test]
fn virtual_preview_keyboard_extends_selection_across_lines() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "abcd\nABCD\nlast".into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "abcd" => Some(row),
            _ => None,
        }).unwrap();
        let pos = line.pos + egui::vec2(line.galley.rows[0].glyphs[1].pos.x, line.galley.rows[0].rect().center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
        frame(&ctx, &mut app, vec![button(false)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowDown, Modifiers::SHIFT)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "bcd\nAB"
        )), "wrap={wrap}: {:?}", output.platform_output.commands);
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND | Modifiers::SHIFT)], false);
        frame(&ctx, &mut app, vec![], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "bcd\nABCD\nlast"
        )), "wrap={wrap}: {:?}", output.platform_output.commands);
    }
}

#[test]
fn virtual_preview_edit_menu_copies_selection_without_editing() {
    let ctx = egui::Context::default();
    let mut app = test_app();

    toolbar_frame(&ctx, &mut app, vec![]);
    toolbar_frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)]);
    let menu = open_edit(&ctx, &mut app);
    let pos = find_label(&menu, "Copy");
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    toolbar_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
    let output = toolbar_frame(&ctx, &mut app, vec![button(false)]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == &app.tabs[0].text.to_string()
    )), "{:?}", output.platform_output.commands);
}

#[test]
fn virtual_preview_selection_survives_tail_append_but_not_other_changes() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-preview-selection-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "original\n").unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
    writer.write_all(b"appended\n").unwrap();
    assert!(crate::app::read_tail(&mut app.tabs[0], &path));
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "original\n"
    )));
    app.tabs[0].text = "replacement".into();
    writer.write_all(b"more\n").unwrap();
    assert!(crate::app::read_tail(&mut app.tabs[0], &path));
    frame(&ctx, &mut app, vec![], false);
    assert!(!app.tabs[0].preview.selection.has_selection());
    drop(writer);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn virtual_preview_keyboard_selects_unicode_and_scrolls_to_document_end() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = format!("é😀z\n{}", (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>()).into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "é😀z" => Some(row),
            _ => None,
        }).unwrap();
        let pos = line.pos + egui::vec2(0.0, line.galley.rows[0].rect().center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
        frame(&ctx, &mut app, vec![button(false)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == "é😀"
        )), "wrap={wrap}");
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND | Modifiers::SHIFT)], false);
        let output = frame(&ctx, &mut app, vec![], false);
        assert!(virtual_rows(&output).iter().any(|text| text == "row 0999"), "wrap={wrap}: {:?}", virtual_rows(&output));
    }
}

#[test]
fn virtual_preview_drag_selection_autoscrolls_horizontally() {
    for rectangle in [false, true] {
        for left in [false, true] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = test_app();

            let text = "0123456789".repeat(300);
            app.tabs[0].text = format!("{text}\n{text}").into();
            frame(&ctx, &mut app, vec![], false);
            if left {
                frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
                for _ in 0..4 { frame(&ctx, &mut app, vec![], false); }
            }
            let output = frame(&ctx, &mut app, vec![], false);
            let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(rows.len(), 2);
            let before_x = rows[0].pos.x;
            let y = |line: usize| rows[line].pos.y + rows[line].galley.rows[0].rect().center().y;
            let start = egui::pos2(if left { 700.0 } else { 200.0 }, y(0));
            let end = egui::pos2(if left { 0.0 } else { 860.0 }, y(usize::from(rectangle)));
            let modifiers = if rectangle { Modifiers::ALT } else { Modifiers::NONE };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers,
            };
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], rectangle);
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], rectangle);
            let copied = |output: &egui::FullOutput| output.platform_output.commands.iter().find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            }).expect("drag should select text");
            let initial = copied(&frame(&ctx, &mut app, vec![egui::Event::Copy], rectangle));
            for _ in 0..10 { frame(&ctx, &mut app, vec![], rectangle); }
            frame(&ctx, &mut app, vec![button(end, false)], rectangle);
            let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
            let final_text = copied(&output);
            let after_x = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == text => Some(row.pos.x),
                _ => None,
            }).unwrap();
            assert!(if left { after_x > before_x + 100.0 } else { after_x < before_x - 100.0 },
                "rectangle={rectangle} left={left}: x {before_x} -> {after_x}");
            assert!(final_text.len() > initial.len() + 25,
                "rectangle={rectangle} left={left}: selected {} -> {} bytes", initial.len(), final_text.len());
            if rectangle {
                assert_eq!(final_text.lines().count(), 2);
                assert!(final_text.lines().all(|line| text.contains(line)));
            } else {
                assert!(text.contains(&final_text));
            }
            for _ in 0..3 { frame(&ctx, &mut app, vec![], false); }
            let output = frame(&ctx, &mut app, vec![], false);
            let released_x = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == text => Some(row.pos.x),
                _ => None,
            }).unwrap();
            assert_eq!(released_x, after_x, "scrolling should stop when the button is released");
        }
    }
}

#[test]
fn virtual_preview_diagonal_drag_scrolls_both_axes() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].text = (0..1000).map(|i| format!("row {i:04} {}\n", "abcdefghij".repeat(200))).collect::<String>().into();
    let output = frame(&ctx, &mut app, vec![], false);
    let row = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("row 0000 ") => Some(row),
        _ => None,
    }).unwrap();
    let initial_x = row.pos.x;
    let start = row.pos + egui::vec2(0.0, row.galley.rows[0].rect().center().y);
    let end = egui::pos2(860.0, 660.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
    for _ in 0..15 { frame(&ctx, &mut app, vec![], false); }
    frame(&ctx, &mut app, vec![button(end, false)], false);
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    let row_x = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("row ") && row.galley.job.text.len() > 100 => Some(row.pos.x),
        _ => None,
    }).unwrap();
    let copied = output.platform_output.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text),
        _ => None,
    }).unwrap();
    assert!(row_x < initial_x - 100.0);
    assert!(copied.starts_with("row 0000 ") && copied.lines().count() > 40);
}

#[test]
fn virtual_selection_drag_scroll_stops_tailing() {
    for (wrap, horizontal) in [(false, true), (false, false), (true, false)] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = format!("{}\n", "long text ".repeat(200)).into();
        app.tabs[0].tail = true;
        frame(&ctx, &mut app, vec![], false);
        let start = egui::pos2(200.0, 100.0);
        let end = if horizontal { egui::pos2(860.0, 100.0) } else { egui::pos2(200.0, 660.0) };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
        assert!(app.tabs[0].tail);
        app.tabs[0].scroll_to_end = true;
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
        assert!(!app.tabs[0].tail, "wrap={wrap} horizontal={horizontal}");
        assert!(!app.tabs[0].scroll_to_end);
        frame(&ctx, &mut app, vec![button(end, false)], false);
    }
}

#[test]
fn tail_append_does_not_override_horizontal_drag_scroll() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();

    let text = "abcdefghij".repeat(300);
    app.tabs[0].text = text.clone().into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
    for _ in 0..4 { frame(&ctx, &mut app, vec![], false); }
    let output = frame(&ctx, &mut app, vec![], false);
    let row = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
        _ => None,
    }).unwrap();
    let initial_x = row.pos.x;
    let start = egui::pos2(700.0, row.pos.y + row.galley.rows[0].rect().center().y);
    let end = egui::pos2(0.0, start.y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    app.tabs[0].tail = true;
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
    app.tabs[0].scroll_to_end = true;
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
    let output = frame(&ctx, &mut app, vec![], false);
    let after_x = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some(row.pos.x),
        _ => None,
    }).unwrap();
    assert!(!app.tabs[0].tail);
    assert!(after_x > initial_x && after_x < initial_x + 100.0,
        "tail jump overrode drag scroll: x {initial_x} -> {after_x}");
    frame(&ctx, &mut app, vec![button(end, false)], false);
}

#[test]
fn wrapped_selection_horizontal_drag_does_not_stop_tailing() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].text = "long text ".repeat(200).into();
    app.tabs[0].tail = true;
    frame(&ctx, &mut app, vec![], false);
    let start = egui::pos2(200.0, 100.0);
    let end = egui::pos2(860.0, 100.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
    for _ in 0..5 { frame(&ctx, &mut app, vec![], false); }
    assert!(app.tabs[0].tail);
    frame(&ctx, &mut app, vec![button(end, false)], false);
}

#[test]
fn virtual_preview_drag_selection_autoscrolls() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "row 0000" => Some(row),
            _ => None,
        }).unwrap();
        let start = line.pos + egui::vec2(0.0, line.galley.rows[0].rect().center().y);
        let end = egui::pos2(start.x + 30.0, 660.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
        for _ in 0..15 {
            frame(&ctx, &mut app, vec![], false);
        }
        frame(&ctx, &mut app, vec![button(end, false)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        let copied = output.platform_output.commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        }).unwrap();
        assert!(copied.starts_with("row 0000\n") && copied.lines().count() > 40,
            "wrap={wrap}, selected {} lines", copied.lines().count());
    }
}

#[test]
fn virtual_preview_rectangular_selection_copies_offscreen_rows() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
        let output = frame(&ctx, &mut app, vec![], false);
        let line = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(row) if row.galley.job.text == "row 0000" => Some(row),
            _ => None,
        }).unwrap();
        let start = line.pos + egui::vec2(0.0, line.galley.rows[0].rect().center().y);
        let end = egui::pos2(line.pos.x + line.galley.rows[0].glyphs[3].pos.x, 660.0);
        let modifiers = Modifiers { alt: true, ..Modifiers::NONE };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers,
        };
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], true);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], true);
        for _ in 0..15 {
            frame(&ctx, &mut app, vec![], true);
        }
        frame(&ctx, &mut app, vec![button(end, false)], true);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        let copied = output.platform_output.commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        }).unwrap();
        assert!(copied.lines().count() > 40 && copied.lines().all(|line| line == "row"),
            "wrap={wrap}, selected {} lines", copied.lines().count());
    }
}

#[test]
fn virtual_preview_rectangular_selection_copies_columns_after_tabs() {
    for scale in [1.0, 1.25] {
        for (wrap, search, hidden) in [
            (false, false, false), (false, true, false), (true, false, false), (true, true, false),
            (false, true, true), (true, true, true),
        ] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].hidden_chars = hidden;
            app.tabs[0].text = "prefix\tABCDEFG\nprefix\tABCDEFG".into();
            if search {
                app.tabs[0].filter_text = "CDE".into();
                app.apply_search();
            }
            let output = frame(&ctx, &mut app, vec![], false);
            let lines = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == "prefix\tABCDEFG" => Some(row),
                _ => None,
            }).collect::<Vec<_>>();
            assert_eq!(lines.len(), 2);
            let point = |line: usize, glyph: usize| {
                let row = &lines[line].galley.rows[0];
                lines[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
            };
            let (start, end) = (point(0, 8), point(1, 11));
            let alt = Modifiers { alt: true, ..Modifiers::NONE };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: alt,
            };
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], true);
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], true);
            frame(&ctx, &mut app, vec![button(end, false)], true);
            app.tabs[0].hidden_chars = !hidden;
            let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
            assert!(output.platform_output.commands.iter().any(|command| matches!(
                command, egui::OutputCommand::CopyText(text) if text == "BCD\nBCD"
            )), "wrap={wrap} scale={scale} search={search}: {:?}", output.platform_output.commands);
        }
    }
}

#[test]
fn virtual_preview_rectangular_selection_spans_wrapped_visual_rows() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    let text = "0123456789".repeat(30);
    app.tabs[0].text = text.clone().into();
    let output = frame(&ctx, &mut app, vec![], false);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
        _ => None,
    }).unwrap();
    assert!(line.galley.rows.len() > 2);
    let point = |row_index: usize, glyph: usize| {
        let row = &line.galley.rows[row_index];
        line.pos + egui::vec2(row.pos.x + row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    let expected = line.galley.rows[..3].iter().map(|row| row.glyphs[2..5].iter().map(|g| g.chr).collect::<String>()).collect::<Vec<_>>().join("\n");
    let (start, end) = (point(0, 2), point(2, 5));
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: alt,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], true);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], true);
    frame(&ctx, &mut app, vec![button(end, false)], true);
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == &expected
    )), "expected {expected:?}: {:?}", output.platform_output.commands);
}

#[test]
fn virtual_preview_truncates_long_lines_without_losing_following_rows() {
    let ctx = egui::Context::default();
    let mut app = test_app();

    let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
    app.tabs[0].text = format!("{}😀end\nrow after", "x".repeat(limit - 1) + &"y".repeat(100_000)).into();
    let output = frame(&ctx, &mut app, vec![], false);
    let shown = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("xxxx") => Some(&text.galley.job.text),
        _ => None,
    }).unwrap();
    assert!(shown.ends_with('…'));
    assert_eq!(shown.len(), limit + '…'.len_utf8());
    assert!(virtual_rows(&output).contains(&"row after".to_owned()));
}

#[test]
fn virtual_preview_warns_only_when_lines_exceed_limit_and_keeps_full_text() {
    let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "x".repeat(limit).into();
        let warning = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("Warning: lines over ")
        ));
        let output = frame(&ctx, &mut app, vec![], false);
        assert!(!warning(&output), "line at the limit is not truncated");
        let full = format!("{}😀marker", "x".repeat(limit - 1));
        app.tabs[0].text = full.clone().into();
        let output = frame(&ctx, &mut app, vec![], false);
        assert!(warning(&output), "wrap={wrap}");
        let shown = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("xxxx") => Some(&text.galley.job.text),
            _ => None,
        }).unwrap();
        assert_eq!(shown, &format!("{}…", "x".repeat(limit - 1)));
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "marker".into();
        app.apply_search();
        assert_eq!(app.tabs[0].filter.results.len(), 1);
        frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
        let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::CopyText(text) if text == &full
        )), "wrap={wrap}");
        app.tabs[0].text = "short".into();
        assert!(!warning(&frame(&ctx, &mut app, vec![], false)), "warning must clear after replacing the text");
    }
}

#[test]
fn virtual_preview_warns_when_tail_extends_line_past_limit() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-preview-long-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "x".repeat(crate::document::MAX_PREVIEW_LINE_BYTES)).unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    let warning = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("Warning: lines over ")
    ));
    assert!(!warning(&frame(&ctx, &mut app, vec![], false)));
    writer.write_all(b"tail").unwrap();
    assert!(crate::app::read_tail(&mut app.tabs[0], &path));
    assert!(warning(&frame(&ctx, &mut app, vec![], false)));
    assert!(app.tabs[0].text.ends_with("tail"));
    drop(writer);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn virtual_preview_scrollbar_drag_changes_visible_content() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = (0..10000).map(|i| format!("row {i:05}\n")).collect::<String>().into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![], false);
    let start = egui::pos2(795.0, 55.0);
    let end = egui::pos2(795.0, 450.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
    frame(&ctx, &mut app, vec![button(end, false)], false);
    let rows = virtual_rows(&frame(&ctx, &mut app, vec![], false));
    assert!(rows[0].as_str() > "row 01000", "scrollbar drag did not navigate: {rows:?}");
}

#[test]
fn virtual_preview_scrollbar_drag_preserves_selection() {
    for wrap in [false, true] {
        for (rectangular, hidden) in [(false, false), (true, false), (false, true), (true, true)] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].hidden_chars = hidden;
            app.tabs[0].text = (0..10000).map(|i| format!("row {i:05} sample\n")).collect::<String>().into();
            let output = frame(&ctx, &mut app, vec![], false);
            let line = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text == "row 00000 sample" => Some(row),
                _ => None,
            }).unwrap();
            let start = line.pos + egui::vec2(line.galley.rows[0].glyphs[0].pos.x, line.galley.rows[0].rect().center().y);
            let end = line.pos + egui::vec2(line.galley.rows[0].glyphs[3].pos.x, line.galley.rows[0].rect().center().y);
            let modifiers = Modifiers { alt: rectangular, ..Modifiers::NONE };
            let select_button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers,
            };
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), select_button(start, true)], rectangular);
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], rectangular);
            frame(&ctx, &mut app, vec![select_button(end, false)], rectangular);
            assert!(app.tabs[0].preview.selection.has_selection());
            let scrollbar_start = egui::pos2(795.0, 55.0);
            let scrollbar_end = egui::pos2(795.0, 450.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(scrollbar_start), button(scrollbar_start, true)], false);
            assert!(app.tabs[0].preview.selection.has_selection(), "selection lost on scrollbar press: wrap={wrap}, rectangular={rectangular}");
            frame(&ctx, &mut app, vec![egui::Event::PointerMoved(scrollbar_end)], false);
            frame(&ctx, &mut app, vec![button(scrollbar_end, false)], false);
            assert!((app.tabs[app.active].preview.anchor + 1) > 1000, "scrollbar failed to navigate: wrap={wrap}");
            app.tabs[0].preview.selection.request_copy();
            let output = frame(&ctx, &mut app, vec![], false);
            assert!(output.platform_output.commands.iter().any(|command| matches!(
                command, egui::OutputCommand::CopyText(text) if text == "row"
            )), "selection changed after scrollbar drag: wrap={wrap}, rectangular={rectangular}: {:?}", output.platform_output.commands);
        }
    }
}

#[test]
fn virtual_preview_horizontal_scrollbar_preserves_selection() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].hidden_chars = true;
    let text = format!("row {}\n", "wide text ".repeat(120));
    app.tabs[0].text = text.clone().into();
    let output = frame(&ctx, &mut app, vec![], false);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("row wide") => Some(row),
        _ => None,
    }).unwrap();
    let x_before = line.pos.x;
    let start = line.pos + egui::vec2(line.galley.rows[0].glyphs[0].pos.x, line.galley.rows[0].rect().center().y);
    let end = line.pos + egui::vec2(line.galley.rows[0].glyphs[3].pos.x, line.galley.rows[0].rect().center().y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)], false);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)], false);
    frame(&ctx, &mut app, vec![button(end, false)], false);
    let scrollbar_start = egui::pos2(60.0, 595.0);
    let scrollbar_end = egui::pos2(500.0, 595.0);
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(scrollbar_start), button(scrollbar_start, true)], false);
    assert!(app.tabs[0].preview.selection.has_selection());
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(scrollbar_end)], false);
    frame(&ctx, &mut app, vec![button(scrollbar_end, false)], false);
    app.tabs[0].preview.selection.request_copy();
    let output = frame(&ctx, &mut app, vec![], false);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text.starts_with("row wide") => Some(row),
        _ => None,
    }).unwrap();
    assert!(line.pos.x < x_before, "horizontal scrollbar did not move");
    let dots = output.shapes.iter().filter(|shape| matches!(
        &shape.shape, egui::Shape::Circle(circle) if circle.fill == Color32::from_gray(140)
            && shape.clip_rect.intersects(egui::Rect::from_center_size(circle.center, egui::vec2(circle.radius * 2.0, circle.radius * 2.0)))
    )).count();
    assert!(dots > 0 && dots < 100, "only visible spaces should be painted: {dots}");
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "row"
    )), "selection changed after horizontal scrollbar drag");
}

#[test]
fn virtual_preview_goto_and_tail_show_updated_document() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-preview-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let original = (0..1000).map(|i| format!("row {i:05}\n")).collect::<String>();
    std::fs::write(&path, &original).unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    goto_frame(&ctx, &mut app, vec![]);
    app.open_goto();
    app.tabs[0].goto_text = "501".into();
    let output = goto_frame(&ctx, &mut app, vec![]);
    goto_click(&ctx, &mut app, find_label(&output, "Go"));
    let rows = virtual_rows(&goto_frame(&ctx, &mut app, vec![]));
    assert!(rows.contains(&"row 00500".to_owned()), "{rows:?}");
    writer.write_all(b"row 01000\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    goto_frame(&ctx, &mut app, vec![]);
    let rows = virtual_rows(&goto_frame(&ctx, &mut app, vec![]));
    assert!(rows.contains(&"row 01000".to_owned()), "{rows:?}");
    drop(writer);
    std::fs::remove_file(path).unwrap();
}

fn wrapped_frame(ctx: &egui::Context, app: &mut App, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.editor_ui(ui));
    output.textures_delta.clear();
    output
}

#[test]
fn wrapped_virtual_preview_wraps_and_scrolls_without_overlapping_lines() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].text = (0..1000).map(|i| format!("row {i:05} é\t{}\n", "long word ".repeat(20))).collect::<String>().into();
    let size = egui::vec2(400.0, 600.0);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("Wrapped scrollbar positions are estimated")
    )));
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("row ") => Some(text),
        _ => None,
    }).collect::<Vec<_>>();
    assert!(rows.len() > 2 && rows.len() < 30, "visible rows: {}", rows.len());
    assert!(rows.iter().all(|text| text.galley.rows.len() > 1));
    for pair in rows.windows(2) {
        assert!(pair[1].pos.y >= pair[0].pos.y + pair[0].galley.size().y - 0.1);
    }
    let first = rows[0].galley.job.text.clone();
    wrapped_frame(&ctx, &mut app, size, vec![]);
    wrapped_frame(&ctx, &mut app, size, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(virtual_rows(&output)[0] > first, "first={first:?}, after={:?}, status={:?}", virtual_rows(&output), app.tabs[app.active].preview.anchor + 1);
    app.tabs[0].scroll_to_goto = Some(900);
    wrapped_frame(&ctx, &mut app, size, vec![]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with("row 00900")), "{:?}", virtual_rows(&output));
    let before_resize = app.tabs[app.active].preview.anchor + 1;
    let output = wrapped_frame(&ctx, &mut app, egui::vec2(300.0, 600.0), vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with(&format!("row {:05}", before_resize - 1))));
    app.font_size = 20.0;
    let output = wrapped_frame(&ctx, &mut app, egui::vec2(300.0, 600.0), vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with(&format!("row {:05}", before_resize - 1))));
    wrapped_frame(&ctx, &mut app, size, vec![key_event(Key::End, Modifiers::COMMAND)]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with("row 00999")), "{:?}", virtual_rows(&output));
}

#[test]
fn wrapped_virtual_preview_hidden_ending_wraps_and_rectangle_copies_visual_rows() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].hidden_chars = true;
    let size = egui::vec2(400.0, 600.0);
    app.tabs[0].text = format!("{}\nXYZ", "X".repeat(40)).into();
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("XXXX") => Some(text),
        _ => None,
    }).unwrap();
    let width = line.galley.job.wrap.max_width;
    let cell = line.galley.rows[0].glyphs[0].advance_width;
    let approx = (width / cell).floor() as usize;
    let mut found = None;
    for len in approx.saturating_sub(3)..=approx + 3 {
        app.tabs[0].text = format!("{}\nXYZ", "X".repeat(len)).into();
        let output = wrapped_frame(&ctx, &mut app, size, vec![]);
        let first = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "X".repeat(len) => Some(text),
            _ => None,
        }).unwrap();
        let marker = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "¶" => Some((text, shape.clip_rect)),
            _ => None,
        }).unwrap();
        if marker.0.pos.y >= first.pos.y + first.galley.size().y - 0.1 {
            let second = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "XYZ" => Some(text),
                _ => None,
            }).unwrap();
            assert!(marker.1.contains(marker.0.pos));
            assert!(second.pos.y >= marker.0.pos.y + first.galley.rows[0].rect().height() - 0.1);
            assert_eq!(first.galley.rows.len(), 1);
            let start = first.pos + egui::vec2(0.0, first.galley.rows[0].rect().center().y);
            let end = second.pos + egui::vec2(second.galley.rows[0].glyphs[2].pos.x, second.galley.rows[0].rect().center().y);
            found = Some((start, end));
            break;
        }
    }
    let (start, end) = found.expect("a full visual row should wrap its paragraph marker");
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: alt,
    };
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::ModifiersChanged(alt), egui::Event::PointerMoved(start), button(start, true)]);
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::ModifiersChanged(alt), egui::Event::PointerMoved(end)]);
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::ModifiersChanged(alt), button(end, false)]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![egui::Event::ModifiersChanged(Modifiers::NONE), egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "XX\n\nXY"
    )), "{:?}", output.platform_output.commands);
}

#[test]
fn wrapped_virtual_preview_hidden_toggle_preserves_position_inside_long_line() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    let text = format!("{}end", "long word ".repeat(600));
    app.tabs[0].text = format!("{text}\nnext").into();
    let size = egui::vec2(400.0, 600.0);
    wrapped_frame(&ctx, &mut app, size, vec![]);
    wrapped_frame(&ctx, &mut app, size, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -600.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    let position = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some((row.pos.y, row.galley.rows[0].rect().height())),
        _ => None,
    }).unwrap();
    let (before, row_height) = position(&output);
    assert!(before < -50.0, "test must scroll inside the line: {before}");
    app.tabs[0].hidden_chars = true;
    let (after, _) = position(&wrapped_frame(&ctx, &mut app, size, vec![]));
    assert!((before - after).abs() <= row_height + 1.0, "before={before}, after={after}");
    app.tabs[0].hidden_chars = false;
    let (after_off, _) = position(&wrapped_frame(&ctx, &mut app, size, vec![]));
    assert!((after - after_off).abs() <= row_height + 1.0, "after={after}, off={after_off}");
}

#[test]
fn wrapped_virtual_preview_marks_only_real_line_endings() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].hidden_chars = true;
    let text = "word ".repeat(35);
    app.tabs[0].text = format!("{text}\nlast").into();
    let output = wrapped_frame(&ctx, &mut app, egui::vec2(400.0, 600.0), vec![]);
    let line = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == text => Some(row),
        _ => None,
    }).unwrap();
    assert!(line.galley.rows.len() > 2);
    let markers = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "¶" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(markers.len(), 1);
    assert!(markers[0].pos.y >= line.pos.y + line.galley.rows.last().unwrap().rect().top() - 0.1);
}

#[test]
#[ignore = "manual release-mode hidden-character scrolling profile"]
fn profile_virtual_preview_hidden_markers() {
    let path = std::env::var_os("RUSTED_PROFILE_FILE")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("test-large-file.txt"));
    let mut app = test_app();
    app.open_path(path);
    app.wait_for_file_io();
    assert!(app.message.is_none(), "{:?}", app.message);

    app.tabs[app.active].filter_text = "response".into();
    app.apply_search();
    for wrap in [false, true] {
        for hidden in [false, true] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            app.tabs[app.active].word_wrap = wrap;
            app.tabs[app.active].hidden_chars = hidden;
            app.tabs[app.active].scroll_to_goto = Some(app.tabs[app.active].text.line_count() / 2);
            frame(&ctx, &mut app, vec![], false);
            frame(&ctx, &mut app, vec![], false);
            let mut timings = Vec::new();
            for _ in 0..20 {
                let start = Instant::now();
                frame(&ctx, &mut app, vec![
                    egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                        phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    },
                ], false);
                timings.push(start.elapsed());
            }
            timings.sort();
            eprintln!("wrap={wrap} hidden={hidden}: median={:?}, max={:?}", timings[10], timings[19]);
        }
    }
}

#[test]
fn wrapped_virtual_preview_invalidates_geometry_on_same_length_edit() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].text = format!("row first {}\nrow second", "a".repeat(30)).into();
    let size = egui::vec2(300.0, 400.0);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    let first_height = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("row first") => Some(text.galley.size().y),
        _ => None,
    }).unwrap();
    app.tabs[0].text = format!("row first {}\nrow second", "\t".repeat(30)).into();
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    let first_height_after = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("row first") => Some(text.galley.size().y),
        _ => None,
    }).unwrap();
    assert_ne!(first_height, first_height_after);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("row ") => Some(text),
        _ => None,
    }).collect::<Vec<_>>();
    assert!(rows[1].pos.y >= rows[0].pos.y + rows[0].galley.size().y - 0.1);
}

#[test]
fn wrapped_virtual_preview_preserves_line_geometry_at_different_scales() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        let mut app = test_app();
        app.tabs[0].word_wrap = true;
        app.font_size = 17.0;
        app.tabs[0].text = (0..20).map(|i| format!("row {i:05} é\t{}\n", "some words ".repeat(10))).collect::<String>().into();
        let output = wrapped_frame(&ctx, &mut app, egui::vec2(400.0, 600.0), vec![]);
        let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("row ") => Some(text),
            _ => None,
        }).collect::<Vec<_>>();
        assert!(rows.len() > 2);
        for pair in rows.windows(2) {
            assert!((pair[1].pos.y - pair[0].pos.y - pair[0].galley.size().y).abs() < 0.1,
                "scale={scale}, delta={}, height={}, rows={}", pair[1].pos.y - pair[0].pos.y, pair[0].galley.size().y, pair[0].galley.rows.len());
        }
    }
}

#[test]
fn wrapped_virtual_preview_scrollbar_and_mode_switch() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].text = (0..10000).map(|i| format!("row {i:05} {}\n", "wide words ".repeat(15))).collect::<String>().into();
    let size = egui::vec2(400.0, 600.0);
    wrapped_frame(&ctx, &mut app, size, vec![]);
    wrapped_frame(&ctx, &mut app, size, vec![]);
    let start = egui::pos2(395.0, 80.0);
    let end = egui::pos2(395.0, 450.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::PointerMoved(start), button(start, true)]);
    wrapped_frame(&ctx, &mut app, size, vec![egui::Event::PointerMoved(end)]);
    wrapped_frame(&ctx, &mut app, size, vec![button(end, false)]);
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!((app.tabs[app.active].preview.anchor + 1) > 1000, "{:?}", virtual_rows(&output));
    let line = app.tabs[app.active].preview.anchor + 1;
    app.tabs[0].word_wrap = false;
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with(&format!("row {:05}", line - 1))));
    app.tabs[0].word_wrap = true;
    let output = wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!(virtual_rows(&output).iter().any(|text| text.starts_with(&format!("row {:05}", line - 1))));
    wrapped_frame(&ctx, &mut app, size, vec![key_event(Key::PageDown, Modifiers::NONE)]);
    wrapped_frame(&ctx, &mut app, size, vec![]);
    assert!((app.tabs[app.active].preview.anchor + 1) > line);
}

#[test]
fn wrapped_virtual_preview_follows_tail_after_append() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-wrapped-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let text = (0..200).map(|i| format!("row {i:05} {}\n", "long word ".repeat(20))).collect::<String>();
    std::fs::write(&path, text).unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    app.tabs[0].word_wrap = true;
    goto_frame(&ctx, &mut app, vec![]);
    writer.write_all(b"row 00200 appended\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    goto_frame(&ctx, &mut app, vec![]);
    let output = goto_frame(&ctx, &mut app, vec![]);
    let found = virtual_rows(&output).iter().any(|text| text.starts_with("row 00200 appended"));
    drop(writer);
    std::fs::remove_file(path).unwrap();
    assert!(found, "new tail line should be visible");
}

#[test]
#[ignore = "manual release-mode synthetic long-line profile"]
fn profile_virtual_preview_long_lines() {
    for line_bytes in [10_000, 100_000] {
        let text = (0..100).map(|i| {
            format!("row {i:05} {}\n", "word ".repeat((line_bytes - 10) / 5))
        }).collect::<String>();
        for wrap in [false, true] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = text.clone().into();
            let start = Instant::now();
            let output = frame(&ctx, &mut app, vec![], false);
            let initial = start.elapsed();
            let shown = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(row) if row.galley.job.text.starts_with("row 00000 ") => Some(&row.galley.job.text),
                _ => None,
            }).expect("first line is visible");
            let limit = crate::document::MAX_PREVIEW_LINE_BYTES;
            assert_eq!(shown.ends_with('…'), line_bytes > limit);
            assert_eq!(shown.len(), line_bytes.min(limit) + if line_bytes > limit { '…'.len_utf8() } else { 0 });
            let start = Instant::now();
            frame(&ctx, &mut app, vec![], false);
            let redraw = start.elapsed();
            app.tabs[0].scroll_to_goto = Some(50);
            let start = Instant::now();
            let output = frame(&ctx, &mut app, vec![], false);
            let jump = start.elapsed();
            assert!(output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(row) if row.galley.job.text.starts_with("row 00050 ")
            )), "target line must be rendered");
            let start = Instant::now();
            frame(&ctx, &mut app, vec![
                egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ], false);
            let wheel = start.elapsed();
            let start = Instant::now();
            frame(&ctx, &mut app, vec![], false);
            let scrolled = start.elapsed();
            eprintln!("limit={limit} line={line_bytes} wrap={wrap}: initial={initial:?}, redraw={redraw:?}, jump={jump:?}, wheel={wheel:?}, scrolled={scrolled:?}");
        }
    }
}

#[test]
#[ignore = "manual release-mode profile using test-large-file.txt"]
fn profile_wrapped_virtual_preview() {
    let path = std::env::var_os("RUSTED_PROFILE_FILE")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("test-large-file.txt"));
    let mut app = test_app();
    app.open_path(path);
    app.wait_for_file_io();
    assert!(app.message.is_none(), "{:?}", app.message);

    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    goto_frame(&ctx, &mut app, vec![]);
    app.tabs[app.active].filter_open = true;
    app.tabs[app.active].filter_text = "response".into();
    app.apply_search();
    goto_frame(&ctx, &mut app, vec![]);
    app.tabs[app.active].word_wrap = true;
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![]);
    eprintln!("wrap toggle frame: {:?}", start.elapsed());
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![]);
    eprintln!("wrapped redraw: {:?}", start.elapsed());
    let target = app.tabs[app.active].text.line_count() * 9 / 10;
    let (text, truncated) = app.tabs[app.active].text.preview_lines_from(target).unwrap().next().unwrap();
    let target_text = if truncated { format!("{text}…") } else { text.to_owned() };
    app.tabs[app.active].scroll_to_goto = Some(target);
    let start = Instant::now();
    let output = goto_frame(&ctx, &mut app, vec![]);
    eprintln!("wrapped deep jump: {:?}", start.elapsed());
    assert_eq!((app.tabs[app.active].preview.anchor + 1), target + 1);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == target_text
    )), "deep target text was not rendered");
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    eprintln!("wrapped wheel input: {:?}", start.elapsed());
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![]);
    eprintln!("wrapped scrolled frame: {:?}", start.elapsed());
}

#[test]
#[ignore = "manual release-mode profile using test-large-file.txt"]
fn profile_virtual_preview() {
    let path = std::env::var_os("RUSTED_PROFILE_FILE")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("test-large-file.txt"));
    let start = Instant::now();
    let mut app = test_app();
    app.open_path(path.clone());
    app.wait_for_file_io();
    assert!(app.message.is_none(), "{:?}", app.message);

    eprintln!("open {}: {:?}", path.display(), start.elapsed());
    let ctx = egui::Context::default();
    for name in ["initial", "redraw", "search", "deep"] {
        let start = Instant::now();
        if name == "search" {
            app.tabs[app.active].filter_open = true;
            app.tabs[app.active].filter_text = "response".into();
            app.apply_search();
            eprintln!("search setup: {:?}", start.elapsed());
            eprintln!("search matches: {}", app.tabs[app.active].filter.results.len());
        } else if name == "deep" {
            app.tabs[app.active].scroll_to_goto = Some(app.tabs[app.active].text.line_count() * 9 / 10);
        }
        let start = Instant::now();
        let output = goto_frame(&ctx, &mut app, vec![]);
        eprintln!("{name} frame: {:?}, {} shapes", start.elapsed(), output.shapes.len());
    }
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    eprintln!("search wheel input frame: {:?}", start.elapsed());
    let start = Instant::now();
    goto_frame(&ctx, &mut app, vec![]);
    eprintln!("search scrolled frame: {:?}", start.elapsed());
}

fn filter_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.filter_ui(ui));
    output.textures_delta.clear();
    output
}

#[test]
fn find_bar_enter_runs_search_and_replace_and_tab_follows_the_fixed_order() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abc\nabd".into();
    app.tabs[0].saved_text = app.tabs[0].text.to_string();
    app.tabs[0].filter_open = true;
    app.tabs[0].focus_filter = true;
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let focused = |ctx: &egui::Context| ctx.memory(|memory| memory.focused());
    let tab = |ctx: &egui::Context, app: &mut App, modifiers| {
        filter_frame(ctx, app, vec![key_event(Key::Tab, modifiers)]);
        filter_frame(ctx, app, vec![]);
        focused(ctx)
    };
    filter_frame(&ctx, &mut app, vec![egui::Event::Text("ab".into())]);
    filter_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.tabs[0].filter.results.len(), 2, "Enter in the find box searches");
    app.tabs[0].focus_filter = true;
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let find = focused(&ctx);
    let replace = tab(&ctx, &mut app, Modifiers::NONE);
    assert_ne!(replace, find);
    filter_frame(&ctx, &mut app, vec![egui::Event::Text("XY".into())]);
    assert_eq!(app.tabs[0].replace_text, "XY");
    let order = (0..4).map(|_| tab(&ctx, &mut app, Modifiers::NONE)).collect::<Vec<_>>();
    assert_eq!(tab(&ctx, &mut app, Modifiers::NONE), find, "Tab wraps around after six controls");
    assert!(order.iter().chain([&find, &replace]).collect::<std::collections::HashSet<_>>().len() == 6);
    assert_eq!(tab(&ctx, &mut app, Modifiers::SHIFT), *order.last().unwrap());
    for expected in order.iter().rev().skip(1).chain([&replace, &find]) {
        assert_eq!(tab(&ctx, &mut app, Modifiers::SHIFT), *expected);
    }

    app.tabs[0].focus_filter = true;
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    tab(&ctx, &mut app, Modifiers::NONE);
    filter_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.tabs[0].text, "XYc\nXYd", "Enter in the replace box replaces");
}

#[test]
fn find_controls_have_equal_width_and_expected_row_spacing() {
    for (size, scale, light) in [(14.0, 1.0, false), (14.0, 1.25, true), (24.0, 2.0, false)] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        ctx.set_visuals(theme_visuals(light));
        ctx.all_styles_mut(|style| {
            style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(size));
            style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(size));
        });
        let mut app = test_app();
        app.light_theme = light;
        app.tabs[0].highlight_color = HighlightColor::DarkPurple;
        let mut top = 0.0;
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 600.0))),
            ..Default::default()
        }, |ui| {
            top = ui.cursor().top();
            app.filter_ui(ui);
        });
        output.textures_delta.clear();
        let control_rect = |label: &str| {
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing {label}"));
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.rect.contains_rect(text) => Some(rect.rect),
                _ => None,
            }).min_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or_else(|| panic!("missing control for {label}"))
        };
        let search = control_rect("Search");
        let replace = control_rect("Replace all");
        let options = control_rect("Options");
        let color = control_rect("Yellow");
        let tolerance = 0.25;
        for control in [replace, options, color] {
            assert!((search.width() - control.width()).abs() <= tolerance,
                "size={size}, scale={scale}, search={search:?}, control={control:?}");
        }
        assert!((search.top() - top - 2.0).abs() <= tolerance, "top={top}, search={search:?}");
        assert!((replace.top() - search.bottom() - 4.0).abs() <= tolerance,
            "search={search:?}, replace={replace:?}");
    }
}

#[test]
fn find_and_replace_inputs_are_left_aligned() {
    for size in [14.0, 24.0] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| {
            style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(size));
        });
        let mut app = test_app();
        app.tabs[0].filter_text = "find input".into();
        app.tabs[0].replace_text = "replacement input".into();
        let output = filter_frame(&ctx, &mut app, vec![]);
        let text_rect = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text.galley.rect.translate(text.pos.to_vec2())),
            _ => None,
        }).unwrap();
        let find = text_rect("find input");
        let replace = text_rect("replacement input");
        let find_label = text_rect("Find:");
        let replace_label = text_rect("Replace:");
        assert!((find.left() - replace.left()).abs() < 0.1, "{find:?} {replace:?}");
        assert!((find_label.right() - replace_label.right()).abs() < 0.1, "{find_label:?} {replace_label:?}");
        assert!((find_label.center().y - find.center().y).abs() < 1.0, "{find_label:?} {find:?}");
        assert!((replace_label.center().y - replace.center().y).abs() < 1.0, "{replace_label:?} {replace:?}");
        assert!(find.top() < replace.top());
    }
}

#[test]
fn find_result_spacing_matches_editor_at_different_zoom_levels() {
    for wrap in [false, true] {
        for (size, scale, consolas) in [
            (6.0, 1.0, false), (9.0, 1.25, false), (14.0, 1.0, false), (24.0, 2.0, false),
            (6.0, 1.0, true), (9.0, 1.25, true), (14.0, 1.0, true), (24.0, 2.0, true),
        ] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            #[cfg(windows)]
            if consolas {
                if let Err(error) = crate::editor::configure_font(&ctx) {
                    assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
                    continue;
                }
            }
            #[cfg(not(windows))]
            if consolas { continue; }
            let mut app = test_app();
            app.font_size = size;
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = "hit first\nhit second\nhit third".into();
            app.tabs[0].filter_text = "hit".into();
            app.tabs[0].filter_open = true;
            app.apply_search();
            app.tabs[0].filter.selected = Some(1);
            let editor = frame(&ctx, &mut app, vec![], false);
            let find = filter_frame(&ctx, &mut app, vec![]);
            let position = |output: &egui::FullOutput, label: &str| {
                output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.y),
                    _ => None,
                }).expect("line should be rendered")
            };
            let editor_gap = position(&editor, "hit second") - position(&editor, "hit first");
            let find_gap = position(&find, "     2  hit second") - position(&find, "     1  hit first");
            assert!((find_gap - editor_gap).abs() <= 1.0 / scale + 0.01,
                "wrap={wrap}, size={size}, scale={scale}, consolas={consolas}, editor={editor_gap}, find={find_gap}");
        }
    }
}

#[cfg(windows)]
#[test]
fn highlighted_text_is_centered_in_editor_and_find_rows() {
    for wrap in [false, true] {
        for (size, scale) in [(6.0, 1.0), (9.0, 1.25), (14.0, 1.0), (24.0, 2.0), (48.0, 1.25)] {
            for sample in ["H0@py", "H0@py ÅÉgj"] {
                let ctx = egui::Context::default();
                ctx.set_pixels_per_point(scale);
                if let Err(error) = crate::editor::configure_font(&ctx) {
                    assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
                    continue;
                }
                let mut app = test_app();
                app.font_size = size;
                app.tabs[0].word_wrap = wrap;
                app.tabs[0].text = format!("{sample}\nother").into();
                app.tabs[0].filter_text = sample.into();
                app.tabs[0].filter_open = true;
                app.apply_search();
                app.tabs[0].filter.selected = Some(0);
                let editor = frame(&ctx, &mut app, vec![], false);
                let find = filter_frame(&ctx, &mut app, vec![]);
                for (output, label, color) in [
                    (&editor, sample.to_owned(), HighlightColor::DarkGreen.color()),
                    (&find, format!("     1  {sample}"), ctx.global_style().visuals.selection.bg_fill),
                ] {
                    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                        _ => None,
                    }).expect("highlighted text must be rendered");
                    let bounds = text.galley.mesh_bounds.translate(text.pos.to_vec2());
                    let background = output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect) if rect.fill == color && rect.rect.contains(bounds.center()) => Some(rect.rect),
                        _ => None,
                    }).expect("highlight must be rendered");
                    let pixel = 1.0 / scale + 0.01;
                    if sample == "H0@py" {
                        assert!((background.center().y - bounds.center().y).abs() <= 2.0 / scale + 0.01,
                            "text is not centered: wrap={wrap}, size={size}, scale={scale}, label={label:?}, background={background:?}, glyphs={bounds:?}");
                    }
                    assert!(bounds.top() >= background.top() - pixel && bounds.bottom() <= background.bottom() + pixel,
                        "glyphs extend beyond the row: wrap={wrap}, size={size}, scale={scale}, label={label:?}, background={background:?}, glyphs={bounds:?}");
                }
            }
        }
    }
}

#[test]
fn compact_find_results_select_the_clicked_row() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.font_size = 6.0;
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "hit first\nhit second\nhit third".into();
        app.tabs[0].filter_text = "hit".into();
        app.tabs[0].filter_open = true;
        app.apply_search();
        for (index, label) in ["     1  hit first", "     2  hit second", "     3  hit third"].iter().enumerate() {
            let output = filter_frame(&ctx, &mut app, vec![]);
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == *label =>
                    Some(text.pos + text.galley.rect.center().to_vec2()),
                _ => None,
            }).expect("result should be rendered");
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
            filter_frame(&ctx, &mut app, vec![button(false)]);
            assert_eq!(app.tabs[0].filter.selected, Some(index), "wrap={wrap}");
        }
    }
}

#[test]
fn filter_results_follow_wrap_and_hidden_character_settings() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let long = format!("hit \t{}", "word ".repeat(80));
    app.tabs[0].text = format!("{long}\nhit second\nhit last").into();
    app.tabs[0].filter_text = "hit".into();
    app.tabs[0].filter_open = true;
    app.apply_search();

    let output = filter_frame(&ctx, &mut app, vec![]);
    let normal = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit ") => Some(text),
        _ => None,
    }).unwrap();
    assert_eq!(normal.galley.rows.len(), 1);
    assert!(normal.galley.job.text.contains('\t'));
    let word_x = normal.galley.rows[0].glyphs.iter().find(|glyph| glyph.chr == 'w').unwrap().pos.x;

    app.tabs[0].hidden_chars = true;
    let output = filter_frame(&ctx, &mut app, vec![]);
    let marked = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit·───→") => Some(text),
        _ => None,
    }).unwrap();
    let marked_word_x = marked.galley.rows[0].glyphs.iter().find(|glyph| glyph.chr == 'w').unwrap().pos.x;
    assert!((word_x - marked_word_x).abs() < 0.1);

    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::ScrollArea::both().id_salt(("filter_results", app.tabs[0].id))
            .horizontal_scroll_offset(200.0).show(ui, |ui| ui.set_min_size(egui::vec2(2000.0, 600.0)));
    });
    output.textures_delta.clear();
    app.tabs[0].word_wrap = true;
    filter_frame(&ctx, &mut app, vec![]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let first = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit·───→") => Some(text),
        _ => None,
    }).unwrap();
    assert!(first.galley.rows.len() > 1);
    assert!(first.pos.x >= 0.0);
    assert!(first.galley.job.text.ends_with('¶'));
    let second = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "     2  hit·second¶" => Some(text),
        _ => None,
    }).unwrap();
    assert!((second.pos.y - first.pos.y - first.galley.rect.height()).abs() <= 1.0,
        "wrapped results should have no extra spacing");
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "     3  hit·last"
    )));
    assert_eq!(app.tabs[0].text, format!("{long}\nhit second\nhit last"));

    let old_height = first.galley.rect.height();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.filter_ui(ui));
    output.textures_delta.clear();
    let resized = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit·───→") => Some(text),
        _ => None,
    }).unwrap();
    assert!(resized.galley.rect.height() > old_height);
    assert!(resized.galley.job.wrap.max_width <= 400.0);

    app.tabs[0].word_wrap = false;
    app.tabs[0].hidden_chars = false;
    let output = filter_frame(&ctx, &mut app, vec![]);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == format!("     1  {long}") && text.galley.rows.len() == 1
    )));
}

#[test]
fn wrapped_filter_results_allow_double_clicking_continuation_rows() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = format!("hit {}\nhit second", "word ".repeat(80)).into();
    app.tabs[0].filter_text = "hit".into();
    app.tabs[0].filter_open = true;
    app.tabs[0].word_wrap = true;
    app.apply_search();
    let mut time = 0.0;
    let mut run = |app: &mut App, events| {
        time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.filter_ui(ui));
        output.textures_delta.clear();
        output
    };
    run(&mut app, vec![]);
    let output = run(&mut app, vec![]);
    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit ") => Some(text),
        _ => None,
    }).unwrap();
    let pos = text.pos + text.galley.rows[1].rect().center().to_vec2();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    run(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
    run(&mut app, vec![button(false)]);
    run(&mut app, vec![button(true)]);
    run(&mut app, vec![button(false)]);
    assert_eq!(app.tabs[0].filter.selected, Some(0));
    assert_eq!(app.tabs[0].highlight, Some(0));
    assert_eq!(app.tabs[0].goto_line, Some(0));
    assert!(app.focus_editor);
}

#[test]
fn preview_wrapped_find_lays_out_only_visible_results() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].hidden_chars = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].text = (0..10000).map(|i| format!("hit {i:05} é\t{}\n", "some words ".repeat(20))).collect::<String>().into();
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    filter_frame(&ctx, &mut app, vec![]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.contains("hit·") => Some(text),
        _ => None,
    }).collect::<Vec<_>>();
    assert!(rows.len() > 1 && rows.len() < 30, "visible results: {}", rows.len());
    assert!(rows[0].galley.rows.len() > 1);
    assert!(rows[0].galley.job.text.contains("───→"));
    for pair in rows.windows(2) {
        assert!(pair[1].pos.y >= pair[0].pos.y + pair[0].galley.size().y - 0.1);
    }
    let measured = app.tabs[0].filter.preview_wrap_cache.as_ref().unwrap().measured_count();
    assert!(measured < 30, "measured {measured} of 10000 results");
    let first = rows[0].galley.job.text.clone();
    filter_frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let after = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.contains("hit·") => Some(&text.galley.job.text),
        _ => None,
    }).unwrap();
    assert!(after > &first, "wheel did not advance results: {first:?} -> {after:?}");
}

#[test]
fn preview_wrapped_find_handles_empty_and_replaced_results() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].text = format!("first {}\nsecond {}", "x ".repeat(120), "y ".repeat(120)).into();
    app.tabs[0].filter_text = "absent".into();
    app.apply_search();
    filter_frame(&ctx, &mut app, vec![]);
    app.tabs[0].filter_text = "first".into();
    app.apply_search();
    let output = filter_frame(&ctx, &mut app, vec![]);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  first ")
    )));
    app.tabs[0].filter_text = "second".into();
    app.apply_search();
    let output = filter_frame(&ctx, &mut app, vec![]);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("     2  second ")
    )));
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  first ")
    )));
}

#[test]
fn preview_wrapped_find_double_clicks_continuation_and_truncates_long_results() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].text = format!("hit {}\nhit second", "word ".repeat(10000)).into();
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    let mut time = 0.0;
    let mut run = |app: &mut App, events| {
        time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            time: Some(time), events, ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.filter_ui(ui));
        output.textures_delta.clear();
        output
    };
    run(&mut app, vec![]);
    let output = run(&mut app, vec![]);
    let row = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("     1  hit ") => Some(text),
        _ => None,
    }).unwrap();
    assert!(row.galley.job.text.ends_with('…'));
    assert!(row.galley.job.text.len() <= 8 + crate::document::MAX_PREVIEW_LINE_BYTES + '…'.len_utf8());
    let pos = row.pos + row.galley.rows[1].rect().center().to_vec2();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    run(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
    run(&mut app, vec![button(false)]);
    run(&mut app, vec![button(true)]);
    run(&mut app, vec![button(false)]);
    assert_eq!(app.tabs[0].filter.selected, Some(0));
    assert_eq!(app.tabs[0].highlight, Some(0));
}

#[test]
fn preview_wrapped_find_double_click_navigates_the_editor() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].text = (0..1000).map(|i| {
        if i == 900 { format!("hit target {}", "words ".repeat(20)) } else { format!("other {i}") }
    }).collect::<Vec<_>>().join("\n").into();
    app.tabs[0].filter_text = "hit target".into();
    app.tabs[0].highlight_color = HighlightColor::DarkGray;
    app.apply_search();
    goto_frame(&ctx, &mut app, vec![]);
    let output = goto_frame(&ctx, &mut app, vec![]);
    let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("   901  hit target") => {
            Some(text.pos + text.galley.rows[0].rect().center().to_vec2())
        }
        _ => None,
    }).unwrap();
    goto_click(&ctx, &mut app, pos);
    goto_click(&ctx, &mut app, pos);
    let output = goto_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.tabs[0].highlight, Some(900));
    assert_eq!(app.tabs[0].goto_line, Some(900));
    assert_eq!((app.tabs[app.active].preview.anchor + 1), 901);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("hit target ")
            && text.galley.job.sections.iter().all(|section| section.format.color != Color32::from_rgb(0, 255, 255))
    )));
}

#[test]
fn virtual_preview_find_result_highlights_unwrapped_line() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].filter_open = true;
    app.tabs[0].text = (0..1000).map(|i| {
        if i == 900 { "hit target".to_owned() } else { format!("other {i}") }
    }).collect::<Vec<_>>().join("\n").into();
    app.tabs[0].filter_text = "hit target".into();
    app.tabs[0].highlight_color = HighlightColor::DarkGray;
    app.apply_search();
    goto_frame(&ctx, &mut app, vec![]);
    let output = goto_frame(&ctx, &mut app, vec![]);
    let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.starts_with("   901  hit target") => {
            Some(text.pos + text.galley.rows[0].rect().center().to_vec2())
        }
        _ => None,
    }).unwrap();
    goto_click(&ctx, &mut app, pos);
    goto_click(&ctx, &mut app, pos);
    let output = goto_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.tabs[0].highlight, Some(900));
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "hit target"
            && text.galley.job.sections.iter().all(|section| section.format.color != Color32::from_rgb(0, 255, 255))
    )));
}

#[test]
fn preview_wrapped_find_follows_tail_and_rescans_changed_last_result() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-preview-find-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let text = (0..100).map(|i| format!("hit {i:05} {}\n", "word ".repeat(40))).collect::<String>();
    std::fs::write(&path, text).unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    app.tabs[0].word_wrap = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let initial = output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("hit 00099")
    ));
    writer.write_all(b"hit appended").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let appended = output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("hit appended")
    ));
    writer.write_all(b" continued").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let extended = output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("hit appended continued")
    ));
    drop(writer);
    std::fs::remove_file(path).unwrap();
    assert!(initial, "tail must show the last result");
    assert!(appended, "tail must show appended matches");
    assert!(extended, "tail must remeasure an extended result");
}

#[test]
fn preview_wrapped_find_scrollbar_resize_and_scale_preserve_visible_result() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].word_wrap = true;
    app.tabs[0].filter_open = true;
    app.tabs[0].text = (0..10000).map(|i| format!("hit {i:05} {}\n", "wide words ".repeat(i % 5 + 5))).collect::<String>().into();
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    filter_frame(&ctx, &mut app, vec![]);
    filter_frame(&ctx, &mut app, vec![]);
    let start = egui::pos2(795.0, 100.0);
    let end = egui::pos2(795.0, 450.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(start), button(start, true)]);
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(end)]);
    filter_frame(&ctx, &mut app, vec![button(end, false)]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let result = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.contains("hit ") => Some(text.galley.job.text.clone()),
        _ => None,
    }).unwrap();
    let line = result.split_whitespace().next().unwrap().parse::<usize>().unwrap();
    assert!(line > 1000, "{result}");
    let run = |app: &mut App| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.filter_ui(ui));
        output.textures_delta.clear();
        output
    };
    run(&mut app);
    let output = run(&mut app);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == result
    )), "resize lost result {line}");
    ctx.set_pixels_per_point(1.25);
    app.font_size = 20.0;
    run(&mut app);
    let output = run(&mut app);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == result
    )), "scale change lost result {line}: {:?}", output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.contains("hit ") => Some(&text.galley.job.text),
        _ => None,
    }).take(3).collect::<Vec<_>>());
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.contains("hit ") => Some(text),
        _ => None,
    }).collect::<Vec<_>>();
    for pair in rows.windows(2) {
        assert!(pair[1].pos.y >= pair[0].pos.y + pair[0].galley.size().y - 0.1);
    }
}

#[test]
#[ignore = "manual release-mode profile using test-large-file.txt"]
fn profile_preview_wrapped_find() {
    let path = std::env::var_os("RUSTED_PROFILE_FILE")
        .map(PathBuf::from).unwrap_or_else(|| PathBuf::from("test-large-file.txt"));
    let mut app = test_app();
    app.open_path(path);
    app.wait_for_file_io();
    assert!(app.message.is_none(), "{:?}", app.message);

    app.tabs[app.active].filter_open = true;
    app.tabs[app.active].filter_text = "response".into();
    let start = Instant::now();
    app.apply_search();
    eprintln!("search setup: {:?}, {} matching lines", start.elapsed(), app.tabs[app.active].filter.results.len());
    assert!(!app.tabs[app.active].filter.results.is_empty());
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    filter_frame(&ctx, &mut app, vec![]);
    app.tabs[app.active].word_wrap = true;
    let start = Instant::now();
    let output = filter_frame(&ctx, &mut app, vec![]);
    eprintln!("wrapped Find toggle frame: {:?}", start.elapsed());
    let first_result = |output: &egui::FullOutput| {
        output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.to_lowercase().contains("response") => {
                text.galley.job.text.split_whitespace().next()?.parse::<usize>().ok()
            }
            _ => None,
        }).min()
    };
    let before = first_result(&output).expect("no wrapped Find result");
    let measured = app.tabs[app.active].filter.preview_wrap_cache.as_ref().unwrap().measured_count();
    assert!(measured < 100, "measured {measured} results in the first frame");
    let start = Instant::now();
    filter_frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -1800.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    eprintln!("wrapped Find wheel input: {:?}", start.elapsed());
    let start = Instant::now();
    let output = filter_frame(&ctx, &mut app, vec![]);
    eprintln!("wrapped Find scrolled frame: {:?}", start.elapsed());
    let after = first_result(&output).expect("no wrapped Find result after scrolling");
    assert!(after > before, "wheel did not advance results: {before} -> {after}");
    eprintln!("visible result line: {before} -> {after}");
}

#[test]
fn double_click_search_result_preserves_horizontal_scroll() {
    for font_size in [14.0, 30.0] {
        for horizontal in [0.0, 120.0] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = test_app();
            app.font_size = font_size;
            let long_line = "abcdefghij".repeat(80);
            app.tabs[0].text = (0..100).map(|i| {
                if i == 70 { format!("needle {long_line}") } else { format!("line {i} {long_line}") }
            }).collect::<Vec<_>>().join("\n").into();
            app.tabs[0].filter_open = true;
            app.tabs[0].filter_text = "needle".into();
            app.apply_search();
            app.tabs[0].highlight_color = HighlightColor::DarkRed;
            let mut time = 0.0;
            let mut run = |app: &mut App, events: Vec<egui::Event>| {
                time += 0.05;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                };
                let mut offset = egui::Vec2::ZERO;
                let mut editor_pos = None;
                let mut output = ctx.run_ui(input, |ui| {
                    egui::Panel::bottom("test_filter").exact_size(150.0).show(ui, |ui| app.filter_ui(ui));
                    egui::CentralPanel::default().show(ui, |ui| {
                        editor_pos = Some(ui.min_rect().min);
                        app.editor_ui(ui);
                    });
                });
                if let Some(pos) = editor_pos {
                    let text = output.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text.starts_with("line ")
                            || t.galley.job.text.starts_with("needle ") => Some(t),
                        _ => None,
                    });
                    if let Some(text) = text {
                        offset.x = text.pos.x - pos.x;
                    }
                }
                output.textures_delta.clear();
                (output, offset)
            };
            if horizontal > 0.0 {
                // Set the offset using the actual editor scroll-area ID in the same panel.
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        egui::ScrollArea::both().id_salt(("virtual_scroll", app.tabs[0].id))
                            .horizontal_scroll_offset(horizontal).show(ui, |ui| ui.set_min_size(egui::vec2(8000.0, 3000.0)));
                    });
                });
                output.textures_delta.clear();
            }
            let (output, before) = run(&mut app, vec![]);
            let first_visible = app.tabs[0].preview.anchor;
            assert!(before.x.is_finite(), "{before:?}");
            if horizontal > 0.0 {
                assert!(before.x < -20.0, "horizontal scroll was not established: {before:?}");
            }
            let label = format!("{:>6}  needle {long_line}", 71);
            let pos = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos + egui::vec2(60.0, t.galley.rect.center().y)),
                _ => None,
            }).unwrap();
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            run(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
            run(&mut app, vec![button(false)]);
            run(&mut app, vec![button(true)]);
            let (_, after) = run(&mut app, vec![button(false)]);
            let (_, settled) = run(&mut app, vec![]);
            let (output, settled2) = run(&mut app, vec![]);
            assert_eq!(app.tabs[0].highlight, Some(70));
            let text = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text.starts_with("needle ") => Some(t),
                _ => None,
            }).unwrap();
            assert!(text.galley.job.sections.iter().all(|s| s.format.color != Color32::from_rgb(0, 255, 255)));
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == Color32::from_rgba_unmultiplied(255, 214, 0, 55))));
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == HighlightColor::DarkRed.color())));
            assert!((after.x - before.x).abs() < 0.1, "{before:?} -> {after:?}");
            assert!((settled.x - before.x).abs() < 0.1, "{before:?} -> {settled:?}");
            assert!((settled2.x - before.x).abs() < 0.1, "{before:?} -> {settled2:?}");
            assert!(app.tabs[0].preview.anchor > first_visible + 10);
        }
    }
}

#[test]
fn find_history_arrow_is_drawn_and_history_remains_selectable() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].filter_open = true;
    app.filter_history.push("history entry".into());
    let output = filter_frame(&ctx, &mut app, vec![]);
    let triangle = output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Path(path) if path.closed && path.points.len() == 3 => Some(path),
        _ => None,
    }).expect("find history arrow was not painted");
    let rect = egui::Rect::from_points(&triangle.points);
    assert!(rect.width() > 0.0 && rect.height() > 0.0);
    assert!(triangle.points.iter().any(|point| point.y > rect.center().y));
    let pos = rect.center();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let pos = find_label(&output, "history entry");
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    assert_eq!(app.tabs[0].filter_text, "history entry");
    assert_eq!(app.tabs[0].applied.0, "history entry");
}

#[test]
fn replace_history_tracks_recent_values_and_selection_does_not_replace() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].filter_open = true;
    app.tabs[0].filter_text = "not present".into();
    for i in 0..12 {
        app.tabs[0].replace_text = format!("replacement {i}");
        filter_frame(&ctx, &mut app, vec![]);
        ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    }
    assert_eq!(app.replace_history.len(), 10);
    assert_eq!(app.replace_history[0], "replacement 11");
    assert_eq!(app.replace_history[9], "replacement 2");
    app.tabs[0].replace_text = "replacement 5".into();
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    assert_eq!(app.replace_history[0], "replacement 5");
    assert_eq!(app.replace_history.iter().filter(|s| *s == "replacement 5").count(), 1);
    app.tabs[0].replace_text.clear();
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    app.tabs[0].replace_text = "ignored".into();
    app.tabs[0].filter_text.clear();
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    app.tabs[0].filter_text = "not present".into();
    app.tabs[0].tail = true;
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    assert_eq!(app.replace_history.len(), 10);
    assert!(!app.replace_history.iter().any(|entry| entry == "ignored"));
    app.tabs[0].tail = false;
    app.filter_history.push("find history".into());
    app.new_tab(None, "replacement 5 not present".into(), false, 0);
    app.tabs[1].filter_open = true;
    let before = app.tabs[1].text.clone();
    let output = filter_frame(&ctx, &mut app, vec![]);
    let mut arrows: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Path(path) if path.closed && path.points.len() == 3 => Some(egui::Rect::from_points(&path.points).center()),
        _ => None,
    }).collect();
    arrows.retain(|p| p.x < find_label(&output, "Replace all").x);
    arrows.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(arrows.len(), 2);
    assert!((arrows[0].x - arrows[1].x).abs() < 0.1);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    let pos = arrows[1];
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let pos = find_label(&output, "replacement 5");
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    assert_eq!(app.tabs[1].replace_text, "replacement 5");
    assert_eq!(app.tabs[1].text, before);
    assert!(!app.tabs[1].dirty);
}

#[test]
fn search_highlighting_handles_unicode_wrap_and_tail_updates() {
    assert_eq!(match_ranges("İx İX", "i\u{307}x", false, false), vec![0..3, 4..7]);
    assert_eq!(match_ranges("Alpha alpha", "alpha", true, false), vec![6..11]);
    assert_eq!(match_ranges("RESPONSE response", "response", false, false), vec![0..8, 9..17]);
    assert_eq!(match_ranges("abc", "é", false, false), Vec::new());
    let mut highlights = SearchHighlights::default();
    highlights.search("hit\nother\nhit", "hit", false, false);
    highlights.tailed("hit\nother\nhit\nHIT", "hit", false, false);
    assert_eq!(highlights.lines.iter().map(|r| r.len()).collect::<Vec<_>>(), vec![1, 0, 1, 1]);
}

#[test]
fn special_chars_match_only_line_boundaries() {
    assert_eq!(match_ranges("^foo$", "^foo$", true, false), vec![0..5]);
    assert_eq!(match_ranges("Foo bar", "^foo", false, true), vec![0..3]);
    assert!(match_ranges("xfoo", "^foo", false, true).is_empty());
    assert_eq!(match_ranges("aaa", "aa$", true, true), vec![1..3]);
    assert_eq!(match_ranges("Foo", "^foo$", false, true), vec![0..3]);
    assert!(match_ranges("Foo", "^foo$", true, true).is_empty());
    assert_eq!(match_ranges("éİ", "i\u{307}$", false, true), vec![2..4]);
    assert!(match_ranges("İ", "i$", false, true).is_empty());
    assert_eq!(match_ranges("abc", "^", true, true), vec![0..0]);
    assert_eq!(match_ranges("abc", "$", true, true), vec![3..3]);
    assert_eq!(match_ranges("", "^$", true, true), vec![0..0]);
    assert!(match_ranges("abc", "^$", true, true).is_empty());
    assert_eq!(match_ranges("", "$^", true, true), vec![0..0]);
    assert!(match_ranges("abc", "a^bc", true, true).is_empty());
    assert_eq!(match_ranges("a.b", "^a.b$", true, true), vec![0..3]);
    assert!(match_ranges("abc", "^a.b$", true, true).is_empty());
}

#[test]
fn special_chars_replace_line_boundaries_including_empty_lines() {
    let text = "alpha\n\nbeta\n";
    assert_eq!(replace_matches(text, "^", ">", true, true).as_deref(), Some(">alpha\n>\n>beta\n>"));
    assert_eq!(replace_matches(text, "$", "!", true, true).as_deref(), Some("alpha!\n!\nbeta!\n!"));
    assert_eq!(replace_matches(text, "^$", "x", true, true).as_deref(), Some("alpha\nx\nbeta\nx"));
    assert_eq!(replace_matches("", "$", "x", true, true).as_deref(), Some("x"));
    assert_eq!(replace_matches("aaa", "aa$", "x", true, true).as_deref(), Some("ax"));
    assert_eq!(replace_matches(text, "^", "", true, true), None);
    assert_eq!(replace_matches("^foo$", "^foo$", "x", true, false).as_deref(), Some("x"));
}

#[test]
fn special_chars_zero_width_matches_draw_no_marker_or_line_background() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.focus_editor = false;
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "text\n\n".into();
        app.tabs[0].filter_text = "$".into();
        app.tabs[0].special_chars = true;
        app.tabs[0].highlight_color = HighlightColor::DarkGray;
        app.apply_search();
        let output = frame(&ctx, &mut app, vec![], false);
        let marks = output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::LineSegment { points, stroke }
                if stroke.color == Color32::WHITE && points[0].x == points[1].x
                    && points[1].y - points[0].y > 5.0
        )).count();
        assert_eq!(marks, 0, "wrap={wrap}");
    }
}

#[test]
fn special_chars_checkbox_updates_results_tooltip_and_replace() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    let mut app = test_app();
    app.tabs[0].filter_open = true;
    app.tabs[0].text = "^foo$\nFoo\nfoo\nxfoo\nfoox\n\n".into();
    app.tabs[0].filter_text = "^foo$".into();
    app.tabs[0].replace_text = "bar".into();
    app.apply_search();
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![0]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let search_pos = find_label(&output, "Search");
    let options_pos = find_label(&output, "Options");
    assert!(options_pos.x > search_pos.x && (options_pos.y - search_pos.y).abs() < 1.0);
    for label in ["Case sensitive", "Special chars"] {
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == label
        )), "{label} must be inside Options");
    }
    let click = |app: &mut App, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        filter_frame(&ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
        filter_frame(&ctx, app, vec![button(false)]);
        filter_frame(&ctx, app, vec![])
    };
    let output = click(&mut app, options_pos);
    find_label(&output, "Case sensitive");
    let pos = find_label(&output, "Special chars");
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
    let mut output = filter_frame(&ctx, &mut app, vec![]);
    for _ in 0..15 {
        output = filter_frame(&ctx, &mut app, vec![]);
    }
    find_label(&output, "^ matches line start\n$ matches line end");
    let output = click(&mut app, pos);
    assert!(app.tabs[0].special_chars);
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(app.tabs[0].search_highlights.lines.iter().map(|ranges| !ranges.is_empty()).collect::<Vec<_>>(),
        vec![false, true, true, false, false, false, false]);
    let case_pos = find_label(&output, "Case sensitive");
    let output = click(&mut app, case_pos);
    assert!(app.tabs[0].case_sensitive);
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![2]);
    let output = click(&mut app, find_label(&output, "Case sensitive"));
    assert!(!app.tabs[0].case_sensitive);
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2]);
    let output = click(&mut app, find_label(&output, "Special chars"));
    assert!(!app.tabs[0].special_chars);
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![0]);
    click(&mut app, find_label(&output, "Special chars"));
    assert!(app.tabs[0].special_chars);
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2]);
    let output = click(&mut app, search_pos);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Special chars"
    )), "Options should close when clicking outside");
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    assert_eq!(app.tabs[0].text.as_str(), "^foo$\nbar\nbar\nxfoo\nfoox\n\n");
    assert!(app.tabs[0].filter.results.is_empty());
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text.as_str(), "^foo$\nFoo\nfoo\nxfoo\nfoox\n\n");
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1, 2]);
    app.new_tab(None, "other".into(), false, 0);
    assert!(!app.tabs[1].special_chars);
    assert!(!app.tabs[1].case_sensitive);
}

#[test]
fn special_chars_follow_edits_and_tailing() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "foo\nfoo\nxfoo".into();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "^foo$".into();
        app.tabs[0].special_chars = true;
        app.apply_search();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
        assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1]);
        assert!(app.tabs[0].search_highlights.lines[0].is_empty());
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![0, 1]);
    }

    let path = std::env::temp_dir().join(format!("rusted-special-tail-{}.txt", std::process::id()));
    std::fs::write(&path, "foo").unwrap();
    let mut app = test_app();
    app.tabs[0].path = Some(path.clone());
    assert!(reload_from_disk(&mut app.tabs[0], &path));
    app.tabs[0].filter_open = true;
    app.tabs[0].filter_text = "$".into();
    app.tabs[0].special_chars = true;
    app.apply_search();
    app.tabs[0].tail = true;
    std::fs::write(&path, "food\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(app.tabs[0].search_highlights.lines, vec![vec![4..4], vec![0..0]]);
    assert_eq!(app.tabs[0].search_highlights.matching_lines, 2);
    app.tabs[0].filter_text = "^$".into();
    app.apply_search();
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![1]);
    std::fs::write(&path, "food\nbar").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert!(app.tabs[0].filter.results.is_empty());
    assert_eq!(app.tabs[0].search_highlights.matching_lines, 0);
    std::fs::write(&path, "food\nbar\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![2]);
    assert_eq!(app.tabs[0].search_highlights.lines, vec![vec![], vec![], vec![0..0]]);
    assert_eq!(app.tabs[0].search_highlights.matching_lines, 1);
    std::fs::remove_file(path).unwrap();

    let mut empty = test_app();
    empty.tabs[0].text = String::new().into();
    empty.tabs[0].filter_open = true;
    empty.tabs[0].filter_text = "^$".into();
    empty.tabs[0].special_chars = true;
    empty.apply_search();
    assert_eq!(empty.tabs[0].filter.results.iter().map(|r| r.0).collect::<Vec<_>>(), vec![0]);
    assert_eq!(empty.tabs[0].search_highlights.lines, vec![vec![0..0]]);
}

fn status_frame(ctx: &egui::Context, app: &mut App) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::Panel::bottom("status_test").show(ui, |ui| { app.status_ui(ui); });
        egui::CentralPanel::default().show(ui, |ui| app.editor_ui(ui));
    });
    output.textures_delta.clear();
    output
}

#[test]
fn status_shows_matching_line_count_for_current_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "hit hit\nmiss\nHIT".into();
    let has_count = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("Matching lines:")
    ));
    assert!(!has_count(&status_frame(&ctx, &mut app)));
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 2");
    app.tabs[0].filter_text = "not yet searched".into();
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 2");
    app.apply_search();
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 0");
    app.tabs[0].filter_text = "^".into();
    app.tabs[0].special_chars = true;
    app.apply_search();
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 3");
    app.new_tab(None, "other".into(), false, 0);
    assert!(!has_count(&status_frame(&ctx, &mut app)));
    app.select_tab(0);
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 3");
    app.tabs[0].filter_text.clear();
    app.apply_search();
    assert!(!has_count(&status_frame(&ctx, &mut app)));
}

#[test]
fn status_matching_lines_follow_edits_and_undo_with_filter_closed() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "hit\nmiss".into();
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![egui::Event::Text("x".into())], false);
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 1");
    frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![egui::Event::Text("miss".into())], false);
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 0");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    find_label(&status_frame(&ctx, &mut app), "Matching lines: 1");
}

#[test]
fn save_errors_follow_their_tab_and_global_errors_remain_visible() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].path = Some(std::env::temp_dir());
    app.save();
    app.wait_for_file_io();
    let error = app.tabs[0].message.clone().unwrap();
    app.message = Some("Application error".into());
    let output = status_frame(&ctx, &mut app);
    find_label(&output, &error);
    find_label(&output, "Application error");
    app.new_tab(None, "second".into(), false, 0);
    let output = status_frame(&ctx, &mut app);
    find_label(&output, "Application error");
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == error
    )));
    app.select_tab(0);
    find_label(&status_frame(&ctx, &mut app), &error);
}

#[test]
fn virtual_status_tracks_logical_caret_position() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "é\t😀a\nsecond\nlast".into();
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: -    Col: -");
        frame(&ctx, &mut app, vec![], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 1    Col: 1");
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 1    Col: 3");
        frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 1    Col: 4");
        frame(&ctx, &mut app, vec![egui::Event::Text("Ω".into())], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 1    Col: 4");
        frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 1    Col: 4");
        frame(&ctx, &mut app, vec![key_event(Key::End, Modifiers::COMMAND)], false);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 3    Col: 5");
        let revision = app.tabs[0].text.revision();
        app.tabs[0].preview.selection.move_to_line(revision, 1);
        find_label(&status_frame(&ctx, &mut app), "Lines: 3    Ln: 2    Col: 1");
        app.tabs[0].text = "replacement".into();
        find_label(&status_frame(&ctx, &mut app), "Lines: 1    Ln: -    Col: -");
    }
}

#[test]
fn virtual_status_tracks_primary_rectangular_caret_and_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "abcdef\nabcdef".into();
    let output = frame(&ctx, &mut app, vec![], false);
    let rows = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(row) if row.galley.job.text == "abcdef" => Some(row),
        _ => None,
    }).collect::<Vec<_>>();
    let point = |line: usize, glyph: usize| {
        let row = &rows[line].galley.rows[0];
        rows[line].pos + egui::vec2(row.glyphs[glyph].pos.x, row.rect().center().y)
    };
    select_virtual_rectangle(&ctx, &mut app, point(1, 4), point(0, 1));
    find_label(&status_frame(&ctx, &mut app), "Lines: 2    Ln: 1    Col: 2");
    frame(&ctx, &mut app, vec![egui::Event::Text("Z".into())], false);
    find_label(&status_frame(&ctx, &mut app), "Lines: 2    Ln: 1    Col: 3");
    app.new_tab(None, "other".into(), false, 0);
    find_label(&status_frame(&ctx, &mut app), "Lines: 1    Ln: -    Col: -");
    frame(&ctx, &mut app, vec![], false);
    find_label(&status_frame(&ctx, &mut app), "Lines: 1    Ln: 1    Col: 1");
    app.active = 0;
    frame(&ctx, &mut app, vec![], false);
    find_label(&status_frame(&ctx, &mut app), "Lines: 2    Ln: 1    Col: 3");
}

#[test]
fn virtual_status_counts_full_long_unicode_line() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "é".repeat(12_000).into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::A, Modifiers::COMMAND)], false);
    find_label(&status_frame(&ctx, &mut app), "Lines: 1    Ln: 1    Col: 12001");
}

#[test]
fn virtual_status_uses_logical_columns_and_keeps_caret_when_scrolling() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = format!("{}\n{}", "a".repeat(200), "other\n".repeat(999)).into();
        frame(&ctx, &mut app, vec![], false);
        for _ in 0..120 {
            frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::NONE)], false);
        }
        find_label(&status_frame(&ctx, &mut app), "Lines: 1,001    Ln: 1    Col: 121");
        frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -1800.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
        for _ in 0..5 { frame(&ctx, &mut app, vec![], false); }
        let first = app.tabs[0].preview.anchor + 1;
        assert!(first > 1, "wrap={wrap}");
        find_label(&status_frame(&ctx, &mut app), "Lines: 1,001    Ln: 1    Col: 121");
    }
}

#[test]
fn viewport_gutter_tracks_mouse_wheel_scroll() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
    goto_frame(&ctx, &mut app, vec![]);
    goto_frame(&ctx, &mut app, vec![]);
    let before = app.tabs[0].preview.anchor;
    goto_frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::Start,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -180.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ]);
    let output = goto_frame(&ctx, &mut app, vec![]);
    let first = app.tabs[0].preview.anchor;
    assert!(first > before);
    let y = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.y),
        _ => None,
    }).unwrap();
    assert!((y(&format!("row {first:04}")) - y(&(first + 1).to_string())).abs() < 1.0);
}

#[test]
fn highlight_color_selector_changes_current_matches() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].filter_text = "abc".into();
    app.apply_search();
    let output = filter_frame(&ctx, &mut app, vec![]);
    let pos = find_label(&output, "Green");
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == HighlightColor::DarkGreen.color() && r.rect.contains(pos))));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    let output = filter_frame(&ctx, &mut app, vec![]);
    for color in HighlightColor::ALL {
        find_label(&output, color.name());
    }
    let pos = find_label(&output, "Blue");
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    assert_eq!(app.tabs[0].highlight_color, HighlightColor::DarkBlue);
    assert_eq!(app.tabs[0].search_highlights.lines.len(), 4);
    let output = filter_frame(&ctx, &mut app, vec![]);
    let pos = find_label(&output, "Blue");
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == HighlightColor::DarkBlue.color() && r.rect.contains(pos))));
    filter_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    filter_frame(&ctx, &mut app, vec![button(pos, false)]);
    let mut output = filter_frame(&ctx, &mut app, vec![]);
    for _ in 0..30 {
        output = filter_frame(&ctx, &mut app, vec![]);
    }
    for color in HighlightColor::ALL {
        let texts: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == color.name() => Some(t.pos + t.galley.rect.center().to_vec2()),
            _ => None,
        }).collect();
        assert_eq!(texts.len(), if color == HighlightColor::DarkBlue { 2 } else { 1 });
        for pos in texts {
            let fills: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.contains(pos) && r.fill != Color32::TRANSPARENT => Some(r.fill),
                _ => None,
            }).collect();
            assert_eq!(fills.last(), Some(&color.color()), "{}: {fills:?}", color.name());
        }
    }
}

#[test]
fn tail_poll_highlights_appended_matches() {
    let path = std::env::temp_dir().join(format!(
        "rusted-highlight-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "hit\n").unwrap();
    let mut app = test_app();
    app.tabs[0].path = Some(path.clone());
    assert!(reload_from_disk(&mut app.tabs[0], &path));
    app.tabs[0].filter_open = true;
    app.tabs[0].filter_text = "hit".into();
    app.apply_search();
    app.tabs[0].tail = true;
    std::fs::write(&path, "hit\nmiss\nHIT\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].search_highlights.lines.iter().map(|r| r.len()).collect::<Vec<_>>(), vec![1, 0, 1, 0]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tail_keeps_latest_line_visible_after_repeated_appends() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-tail-follow-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    for wrap in [false, true] {
        std::fs::write(&path, (0..100).map(|i| format!("row {i:04}\n")).collect::<String>()).unwrap();
        let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs.clear();
        app.open_startup_file(path.clone(), true);
        app.wait_for_file_io();
        app.tabs[0].word_wrap = wrap;
        let mut time = 0.0;
        let mut draw = |app: &mut App, latest: &str, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.editor_ui(ui));
            let latest_rect = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == latest => {
                    Some((text.pos.y, text.pos.y + text.galley.rect.bottom(), shape.clip_rect))
                }
                _ => None,
            });
            output.textures_delta.clear();
            latest_rect
        };
        for _ in 0..30 { draw(&mut app, "row 0099", vec![]); }
        for n in 0..3 {
            let latest = format!("tail {n}");
            if n == 2 {
                for i in 0..100 { writeln!(writer, "extra {i}").unwrap(); }
            }
            writeln!(writer, "{latest}").unwrap();
            app.update_filter(true);
            app.wait_for_file_io();
            let mut first_bottom = None;
            for step in 0..30 {
                let rect = draw(&mut app, &latest, vec![]);
                if step >= 2 {
                    let (top, bottom, clip) = rect.unwrap_or_else(|| panic!(
                        "latest line must be rendered: wrap={wrap} append={n} frame={step} first={}",
                        (app.tabs[app.active].preview.anchor + 1),
                    ));
                    assert!(top >= clip.top() - 1.0 && bottom <= clip.bottom() + 1.0,
                        "wrap={wrap} append={n} frame={step}: {top}..{bottom} clip={clip:?}");
                    assert!(clip.bottom() - bottom <= 25.0,
                        "wrap={wrap} append={n} frame={step}: last line is not at the bottom");
                    let initial = *first_bottom.get_or_insert(bottom);
                    assert!((bottom - initial).abs() <= 2.0,
                        "wrap={wrap} append={n} frame={step}: bottom drifted {initial} -> {bottom}");
                }
            }
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tail_stops_when_main_editor_is_scrolled() {
    for wrap in [false, true] {
        for input in ["wheel", "scrollbar", "page", "arrow", "document", "document-arrow"] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = (0..1000).map(|i| format!("row {i:04}\n")).collect::<String>().into();
            app.tabs[0].tail = true;
            app.tabs[0].scroll_to_end = true;
            app.new_tab(None, "other".into(), false, 0);
            app.tabs[1].tail = true;
            app.active = 0;
            frame(&ctx, &mut app, vec![], false);
            frame(&ctx, &mut app, vec![], false);
            assert!(app.tabs[0].tail);
            match input {
                "wheel" => {
                    frame(&ctx, &mut app, vec![
                        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 180.0),
                            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                            modifiers: Modifiers::NONE,
                        },
                    ], false);
                }
                "scrollbar" => {
                    let pos = egui::pos2(795.0, 450.0);
                    frame(&ctx, &mut app, vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE,
                        },
                    ], false);
                }
                "page" => {
                    frame(&ctx, &mut app, vec![key_event(Key::PageUp, Modifiers::NONE)], false);
                }
                "arrow" => {
                    frame(&ctx, &mut app, vec![key_event(Key::ArrowUp, Modifiers::NONE)], false);
                }
                "document" => {
                    frame(&ctx, &mut app, vec![key_event(Key::Home, Modifiers::COMMAND)], false);
                }
                "document-arrow" => {
                    frame(&ctx, &mut app, vec![key_event(Key::ArrowUp, Modifiers::COMMAND)], false);
                }
                _ => unreachable!(),
            }
            assert!(!app.tabs[0].tail, "wrap={wrap} input={input}");
            assert!(app.tabs[1].tail, "scrolling must not stop another tab");
    }
}
}

#[test]
fn tail_stops_when_horizontal_scrollbar_is_used() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = format!("{}\n", "wide text ".repeat(200)).into();
    app.tabs[0].tail = true;
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![], false);
    let pos = egui::pos2(300.0, 595.0);
    frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE,
        },
    ], false);
    assert!(!app.tabs[0].tail);
}

#[test]
fn tail_stays_enabled_when_editor_is_clicked_or_ignores_non_scroll_wheel_events() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].tail = true;
        frame(&ctx, &mut app, vec![], false);
        let pos = egui::pos2(200.0, 100.0);
        frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE,
            },
        ], false);
        assert!(app.tabs[0].tail, "click must not stop tailing");
        frame(&ctx, &mut app, vec![egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE,
        }], false);
        frame(&ctx, &mut app, vec![
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
                phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
        assert!(app.tabs[0].tail, "zero-delta wheel must not stop tailing");
        frame(&ctx, &mut app, vec![
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 100.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::COMMAND,
            },
        ], false);
        assert!(app.tabs[0].tail, "zoom must not stop tailing");
        frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(egui::pos2(900.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 100.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ], false);
        assert!(app.tabs[0].tail, "scrolling outside the editor must not stop tailing");
}
}

#[test]
fn scrolling_stops_tail_polls_until_tail_is_reenabled() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!(
        "rusted-stop-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "original\n").unwrap();
    let mut writer = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.open_startup_file(path.clone(), true);
    app.wait_for_file_io();
    frame(&ctx, &mut app, vec![], false);
    writer.write_all(b"first\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert!(app.tabs[0].scroll_to_end);
    frame(&ctx, &mut app, vec![
        egui::Event::PointerMoved(egui::pos2(200.0, 200.0)),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 100.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        },
    ], false);
    assert!(!app.tabs[0].tail && !app.tabs[0].scroll_to_end);
    writer.write_all(b"second\n").unwrap();
    app.update_filter(true);
    app.wait_for_file_io();
    assert_eq!(app.tabs[0].text, "original\nfirst\n");
    app.toggle_tail();
    app.wait_for_file_io();
    assert!(app.tabs[0].tail);
    assert_eq!(app.tabs[0].text, "original\nfirst\nsecond\n");
    drop(writer);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tail_scrolls_to_bottom_left_when_enabled_and_when_file_grows() {
    let path = std::env::temp_dir().join(format!(
        "rusted-tail-scroll-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let long = "abcdefghij".repeat(80);
    let initial = (0..100).map(|i| format!("line {i} {long}\n")).collect::<String>();
    std::fs::write(&path, &initial).unwrap();
    for font_size in [14.0, 30.0] {
        for horizontal in [0.0, 120.0] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
            let mut app = test_app();
            app.font_size = font_size;
            app.tabs[0].path = Some(path.clone());
            assert!(reload_from_disk(&mut app.tabs[0], &path));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    egui::ScrollArea::both().id_salt(("virtual_scroll", app.tabs[0].id))
                        .horizontal_scroll_offset(horizontal).show(ui, |ui| ui.set_min_size(egui::vec2(8000.0, 3000.0)));
                });
            });
            output.textures_delta.clear();
            let run = |app: &mut App| {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                    ..Default::default()
                };
                let mut area = egui::Rect::NOTHING;
                let mut output = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        area = ui.clip_rect();
                        app.editor_ui(ui);
                    });
                });
                let text_x = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text.starts_with("line ")
                        || t.galley.job.text.starts_with("last ") => Some(t.pos.x),
                    _ => None,
                });
                let final_line = (app.tabs[0].text.bytes().filter(|&b| b == b'\n').count() + 1).to_string();
                let gutter = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == final_line => Some(t.pos.y),
                    _ => None,
                });
                output.textures_delta.clear();
                (text_x.expect("visible text exists"), area, gutter)
            };
            let (before_x, _, before_gutter) = run(&mut app);
            app.toggle_tail();
            app.wait_for_file_io();
            assert!(app.tabs[0].tail);
            run(&mut app);
            let (after_x, area, gutter) = run(&mut app);
            if horizontal == 0.0 {
                assert!((after_x - before_x).abs() < 0.1, "{before_x} -> {after_x}");
            } else {
                assert!(after_x > before_x + 100.0, "{before_x} -> {after_x}");
            }
            assert!(before_gutter.is_none());
            assert!(gutter.is_some_and(|y| y >= area.bottom() - font_size * 3.0 && y <= area.bottom()), "{area:?} {gutter:?}");
            let appended = format!("{initial}last {long}\n");
            std::fs::write(&path, &appended).unwrap();
            app.update_filter(true);
            app.wait_for_file_io();
            assert!(app.tabs[0].scroll_to_end);
            run(&mut app);
            let (tail_x, area, gutter) = run(&mut app);
            assert!((tail_x - after_x).abs() < 0.1);
            assert!(gutter.is_some_and(|y| y >= area.bottom() - font_size * 3.0 && y <= area.bottom()), "{area:?} {gutter:?}");
            std::fs::write(&path, &initial).unwrap();
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tail_editor_stays_read_only_when_clicked_and_typed() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].tail = true;
    let output = frame(&ctx, &mut app, vec![], false);
    let text = output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text == "abcdefghij" => Some(t),
        _ => None,
    }).unwrap();
    let pos = text.pos + text.galley.rows[0].rect().center().to_vec2();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), button(true)], false);
    frame(&ctx, &mut app, vec![button(false), egui::Event::Text("x".into()), egui::Event::Paste("y".into())], false);
    assert!(app.tabs[0].tail);
    assert_eq!(app.tabs[0].text, "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
}

fn toolbar_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.menu_bar(ui);
        app.view_toolbar(ui);
        ui.separator();
        app.editor_ui(ui);
        app.about_ui(ui.ctx());
    });
    output.textures_delta.clear();
    output
}

fn find_label(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => {
            Some(text.pos + text.galley.rect.center().to_vec2())
        }
        _ => None,
    }).unwrap_or_else(|| panic!("missing {label}: {:?}", output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
        _ => None,
    }).collect::<Vec<_>>()))
}

#[test]
fn about_dialog_reopens_at_the_top() {
    for close_with_escape in [true, false] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.about_open = true;
        for _ in 0..3 {
            browser_frame(&ctx, &mut app, vec![]);
        }
        let title_y = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "RustEd" => Some(text.pos.y - shape.clip_rect.top()),
            _ => None,
        });
        let initial = browser_frame(&ctx, &mut app, vec![]);
        let top = title_y(&initial).expect("About content title should be rendered");
        let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique("about_dialog"))).unwrap();
        browser_frame(&ctx, &mut app, vec![
            egui::Event::PointerMoved(rect.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
                phase: egui::TouchPhase::Start, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -180.0),
                phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ]);
        let mut scrolled = browser_frame(&ctx, &mut app, vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::Vec2::ZERO,
            phase: egui::TouchPhase::End, source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..4 {
            scrolled = browser_frame(&ctx, &mut app, vec![]);
        }
        assert!(title_y(&scrolled).is_none_or(|y| y < top - 50.0), "dialog should scroll while open");
        if close_with_escape {
            browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
        } else {
            browser_click(&ctx, &mut app, find_label(&scrolled, "×"));
        }
        assert!(!app.about_open);
        app.about_open = true;
        for _ in 0..6 {
            browser_frame(&ctx, &mut app, vec![]);
        }
        let reopened = browser_frame(&ctx, &mut app, vec![]);
        let reopened_top = title_y(&reopened).expect("About content title should be visible again");
        assert!((reopened_top - top).abs() < 1.0, "dialog should reopen at the top: {top}, {reopened_top}, escape={close_with_escape}");
    }
}

#[test]
fn about_dialog_stays_centered_when_window_resizes() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.about_open = true;
    for size in [egui::vec2(800.0, 600.0), egui::vec2(1000.0, 700.0), egui::vec2(400.0, 600.0)] {
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.about_ui(ui.ctx()));
            output.textures_delta.clear();
        }
        let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique("about_dialog"))).unwrap();
        assert!(rect.center().distance(egui::pos2(size.x / 2.0, size.y / 2.0)) < 1.0, "{rect:?}");
        assert!(rect.width() <= size.x - 20.0, "{rect:?}");
    }
}

#[test]
fn about_dialog_uses_bold_headings_bright_text_and_warning_icon() {
    for light in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_visuals(theme_visuals(light));
        let mut app = test_app();
        app.about_open = true;
        let mut output = egui::FullOutput::default();
        for frame in 0..4 {
            output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 2000.0))),
                time: Some(frame as f64),
                ..Default::default()
            }, |ui| app.about_ui(ui.ctx()));
            output.textures_delta.clear();
        }
        let area = ctx.memory(|memory| memory.area_rect(egui::Id::unique("about_dialog"))).unwrap();
        assert!((480.0..=505.0).contains(&area.width()), "{area:?}");
        for label in ["About", "RustEd", "Command-line usage", "Shortcuts", "Unsaved edits", "Total Commander integration"] {
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                _ => None,
            }).unwrap_or_else(|| panic!("missing heading {label}: {:?}", output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((text.galley.job.text.clone(), text.pos)),
                _ => None,
            }).collect::<Vec<_>>()));
            assert_eq!(text.galley.job.sections[0].format.font_id.family, egui::FontFamily::Name("Ubuntu Bold".into()));
        }
        if !light {
            for label in [
                "About", "RustEd", "Command-line usage", "Shortcuts", "Unsaved edits",
                "Total Commander integration", "file: Optional file to open", "Ctrl+S",
            ] {
                let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                }).unwrap();
                let color = text.override_text_color.unwrap_or_else(|| {
                    let color = text.galley.job.sections[0].format.color;
                    if color == Color32::PLACEHOLDER { text.fallback_color } else { color }
                });
                assert_eq!(color, Color32::WHITE, "{label}");
            }
        }
        let icon = app.warning_icon.as_ref().unwrap().as_ref().unwrap();
        let rect = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.brush.as_ref().is_some_and(|brush| brush.fill_texture_id == icon.id()) => Some(rect.rect),
            egui::Shape::Mesh(mesh) if mesh.texture_id == icon.id() => Some(mesh.calc_bounds()),
            _ => None,
        }).expect("warning icon must be drawn");
        let message = find_label(&output, "RustEd is designed for power users.  When closing a file or quitting the program, by default, all unsaved local edits are automatically discarded, you will not be prompted to 'Save changes'.  Use Ctrl+S to save your changes whenever needed or enable prompting in the Program menu.");
        assert!(rect.right() < message.x);
        assert!((rect.width() / rect.height() - icon.size_vec2().x / icon.size_vec2().y).abs() < 0.01);
    }
}

#[test]
fn about_dialog_links_request_the_correct_urls() {
    for (label, url) in [
        ("https://github.com/peterhorsley/rusted", "https://github.com/peterhorsley/rusted"),
        ("Total Commander", "https://www.ghisler.com/"),
    ] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.about_open = true;
        let mut frame = |events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 2000.0))),
                events,
                ..Default::default()
            }, |ui| app.about_ui(ui.ctx()));
            output.textures_delta.clear();
            output
        };
        let mut output = egui::FullOutput::default();
        for _ in 0..4 {
            output = frame(vec![]);
        }
        let pos = find_label(&output, label);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        let output = frame(vec![button(false)]);
        assert!(output.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::OpenUrl(open) if open.url == url
        )), "{label}: {:?}", output.platform_output.commands);
    }
}

#[test]
fn about_dialog_blocks_background_and_closes_with_escape_or_button() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let output = browser_frame(&ctx, &mut app, vec![]);
    let find = find_label(&output, "Find");
    let original = app.tabs[0].text.clone();
    app.about_open = true;
    for _ in 0..3 {
        browser_frame(&ctx, &mut app, vec![]);
    }
    browser_click(&ctx, &mut app, find);
    let input = egui::RawInput {
        events: vec![key_event(Key::N, Modifiers::COMMAND), egui::Event::Text("unexpected".into())],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert!(app.about_open);
    assert!(!app.tabs[0].filter_open);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, original);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(!app.about_open);
    app.about_open = true;
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "×"));
    assert!(!app.about_open);
}

#[test]
fn about_dialog_preserves_browser_on_enter_and_escape() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser::new(BrowserMode::Open, std::env::temp_dir(), String::new()));
    browser_frame(&ctx, &mut app, vec![]);
    app.about_open = true;
    for _ in 0..3 {
        browser_frame(&ctx, &mut app, vec![]);
    }
    let directory = app.browser.as_ref().unwrap().dir.clone();
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.browser.as_ref().unwrap().dir, directory);
    assert!(app.about_open);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(!app.about_open);
    assert!(app.browser.is_some());
}

fn goto_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    app.wait_for_file_io();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.goto_shortcut(ui.ctx());
        egui::Panel::top("test_menu").show(ui, |ui| app.menu_bar(ui));
        egui::Panel::bottom("test_status").show(ui, |ui| { ui.label("Status"); });
        if app.tabs[app.active].goto_open && app.browser.is_none() {
            egui::Panel::bottom(("goto", app.tabs[app.active].id)).show(ui, |ui| app.goto_ui(ui));
        }
        if app.tabs[app.active].filter_open && app.browser.is_none() {
            egui::Panel::bottom("test_goto_filter").exact_size(150.0).show(ui, |ui| app.filter_ui(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if app.browser.is_some() { app.browser_ui(ui); } else { app.editor_ui(ui); }
        });
    });
    app.wait_for_file_io();
    output.textures_delta.clear();
    output
}

fn goto_click(ctx: &egui::Context, app: &mut App, pos: egui::Pos2) -> egui::FullOutput {
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    goto_frame(ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
    goto_frame(ctx, app, vec![button(false)]);
    goto_frame(ctx, app, vec![])
}

fn menu_key(ctx: &egui::Context, app: &mut App, key: Key, modifiers: Modifiers) -> egui::FullOutput {
    goto_frame(ctx, app, vec![key_event(key, modifiers)])
}

fn assert_menu_underline(output: &egui::FullOutput, label: &str, character: char) {
    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
        _ => None,
    }).unwrap_or_else(|| panic!("missing menu label {label:?}"));
    assert!(text.galley.job.sections.iter().any(|section| {
        section.format.underline.width > 0.0
            && label[section.byte_range.start.0..section.byte_range.end.0].eq_ignore_ascii_case(&character.to_string())
    }), "missing {character:?} underline in {label:?}");
}

#[test]
fn keyboard_menu_mnemonics_open_and_activate_without_editing_text() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let original = app.tabs[0].text.clone();
    goto_frame(&ctx, &mut app, vec![]);
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let output = goto_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(alt)]);
    for (label, character) in [("File", 'F'), ("Edit", 'E'), ("Program", 'P')] {
        assert_menu_underline(&output, label, character);
    }
    goto_frame(&ctx, &mut app, vec![key_event(Key::F, alt), egui::Event::Text("f".into())]);
    let output = goto_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
    for (label, character) in     [("New", 'N'), ("Open Recent", 'R'), ("Save As", 'A'), ("Reload", 'E')] {
        assert_menu_underline(&output, label, character);
    }
    goto_frame(&ctx, &mut app, vec![key_event(Key::N, Modifiers::NONE), egui::Event::Text("n".into())]);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[0].text, original);
    assert_eq!(app.tabs[1].text.as_str(), "");
        menu_key(&ctx, &mut app, Key::E, alt);
        let output = goto_frame(&ctx, &mut app, vec![]);
        for (label, character) in [("Find / Replace", 'F'), ("Go to line", 'G'), ("Delete line", 'D')] {
            assert_menu_underline(&output, label, character);
        }
}

#[test]
fn keyboard_alt_key_shows_main_menu_underlines_until_released() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    let output = goto_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(alt),
        key_event(Key::AltLeft, alt),
    ]);
    for (label, character) in [("File", 'F'), ("Edit", 'E'), ("Program", 'P')] {
        assert_menu_underline(&output, label, character);
    }
    let output = goto_frame(&ctx, &mut app, vec![key_event(Key::F, alt)]);
    for (label, character) in [("File", 'F'), ("Edit", 'E'), ("Program", 'P')] {
        assert_menu_underline(&output, label, character);
    }
}

#[test]
fn keyboard_alt_key_tap_enables_menu_navigation() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    goto_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(alt), key_event(Key::AltLeft, alt)]);
    goto_frame(&ctx, &mut app, vec![
        egui::Event::Key { key: Key::AltLeft, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE },
        egui::Event::ModifiersChanged(Modifiers::NONE),
    ]);
    menu_key(&ctx, &mut app, Key::F, Modifiers::NONE);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::N, Modifiers::NONE);
    assert_eq!(app.tabs.len(), 2);
}

#[test]
fn keyboard_menu_handles_fast_mnemonic_sequence() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    goto_frame(&ctx, &mut app, vec![
        key_event(Key::F, alt),
        egui::Event::ModifiersChanged(Modifiers::NONE),
        key_event(Key::N, Modifiers::NONE),
        egui::Event::Text("n".into()),
    ]);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[1].text.as_str(), "");
}

#[test]
fn keyboard_menu_arrows_enter_escape_and_disabled_items() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    goto_frame(&ctx, &mut app, vec![egui::Event::ModifiersChanged(alt), egui::Event::ModifiersChanged(Modifiers::NONE)]);
    menu_key(&ctx, &mut app, Key::F, Modifiers::NONE);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert!(app.browser.is_some(), "Down then Enter should select Open");

    menu_key(&ctx, &mut app, Key::E, alt);
    let original = app.tabs[0].text.clone();
    menu_key(&ctx, &mut app, Key::D, Modifiers::NONE);
    assert_eq!(app.tabs[0].text, original, "disabled Delete line must not run");
    let output = goto_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Delete line");
    menu_key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    let output = goto_frame(&ctx, &mut app, vec![]);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Delete line"
    )));
}

#[test]
fn keyboard_menu_up_wraps_and_alt_bar_navigates_between_menus() {
    let path = std::env::temp_dir().join(format!("rusted-menu-wrap-{}.txt", std::process::id()));
    std::fs::write(&path, "on disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    app.open_path(path.clone());
    app.wait_for_file_io();
    app.tabs[app.active].text = "modified".into();
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::F, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::ArrowUp, Modifiers::NONE);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.tabs[app.active].text.as_str(), "on disk", "Up from New should wrap to Reload");
    std::fs::remove_file(path).unwrap();

    goto_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(alt),
        egui::Event::ModifiersChanged(Modifiers::NONE),
    ]);
    menu_key(&ctx, &mut app, Key::ArrowRight, Modifiers::NONE);
    menu_key(&ctx, &mut app, Key::ArrowDown, Modifiers::NONE);
    let output = goto_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Undo");
}

#[test]
fn keyboard_recent_submenu_opens_selected_file() {
    let path = std::env::temp_dir().join(format!("rusted-menu-recent-{}.txt", std::process::id()));
    std::fs::write(&path, "recent content").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.recent.push(path.clone());
    goto_frame(&ctx, &mut app, vec![]);
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    menu_key(&ctx, &mut app, Key::F, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::R, Modifiers::NONE);
    let output = goto_frame(&ctx, &mut app, vec![]);
    let label = format!("1  {}", path.display());
    assert_menu_underline(&output, &label, '1');
    menu_key(&ctx, &mut app, Key::Num1, Modifiers::NONE);
    assert_eq!(app.tabs[app.active].path.as_deref(), Some(path.as_path()));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn keyboard_enter_opens_recent_without_editing_file() {
    let path = std::env::temp_dir().join(format!("rusted-menu-enter-{}.txt", std::process::id()));
    std::fs::write(&path, "recent content").unwrap();
    for (wrap, already_open) in [(false, false), (false, true), (true, true)] {
        for activation in [Key::Enter, Key::Space] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            if already_open {
                app.open_path(path.clone());
                app.wait_for_file_io();
                app.tabs[app.active].word_wrap = wrap;
            } else {
                app.recent.push(path.clone());
            }
            goto_frame(&ctx, &mut app, vec![]);
            let alt = Modifiers { alt: true, ..Modifiers::NONE };
            menu_key(&ctx, &mut app, Key::F, alt);
            goto_frame(&ctx, &mut app, vec![]);
            menu_key(&ctx, &mut app, Key::R, Modifiers::NONE);
            goto_frame(&ctx, &mut app, vec![]);
            goto_frame(&ctx, &mut app, vec![]);
            let mut events = vec![key_event(activation, Modifiers::NONE)];
            if activation == Key::Space {
                events.push(egui::Event::Text(" ".into()));
            }
            goto_frame(&ctx, &mut app, events);
            goto_frame(&ctx, &mut app, vec![]);
            let tab = &app.tabs[app.active];
            assert_eq!(tab.path.as_deref(), Some(path.as_path()));
            assert_eq!(tab.text.as_str(), "recent content", "wrap={wrap}, already_open={already_open}, activation={activation:?}");
            assert!(!tab.dirty, "opening a recent file must not mark it dirty");
            goto_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
            assert_eq!(app.tabs[app.active].text.as_str(), "xrecent content");
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn keyboard_menu_restores_focus_and_supports_other_mnemonics() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::E, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::G, Modifiers::NONE);
    assert!(app.tabs[0].goto_open);
    goto_frame(&ctx, &mut app, vec![egui::Event::Text("2".into())]);
    assert_eq!(app.tabs[0].goto_text, "2", "Go to line must receive focus");

    app.tabs[0].goto_open = false;
    app.focus_editor = true;
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::F, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::Escape, Modifiers::NONE);
    goto_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
    assert!(app.tabs[0].text.as_str().contains('x'), "Escape must restore editor focus");

    menu_key(&ctx, &mut app, Key::P, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::A, Modifiers::NONE);
    assert!(app.about_open);
}

#[test]
fn keyboard_file_menu_save_as_and_reload() {
    let path = std::env::temp_dir().join(format!("rusted-menu-reload-{}.txt", std::process::id()));
    std::fs::write(&path, "on disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.open_path(path.clone());
    app.wait_for_file_io();
    app.tabs[app.active].text = "modified".into();
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::F, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::E, Modifiers::NONE);
    assert_eq!(app.tabs[app.active].text.as_str(), "on disk");

    menu_key(&ctx, &mut app, Key::F, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::A, alt);
    assert!(matches!(app.browser.as_ref().map(|browser| browser.mode), Some(BrowserMode::SaveAs)));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn alt_drag_and_altgr_do_not_activate_the_menu() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    goto_frame(&ctx, &mut app, vec![]);
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    let pos = egui::pos2(100.0, 100.0);
    goto_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(alt),
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: alt },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: alt },
        egui::Event::ModifiersChanged(Modifiers::NONE),
    ]);
    goto_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
    assert!(app.tabs[0].text.as_str().contains('x'));
    assert_eq!(app.tabs.len(), 1);

    let altgr = Modifiers { alt: true, ctrl: true, command: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![
        egui::Event::ModifiersChanged(altgr),
        key_event(Key::P, altgr),
        egui::Event::Text("å".into()),
        egui::Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert!(app.tabs[0].text.as_str().contains('å'), "AltGr text must reach the editor");
    assert!(!app.tabs[0].filter_open);
}

#[test]
fn replace_matches_handles_case_unicode_empty_and_nonoverlapping_matches() {
    assert_eq!(replace_matches("Foo foo\nfOO\n", "foo", "bar", false, false).as_deref(), Some("bar bar\nbar\n"));
    assert_eq!(replace_matches("Foo foo", "foo", "", true, false).as_deref(), Some("Foo "));
    assert_eq!(replace_matches("aaaa", "aa", "a", true, false).as_deref(), Some("aa"));
    assert_eq!(replace_matches("İ İX", "i\u{307}", "z", false, false).as_deref(), Some("z zX"));
    assert_eq!(replace_matches("İ", "\u{307}", "z", false, false).as_deref(), Some("z"));
    assert_eq!(replace_matches("abc", "", "x", false, false), None);
    assert_eq!(replace_matches("abc", "x", "y", false, false), None);
    assert_eq!(replace_matches("abc", "a", "a", true, false), None);
}

#[test]
fn replace_all_keyboard_activation_keeps_focus_without_inserting_space() {
    for wrap in [false, true] {
        for (key, split_text_event) in [(Key::Space, false), (Key::Space, true), (Key::Enter, false)] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = wrap;
            app.tabs[0].text = "foo foo".into();
            app.tabs[0].filter_open = true;
            app.tabs[0].filter_text = "foo".into();
            app.tabs[0].replace_text = "bar".into();
            let output = goto_frame(&ctx, &mut app, vec![]);
            let replace_field = find_label(&output, "Replace:");
            let button = find_label(&output, "Replace all");
            goto_click(&ctx, &mut app, egui::pos2(replace_field.x + 100.0, replace_field.y));
            let mut button_id = None;
            for _ in 0..10 {
                goto_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
                let focus = ctx.memory(|memory| memory.focused());
                if focus.and_then(|id| ctx.read_response(id))
                    .is_some_and(|response| response.rect.contains(button))
                {
                    button_id = focus;
                    break;
                }
                goto_frame(&ctx, &mut app, vec![egui::Event::Key {
                    key: Key::Tab, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE,
                }]);
            }
            let button_id = button_id.expect("Tab must reach Replace all");
            let mut events = vec![key_event(key, Modifiers::NONE)];
            if key == Key::Space && !split_text_event {
                events.push(egui::Event::Text(" ".into()));
            }
            goto_frame(&ctx, &mut app, events);
            if split_text_event {
                goto_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
            }
            assert_eq!(app.tabs[0].text, "bar bar", "wrap={wrap}, key={key:?}, split={split_text_event}");
            assert!(ctx.memory(|memory| memory.has_focus(button_id)), "Replace all should retain keyboard focus");
            goto_frame(&ctx, &mut app, vec![]);
            goto_click(&ctx, &mut app, egui::pos2(200.0, 100.0));
            goto_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
            assert_eq!(app.tabs[0].text, "foo foo");
            goto_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
            assert_eq!(app.tabs[0].text.len(), "foo foo".len() + 1);
            assert_eq!(app.tabs[0].text.replace(' ', ""), "foofoo");
        }
    }
}

#[test]
fn replace_all_ui_updates_active_tab_results_and_supports_undo_redo() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs.clear();
        app.new_tab(Some(PathBuf::from("test.txt")), "foo FOO\nfoo\nother".into(), false, 0);
        app.tabs[0].word_wrap = wrap;
        app.new_tab(None, "foo other tab".into(), false, 0);
        app.active = 0;
        let output = goto_frame(&ctx, &mut app, vec![]);
        let output = goto_click(&ctx, &mut app, find_label(&output, "Edit"));
        let output = goto_click(&ctx, &mut app, find_label(&output, "Find / Replace"));
        assert!(app.tabs[0].filter_open);
        assert!(find_label(&output, "Replace:").y > find_label(&output, "Find:").y);
        app.tabs[0].filter_text = "foo".into();
        app.tabs[0].replace_text = "bar".into();
        app.apply_search();
        assert_eq!(app.tabs[0].filter.results.len(), 2);
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Replace all"));
        assert_eq!(app.tabs[0].text, "bar bar\nbar\nother");
        assert_eq!(app.tabs[1].text, "foo other tab");
        assert!(app.tabs[0].dirty);
        assert!(app.tabs[0].filter.results.is_empty());
        assert!(app.tabs[0].search_highlights.lines.iter().all(Vec::is_empty));
        goto_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, "foo FOO\nfoo\nother");
        assert!(!app.tabs[0].dirty);
        app.update_filter(false);
        assert_eq!(app.tabs[0].filter.results.len(), 2);
        goto_frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, "bar bar\nbar\nother");
    }
}

#[test]
fn replace_all_respects_tail_noops_case_and_per_tab_input() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].text = "Foo foo".into();
        app.tabs[0].saved_text = app.tabs[0].text.clone();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "foo".into();
        app.tabs[0].replace_text = String::new();
        app.tabs[0].case_sensitive = true;
        app.tabs[0].tail = true;
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Replace all"));
        assert_eq!(app.tabs[0].text, "Foo foo");
        assert!(app.tabs[0].tail);
        app.tabs[0].tail = false;
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Replace all"));
        assert_eq!(app.tabs[0].text, "Foo ");
        goto_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, "Foo foo");
        for (find, replacement) in [("", ""), ("missing", "x"), ("foo", "foo")] {
            app.tabs[0].filter_text = find.into();
            app.tabs[0].replace_text = replacement.into();
            let output = goto_frame(&ctx, &mut app, vec![]);
            goto_click(&ctx, &mut app, find_label(&output, "Replace all"));
            assert_eq!(app.tabs[0].text, "Foo foo");
        }
        app.focus_editor = true;
        goto_frame(&ctx, &mut app, vec![]);
        goto_frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, "Foo ");
        app.tabs[0].replace_text = "per tab".into();
        app.new_tab(None, "foo".into(), false, 0);
        assert_eq!(app.tabs[1].replace_text, "");
        assert_eq!(app.tabs[0].replace_text, "per tab");
    }
}

#[test]
fn virtual_replace_all_preserves_edit_history_and_replaces_hidden_long_line_text() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        let original = format!("é foo\n{}FOO\n", "x".repeat(10_300));
        app.tabs[0].text = original.clone().into();
        app.tabs[0].saved_text = app.tabs[0].text.clone();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "foo".into();
        app.tabs[0].replace_text = "β\nnew".into();
        app.apply_search();
        frame(&ctx, &mut app, vec![], false);
        frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
        let edited = format!("!{original}");
        assert_eq!(app.tabs[0].text, edited);
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Replace all"));
        let replaced = format!("!é β\nnew\n{}β\nnew\n", "x".repeat(10_300));
        assert_eq!(app.tabs[0].text, replaced);
        assert!(app.tabs[0].filter.results.is_empty());
        assert!(app.tabs[0].search_highlights.lines.iter().all(Vec::is_empty));
        goto_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, edited);
        assert_eq!(app.tabs[0].filter.results.len(), 2);
        goto_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, original);
        assert!(!app.tabs[0].dirty);
        goto_frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, edited);
        goto_frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)]);
        assert_eq!(app.tabs[0].text, replaced);
        assert!(app.tabs[0].dirty);
    }
}

#[test]
fn virtual_replace_all_preserves_unicode_cursor_and_restores_selection_on_undo() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "éfoo\nlast".into();
    app.tabs[0].filter_text = "foo".into();
    app.tabs[0].replace_text = "bar".into();
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![key_event(Key::ArrowRight, Modifiers::SHIFT)], false);
    ctx.run_ui(egui::RawInput::default(), |_| app.replace_all()).textures_delta.clear();
    assert_eq!(app.tabs[0].text, "ébar\nlast");
    frame(&ctx, &mut app, vec![], false);
    frame(&ctx, &mut app, vec![egui::Event::Text("!".into())], false);
    assert_eq!(app.tabs[0].text, "é!bar\nlast");
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)], false);
    assert_eq!(app.tabs[0].text, "éfoo\nlast");
    let output = frame(&ctx, &mut app, vec![egui::Event::Copy], false);
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::CopyText(text) if text == "é"
    )));
}

#[test]
fn goto_line_shortcut_validation_cancel_and_tab_state() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let key = egui::Event::Key {
        key: Key::G, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND,
    };
    let output = goto_frame(&ctx, &mut app, vec![key.clone()]);
    assert!(app.tabs[0].goto_open);
    assert!(ctx.memory(|m| m.has_focus(egui::Id::unique(("goto_input", app.tabs[0].id)))));
    assert!(find_label(&output, "Line:").y < find_label(&output, "Status").y);
    for invalid in ["", "0", "5", "1x", "-1", "999999999999999999999999999999999"] {
        app.tabs[0].goto_text = invalid.into();
        let output = goto_frame(&ctx, &mut app, vec![]);
        goto_click(&ctx, &mut app, find_label(&output, "Go"));
        assert!(app.tabs[0].goto_open, "{invalid:?}");
        assert_eq!(app.tabs[0].goto_line, None);
    }
    let output = goto_frame(&ctx, &mut app, vec![]);
    goto_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert!(!app.tabs[0].goto_open);
    goto_frame(&ctx, &mut app, vec![key.clone()]);
    goto_frame(&ctx, &mut app, vec![egui::Event::Text("4".into())]);
    assert_eq!(app.tabs[0].goto_text, "4");
    let output = goto_frame(&ctx, &mut app, vec![]);
    goto_click(&ctx, &mut app, find_label(&output, "Go"));
    assert!(!app.tabs[0].goto_open);
    assert_eq!(app.tabs[0].goto_line, Some(3));
    app.tabs[0].text = "first\n".into();
    goto_frame(&ctx, &mut app, vec![key.clone()]);
    goto_frame(&ctx, &mut app, vec![egui::Event::Text("2".into())]);
    let enter = egui::Event::Key {
        key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
    };
    goto_frame(&ctx, &mut app, vec![enter]);
    assert!(!app.tabs[0].goto_open);
    assert_eq!(app.tabs[0].goto_line, Some(1));
    goto_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.tabs[0].text, "first\n", "Enter in Go to line must not edit the document");
    let tab = &mut app.tabs[0];
    assert_eq!(tab.preview.selection.caret_position(&mut tab.text), Some((2, 1)));
    app.new_tab(None, "other".into(), false, 0);
    assert_eq!(app.tabs[1].goto_line, None);
    app.open_browser();
    goto_frame(&ctx, &mut app, vec![key]);
    assert!(!app.tabs[1].goto_open);
}

#[test]
fn goto_line_menu_scrolls_and_paints_white_with_wrap_and_tail() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
        let mut app = test_app();
        app.tabs[0].text = (1..=100).map(|i| format!("line {i} {}", "abcdefghij".repeat(12)))
            .collect::<Vec<_>>().join("\n").into();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].tail = true;
        app.tabs[0].filter_open = true;
        let output = goto_frame(&ctx, &mut app, vec![]);
        let output = goto_click(&ctx, &mut app, find_label(&output, "Edit"));
        let output = goto_click(&ctx, &mut app, find_label(&output, "Go to line"));
        assert!(app.tabs[0].goto_open);
        assert!(ctx.memory(|m| m.has_focus(egui::Id::unique(("goto_input", app.tabs[0].id)))));
        app.tabs[0].goto_text = "71".into();
        goto_click(&ctx, &mut app, find_label(&output, "Go"));
        let output = goto_frame(&ctx, &mut app, vec![]);
        assert!(app.tabs[0].tail);
        assert_eq!(app.tabs[0].goto_line, Some(70));
        let number = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "71" => Some(t),
            _ => None,
        }).expect("target line number is not visible");
        assert_eq!(number.galley.job.sections[0].format.color, Color32::WHITE);
        assert!(number.pos.y >= 0.0 && number.pos.y < find_label(&output, "Status").y);
        let other = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == "70" => Some(t),
            _ => None,
        });
        if let Some(other) = other {
            assert_eq!(other.galley.job.sections[0].format.color, Color32::from_gray(110));
        }
    }
}

#[test]
fn goto_line_preserves_horizontal_scroll_and_search_highlight() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.scroll_animation = egui::style::ScrollAnimation::none());
    let mut app = test_app();
    app.tabs[0].text = (0..100).map(|i| format!("line {i} {}", "abcdefghij".repeat(80)))
        .collect::<Vec<_>>().join("\n").into();
    app.tabs[0].filter_text = "line".into();
    app.apply_search();
    app.tabs[0].highlight = Some(2);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::Panel::top("test_menu").show(ui, |ui| app.menu_bar(ui));
        egui::Panel::bottom("test_status").show(ui, |ui| { ui.label("Status"); });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both().id_salt(("virtual_scroll", app.tabs[0].id))
                .horizontal_scroll_offset(120.0).show(ui, |ui| ui.set_min_size(egui::vec2(8000.0, 3000.0)));
        });
    });
    output.textures_delta.clear();
    let output = goto_frame(&ctx, &mut app, vec![]);
    let text_x = |output: &egui::FullOutput| output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text.starts_with("line ") => Some(t.pos.x),
        _ => None,
    }).unwrap();
    let before = text_x(&output);
    assert!(before < -20.0);
    app.open_goto();
    app.tabs[0].goto_text = "71".into();
    let output = goto_frame(&ctx, &mut app, vec![]);
    goto_click(&ctx, &mut app, find_label(&output, "Go"));
    let output = goto_frame(&ctx, &mut app, vec![]);
    assert!((text_x(&output) - before).abs() < 0.1);
    assert_eq!(app.tabs[0].highlight, Some(2));
    assert!(app.tabs[0].search_highlights.active);
}

fn tab_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.tab_bar(ui);
        ui.separator();
        app.editor_ui(ui);
        app.finish_pending_unsaved_action(ui.ctx());
    });
    output.textures_delta.clear();
    output
}

#[test]
fn active_toolbar_buttons_and_tabs_have_readable_theme_colors() {
    let luminance = |color: Color32| {
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    };
    for light in [false, true] {
        let ctx = egui::Context::default();
        let visuals = theme_visuals(light);
        let default_selection = visuals.selection.bg_fill;
        ctx.set_visuals(visuals);
        let mut app = test_app();
        app.light_theme = light;
        app.tabs[0].word_wrap = true;
        app.new_tab(None, "second".into(), false, 0);
        app.active = 0;
        let mut render = |events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            }, |ui| {
                app.tab_bar(ui);
                app.view_toolbar(ui);
            });
            output.textures_delta.clear();
            output
        };
        let mut output = render(vec![]);
        for hover in [false, true] {
            if hover {
                let pos = find_label(&output, "Word wrap");
                output = render(vec![egui::Event::PointerMoved(pos)]);
            }
            for label in ["Untitled", "Word wrap"] {
                let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                }).unwrap();
                let center = text.pos + text.galley.rect.center().to_vec2();
                let background = output.shapes.iter().rev().find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.rect.contains(center) && rect.fill != Color32::TRANSPARENT => Some(rect.fill),
                    _ => None,
                }).expect("active button background");
                let color = text.override_text_color.unwrap_or_else(|| {
                    let color = text.galley.job.sections[0].format.color;
                    if color == Color32::PLACEHOLDER { text.fallback_color } else { color }
                });
                let (low, high) = (luminance(background).min(luminance(color)), luminance(background).max(luminance(color)));
                assert!((high + 0.05) / (low + 0.05) >= 6.0, "light={light}, hover={hover}, {label}: {color:?} on {background:?}");
                assert_eq!(luminance(background) > luminance(default_selection), light);
            }
        }
        assert_eq!(ctx.style_of(ctx.theme()).visuals.selection.bg_fill, default_selection);
    }
}

#[test]
fn file_tooltip_byte_count_uses_thousands_separators() {
    for (bytes, expected) in [
        (0, "0"),
        (999, "999"),
        (1_000, "1,000"),
        (1_000_005, "1,000,005"),
        (u64::MAX, "18,446,744,073,709,551,615"),
    ] {
        assert_eq!(crate::toolbar::format_byte_count(bytes), expected);
    }
}

#[test]
fn file_tab_tooltip_shows_disk_metadata_and_reports_missing_files() {
    let path = std::env::temp_dir().join(format!(
        "rusted-tooltip-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "café").unwrap();
    let modified = chrono::DateTime::<chrono::Local>::from(std::fs::metadata(&path).unwrap().modified().unwrap())
        .format("%Y-%m-%d %H:%M:%S %:z").to_string();
    let mut app = test_app();
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].dirty = true;
    app.tabs[0].text = "unsaved document contents".into();

    let hover = |ctx: &egui::Context, app: &mut App| {
        ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
        let output = tab_frame(ctx, app, vec![]);
        let pos = find_label(&output, &app.tabs[0].tab_title());
        tab_frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
        tab_frame(ctx, app, vec![])
    };
    let wait_for = |ctx: &egui::Context, app: &mut App, text: &str| {
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let output = tab_frame(ctx, app, vec![]);
            if output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(galley) if galley.galley.job.text.contains(text)
            )) {
                break output;
            }
            assert!(Instant::now() < deadline, "tooltip did not show {text}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let ctx = egui::Context::default();
    hover(&ctx, &mut app);
    let output = wait_for(&ctx, &mut app, "Size: 5 bytes");
    find_label(&output, &format!("{} (unsaved)", path.display()));
    find_label(&output, &format!("Last modified: {modified}\nSize: 5 bytes"));

    std::fs::write(&path, vec![b'x'; 1_234_567]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1050));
    for _ in 0..3 {
        let output = tab_frame(&ctx, &mut app, vec![]);
        find_label(&output, &format!("Last modified: {modified}\nSize: 5 bytes"));
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Loading file metadata..."
        )));
    }
    tab_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(egui::pos2(780.0, 580.0))]);
    tab_frame(&ctx, &mut app, vec![]);
    hover(&ctx, &mut app);
    let output = wait_for(&ctx, &mut app, "Size: 1,234,567 bytes");
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.contains("\nSize: 1,234,567 bytes")
    )));
    std::fs::remove_file(&path).unwrap();
    tab_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(egui::pos2(780.0, 580.0))]);
    tab_frame(&ctx, &mut app, vec![]);
    hover(&ctx, &mut app);
    let output = wait_for(&ctx, &mut app, "File metadata unavailable:");
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("File metadata unavailable:")
    )));
    std::thread::sleep(std::time::Duration::from_millis(1050));
    for _ in 0..3 {
        let output = tab_frame(&ctx, &mut app, vec![]);
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text.starts_with("File metadata unavailable:")
        )));
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Loading file metadata..."
        )));
    }
}

#[test]
fn tail_indicator_uses_darker_green_in_light_theme() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].tail = true;
    let colors = |app: &mut App| {
        let input = egui::RawInput { time: Some(0.0), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| app.tab_bar(ui));
        output.textures_delta.clear();
        output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle) if circle.fill != Color32::TRANSPARENT => Some(circle.fill),
            _ => None,
        }).collect::<Vec<_>>()
    };
    let dark = colors(&mut app);
    app.light_theme = true;
    ctx.set_visuals(theme_visuals(true));
    let light = colors(&mut app);
    assert_eq!(dark.len(), 1);
    assert_eq!(light.len(), 1);
    assert_eq!(dark[0], Color32::from_rgb(90, 200, 120));
    assert!(light[0].g() > light[0].r() && light[0].g() > light[0].b());
    assert!(light[0].r() < dark[0].r() && light[0].g() < dark[0].g() && light[0].b() < dark[0].b());
    app.tabs[0].tail_error = Some("network unavailable".into());
    assert_eq!(colors(&mut app), vec![Color32::LIGHT_RED]);
    app.light_theme = false;
    ctx.set_visuals(theme_visuals(false));
    assert_eq!(colors(&mut app), vec![Color32::LIGHT_RED]);
    app.tabs[0].tail_error = None;
    assert_eq!(colors(&mut app), dark);
}

#[test]
fn tail_indicator_tooltip_shows_failure_reason() {
    let ctx = egui::Context::default();
    ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    let mut app = test_app();
    app.tabs[0].tail = true;
    app.tabs[0].tail_error = Some("network unavailable".into());
    let output = tab_frame(&ctx, &mut app, vec![]);
    let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text.trim_start() == "Untitled" =>
            Some(text.pos + text.galley.rect.center().to_vec2()),
        _ => None,
    }).unwrap();
    tab_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
    let output = tab_frame(&ctx, &mut app, vec![]);
    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Cannot tail: network unavailable" => Some(text),
        _ => None,
    }).expect("tail error is visible in the tooltip");
    assert!(text.galley.job.sections.iter().all(|section| section.format.color == Color32::LIGHT_RED));
}

fn wrapped_tab_frame(ctx: &egui::Context, app: &mut App, width: f32, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::Panel::top("tabs").show(ui, |ui| app.tab_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| app.editor_ui(ui));
    });
    output.textures_delta.clear();
    output
}

#[test]
fn tabs_wrap_and_remain_clickable_when_window_resizes() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    for i in 0..6 {
        app.new_tab(Some(PathBuf::from(format!("tab-{i}.txt"))), String::new(), false, 0);
    }
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![]);
    let output = wrapped_tab_frame(&ctx, &mut app, 240.0, vec![]);
    let first = find_label(&output, "tab-0.txt");
    let last = find_label(&output, "tab-5.txt");
    assert!(last.y > first.y, "tabs did not wrap: {first:?}, {last:?}");
    let fourth = find_label(&output, "tab-3.txt");
    assert!(fourth.y > first.y && (fourth.x - first.x).abs() < 1.0,
        "first overflowing tab did not start a new row: {first:?}, {fourth:?}");
    assert!((find_label(&output, "tab-2.txt").y - first.y).abs() < 1.0);
    assert!((last.y - fourth.y).abs() < 1.0);
    for i in 0..6 {
        let label = format!("tab-{i}.txt");
        let (text, clip) = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some((text, shape.clip_rect)),
            _ => None,
        }).unwrap();
        let rect = text.galley.rect.translate(text.pos.to_vec2());
        assert!(rect.right() <= 240.0 && clip.contains_rect(rect),
            "tab {i} is clipped: {rect:?}, {clip:?}");
    }
    app.active = 0;
    let event = |pressed| egui::Event::PointerButton {
        pos: last, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![egui::Event::PointerMoved(last), event(true)]);
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![event(false)]);
    assert_eq!(app.active, 5);

    let event = |pos, button, pressed| egui::Event::PointerButton {
        pos, button, pressed, modifiers: Modifiers::NONE,
    };
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![event(last, egui::PointerButton::Secondary, true)]);
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![event(last, egui::PointerButton::Secondary, false)]);
    let output = wrapped_tab_frame(&ctx, &mut app, 240.0, vec![]);
    let close = find_label(&output, "Close");
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![egui::Event::PointerMoved(close), event(close, egui::PointerButton::Primary, true)]);
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![event(close, egui::PointerButton::Primary, false)]);
    assert_eq!(app.tabs.len(), 5);
    assert!(app.tabs.iter().all(|tab| tab.title() != "tab-5.txt"));

    let output = wrapped_tab_frame(&ctx, &mut app, 800.0, vec![]);
    assert!((find_label(&output, "tab-4.txt").y - find_label(&output, "tab-0.txt").y).abs() < 1.0);
}

#[test]
fn long_tab_does_not_push_other_tabs_outside_window() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    let name = "a-very-long-file-name-that-does-not-fit-in-a-narrow-window.txt";
    app.new_tab(Some(PathBuf::from(name)), String::new(), false, 0);
    app.new_tab(Some(PathBuf::from("next.txt")), String::new(), false, 0);
    wrapped_tab_frame(&ctx, &mut app, 240.0, vec![]);
    let output = wrapped_tab_frame(&ctx, &mut app, 240.0, vec![]);
    let (rect, clip) = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == name =>
            Some((text.galley.rect.translate(text.pos.to_vec2()), shape.clip_rect)),
        _ => None,
    }).unwrap();
    assert!(rect.right() <= 240.0 && clip.contains_rect(rect), "long tab is clipped: {rect:?}, {clip:?}");
    let next = find_label(&output, "next.txt");
    assert!(next.x < 240.0 && next.y < 600.0, "next tab is outside the window: {next:?}");
}

fn tab_shortcut_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.tab_shortcuts(ui.ctx());
        app.editor_ui(ui);
    });
    output.textures_delta.clear();
}

#[test]
fn close_shortcut_discards_active_tab_and_preserves_a_blank_last_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "keep".into();
    app.new_tab(None, "unsaved".into(), false, 0);
    app.tabs[1].dirty = true;
    let run = |app: &mut App| {
        let input = egui::RawInput { events: vec![key_event(Key::W, Modifiers::COMMAND)], ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            app.close_shortcut(ui.ctx());
            app.view_shortcuts(ui.ctx());
            app.editor_ui(ui);
        });
        output.textures_delta.clear();
    };
    run(&mut app);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, "keep");
    assert!(!app.tabs[0].word_wrap);
    run(&mut app);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, "");
    assert!(!app.tabs[0].dirty);

    app.browser = Some(Browser {
        mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
        name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    let id = app.tabs[0].id;
    run(&mut app);
    assert_eq!(app.tabs[0].id, id);
    assert!(app.browser.is_some());
}

#[test]
fn tab_shortcuts_cycle_wrap_and_focus_active_editor() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "first".into();
    app.new_tab(None, "second".into(), false, 0);
    app.new_tab(None, "third".into(), false, 0);
    app.tabs[1].word_wrap = true;
    app.active = 0;
    tab_shortcut_frame(&ctx, &mut app, vec![]);
    let forward = || key_event(Key::Tab, Modifiers::CTRL);
    let backward = || key_event(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT);
    tab_shortcut_frame(&ctx, &mut app, vec![forward()]);
    assert_eq!(app.active, 1);
    assert!(app.tabs[1].word_wrap);
    let id = egui::Id::unique(("virtual_preview", app.tabs[1].id));
    assert!(ctx.memory(|memory| memory.has_focus(id)));
    assert_eq!(app.tabs[1].text, "second");
    tab_shortcut_frame(&ctx, &mut app, vec![forward(), forward()]);
    assert_eq!(app.active, 0);
    tab_shortcut_frame(&ctx, &mut app, vec![backward()]);
    assert_eq!(app.active, 2);
    tab_shortcut_frame(&ctx, &mut app, vec![backward(), forward()]);
    assert_eq!(app.active, 2);
}

#[test]
fn tab_shortcuts_preserve_plain_tab_and_handle_browser_and_single_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "text".into();
    tab_shortcut_frame(&ctx, &mut app, vec![]);
    tab_shortcut_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::CTRL)]);
    assert_eq!(app.tabs[0].text, "text");
    tab_shortcut_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
    assert!(app.tabs[0].text.contains('\t'));
    app.new_tab(None, "other".into(), false, 0);
    app.active = 0;
    app.browser = Some(Browser {
        mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
        name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    tab_shortcut_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::CTRL | Modifiers::SHIFT)]);
    assert_eq!(app.active, 1);
    assert!(app.browser.is_none());
}

fn tab_click(ctx: &egui::Context, app: &mut App, pos: egui::Pos2, button: egui::PointerButton) -> egui::FullOutput {
    let event = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
    tab_frame(ctx, app, vec![egui::Event::PointerMoved(pos), event(true)]);
    tab_frame(ctx, app, vec![event(false)])
}

fn tab_context(ctx: &egui::Context, app: &mut App, tab: &str, action: &str) -> egui::FullOutput {
    let output = tab_frame(ctx, app, vec![]);
    let pos = find_label(&output, tab);
    tab_click(ctx, app, pos, egui::PointerButton::Secondary);
    let output = tab_frame(ctx, app, vec![]);
    let pos = find_label(&output, action);
    tab_click(ctx, app, pos, egui::PointerButton::Primary)
}

#[test]
fn tab_unsaved_indicator_tracks_edits_undo_and_save() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let path = std::env::temp_dir().join(format!(
        "rusted-tabs-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    app.tabs.clear();
    app.new_tab(Some(path.clone()), "original".into(), false, 0);
    let output = tab_frame(&ctx, &mut app, vec![]);
    find_label(&output, path.file_name().unwrap().to_str().unwrap());
    assert_eq!(app.tabs[0].tooltip(), path.to_string_lossy());
    tab_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
    assert!(app.tabs[0].dirty);
    let title = format!("{}*", path.file_name().unwrap().to_str().unwrap());
    find_label(&tab_frame(&ctx, &mut app, vec![]), &title);
    assert_eq!(app.tabs[0].tooltip(), format!("{} (unsaved)", path.display()));
    app.tabs[0].tail = true;
    assert_eq!(app.tabs[0].tooltip(), format!("Tailing {} (unsaved)", path.display()));
    app.tabs[0].tail = false;
    tab_frame(&ctx, &mut app, vec![key_event(Key::Z, Modifiers::COMMAND)]);
    assert!(!app.tabs[0].dirty);
    assert_eq!(app.tabs[0].text, "original");
    tab_frame(&ctx, &mut app, vec![key_event(Key::Y, Modifiers::COMMAND)]);
    assert!(app.tabs[0].dirty);
    app.write_tab(0, path.clone());
    app.wait_for_file_io();
    assert!(!app.tabs[0].dirty);
    assert_eq!(app.tabs[0].tooltip(), path.to_string_lossy());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tab_context_actions_target_clicked_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.new_tab(Some(PathBuf::from("first.txt")), "first".into(), false, 0);
    app.new_tab(Some(PathBuf::from("second.txt")), "second".into(), false, 0);
    app.new_tab(Some(PathBuf::from("third.txt")), "third".into(), false, 0);
    app.tabs[0].dirty = true;
    app.tabs[2].dirty = true;
    let output = tab_context(&ctx, &mut app, "first.txt*", "Copy file path");
    assert!(output.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "first.txt")));
    assert_eq!(app.active, 2);
    tab_context(&ctx, &mut app, "first.txt*", "Close all others");
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, "first");
    assert!(app.tabs[0].dirty);
    assert_eq!(app.active, 0);
    tab_context(&ctx, &mut app, "first.txt*", "Close");
    assert_eq!(app.tabs.len(), 1);
    assert!(app.tabs[0].path.is_none());
    assert!(app.tabs[0].text.is_empty());
}

#[test]
fn unsaved_edits_menu_persists_choice_and_reports_errors() {
    let path = std::env::temp_dir().join(format!("rusted-unsaved-setting-{}.txt", std::process::id()));
    assert_eq!(load_unsaved_edits(&path).unwrap(), UnsavedEdits::AutoDiscard);
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits_path = Some(path.clone());
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    let output = browser_click(&ctx, &mut app, find_label(&output, "Unsaved edits"));
    find_label(&output, "Auto discard");
    let output = browser_click(&ctx, &mut app, find_label(&output, "Prompt to save"));
    assert_eq!(app.unsaved_edits, UnsavedEdits::PromptToSave);
    assert_eq!(load_unsaved_edits(&path).unwrap(), UnsavedEdits::PromptToSave);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    let output = browser_click(&ctx, &mut app, find_label(&output, "Unsaved edits"));
    browser_click(&ctx, &mut app, find_label(&output, "Auto discard"));
    assert_eq!(app.unsaved_edits, UnsavedEdits::AutoDiscard);
    assert_eq!(load_unsaved_edits(&path).unwrap(), UnsavedEdits::AutoDiscard);
    app.unsaved_edits_path = Some(path.join("invalid.txt"));
    app.set_unsaved_edits(UnsavedEdits::PromptToSave);
    assert_eq!(app.unsaved_edits, UnsavedEdits::AutoDiscard);
    assert!(app.message.as_deref().unwrap().starts_with("Cannot save unsaved edits setting:"));
    std::fs::write(&path, "invalid").unwrap();
    assert!(load_unsaved_edits(&path).is_err());
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn file_explorer_menu_registers_and_unregisters_and_persists_choice() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-shell-menu-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = dir.join("shell-menu.txt");
    assert!(load_shell_menu(&path).unwrap());
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.shell_menu_path = Some(path.clone());
    let key = app.shell_menu_key.clone();
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    browser_click(&ctx, &mut app, find_label(&output, "Shell integration"));
    assert!(!app.shell_menu);
    assert!(!load_shell_menu(&path).unwrap());
    assert_eq!(crate::shell_menu::read_value(&key, "").unwrap(), None);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    browser_click(&ctx, &mut app, find_label(&output, "Shell integration"));
    assert!(app.shell_menu);
    assert!(load_shell_menu(&path).unwrap());
    assert_eq!(crate::shell_menu::read_value(&key, "").unwrap().as_deref(), Some("Edit in RustEd"));
    app.shell_menu_path = Some(path.join("invalid.txt"));
    app.set_shell_menu(false);
    assert!(app.shell_menu);
    assert!(app.message.as_deref().unwrap().starts_with("Cannot change File Explorer menu:"));
    std::fs::write(&path, "invalid").unwrap();
    assert!(load_shell_menu(&path).is_err());
    crate::shell_menu::remove_test_key(&key);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn auto_update_menu_persists_choice_and_reports_errors() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-auto-update-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = dir.join("auto-update.txt");
    assert!(load_auto_update(&path).unwrap());
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.auto_update_path = Some(path.clone());
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    browser_click(&ctx, &mut app, find_label(&output, "Check for updates"));
    assert!(!app.auto_update);
    assert!(!load_auto_update(&path).unwrap());
    assert!(app.update_check.is_none());
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Program"));
    browser_click(&ctx, &mut app, find_label(&output, "Check for updates"));
    assert!(app.auto_update);
    assert!(load_auto_update(&path).unwrap());
    // Turning it on starts a check straight away.
    assert!(app.update_check.is_some());
    app.auto_update_path = Some(path.join("invalid.txt"));
    app.set_auto_update(false);
    assert!(app.auto_update);
    assert!(app.message.as_deref().unwrap().starts_with("Cannot save update check setting:"));
    std::fs::write(&path, "invalid").unwrap();
    assert!(load_auto_update(&path).is_err());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn auto_update_menu_supports_keyboard_mnemonic() {
    let dir = std::env::temp_dir().join(format!(
        "rusted-auto-update-keyboard-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = dir.join("auto-update.txt");
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.auto_update_path = Some(path.clone());
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::P, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::C, Modifiers::NONE);
    assert!(!app.auto_update);
    assert!(!load_auto_update(&path).unwrap());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn update_prompt_is_right_aligned_without_a_cancel_button() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let (sender, receiver) = std::sync::mpsc::channel();
    app.update_check = Some(receiver);
    sender.send(Ok(Some(semver::Version::parse("9.0.0").unwrap()))).unwrap();
    app.finish_update_check(&ctx);
    assert!(app.update_check.is_none());
    app.message = Some("An existing long status message ".repeat(20));
    let output = browser_frame(&ctx, &mut app, vec![]);
    let label = find_label(&output, "Update available");
    let install = find_label(&output, "Install");
    assert!(label.x < install.x && install.x > 700.0);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Cancel"
    )));
}

#[cfg(windows)]
#[test]
fn up_to_date_notice_follows_a_user_requested_check_and_expires() {
    let ctx = egui::Context::default();
    let shown = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Up to date."
    ));
    let mut app = test_app();
    let finish = |app: &mut App, result: Result<Option<semver::Version>, String>, report: bool| {
        let (sender, receiver) = std::sync::mpsc::channel();
        app.update_check = Some(receiver);
        app.report_up_to_date = report;
        sender.send(result).unwrap();
        app.finish_update_check(&ctx);
    };
    finish(&mut app, Ok(None), false);
    assert!(!shown(&browser_frame(&ctx, &mut app, vec![])));
    finish(&mut app, Err("offline".into()), true);
    assert!(!shown(&browser_frame(&ctx, &mut app, vec![])));
    assert!(!app.report_up_to_date);
    finish(&mut app, Ok(Some(semver::Version::parse("9.0.0").unwrap())), true);
    assert!(!shown(&browser_frame(&ctx, &mut app, vec![])));
    app.available_update = None;
    finish(&mut app, Ok(None), true);
    assert!(shown(&browser_frame(&ctx, &mut app, vec![])));
    assert!(app.up_to_date_until.is_some());
    app.up_to_date_until = Some(std::time::Instant::now());
    assert!(!shown(&browser_frame(&ctx, &mut app, vec![])));
    assert!(app.up_to_date_until.is_none());
}

#[cfg(windows)]
#[test]
fn update_install_starts_download_and_ignores_repeat_clicks() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.available_update = Some(semver::Version::parse(env!("RUSTED_VERSION")).unwrap());
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Install"));
    assert!(app.update_download.is_some());
    find_label(&output, "Downloading update...");
    let (sender, receiver) = std::sync::mpsc::channel();
    app.update_download = Some(receiver);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Install"));
    assert!(sender.send(Err("test download".into())).is_ok());
    match app.update_download.as_ref() {
        Some(receiver) => {
            assert!(matches!(receiver.try_recv().unwrap(), Err(error) if error == "test download"));
        }
        None => panic!("the active download was replaced"),
    }
    assert!(app.available_update.is_some());
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Cancel"
    )));
}

#[cfg(windows)]
#[test]
fn update_check_failures_are_silent_and_disabled_checks_are_ignored() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let (sender, receiver) = std::sync::mpsc::channel();
    app.update_check = Some(receiver);
    app.message = Some("Existing error".into());
    sender.send(Err("offline".into())).unwrap();
    app.finish_update_check(&ctx);
    assert!(app.update_check.is_none());
    assert!(app.available_update.is_none());
    assert_eq!(app.message.as_deref(), Some("Existing error"));
    let (sender, receiver) = std::sync::mpsc::channel();
    app.update_check = Some(receiver);
    drop(sender);
    app.finish_update_check(&ctx);
    assert!(app.update_check.is_none());
    assert_eq!(app.message.as_deref(), Some("Existing error"));

    let dir = std::env::temp_dir().join(format!(
        "rusted-disable-update-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let path = dir.join("auto-update.txt");
    app.auto_update_path = Some(path.clone());
    let (sender, receiver) = std::sync::mpsc::channel();
    app.update_check = Some(receiver);
    app.available_update = Some(semver::Version::parse("9.0.0").unwrap());
    app.set_auto_update(false);
    assert!(app.update_check.is_none());
    assert!(app.available_update.is_none());
    assert!(sender.send(Ok(Some(semver::Version::parse("10.0.0").unwrap()))).is_err());
    app.finish_update_check(&ctx);
    assert!(app.available_update.is_none());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn unsaved_edits_menu_supports_keyboard_mnemonics() {
    let path = std::env::temp_dir().join(format!("rusted-unsaved-keyboard-{}.txt", std::process::id()));
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits_path = Some(path.clone());
    let alt = Modifiers { alt: true, ..Modifiers::NONE };
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::P, alt);
    goto_frame(&ctx, &mut app, vec![]);
    menu_key(&ctx, &mut app, Key::U, Modifiers::NONE);
    let output = goto_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Prompt to save");
    menu_key(&ctx, &mut app, Key::P, Modifiers::NONE);
    assert_eq!(app.unsaved_edits, UnsavedEdits::PromptToSave);
    assert_eq!(load_unsaved_edits(&path).unwrap(), UnsavedEdits::PromptToSave);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn unsaved_edits_close_entry_points_target_the_correct_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].path = Some(PathBuf::from("first.txt"));
    app.tabs[0].dirty = true;
    app.new_tab(Some(PathBuf::from("second.txt")), "second".into(), false, 0);
    app.tabs[1].dirty = true;
    let first = app.tabs[0].id;
    let second = app.tabs[1].id;
    tab_context(&ctx, &mut app, "first.txt*", "Close");
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Close(first)));
    app.unsaved_prompt = None;
    let output = tab_frame(&ctx, &mut app, vec![]);
    tab_click(&ctx, &mut app, find_label(&output, "first.txt*"), egui::PointerButton::Middle);
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Close(first)));
    app.unsaved_prompt = None;
    let input = egui::RawInput { events: vec![key_event(Key::W, Modifiers::COMMAND)], ..Default::default() };
    ctx.run_ui(input, |ui| {
        app.close_shortcut(ui.ctx());
        app.finish_pending_unsaved_action(ui.ctx());
    }).textures_delta.clear();
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Close(second)));
    app.unsaved_prompt = None;
    tab_context(&ctx, &mut app, "first.txt*", "Close all others");
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::CloseOthers(first)));
    assert_eq!(app.tabs.len(), 2);
}

#[test]
fn unsaved_edits_close_prompt_is_modal_and_can_cancel_or_discard() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    let output = browser_frame(&ctx, &mut app, vec![]);
    let find_pos = find_label(&output, "Find");
    let original = app.tabs[0].text.clone();
    let id = app.tabs[0].id;
    app.close_tab(0);
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Close(id)));
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Save changes to Untitled?");
    find_label(&output, "Save");
    find_label(&output, "Discard changes");
    browser_click(&ctx, &mut app, find_pos);
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("unexpected".into())]);
    assert!(!app.tabs[0].filter_open);
    assert_eq!(app.tabs[0].text, original);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.tabs[0].id, id);
    app.close_tab(0);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Discard changes"));
    assert_ne!(app.tabs[0].id, id);
    assert!(app.tabs[0].text.is_empty());
}

#[test]
fn unsaved_edits_modal_has_padded_title_bar_and_close_button() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    let title = find_label(&output, "Unsaved changes");
    let message = find_label(&output, "Save changes to Untitled?");
    let cancel = find_label(&output, "Cancel");
    let close = find_label(&output, "×");
    assert!(title.y < message.y && message.y + 15.0 < cancel.y);
    assert!(close.x > title.x && (close.y - title.y).abs() < 5.0);
    let area = ctx.memory(|memory| memory.area_rect(egui::Id::unique("unsaved_edits_prompt"))).unwrap();
    let title_shape = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Unsaved changes" => Some(text),
        _ => None,
    }).unwrap();
    let title_bounds = title_shape.galley.mesh_bounds.translate(title_shape.pos.to_vec2());
    let header = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect) if rect.rect.contains(title_bounds.center())
            && rect.rect.width() >= area.width() - 4.0 && rect.rect.height() < 70.0 => Some(rect.rect),
        _ => None,
    }).unwrap();
    assert!((title_bounds.center().y - header.center().y).abs() <= 1.5,
        "title bounds={title_bounds:?}, header={header:?}");
    let font_size = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => text.galley.job.sections.first().map(|section| section.format.font_id.size),
        _ => None,
    }).unwrap();
    assert!(font_size("×") >= font_size("Unsaved changes") * 1.15);
    assert!(!output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::LineSegment { points, .. }
            if points[0].y == points[1].y && points[0].y > title.y && points[0].y < message.y
                && (points[1].x - points[0].x).abs() > area.width() / 2.0
    )), "dialog should not have a separator below the title bar");
    let message_left = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Save changes to Untitled?" => Some(text.pos.x),
        _ => None,
    }).unwrap();
    assert!(message_left - area.left() >= 10.0, "dialog needs horizontal padding");
    browser_click(&ctx, &mut app, close);
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.tabs[0].id, id);
    assert!(app.tabs[0].dirty);
}

#[test]
fn unsaved_edits_modal_counts_only_files_being_discarded() {
    for (others, expected_others, expected_quit) in [
        (1, "1 file(s) have unsaved changes, discard or cancel?", "2 file(s) have unsaved changes, discard or cancel?"),
        (3, "3 file(s) have unsaved changes, discard or cancel?", "4 file(s) have unsaved changes, discard or cancel?"),
    ] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.unsaved_edits = UnsavedEdits::PromptToSave;
        app.tabs[0].dirty = true;
        for _ in 0..others {
            app.new_tab(None, "edited".into(), false, 0);
            app.tabs[app.active].dirty = true;
        }
        app.close_other_tabs(0);
        browser_frame(&ctx, &mut app, vec![]);
        let output = browser_frame(&ctx, &mut app, vec![]);
        find_label(&output, expected_others);
        browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
        let output = unsaved_quit_frame(&ctx, &mut app, true);
        find_label(&output, expected_quit);
    }
}

#[test]
fn unsaved_edits_prompts_show_question_icon_and_high_contrast_text() {
    for light in [false, true] {
        for action in ["close", "reload", "others", "quit"] {
            let ctx = egui::Context::default();
            ctx.set_visuals(theme_visuals(light));
            let mut app = test_app();
            app.light_theme = light;
            app.unsaved_edits = UnsavedEdits::PromptToSave;
            app.tabs[0].dirty = true;
            let message = match action {
                "close" => {
                    app.close_tab(0);
                    "Save changes to Untitled?"
                }
                "reload" => {
                    app.tabs[0].path = Some(PathBuf::from("question-icon-test.txt"));
                    app.reload();
                    "This file has unsaved changes, discard or cancel?"
                }
                "others" => {
                    app.new_tab(None, "other".into(), false, 0);
                    app.tabs[1].dirty = true;
                    app.close_other_tabs(0);
                    "1 file(s) have unsaved changes, discard or cancel?"
                }
                _ => {
                    unsaved_quit_frame(&ctx, &mut app, true);
                    "1 file(s) have unsaved changes, discard or cancel?"
                }
            };
            browser_frame(&ctx, &mut app, vec![]);
            let output = browser_frame(&ctx, &mut app, vec![]);
            let icon = app.question_icon.as_ref().unwrap().as_ref().unwrap();
            let icon_id = icon.id();
            let icon_rect = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == icon_id => Some(mesh.calc_bounds()),
                egui::Shape::Rect(rect) if rect.brush.as_ref().is_some_and(|brush| brush.fill_texture_id == icon_id) => Some(rect.rect),
                _ => None,
            }).expect("question icon must be drawn");
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == message => Some(text),
                _ => None,
            }).unwrap();
            let text_rect = text.galley.rect.translate(text.pos.to_vec2());
            assert!(icon_rect.right() < text_rect.left(), "{action} light={light}");
            assert!((icon_rect.width() / icon_rect.height() - icon.size_vec2().x / icon.size_vec2().y).abs() < 0.01);
            let expected = if light { Color32::BLACK } else { Color32::WHITE };
            assert!(text.galley.job.sections.iter().all(|section| section.format.color == expected));
            let area = ctx.memory(|memory| memory.area_rect(egui::Id::unique("unsaved_edits_prompt"))).unwrap();
            assert!(text_rect.right() <= area.right() - 10.0, "{action} light={light}: {text_rect:?}, {area:?}");
            browser_frame(&ctx, &mut app, vec![]);
            assert_eq!(app.question_icon.as_ref().unwrap().as_ref().unwrap().id(), icon_id);
        }
    }
}

#[test]
fn unsaved_edits_prompt_reports_question_icon_errors() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    app.question_icon = Some(Err("Cannot load question icon: test error".into()));
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Cannot load question icon: test error");
    find_label(&output, "Save changes to Untitled?");
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert!(app.unsaved_prompt.is_none());
    assert!(app.tabs[0].dirty);
}

#[cfg(windows)]
#[test]
fn unsaved_edits_modal_dims_without_fading_the_window() {
    fn apply_alpha(alpha: &mut f32, shape: &egui::Shape, point: egui::Pos2) {
        let source = match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    apply_alpha(alpha, shape, point);
                }
                return;
            }
            egui::Shape::Rect(rect) if rect.rect.contains(point) => rect.fill.a(),
            egui::Shape::Mesh(mesh) if mesh.calc_bounds().contains(point) => {
                mesh.vertices.first().map_or(0, |vertex| vertex.color.a())
            }
            _ => 0,
        };
        let source = f32::from(source) / 255.0;
        *alpha = source + *alpha * (1.0 - source);
    }

    for transparency in [0, 50, 95] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.transparency.set_for_test(transparency);
        app.unsaved_edits = UnsavedEdits::PromptToSave;
        app.tabs[0].dirty = true;
        app.tabs[0].filter_open = true;
        browser_frame(&ctx, &mut app, vec![]);
        let before = browser_frame(&ctx, &mut app, vec![]);
        app.close_tab(0);
        browser_frame(&ctx, &mut app, vec![]);
        let modal = browser_frame(&ctx, &mut app, vec![]);
        let backdrop = modal.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.rect == egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))
                && rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0 =>
                    Some(f32::from(rect.fill.a()) / 255.0),
            _ => None,
        }).expect("modal dimming backdrop");
        for point in [
            egui::pos2(700.5, 10.5), egui::pos2(700.5, 150.5),
            egui::pos2(700.5, 400.5), egui::pos2(700.5, 590.5),
        ] {
            let alpha = |output: &egui::FullOutput| {
                let mut alpha = 0.0;
                for shape in &output.shapes {
                    if shape.clip_rect.contains(point) {
                        apply_alpha(&mut alpha, &shape.shape, point);
                    }
                }
                alpha
            };
            let before_alpha = alpha(&before);
            let expected = backdrop + before_alpha * (1.0 - backdrop);
            assert!((alpha(&modal) - expected).abs() < 0.01,
                "transparency={transparency} point={point:?}: before={before_alpha} modal={} expected={expected}", alpha(&modal));
        }
    }
}

#[test]
fn unsaved_edits_prompt_defaults_to_cancel_for_enter() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    let original = app.tabs[0].text.clone();
    browser_frame(&ctx, &mut app, vec![]);
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Enter, Modifiers::NONE)]);
    browser_frame(&ctx, &mut app, vec![]);
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.tabs[0].id, id);
    assert_eq!(app.tabs[0].text, original);
}

#[test]
fn unsaved_edits_prompt_blocks_global_shortcuts() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    let original = app.tabs[0].text.clone();
    let input = egui::RawInput {
        events: vec![key_event(Key::W, Modifiers::COMMAND), key_event(Key::N, Modifiers::COMMAND)],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Close(id)));
    assert_eq!(app.tabs.len(), 1);
    let input = egui::RawInput {
        events: vec![key_event(Key::N, Modifiers::COMMAND), key_event(Key::S, Modifiers::COMMAND)],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, original);
    assert!(app.browser.is_none());
}

#[test]
fn unsaved_edits_include_edits_received_with_close_reload_or_quit() {
    let path = std::env::temp_dir().join(format!("rusted-unsaved-same-frame-{}.txt", std::process::id()));
    std::fs::write(&path, "original").unwrap();
    for action in ["close", "reload", "tail", "quit"] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.unsaved_edits = UnsavedEdits::PromptToSave;
        app.tabs[0].path = Some(path.clone());
        app.tabs[0].text = "original".into();
        app.tabs[0].saved_text = "original".into();
        browser_frame(&ctx, &mut app, vec![]);
        let id = app.tabs[0].id;
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events: vec![egui::Event::Text("x".into())],
            ..Default::default()
        };
        match action {
            "close" => input.events.push(key_event(Key::W, Modifiers::COMMAND)),
            "reload" => input.events.push(key_event(Key::F5, Modifiers::NONE)),
            "tail" => input.events.push(key_event(Key::T, Modifiers::COMMAND)),
            _ => input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close),
        }
        ctx.run_ui(input, |ui| {
            app.handle_close_request(ui.ctx());
            app.handle_shortcuts(ui.ctx());
            app.show_ui(ui);
        }).textures_delta.clear();
        assert_eq!(app.tabs[0].id, id, "{action}");
        assert!(app.tabs[0].dirty, "{action}");
        assert_eq!(app.tabs[0].text, "xoriginal", "{action}");
        let expected = match action {
            "close" => UnsavedPrompt::Close(id),
            "reload" => UnsavedPrompt::Reload(id),
            "tail" => UnsavedPrompt::Tail(id),
            _ => UnsavedPrompt::Quit,
        };
        assert_eq!(app.unsaved_prompt, Some(expected), "{action}");
    }
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    let keep = app.tabs[0].id;
    app.new_tab(None, "original".into(), false, 0);
    browser_frame(&ctx, &mut app, vec![]);
    app.request_close_other_tabs(0);
    browser_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
    assert_eq!(app.tabs[1].text, "xoriginal");
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::CloseOthers(keep)));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn tail_prompt_cancel_preserves_edits_and_discard_starts_tailing() {
    let path = std::env::temp_dir().join(format!(
        "rusted-unsaved-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "on disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].text = "edited".into();
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;

    app.toggle_tail();
    browser_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Tail(id)));
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "This file has unsaved changes, discard or cancel?");
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert_eq!(app.tabs[0].text, "edited");
    assert!(app.tabs[0].dirty && !app.tabs[0].tail);

    app.toggle_tail();
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Discard changes"));
    assert_eq!(app.tabs[0].text, "on disk");
    assert!(app.tabs[0].tail && !app.tabs[0].dirty);
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn forwarded_tail_prompts_before_discarding_existing_edits() {
    let path = std::env::temp_dir().join(format!(
        "rusted-forward-unsaved-tail-{}-{}.txt", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "on disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].text = "edited".into();
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    let (sender, receiver) = std::sync::mpsc::channel();
    app.launches = Some(receiver);
    sender.send(Ok(crate::single_instance::Launch {
        file: Some(path.clone()), tail: true, error: None, focus_error: None, window: None,
    })).unwrap();
    app.handle_launches();
    browser_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Tail(id)));
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert_eq!(app.tabs[0].text, "edited");
    assert!(app.tabs[0].dirty && !app.tabs[0].tail);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn unsaved_edits_save_existing_tab_and_preserve_it_on_failure() {
    let path = std::env::temp_dir().join(format!("rusted-unsaved-existing-{}.txt", std::process::id()));
    std::fs::write(&path, "original").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].text = "edited".into();
    app.tabs[0].dirty = true;
    app.new_tab(None, "other".into(), false, 0);
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited");
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].text, "other");

    app.tabs[0].path = Some(std::env::temp_dir());
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert_eq!(app.tabs[0].id, id);
    assert!(app.tabs[0].dirty);
    assert!(app.tabs[0].message.as_deref().unwrap().starts_with("Cannot save "));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn unsaved_edits_save_untitled_cancel_failure_and_success() {
    let dir = std::env::temp_dir().join(format!("rusted-unsaved-new-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].text = "new contents".into();
    app.tabs[0].dirty = true;
    let id = app.tabs[0].id;
    app.new_tab(None, "other".into(), false, 0);
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert_eq!(app.close_after_save, Some(id));
    assert_eq!(app.tabs[app.active].id, id);
    let input = egui::RawInput {
        events: vec![key_event(Key::Tab, Modifiers::CTRL), key_event(Key::N, Modifiers::COMMAND)],
        ..Default::default()
    };
    ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_ui(ui);
    }).textures_delta.clear();
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[app.active].id, id);
    assert!(app.browser.is_some());
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert!(app.close_after_save.is_none());
    assert!(app.tabs.iter().any(|tab| tab.id == id && tab.dirty));

    app.close_tab(app.active);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    let browser = app.browser.as_mut().unwrap();
    browser.go(dir.clone());
    browser.name = ".".into();
    browser.focus_name = false;
    let output = browser_frame(&ctx, &mut app, vec![]);
    let output = browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert_eq!(app.close_after_save, Some(id));
    assert!(app.browser.as_ref().unwrap().error.as_deref().unwrap().starts_with("Cannot save "));
    assert!(app.tabs.iter().any(|tab| tab.id == id && tab.dirty));
    app.browser.as_mut().unwrap().name = "saved.txt".into();
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    assert!(app.browser.is_none());
    assert!(app.close_after_save.is_none());
    assert!(app.tabs.iter().all(|tab| tab.id != id));
    let path = dir.join("saved.txt");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new contents");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn unsaved_edits_reload_and_close_others_confirm_only_discarded_tabs() {
    let path = std::env::temp_dir().join(format!("rusted-unsaved-reload-{}.txt", std::process::id()));
    std::fs::write(&path, "on disk").unwrap();
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].text = "edited".into();
    app.tabs[0].dirty = true;
    app.reload();
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "This file has unsaved changes, discard or cancel?");
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert_eq!(app.tabs[0].text, "edited");
    app.reload();
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Discard changes"));
    assert_eq!(app.tabs[0].text, "on disk");
    assert!(!app.tabs[0].dirty);

    app.tabs[0].dirty = true;
    app.new_tab(None, "second".into(), false, 0);
    app.close_other_tabs(0);
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.tabs.len(), 1);
    app.new_tab(None, "other".into(), false, 0);
    app.tabs[1].dirty = true;
    app.close_other_tabs(0);
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "1 file(s) have unsaved changes, discard or cancel?");
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert_eq!(app.tabs.len(), 2);
    app.close_other_tabs(0);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Discard changes"));
    assert_eq!(app.tabs.len(), 1);
    assert!(app.tabs[0].dirty);
    std::fs::remove_file(path).unwrap();
}

fn unsaved_quit_frame(ctx: &egui::Context, app: &mut App, request_close: bool) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
        ..Default::default()
    };
    if request_close {
        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
    }
    let mut output = ctx.run_ui(input, |ui| {
        app.handle_close_request(ui.ctx());
        app.show_ui(ui);
    });
    output.textures_delta.clear();
    output
}

#[test]
fn unsaved_edits_quit_cancels_native_close_until_confirmed() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.new_tab(None, "other".into(), false, 0);
    app.tabs[0].dirty = true;
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
    let output = browser_frame(&ctx, &mut app, vec![]);
    find_label(&output, "1 file(s) have unsaved changes, discard or cancel?");
    browser_click(&ctx, &mut app, find_label(&output, "Cancel"));
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.tabs.len(), 2);
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    let pos = find_label(&output, "Discard changes");
    let event = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    browser_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos), event(true)]);
    let output = browser_frame(&ctx, &mut app, vec![event(false)]);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
    assert!(app.quit_approved);
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    assert!(!output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));

    let mut clean = test_app();
    clean.unsaved_edits = UnsavedEdits::PromptToSave;
    let clean_ctx = egui::Context::default();
    browser_frame(&clean_ctx, &mut clean, vec![]);
    let output = unsaved_quit_frame(&clean_ctx, &mut clean, true);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
    assert!(clean.unsaved_prompt.is_none());
    let text = clean.tabs[0].text.clone();
    browser_frame(&clean_ctx, &mut clean, vec![egui::Event::Text("unexpected".into())]);
    assert_eq!(clean.tabs[0].text, text);
    let mut automatic = test_app();
    automatic.tabs[0].dirty = true;
    let output = unsaved_quit_frame(&egui::Context::default(), &mut automatic, true);
    assert!(!output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
}

#[test]
fn unsaved_edits_quit_during_save_as_can_be_cancelled() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    app.close_tab(0);
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![]);
    browser_click(&ctx, &mut app, find_label(&output, "Save"));
    let id = app.tabs[0].id;
    assert_eq!(app.close_after_save, Some(id));
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(app.unsaved_prompt.is_none());
    assert_eq!(app.close_after_save, Some(id));
    assert!(app.browser.is_some());
    assert!(app.tabs[0].dirty);
}

#[test]
fn unsaved_edits_quit_shortcut_reaches_native_confirmation() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    browser_frame(&ctx, &mut app, vec![]);
    let output = browser_frame(&ctx, &mut app, vec![key_event(Key::Q, Modifiers::COMMAND)]);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
    let output = unsaved_quit_frame(&ctx, &mut app, true);
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::CancelClose));
    assert_eq!(app.unsaved_prompt, Some(UnsavedPrompt::Quit));
}

#[cfg(windows)]
#[test]
fn unsaved_edits_quit_modal_does_not_cancel_transparency_dialog() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.unsaved_edits = UnsavedEdits::PromptToSave;
    app.tabs[0].dirty = true;
    app.transparency.open();
    browser_frame(&ctx, &mut app, vec![]);
    unsaved_quit_frame(&ctx, &mut app, true);
    browser_frame(&ctx, &mut app, vec![]);
    browser_frame(&ctx, &mut app, vec![key_event(Key::Escape, Modifiers::NONE)]);
    assert!(app.unsaved_prompt.is_none());
    assert!(app.transparency.dialog.is_some());
}

#[test]
fn middle_click_closes_dirty_inactive_and_active_tabs() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs.clear();
    app.new_tab(Some(PathBuf::from("first.txt")), "first".into(), false, 0);
    app.new_tab(Some(PathBuf::from("second.txt")), "second".into(), false, 0);
    app.tabs[0].dirty = true;
    app.tabs[1].dirty = true;
    let output = tab_frame(&ctx, &mut app, vec![]);
    tab_click(&ctx, &mut app, find_label(&output, "first.txt*"), egui::PointerButton::Middle);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[app.active].text, "second");
    let output = tab_frame(&ctx, &mut app, vec![]);
    tab_click(&ctx, &mut app, find_label(&output, "second.txt*"), egui::PointerButton::Middle);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].tab_title(), "Untitled");
}

#[test]
fn untitled_tab_has_no_copy_path_and_keeps_plain_save_name() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].dirty = true;
    assert_eq!(app.tabs[0].tab_title(), "Untitled");
    assert_eq!(app.tabs[0].tooltip(), "Untitled (unsaved)");
    app.save_as();
    assert_eq!(app.browser.as_ref().unwrap().name, "Untitled");
    app.browser = None;
    let output = tab_context(&ctx, &mut app, "Untitled", "Copy file path");
    assert!(!output.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_))));
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn saved_file_named_untitled_shows_unsaved_marker() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].dirty = true;
    app.tabs[0].path = Some(PathBuf::from("Untitled"));
    let output = tab_frame(&ctx, &mut app, vec![]);
    find_label(&output, "Untitled*");
    assert_eq!(app.tabs[0].tooltip(), "Untitled (unsaved)");
}

fn open_edit(ctx: &egui::Context, app: &mut App) -> egui::FullOutput {
    let output = toolbar_frame(ctx, app, vec![]);
    let pos = find_label(&output, "Edit");
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    toolbar_frame(ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
    toolbar_frame(ctx, app, vec![button(false)]);
    toolbar_frame(ctx, app, vec![])
}

fn click_edit(ctx: &egui::Context, app: &mut App, label: &str) -> egui::FullOutput {
    let output = open_edit(ctx, app);
    let pos = find_label(&output, label);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    toolbar_frame(ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
    toolbar_frame(ctx, app, vec![button(false)]);
    toolbar_frame(ctx, app, vec![])
}

fn click_at(ctx: &egui::Context, app: &mut App, pos: egui::Pos2) -> egui::FullOutput {
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    toolbar_frame(ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
    toolbar_frame(ctx, app, vec![button(false)]);
    toolbar_frame(ctx, app, vec![])
}

#[test]
fn json_format_preserves_values_order_duplicates_and_escapes() {
    let input = r#" { "z":[1e400,{},[],true,null],"a":"a \"quoted\" : [x]", "z":123456789012345678901234567890 } "#;
    let expected = "{\n  \"z\": [\n    1e400,\n    {},\n    [],\n    true,\n    null\n  ],\n  \"a\": \"a \\\"quoted\\\" : [x]\",\n  \"z\": 123456789012345678901234567890\n}";
    assert_eq!(format_json(input).unwrap(), expected);
    assert_eq!(format_json(expected).unwrap(), expected);
    assert_eq!(format_json(" [ ] ").unwrap(), "[]");
    assert_eq!(format_json(r#""hello ☃""#).unwrap(), r#""hello ☃""#);
    for invalid in ["", "{\"a\":}", "[1,]", "true false", "{\"a\":1}\u{a0}"] {
        assert!(format_json(invalid).is_err(), "{invalid:?}");
    }
}

#[test]
fn json_toolbar_formats_active_file_and_supports_undo_redo() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].path = Some(PathBuf::from("first.JSON"));
    app.tabs[0].text = r#"{"x":[1,2]}"#.into();
    app.tabs[0].filter_open = true;
    app.tabs[0].applied = ("2".into(), false, false);
    app.tabs[0].filter.applied = Some(("2".into(), false, false));
    app.new_tab(Some(PathBuf::from("other.txt")), "other".into(), false, 0);
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == "Format JSON")));
    app.active = 0;
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    assert!(find_label(&output, "Tail").x < find_label(&output, "Format JSON").x);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    let formatted = "{\n  \"x\": [\n    1,\n    2\n  ]\n}";
    assert_eq!(app.tabs[0].text, formatted);
    assert!(app.tabs[0].dirty);
    assert_eq!(app.tabs[0].filter.applied, Some(("2".into(), false, false)));
    assert_eq!(app.tabs[1].text, "other");
    app.update_filter(false);
    assert_eq!(app.tabs[0].filter.results[0].0, 3);
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, r#"{"x":[1,2]}"#);
    app.update_filter(false);
    assert_eq!(app.tabs[0].filter.results[0].0, 0);
    click_edit(&ctx, &mut app, "Redo");
    assert_eq!(app.tabs[0].text, formatted);
    app.update_filter(false);
    assert_eq!(app.tabs[0].filter.results[0].0, 3);
}

#[test]
fn json_toolbar_handles_invalid_json_and_disables_during_tail_or_browser() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].path = Some(PathBuf::from("test.json"));
    app.tabs[0].text = "{invalid}".into();
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert_eq!(app.tabs[0].text, "{invalid}");
    assert!(!app.tabs[0].dirty);
    assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.starts_with("Cannot format JSON:")));
    app.tabs[0].text = r#"{"x":1}"#.into();
    app.tabs[0].tail = true;
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert_eq!(app.tabs[0].text, r#"{"x":1}"#);
    app.tabs[0].tail = false;
    app.browser = Some(Browser {
        mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
        name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert_eq!(app.tabs[0].text, r#"{"x":1}"#);
}

#[test]
fn json_format_noop_preserves_redo_and_changed_format_clears_redo() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].path = Some(PathBuf::from("test.json"));
    app.tabs[0].text = "{}".into();
    toolbar_frame(&ctx, &mut app, vec![]);
    toolbar_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
    let edited = app.tabs[0].text.clone();
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "{}");
    app.tabs[0].dirty = false;
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert!(!app.tabs[0].dirty);
    click_edit(&ctx, &mut app, "Redo");
    assert_eq!(app.tabs[0].text, edited);
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert_eq!(app.tabs[0].text, "{}");
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, edited);
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "{}");
    toolbar_frame(&ctx, &mut app, vec![egui::Event::Text("  ".into())]);
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    click_edit(&ctx, &mut app, "Redo");
    assert_eq!(app.tabs[0].text, "{}");
}

#[test]
fn virtual_json_format_updates_search_and_preserves_edit_history() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].path = Some(PathBuf::from("first.JSON"));
        app.tabs[0].text = r#"{"x":[1,2]}"#.into();
        app.tabs[0].saved_text = app.tabs[0].text.clone();
        app.tabs[0].filter_open = true;
        app.tabs[0].filter_text = "2".into();
        app.apply_search();
        app.new_tab(Some(PathBuf::from("other.json")), "{}".into(), false, 0);
        app.active = 0;
        toolbar_frame(&ctx, &mut app, vec![]);
        toolbar_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
        let edited = r#" {"x":[1,2]}"#;
        assert_eq!(app.tabs[0].text, edited);
        let output = toolbar_frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
        let formatted = "{\n  \"x\": [\n    1,\n    2\n  ]\n}";
        assert_eq!(app.tabs[0].text, formatted);
        assert_eq!(app.tabs[1].text, "{}");
        assert!(app.tabs[0].dirty);
        assert_eq!(app.tabs[0].filter.results[0].0, 3);
        assert_eq!(app.tabs[0].search_highlights.lines[3].len(), 1);
        click_edit(&ctx, &mut app, "Undo");
        assert_eq!(app.tabs[0].text, edited);
        assert_eq!(app.tabs[0].filter.results[0].0, 0);
        click_edit(&ctx, &mut app, "Undo");
        assert_eq!(app.tabs[0].text, r#"{"x":[1,2]}"#);
        assert!(!app.tabs[0].dirty);
        click_edit(&ctx, &mut app, "Redo");
        click_edit(&ctx, &mut app, "Redo");
        assert_eq!(app.tabs[0].text, formatted);
        assert_eq!(app.tabs[0].filter.results[0].0, 3);
    }
}

#[test]
fn virtual_json_format_handles_noop_invalid_and_disabled_states() {
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.tabs[0].word_wrap = wrap;
        app.tabs[0].path = Some(PathBuf::from("test.json"));
        app.tabs[0].text = "{}".into();
        app.tabs[0].saved_text = app.tabs[0].text.clone();
        toolbar_frame(&ctx, &mut app, vec![]);
        toolbar_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
        click_edit(&ctx, &mut app, "Undo");
        let output = toolbar_frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
        assert_eq!(app.tabs[0].text, "{}");
        assert!(!app.tabs[0].dirty);
        click_edit(&ctx, &mut app, "Redo");
        assert_eq!(app.tabs[0].text, " {}");
        click_edit(&ctx, &mut app, "Undo");
        toolbar_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())]);
        assert_eq!(app.tabs[0].text, "x{}");
        let output = toolbar_frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
        assert_eq!(app.tabs[0].text, "x{}");
        assert!(app.tabs[0].message.as_deref().is_some_and(|message| message.starts_with("Cannot format JSON:")));
        click_edit(&ctx, &mut app, "Undo");
        assert_eq!(app.tabs[0].text, "{}");
        app.tabs[0].text = " { } ".into();
        app.tabs[0].message = None;
        app.tabs[0].tail = true;
        let output = toolbar_frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
        ctx.run_ui(egui::RawInput::default(), |_| app.format_current_json()).textures_delta.clear();
        assert!(app.tabs[0].tail);
        assert_eq!(app.tabs[0].text, " { } ");
        assert!(app.message.is_none());
        app.tabs[0].tail = false;
        app.browser = Some(Browser {
            mode: BrowserMode::Open, dir: PathBuf::new(), entries: Vec::new(),
            name: String::new(), error: None, focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
            ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
        });
        let output = toolbar_frame(&ctx, &mut app, vec![]);
        click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
        ctx.run_ui(egui::RawInput::default(), |_| app.format_current_json()).textures_delta.clear();
        assert_eq!(app.tabs[0].text, " { } ");
        assert!(app.message.is_none());
    }
}

#[test]
fn virtual_json_format_preserves_full_long_line() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].path = Some(PathBuf::from("test.json"));
    let value = "x".repeat(10_300);
    let original = format!("{{\"value\":\"{value}\"}}");
    app.tabs[0].text = original.clone().into();
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Format JSON"));
    assert_eq!(app.tabs[0].text, format!("{{\n  \"value\": \"{value}\"\n}}"));
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, original);
}

#[test]
fn json_format_keyboard_activation_does_not_insert_text_or_steal_focus() {
    for wrap in [false, true] {
        for (key, split) in [(Key::Space, false), (Key::Space, true), (Key::Enter, false)] {
            let ctx = egui::Context::default();
            let mut app = test_app();
            app.tabs[0].word_wrap = !wrap;
            app.tabs[0].path = Some(PathBuf::from("test.json"));
            app.tabs[0].text = r#"{"x":1}"#.into();
            let output = toolbar_frame(&ctx, &mut app, vec![]);
            let button = find_label(&output, "Format JSON");
            click_at(&ctx, &mut app, find_label(&output, "Word wrap"));
            let mut button_id = None;
            for _ in 0..15 {
                toolbar_frame(&ctx, &mut app, vec![key_event(Key::Tab, Modifiers::NONE)]);
                let focus = ctx.memory(|memory| memory.focused());
                if focus.and_then(|id| ctx.read_response(id))
                    .is_some_and(|response| response.rect.contains(button))
                {
                    button_id = focus;
                    break;
                }
                toolbar_frame(&ctx, &mut app, vec![egui::Event::Key {
                    key: Key::Tab, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE,
                }]);
            }
            let button_id = button_id.expect("Tab must reach Format JSON");
            let mut events = vec![key_event(key, Modifiers::NONE)];
            if key == Key::Space && !split {
                events.push(egui::Event::Text(" ".into()));
            }
            toolbar_frame(&ctx, &mut app, events);
            if split {
                toolbar_frame(&ctx, &mut app, vec![egui::Event::Text(" ".into())]);
            }
            assert_eq!(app.tabs[0].text, "{\n  \"x\": 1\n}");
            assert!(ctx.memory(|memory| memory.has_focus(button_id)), "Format JSON should retain keyboard focus");
        }
    }
}

#[test]
fn find_toolbar_toggles_active_tab_filter() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.new_tab(None, "second".into(), false, 0);
    app.active = 0;
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    let find = find_label(&output, "Find");
    assert!(find.x < find_label(&output, "Word wrap").x);
    let output = click_at(&ctx, &mut app, find);
    assert!(app.tabs[0].filter_open);
    assert!(app.tabs[0].focus_filter);
    assert!(!app.tabs[1].filter_open);
    click_at(&ctx, &mut app, find_label(&output, "Find"));
    assert!(!app.tabs[0].filter_open);
    let id = egui::Id::unique(("virtual_preview", app.tabs[0].id));
    assert!(ctx.memory(|memory| memory.has_focus(id)));
    app.browser = Some(Browser {
        mode: BrowserMode::Open,
        dir: PathBuf::new(),
        entries: Vec::new(),
        name: String::new(),
        error: None,
        focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    let output = toolbar_frame(&ctx, &mut app, vec![]);
    click_at(&ctx, &mut app, find_label(&output, "Find"));
    assert!(!app.tabs[0].filter_open);
}

#[test]
fn edit_menu_undo_and_redo() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.tabs[0].text = "original".into();
    toolbar_frame(&ctx, &mut app, vec![]);
    toolbar_frame(&ctx, &mut app, vec![egui::Event::Text("X".into())]);
    let edited = app.tabs[0].text.clone();
    assert_ne!(edited, "original");
    click_edit(&ctx, &mut app, "Undo");
    assert_eq!(app.tabs[0].text, "original");
    click_edit(&ctx, &mut app, "Redo");
    assert_eq!(app.tabs[0].text, edited);
}

fn key_event(key: Key, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

#[test]
fn edit_menu_disables_unavailable_actions_and_reports_clipboard_errors() {
    for (status, label) in [
        (Ok(false), "Paste"),
        (Err("test clipboard error".to_owned()), "Paste"),
        (Ok(true), "Undo"),
        (Ok(true), "Redo"),
        (Ok(true), "Cut"),
        (Ok(true), "Copy"),
    ] {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.clipboard_test_status = Some(status.clone());
        let before = app.tabs[0].text.clone();
        let output = click_edit(&ctx, &mut app, label);
        assert_eq!(app.tabs[0].text, before, "{label}");
        assert!(!output.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_))), "{label}");
        assert!(!output.viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::RequestPaste))), "{label}");
        if status.is_err() {
            let output = open_edit(&ctx, &mut app);
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("test clipboard error"))));
        }
    }
}

#[test]
fn view_shortcuts_toggle_only_the_active_tab() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.new_tab(None, "second".into(), false, 0);
    app.active = 0;
    for key in [Key::D, Key::E, Key::T] {
        let input = egui::RawInput {
            events: vec![key_event(key, Modifiers::COMMAND)],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| app.view_shortcuts(&ctx));
        output.textures_delta.clear();
    }
    assert!(app.tabs[0].word_wrap && app.tabs[0].hidden_chars && app.tabs[0].tail);
    assert!(!app.tabs[1].word_wrap && !app.tabs[1].hidden_chars && !app.tabs[1].tail);
    let input = egui::RawInput { events: vec![key_event(Key::T, Modifiers::COMMAND)], ..Default::default() };
    let mut output = ctx.run_ui(input, |_| app.view_shortcuts(&ctx));
    output.textures_delta.clear();
    assert!(!app.tabs[0].tail);
}

#[test]
fn view_shortcuts_respect_browser_and_failed_tail_reload() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    app.browser = Some(Browser {
        mode: BrowserMode::Open,
        dir: PathBuf::new(),
        entries: Vec::new(),
        name: String::new(),
        error: None,
        focus_name: false, path_input: String::new(), path_synced: Default::default(), file_target: None, open_on_probe: false,
        ..Browser::new(BrowserMode::Open, PathBuf::new(), String::new())
    });
    for key in [Key::D, Key::E, Key::T] {
        let input = egui::RawInput { events: vec![key_event(key, Modifiers::COMMAND)], ..Default::default() };
        let mut output = ctx.run_ui(input, |_| app.view_shortcuts(&ctx));
        output.textures_delta.clear();
    }
    assert!(!app.tabs[0].word_wrap && !app.tabs[0].hidden_chars && !app.tabs[0].tail);
    app.browser = None;
    app.tabs[0].path = Some(std::env::temp_dir().join(format!("rusted-missing-{}", std::process::id())).join("file"));
    let input = egui::RawInput { events: vec![key_event(Key::T, Modifiers::COMMAND)], ..Default::default() };
    let mut output = ctx.run_ui(input, |_| app.view_shortcuts(&ctx));
    output.textures_delta.clear();
    app.wait_for_file_io();
    assert!(!app.tabs[0].tail);
    assert!(app.tabs[0].text.contains('\n'));
    assert!(app.message.is_none());
}

#[test]
fn toolbar_controls_current_tab_and_tail_reloads() {
    let ctx = egui::Context::default();
    let mut app = test_app();
    let path = std::env::temp_dir().join(format!(
        "rusted-toolbar-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::write(&path, "disk content").unwrap();
    app.tabs[0].path = Some(path.clone());
    app.tabs[0].text = "unsaved content".into();
    app.tabs[0].dirty = true;
    app.new_tab(None, "second tab".into(), false, 0);
    app.active = 0;

    let run = |app: &mut App, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.view_toolbar(ui));
        output.textures_delta.clear();
        output
    };
    for label in ["Word wrap", "Hidden characters", "Tail"] {
        let output = run(&mut app, vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.contains(label) => {
                Some(text.pos + text.galley.rect.center().to_vec2())
            }
            _ => None,
        }).unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
        run(&mut app, vec![button(false)]);
    }
    app.wait_for_file_io();
    assert!(app.tabs[0].word_wrap);
    assert!(app.tabs[0].hidden_chars);
    assert!(app.tabs[0].tail);
    assert_eq!(app.tabs[0].text, "disk content");
    assert!(!app.tabs[0].dirty);
    assert!(app.tabs[0].scroll_to_end);
    assert!(!app.tabs[1].word_wrap && !app.tabs[1].hidden_chars && !app.tabs[1].tail);
    app.active = 1;
    run(&mut app, vec![]);
    assert!(!app.tabs[1].word_wrap && !app.tabs[1].hidden_chars && !app.tabs[1].tail);
    std::fs::remove_file(path).unwrap();
}
