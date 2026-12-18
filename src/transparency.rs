use crate::app::App;
use crate::settings::recent_file;
use eframe::egui;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_TRANSPARENCY: u8 = 95;

pub(crate) struct Transparency {
    path: Option<PathBuf>,
    value: u8,
    pub(crate) dialog: Option<TransparencyDialog>,
}

pub(crate) struct TransparencyDialog {
    original: u8,
    value: u8,
    error: Option<String>,
}

impl Transparency {
    pub(crate) fn new() -> Self {
        Self {
            path: recent_file().map(|path| path.with_file_name("transparency.txt")),
            value: 0,
            dialog: None,
        }
    }

    pub(crate) fn open(&mut self) {
        if self.dialog.is_none() {
            self.dialog = Some(TransparencyDialog {
                original: self.value,
                value: self.value,
                error: None,
            });
        }
    }

    pub(crate) fn opacity(&self) -> u8 {
        ((u32::from(100 - self.value) * 255 + 50) / 100) as u8
    }

    #[cfg(test)]
    pub(crate) fn set_for_test(&mut self, value: u8) {
        self.value = value;
    }

    fn save(&self) -> io::Result<()> {
        let path = self.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))?;
        save_transparency(path, self.value)
    }

}

impl App {
    pub(crate) fn init_transparency(&mut self) {
        let loaded = self.transparency.path.as_deref()
            .ok_or_else(|| io::Error::other("Cannot determine the application settings directory"))
            .and_then(load_transparency);
        match loaded {
            Ok(value) => self.transparency.value = value,
            Err(error) => {
                let error = format!("Cannot restore background transparency: {error}");
                self.message = Some(match self.message.take() {
                    Some(message) => format!("{message}; {error}"),
                    None => error,
                });
            }
        }
    }

    pub(crate) fn transparency_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.transparency.dialog.take() else { return };
        let mut accept = false;
        let mut cancel = false;
        let mut open = true;
        egui::Window::new("Transparency")
            .id(egui::Id::unique("transparency_dialog"))
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width(240.0)
            .show(ctx, |ui| {
                ui.spacing_mut().slider_width = ui.available_width();
                if ui.add(egui::Slider::new(&mut dialog.value, 0..=MAX_TRANSPARENCY)
                    .show_value(false)).changed()
                {
                    self.transparency.value = dialog.value;
                    dialog.error = None;
                    ctx.request_repaint();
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
        cancel |= !open || ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if cancel {
            self.transparency.value = dialog.original;
            ctx.request_repaint();
            return;
        } else if accept {
            match self.transparency.save() {
                Ok(()) => return,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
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
    fn transparency_converts_to_view_opacity() {
        let mut state = Transparency::new();
        assert_eq!(state.opacity(), 255);
        state.value = 50;
        assert_eq!(state.opacity(), 128);
        state.value = 95;
        assert_eq!(state.opacity(), 13);
    }

    #[test]
    fn transparency_dialog_cancel_ok_and_save_failure() {
        let path = temp_path();
        save_transparency(&path, 20).unwrap();
        let mut app = crate::tests::test_app();
        app.transparency.path = Some(path.clone());
        app.init_transparency();
        assert_eq!(app.transparency.opacity(), 204);
        let ctx = egui::Context::default();
        app.transparency.open();
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        let rail = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if (rect.rect.height() - 8.0).abs() < 0.1
                && rect.rect.width() > 200.0 => Some(rect.rect),
            _ => None,
        }).expect("slider rail");
        let dialog_rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique("transparency_dialog"))).unwrap();
        assert!(rail.left() - dialog_rect.left() < 20.0);
        assert!(dialog_rect.right() - rail.right() < 20.0);
        assert_eq!(output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Transparency"
        )).count(), 1);
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "20%"
                || text.galley.job.text == "20"
        )));
        click(&ctx, &mut app, egui::pos2(rail.left() + rail.width() * 0.8, rail.center().y));
        let preview = app.transparency.value;
        assert!(preview > 60);
        assert_eq!(app.transparency.opacity(), ((u32::from(100 - preview) * 255 + 50) / 100) as u8);
        assert_eq!(load_transparency(&path).unwrap(), 20);
        app.transparency.open();
        assert_eq!(app.transparency.dialog.as_ref().unwrap().value, preview);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "Cancel"));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(app.transparency.opacity(), 204);
        assert_eq!(load_transparency(&path).unwrap(), 20);

        app.transparency.open();
        app.transparency.value = 45;
        app.transparency.dialog.as_mut().unwrap().value = 45;
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, label(&output, "OK"));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(load_transparency(&path).unwrap(), 45);

        app.transparency.open();
        app.transparency.value = 75;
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
        assert_eq!(app.transparency.opacity(), 140);

        app.transparency.open();
        app.transparency.value = 80;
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
        assert_eq!(app.transparency.opacity(), 140);

        app.transparency.open();
        app.transparency.value = 80;
        app.transparency.dialog.as_mut().unwrap().value = 80;
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique("transparency_dialog"))).unwrap();
        click(&ctx, &mut app, egui::pos2(rect.right() - 12.0, rect.top() + 12.0));
        assert!(app.transparency.dialog.is_none());
        assert_eq!(app.transparency.opacity(), 140);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn transparency_dialog_leaves_editor_interactive_without_dimming() {
        let mut app = crate::tests::test_app();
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
            output
        };
        run(&mut app, vec![]);
        app.transparency.open();
        let output = run(&mut app, vec![]);
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect)
                if rect.rect.contains_rect(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)))
                    && rect.fill.a() > 0
        )));
        let pos = egui::pos2(40.0, 20.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(pos), button(true)]);
        run(&mut app, vec![button(false)]);
        run(&mut app, vec![egui::Event::Text("typed".into())]);
        assert!(app.tabs[0].text.to_string().contains("typed"));
        assert!(app.transparency.dialog.is_some());
    }
}
