use crate::app::App;
use crate::settings::recent_file;
use eframe::egui;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::SetLastError;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE, LWA_ALPHA,
    WS_EX_LAYERED,
};

const MAX_TRANSPARENCY: u8 = 95;

pub(crate) struct Transparency {
    hwnd: Option<isize>,
    path: Option<PathBuf>,
    value: u8,
    startup_repaint: bool,
    pub(crate) dialog: Option<TransparencyDialog>,
}

pub(crate) struct TransparencyDialog {
    original: u8,
    value: u8,
    error: Option<String>,
    previous_focus: Option<egui::Id>,
}

impl Transparency {
    pub(crate) fn new() -> Self {
        Self {
            hwnd: None,
            path: recent_file().map(|path| path.with_file_name("transparency.txt")),
            value: 0,
            startup_repaint: false,
            dialog: None,
        }
    }

    pub(crate) fn open(&mut self, ctx: &egui::Context) {
        let previous_focus = ctx.memory_mut(|memory| {
            let focused = memory.focused();
            if let Some(id) = focused {
                memory.surrender_focus(id);
            }
            focused
        });
        self.dialog = Some(TransparencyDialog {
            original: self.value,
            value: self.value,
            error: None,
            previous_focus,
        });
    }

    fn apply(&mut self, value: u8) -> io::Result<()> {
        let hwnd = self.hwnd.ok_or_else(|| io::Error::other("Window handle is unavailable"))?;
        set_window_transparency(hwnd, value)?;
        self.value = value;
        Ok(())
    }

    fn save(&self) -> io::Result<()> {
        let path = self.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))?;
        save_transparency(path, self.value)
    }

    pub(crate) fn ensure_applied(&mut self) -> io::Result<()> {
        if self.value == 0 {
            return Ok(());
        }

        let hwnd = self.hwnd.ok_or_else(|| io::Error::other("Window handle is unavailable"))?;
        unsafe {
            SetLastError(0);
            let style = GetWindowLongW(hwnd as windows_sys::Win32::Foundation::HWND, GWL_EXSTYLE);
            if style == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(0) {
                    return Err(error);
                }
            }
            // winit may replace the extended style when it changes window flags.
            if style & WS_EX_LAYERED as i32 == 0 {
                self.apply(self.value)?;
            }
        }
        Ok(())
    }

    pub(crate) fn request_startup_repaint(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.startup_repaint) {
            // eframe shows the initially hidden window after the first frame; winit may reset its style.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

impl App {
    pub(crate) fn init_transparency(&mut self, hwnd: isize) {
        self.transparency.hwnd = Some(hwnd);
        let loaded = self.transparency.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_transparency);
        match loaded.and_then(|value| self.transparency.apply(value)) {
            Ok(()) => self.transparency.startup_repaint = self.transparency.value != 0,
            Err(error) => self.message = Some(format!("Cannot restore window transparency: {error}")),
        }
    }

    pub(crate) fn transparency_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.transparency.dialog.take() else { return };
        let mut accept = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("transparency_dialog")).show(ctx, |ui| {
            ui.heading("Transparency");
            ui.add_space(8.0);
            if ui.add(egui::Slider::new(&mut dialog.value, 0..=MAX_TRANSPARENCY)
                .text("Transparency").suffix("%")).changed()
            {
                match self.transparency.apply(dialog.value) {
                    Ok(()) => dialog.error = None,
                    Err(error) => {
                        dialog.value = self.transparency.value;
                        dialog.error = Some(format!("Cannot change window transparency: {error}"));
                    }
                }
            }
            if let Some(error) = &dialog.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                accept = ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        cancel |= response.should_close();
        if cancel {
            match self.transparency.apply(dialog.original) {
                Ok(()) => {
                    if let Some(id) = dialog.previous_focus {
                        ctx.memory_mut(|memory| memory.request_focus(id));
                    }
                    return;
                }
                Err(error) => dialog.error = Some(format!("Cannot restore window transparency: {error}")),
            }
        } else if accept {
            match self.transparency.save() {
                Ok(()) => {
                    if let Some(id) = dialog.previous_focus {
                        ctx.memory_mut(|memory| memory.request_focus(id));
                    }
                    return;
                }
                Err(error) => dialog.error = Some(format!("Cannot save window transparency: {error}")),
            }
        }
        self.transparency.dialog = Some(dialog);
    }
}

fn load_transparency(path: &Path) -> io::Result<u8> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    text.trim().parse::<u8>().ok().filter(|value| *value <= MAX_TRANSPARENCY)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid transparency setting"))
}

fn save_transparency(path: &Path, value: u8) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or_else(|| io::Error::other("Invalid settings path"))?;
    std::fs::create_dir_all(parent)?;
    let temp = parent.join(format!(
        "transparency-{}-{}.tmp", std::process::id(), NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let mut created = false;
    let result = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
        created = true;
        write!(file, "{value}")?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() && created {
        if let Err(cleanup) = std::fs::remove_file(&temp) {
            return Err(io::Error::other(format!("{}; cannot remove temporary settings file: {cleanup}", result.unwrap_err())));
        }
    }
    result
}

fn set_window_transparency(hwnd: isize, transparency: u8) -> io::Result<()> {
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    unsafe {
        SetLastError(0);
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        if style == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                return Err(error);
            }
        }
        let layered = WS_EX_LAYERED as i32;
        if style & layered == 0 {
            if transparency == 0 {
                return Ok(());
            }
            SetLastError(0);
            if SetWindowLongW(hwnd, GWL_EXSTYLE, style | layered) == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(0) {
                    return Err(error);
                }
            }
        }
        let alpha = ((u32::from(100 - transparency) * 255 + 50) / 100) as u8;
        if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 {
            let error = io::Error::last_os_error();
            if style & layered == 0 {
                SetLastError(0);
                if SetWindowLongW(hwnd, GWL_EXSTYLE, style) == 0 {
                    let rollback = io::Error::last_os_error();
                    if rollback.raw_os_error() != Some(0) {
                        return Err(io::Error::other(format!("{error}; cannot restore window style: {rollback}")));
                    }
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetLayeredWindowAttributes,
    };

    struct TestWindow(HWND);

    impl TestWindow {
        fn new() -> Self {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let hwnd = unsafe {
                CreateWindowExW(
                    0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 100, 100,
                    std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null(), "{}", io::Error::last_os_error());
            Self(hwnd)
        }

        fn alpha(&self) -> u8 {
            let mut alpha = 0;
            let mut flags = 0;
            assert_ne!(unsafe {
                GetLayeredWindowAttributes(self.0, std::ptr::null_mut(), &mut alpha, &mut flags)
            }, 0);
            assert_eq!(flags, LWA_ALPHA);
            alpha
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            assert_ne!(unsafe { DestroyWindow(self.0) }, 0);
        }
    }

    fn temp_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "rusted-transparency-test-{}-{}.txt", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ))
    }

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        }, |ui| app.transparency_ui(ui.ctx()));
        output.textures_delta.clear();
        output
    }

    fn click(ctx: &egui::Context, app: &mut App, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, app, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(ctx, app, vec![button(false)]);
    }

    fn label(output: &egui::FullOutput, text: &str) -> egui::Pos2 {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(galley) if galley.galley.job.text == text =>
                Some(galley.pos + galley.galley.rect.center().to_vec2()),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing label {text}"))
    }

    #[test]
    fn transparency_setting_round_trips_and_rejects_invalid_values() {
        let path = temp_path();
        assert_eq!(load_transparency(&path).unwrap(), 0);
        save_transparency(&path, 37).unwrap();
        assert_eq!(load_transparency(&path).unwrap(), 37);
        save_transparency(&path, 95).unwrap();
        assert_eq!(load_transparency(&path).unwrap(), 95);
        std::fs::write(&path, "96").unwrap();
        assert_eq!(load_transparency(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        std::fs::write(&path, "broken").unwrap();
        assert_eq!(load_transparency(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn transparency_native_alpha_and_style_recovery() {
        let window = TestWindow::new();
        let mut state = Transparency::new();
        state.hwnd = Some(window.0 as isize);
        state.apply(50).unwrap();
        assert_eq!(window.alpha(), 128);
        unsafe {
            let style = GetWindowLongW(window.0, GWL_EXSTYLE);
            SetWindowLongW(window.0, GWL_EXSTYLE, style & !(WS_EX_LAYERED as i32));
        }
        state.ensure_applied().unwrap();
        assert_eq!(window.alpha(), 128);
        state.apply(0).unwrap();
        assert_eq!(window.alpha(), 255);
    }

    #[test]
    fn transparency_dialog_cancel_ok_and_save_failure() {
        let window = TestWindow::new();
        let path = temp_path();
        save_transparency(&path, 20).unwrap();
        let mut app = crate::tests::test_app();
        app.transparency.path = Some(path.clone());
        app.init_transparency(window.0 as isize);
        assert_eq!(window.alpha(), 204);
        let ctx = egui::Context::default();
        app.transparency.open(&ctx);
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        let rail = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if (rect.rect.width() - 100.0).abs() < 0.1
                && (rect.rect.height() - 8.0).abs() < 0.1 => Some(rect.rect),
            _ => None,
        }).expect("slider rail");
        click(&ctx, &mut app, egui::pos2(rail.left() + rail.width() * 0.8, rail.center().y));
        let preview = app.transparency.value;
        assert!(preview > 60);
        assert_eq!(window.alpha(), ((u32::from(100 - preview) * 255 + 50) / 100) as u8);
        assert_eq!(load_transparency(&path).unwrap(), 20);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "Cancel"));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(window.alpha(), 204);
        assert_eq!(load_transparency(&path).unwrap(), 20);

        app.transparency.open(&ctx);
        app.transparency.apply(45).unwrap();
        app.transparency.dialog.as_mut().unwrap().value = 45;
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "OK"));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(load_transparency(&path).unwrap(), 45);

        app.transparency.open(&ctx);
        app.transparency.apply(75).unwrap();
        app.transparency.dialog.as_mut().unwrap().value = 75;
        app.transparency.path = Some(path.join("unwritable"));
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "OK"));
        assert!(app.transparency.dialog.as_ref().unwrap().error.is_some());
        assert_eq!(load_transparency(&path).unwrap(), 45);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "Cancel"));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(window.alpha(), 140);

        app.transparency.open(&ctx);
        app.transparency.apply(80).unwrap();
        app.transparency.dialog.as_mut().unwrap().value = 80;
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(app.transparency.dialog.is_none());
        assert_eq!(window.alpha(), 140);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn transparency_dialog_blocks_editor_input_and_restores_focus() {
        let window = TestWindow::new();
        let mut app = crate::tests::test_app();
        app.transparency.hwnd = Some(window.0 as isize);
        let ctx = egui::Context::default();
        let run = |app: &mut App, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            }, |ui| {
                app.editor_ui(ui);
                app.transparency_ui(ui.ctx());
            });
            output.textures_delta.clear();
        };
        run(&mut app, vec![]);
        let focused = ctx.memory(|memory| memory.focused()).expect("editor focus");
        app.focus_editor = false;
        app.transparency.open(&ctx);
        run(&mut app, vec![egui::Event::Text("unexpected".into())]);
        assert_eq!(app.tabs[0].text, "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij");
        run(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(app.transparency.dialog.is_none());
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(focused));
    }
}
