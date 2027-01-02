use eframe::egui;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const MAX_RECENT: usize = 10;

#[cfg(windows)]
fn load_enabled(path: &Path, description: &str) -> io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    match text.trim() {
        "enabled" => Ok(true),
        "disabled" => Ok(false),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, format!("Invalid {description} setting"))),
    }
}

#[cfg(windows)]
pub(crate) fn load_auto_update(path: &Path) -> io::Result<bool> {
    load_enabled(path, "update check")
}

#[cfg(windows)]
pub(crate) fn load_shell_menu(path: &Path) -> io::Result<bool> {
    load_enabled(path, "File Explorer menu")
}

#[cfg(windows)]
pub(crate) fn save_auto_update(path: &Path, enabled: bool) -> io::Result<()> {
    save_shell_menu(path, enabled)
}

#[cfg(windows)]
pub(crate) fn save_shell_menu(path: &Path, enabled: bool) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Invalid settings path"))?;
    std::fs::create_dir_all(parent)?;
    std::fs::write(path, if enabled { "enabled" } else { "disabled" })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum UnsavedEdits {
    #[default]
    AutoDiscard,
    PromptToSave,
}

pub(crate) fn load_unsaved_edits(path: &Path) -> io::Result<UnsavedEdits> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(UnsavedEdits::default()),
        Err(error) => return Err(error),
    };
    match text.trim() {
        "auto_discard" => Ok(UnsavedEdits::AutoDiscard),
        "prompt_to_save" => Ok(UnsavedEdits::PromptToSave),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid unsaved edits setting")),
    }
}

pub(crate) fn save_unsaved_edits(path: &Path, choice: UnsavedEdits) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Invalid settings path"))?;
    std::fs::create_dir_all(parent)?;
    std::fs::write(path, match choice {
        UnsavedEdits::AutoDiscard => "auto_discard",
        UnsavedEdits::PromptToSave => "prompt_to_save",
    })
}

pub(crate) fn recent_file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        Some(PathBuf::from(x))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
    }?;
    Some(base.join("rusted").join("recent.txt"))
}

pub(crate) fn load_recent() -> Vec<PathBuf> {
    recent_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| s.lines().filter(|l| !l.is_empty()).map(PathBuf::from).take(MAX_RECENT).collect())
        .unwrap_or_default()
}

pub(crate) struct ZoomState {
    path: Option<PathBuf>,
    last_seen: f32,
    restore_pending: Option<f32>,
}

impl ZoomState {
    pub(crate) fn load(ctx: &egui::Context, path: Option<PathBuf>) -> (Self, Option<String>) {
        let mut state = Self { path, last_seen: ctx.zoom_factor(), restore_pending: None };
        let result = state.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_zoom);
        match result {
            Ok(Some(zoom)) => {
                if zoom != state.last_seen {
                    ctx.set_zoom_factor(zoom);
                    state.restore_pending = Some(zoom);
                }
                state.last_seen = zoom;
                (state, None)
            }
            Ok(None) => (state, None),
            Err(error) => (state, Some(format!("Cannot restore UI zoom: {error}"))),
        }
    }

    pub(crate) fn update(&mut self, ctx: &egui::Context) -> io::Result<()> {
        let zoom = ctx.zoom_factor();
        if let Some(pending) = self.restore_pending {
            if zoom != pending {
                return Ok(());
            }
            self.restore_pending = None;
        }
        if zoom == self.last_seen {
            return Ok(());
        }
        self.last_seen = zoom;
        let path = self.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, zoom.to_string())
    }
}

fn load_zoom(path: &Path) -> io::Result<Option<f32>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let zoom = text.trim().parse::<f32>()
        .ok().filter(|zoom| zoom.is_finite() && (0.2..=5.0).contains(zoom))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid UI zoom setting"))?;
    Ok(Some(zoom))
}

pub(crate) struct WindowState {
    pub(crate) pos: Option<egui::Pos2>,
    pub(crate) size: egui::Vec2,
    pub(crate) maximized: bool,
}

pub(crate) fn update_window_state(
    window: &mut WindowState, viewport: &egui::ViewportInfo, zoom: f32, previous_zoom: &mut Option<f32>,
) -> bool {
    // Viewport geometry may still use the previous scale on the first frame after a zoom.
    if *previous_zoom != Some(zoom) {
        *previous_zoom = Some(zoom);
        return true;
    }
    if viewport.minimized.unwrap_or(false) {
        return false;
    }
    window.maximized = viewport.maximized.unwrap_or(false);
    if !window.maximized {
        if let (Some(inner), Some(outer)) = (viewport.inner_rect, viewport.outer_rect) {
            window.size = inner.size() * zoom;
            window.pos = Some((outer.min.to_vec2() * zoom).to_pos2());
        }
    }
    false
}

pub(crate) fn window_file() -> Option<PathBuf> {
    recent_file().map(|f| f.with_file_name("window.txt"))
}

pub(crate) fn load_light_theme() -> bool {
    recent_file()
        .and_then(|f| std::fs::read_to_string(f.with_file_name("theme.txt")).ok())
        .is_some_and(|s| s.trim() == "light")
}

pub(crate) fn save_light_theme(light: bool) {
    let Some(f) = recent_file().map(|f| f.with_file_name("theme.txt")) else { return };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(f, if light { "light" } else { "dark" });
}

pub(crate) fn theme_visuals(light: bool) -> egui::Visuals {
    if light { egui::Visuals::light() } else { egui::Visuals::dark() }
}

pub(crate) fn load_window() -> Option<WindowState> {
    let s = std::fs::read_to_string(window_file()?).ok()?;
    let v: Vec<f32> = s.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    if v.len() != 5 || v[2] < 200.0 || v[3] < 150.0 || v.iter().any(|x| !x.is_finite()) {
        return None;
    }
    // Reject positions that are clearly off any screen (e.g. minimized sentinel values).
    let pos = (v[0] > -10000.0 && v[1] > -10000.0 && v[0] < 20000.0 && v[1] < 20000.0)
        .then(|| egui::pos2(v[0], v[1]));
    Some(WindowState { pos, size: egui::vec2(v[2], v[3]), maximized: v[4] != 0.0 })
}

pub(crate) fn save_window(w: &WindowState) {
    let Some(f) = window_file() else { return };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let p = w.pos.unwrap_or(egui::pos2(-99999.0, -99999.0));
    let _ = std::fs::write(
        f,
        format!("{} {} {} {} {}", p.x, p.y, w.size.x, w.size.y, w.maximized as u8),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, zoom: &mut ZoomState, events: Vec<egui::Event>) -> io::Result<()> {
        let mut result = Ok(());
        let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            result = zoom.update(ui.ctx());
        });
        output.textures_delta.clear();
        result
    }

    #[test]
    fn ui_zoom_persists_shortcuts_and_restores_across_contexts() {
        let dir = std::env::temp_dir().join(format!(
            "rusted-zoom-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let path = dir.join("zoom.txt");
        let ctx = egui::Context::default();
        let (mut zoom, error) = ZoomState::load(&ctx, Some(path.clone()));
        assert!(error.is_none());
        frame(&ctx, &mut zoom, vec![]).unwrap();
        let shortcut = |key| egui::Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND,
        };
        frame(&ctx, &mut zoom, vec![shortcut(egui::Key::Plus)]).unwrap();
        frame(&ctx, &mut zoom, vec![]).unwrap();
        assert_eq!(load_zoom(&path).unwrap(), Some(1.1));
        frame(&ctx, &mut zoom, vec![shortcut(egui::Key::Plus)]).unwrap();
        frame(&ctx, &mut zoom, vec![]).unwrap();
        assert_eq!(load_zoom(&path).unwrap(), Some(1.2));

        let restored = egui::Context::default();
        let (mut zoom, error) = ZoomState::load(&restored, Some(path.clone()));
        assert!(error.is_none());
        frame(&restored, &mut zoom, vec![]).unwrap();
        assert_eq!(restored.zoom_factor(), 1.2);
        assert_eq!(load_zoom(&path).unwrap(), Some(1.2));
        frame(&restored, &mut zoom, vec![shortcut(egui::Key::Minus)]).unwrap();
        frame(&restored, &mut zoom, vec![]).unwrap();
        assert_eq!(load_zoom(&path).unwrap(), Some(1.1));
        frame(&restored, &mut zoom, vec![shortcut(egui::Key::Num0)]).unwrap();
        frame(&restored, &mut zoom, vec![]).unwrap();
        assert_eq!(load_zoom(&path).unwrap(), Some(1.0));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn ui_zoom_reports_invalid_settings_and_write_failures() {
        let path = std::env::temp_dir().join(format!(
            "rusted-invalid-zoom-{}-{}.txt", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        for invalid in ["NaN", "0", "6", "invalid"] {
            std::fs::write(&path, invalid).unwrap();
            let ctx = egui::Context::default();
            let (_, error) = ZoomState::load(&ctx, Some(path.clone()));
            assert!(error.is_some(), "{invalid}");
        }
        std::fs::remove_file(&path).unwrap();
        let ctx = egui::Context::default();
        let (mut zoom, _) = ZoomState::load(&ctx, None);
        ctx.set_zoom_factor(1.5);
        assert!(frame(&ctx, &mut zoom, vec![]).is_err());
    }

    #[test]
    fn window_geometry_is_saved_independently_of_ui_zoom() {
        let mut window = WindowState { pos: None, size: egui::Vec2::ZERO, maximized: false };
        let viewport = egui::ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(egui::pos2(60.0, 100.0), egui::vec2(800.0, 600.0))),
            outer_rect: Some(egui::Rect::from_min_size(egui::pos2(50.0, 90.0), egui::vec2(820.0, 640.0))),
            ..Default::default()
        };
        let mut previous_zoom = None;
        assert!(update_window_state(&mut window, &viewport, 1.5, &mut previous_zoom));
        assert!(!update_window_state(&mut window, &viewport, 1.5, &mut previous_zoom));
        assert_eq!(window.size, egui::vec2(1200.0, 900.0));
        assert_eq!(window.pos, Some(egui::pos2(75.0, 135.0)));
        let maximized = egui::ViewportInfo { maximized: Some(true), ..viewport };
        assert!(update_window_state(&mut window, &maximized, 2.0, &mut previous_zoom));
        assert!(!update_window_state(&mut window, &maximized, 2.0, &mut previous_zoom));
        assert!(window.maximized);
        assert_eq!(window.size, egui::vec2(1200.0, 900.0));
    }
}
