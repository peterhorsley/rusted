use crate::settings::recent_file;
use eframe::egui;
use std::io;
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/backgrounds.rs"));

pub(crate) struct Background {
    selected: Option<&'static str>,
    texture: Option<egui::TextureHandle>,
    path: Option<PathBuf>,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            selected: None,
            texture: None,
            path: recent_file().map(|path| path.with_file_name("background.txt")),
        }
    }
}

pub(crate) fn friendly_name(name: &str) -> String {
    let name = name.strip_prefix("background-").unwrap_or(name);
    let name = name.strip_suffix(".jpg").unwrap_or(name).replace('-', " ").to_lowercase();
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl Background {
    pub(crate) fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    fn set(&mut self, ctx: &egui::Context, name: Option<&str>) -> Result<(), String> {
        let Some(name) = name else {
            self.selected = None;
            self.texture = None;
            return Ok(());
        };
        let &(name, bytes) = BACKGROUNDS.iter().find(|(candidate, _)| *candidate == name)
            .ok_or_else(|| format!("Unknown background: {name}"))?;
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
            .map_err(|error| format!("Cannot load {name}: {error}"))?
            .into_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        self.selected = Some(name);
        self.texture = Some(texture);
        Ok(())
    }

    pub(crate) fn restore(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let path = self.path.as_deref().ok_or("Cannot determine the application settings directory")?;
        let name = load_selection(path).map_err(|error| error.to_string())?;
        self.set(ctx, name.as_deref())
    }

    pub(crate) fn select(&mut self, ctx: &egui::Context, name: Option<&str>) -> Result<(), String> {
        self.set(ctx, name)?;
        let path = self.path.as_deref().ok_or("Cannot determine the application settings directory")?;
        save_selection(path, name).map_err(|error| error.to_string())
    }

    pub(crate) fn paint(&self, ui: &egui::Ui) {
        let Some(texture) = &self.texture else { return };
        let canvas = ui.ctx().content_rect();
        let clip = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if !canvas.is_positive() || !clip.is_positive() {
            return;
        }
        let size = texture.size_vec2();
        let scale = (canvas.width() / size.x).max(canvas.height() / size.y);
        let rect = egui::Rect::from_center_size(canvas.center(), size * scale);
        ui.painter().with_clip_rect(clip).image(
            texture.id(), rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}

fn save_selection(path: &Path, name: Option<&str>) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Invalid settings path"))?;
    std::fs::create_dir_all(parent)?;
    std::fs::write(path, name.unwrap_or(""))
}

fn load_selection(path: &Path) -> io::Result<Option<String>> {
    let value = match std::fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let name = value.trim_end_matches(['\r', '\n']);
    Ok((!name.is_empty()).then(|| name.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn background_assets_names_selection_and_persistence() {
        let ctx = egui::Context::default();
        let mut background = Background::default();
        let path = std::env::temp_dir().join(format!(
            "rusted-background-test-{}-{}.txt", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        background.path = Some(path.clone());
        assert_eq!(load_selection(&path).unwrap(), None);
        assert_eq!(friendly_name("background-dark-blue.jpg"), "Dark blue");
        assert_eq!(friendly_name("background-pixel-forest.jpg"), "Pixel forest");
        for &(name, _) in BACKGROUNDS {
            background.select(&ctx, Some(name)).unwrap();
            assert_eq!(background.selected(), Some(name));
            let mut restored = Background::default();
            restored.path = Some(path.clone());
            restored.restore(&ctx).unwrap();
            assert_eq!(restored.selected(), Some(name));
        }
        let previous = background.selected();
        assert!(background.set(&ctx, Some("background-missing.jpg")).is_err());
        assert_eq!(background.selected(), previous);
        std::fs::write(&path, "background-missing.jpg").unwrap();
        assert!(background.restore(&ctx).is_err());
        assert_eq!(background.selected(), previous);
        background.path = Some(path.join("cannot-save"));
        assert!(background.select(&ctx, None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "background-missing.jpg");
        background.path = Some(path.clone());
        background.select(&ctx, None).unwrap();
        assert!(background.texture.is_none());
        assert_eq!(load_selection(&path).unwrap(), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn background_menu_selects_and_clears_an_image() {
        let ctx = egui::Context::default();
        let mut app = crate::tests::test_app();
        let path = std::env::temp_dir().join(format!(
            "rusted-background-menu-{}-{}.txt", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        app.background.path = Some(path.clone());
        let run = |app: &mut crate::app::App, events| {
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            }, |ui| app.menu_bar(ui));
            output.textures_delta.clear();
            output
        };
        let label = |output: &egui::FullOutput, target: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == target =>
                    Some(text.pos + text.galley.rect.center().to_vec2()),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing menu label {target}"))
        };
        let click = |app: &mut crate::app::App, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            run(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            run(app, vec![button(false)]);
            run(app, vec![])
        };
        let output = run(&mut app, vec![]);
        let output = click(&mut app, label(&output, "Program"));
        let output = click(&mut app, label(&output, "Background"));
        for &(name, _) in BACKGROUNDS {
            label(&output, &friendly_name(name));
        }
        let (name, _) = BACKGROUNDS.first().expect("a background asset is required for this test");
        click(&mut app, label(&output, &friendly_name(name)));
        assert_eq!(app.background.selected(), Some(*name));
        assert_eq!(load_selection(&path).unwrap().as_deref(), Some(*name));
        let output = run(&mut app, vec![]);
        let output = click(&mut app, label(&output, "Program"));
        let output = click(&mut app, label(&output, "Background"));
        click(&mut app, label(&output, "None"));
        assert_eq!(app.background.selected(), None);
        assert_eq!(load_selection(&path).unwrap(), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn background_fills_window_and_is_clipped_to_both_views() {
        let (name, _) = BACKGROUNDS.first().expect("a background asset is required for this test");
        for wrapped in [false, true] {
            for size in [egui::vec2(800.0, 600.0), egui::vec2(350.0, 800.0)] {
                let ctx = egui::Context::default();
                let mut app = crate::tests::test_app();
                app.background.set(&ctx, Some(name)).unwrap();
                let texture = app.background.texture.as_ref().unwrap();
                let texture_id = texture.id();
                let aspect = texture.size_vec2().x / texture.size_vec2().y;
                app.tabs[0].word_wrap = wrapped;
                app.tabs[0].filter_text = "abc".into();
                app.apply_search();
                for _ in 0..2 {
                    let mut filter_rect = egui::Rect::NOTHING;
                    let mut editor_rect = egui::Rect::NOTHING;
                    let mut output = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    }, |ui| {
                        egui::Panel::top("test_background_menu").show(ui, |ui| { ui.label("Menu"); });
                        filter_rect = egui::Panel::bottom("test_background_filter")
                            .exact_size(240.0).show(ui, |ui| app.filter_ui(ui)).response.rect;
                        editor_rect = egui::CentralPanel::default().show(ui, |ui| app.editor_ui(ui)).response.rect;
                    });
                    let images: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                        egui::Shape::Mesh(mesh) if mesh.texture_id == texture_id => Some((shape.clip_rect, mesh)),
                        _ => None,
                    }).collect();
                    assert_eq!(images.len(), 2);
                    for (clip, mesh) in &images {
                        assert!(filter_rect.contains_rect(*clip) || editor_rect.contains_rect(*clip), "{clip:?}");
                        let min = mesh.vertices.iter().fold(egui::pos2(f32::INFINITY, f32::INFINITY), |min, vertex| min.min(vertex.pos));
                        let max = mesh.vertices.iter().fold(egui::pos2(f32::NEG_INFINITY, f32::NEG_INFINITY), |max, vertex| max.max(vertex.pos));
                        let rect = egui::Rect::from_min_max(min, max);
                        assert!(rect.contains_rect(egui::Rect::from_min_size(egui::Pos2::ZERO, size)));
                        assert!((rect.width() / rect.height() - aspect).abs() < 0.001);
                        assert!(rect.center().distance(egui::pos2(size.x / 2.0, size.y / 2.0)) < 0.01);
                    }
                    assert!(filter_rect.contains_rect(images[0].0));
                    assert!(editor_rect.contains_rect(images[1].0));
                    for shape in &output.shapes {
                        if let egui::Shape::Text(text) = &shape.shape {
                            if ["Menu", "Find:", "Replace:"].contains(&text.galley.job.text.as_str()) {
                                let pos = text.pos + text.galley.rect.center().to_vec2();
                                assert!(images.iter().all(|(clip, _)| !clip.contains(pos)));
                            }
                        }
                    }
                    output.textures_delta.clear();
                }
            }
        }
    }
}
