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
        if BACKGROUNDS.is_empty() {
            return Ok(());
        }
        let path = self.path.as_deref().ok_or("Cannot determine the application settings directory")?;
        let name = load_selection(path).map_err(|error| error.to_string())?;
        self.set(ctx, name.as_deref())
    }

    pub(crate) fn select(&mut self, ctx: &egui::Context, name: Option<&str>) -> Result<(), String> {
        self.set(ctx, name)?;
        let path = self.path.as_deref().ok_or("Cannot determine the application settings directory")?;
        save_selection(path, name).map_err(|error| error.to_string())
    }

    pub(crate) fn paint(
        &self, ui: &egui::Ui, opacity: u8, surround: Option<egui::layers::ShapeIdx>, margin: egui::Vec2,
    ) {
        let canvas = ui.ctx().content_rect();
        let clip = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if let Some(index) = surround {
            let outer = ui.max_rect().expand2(margin).intersect(ui.clip_rect());
            let hole = clip.intersect(outer);
            let color = ui.visuals().panel_fill;
            let rectangles = if hole.is_positive() {
                vec![
                    egui::Rect::from_min_max(outer.min, egui::pos2(outer.right(), hole.top())),
                    egui::Rect::from_min_max(egui::pos2(outer.left(), hole.bottom()), outer.max),
                    egui::Rect::from_min_max(egui::pos2(outer.left(), hole.top()), egui::pos2(hole.left(), hole.bottom())),
                    egui::Rect::from_min_max(egui::pos2(hole.right(), hole.top()), egui::pos2(outer.right(), hole.bottom())),
                ]
            } else {
                vec![outer]
            };
            ui.painter().set(index, egui::Shape::Vec(rectangles.into_iter()
                .filter(|rect| rect.is_positive())
                .map(|rect| egui::Shape::rect_filled(rect, 0.0, color)).collect()));
        }
        if !canvas.is_positive() || !clip.is_positive() {
            return;
        }
        let Some(texture) = &self.texture else {
            if opacity < 255 {
                let [r, g, b, _] = ui.visuals().panel_fill.to_array();
                ui.painter().rect_filled(clip, 0.0, egui::Color32::from_rgba_unmultiplied(r, g, b, opacity));
            }
            return;
        };
        let size = texture.size_vec2();
        let scale = (canvas.width() / size.x).max(canvas.height() / size.y);
        let rect = egui::Rect::from_center_size(canvas.center(), size * scale);
        ui.painter().with_clip_rect(clip).image(
            texture.id(), rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::from_white_alpha(opacity),
        );
    }
}

pub(crate) fn begin_view(ui: &egui::Ui, opacity: u8) -> Option<egui::layers::ShapeIdx> {
    (opacity < 255).then(|| ui.painter().add(egui::Shape::Noop))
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
        if BACKGROUNDS.is_empty() {
            background.restore(&ctx).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "background-missing.jpg");
        } else {
            assert!(background.restore(&ctx).is_err());
        }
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
    fn background_menu_reflects_available_images() {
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
        if BACKGROUNDS.is_empty() {
            assert!(!output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Background"
            )));
            return;
        }
        let output = click(&mut app, label(&output, "Background"));
        for (index, &(name, _)) in BACKGROUNDS.iter().enumerate() {
            label(&output, &crate::menu_keyboard::entry_label(index, &friendly_name(name)).0);
        }
        let (name, _) = BACKGROUNDS.first().expect("a background asset is required for this test");
        click(&mut app, label(&output, &crate::menu_keyboard::entry_label(0, &friendly_name(name)).0));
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
        for wrapped in [false, true] {
            for size in [egui::vec2(800.0, 600.0), egui::vec2(350.0, 800.0)] {
                let ctx = egui::Context::default();
                let mut app = crate::tests::test_app();
                app.background.texture = Some(ctx.load_texture(
                    "test-background", egui::ColorImage::filled([8, 4], egui::Color32::WHITE),
                    egui::TextureOptions::LINEAR,
                ));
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

    #[cfg(windows)]
    #[test]
    fn panel_seams_cover_physical_pixels_at_fractional_zoom() {
        fn opaque_at(primitives: &[egui::ClippedPrimitive], point: egui::Pos2) -> bool {
            primitives.iter().any(|primitive| {
                if !primitive.clip_rect.contains(point) {
                    return false;
                }
                let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else { return false };
                mesh.indices.chunks_exact(3).any(|indices| {
                    let a = mesh.vertices[indices[0] as usize];
                    let b = mesh.vertices[indices[1] as usize];
                    let c = mesh.vertices[indices[2] as usize];
                    if [a.color.a(), b.color.a(), c.color.a()] != [255; 3] {
                        return false;
                    }
                    let cross = |a: egui::Pos2, b: egui::Pos2| {
                        let edge = b - a;
                        let offset = point - a;
                        edge.x * offset.y - edge.y * offset.x
                    };
                    let sides = [cross(a.pos, b.pos), cross(b.pos, c.pos), cross(c.pos, a.pos)];
                    sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
                })
            })
        }

        for zoom in [0.7, 1.0, 1.3, 1.7, 2.4, 5.0] {
            for browser in [false, true] {
                let ctx = egui::Context::default();
                ctx.set_zoom_factor(zoom);
                let mut app = crate::tests::test_app();
                app.transparency.set_for_test(50);
                if browser {
                    app.browser = Some(crate::app::Browser::new(
                        crate::app::BrowserMode::Open, std::env::temp_dir(), String::new(),
                    ));
                }
                let mut output = None;
                for _ in 0..2 {
                    let mut frame = ctx.run_ui(egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 700.0))),
                        ..Default::default()
                    }, |ui| app.show_ui(ui));
                    frame.textures_delta.clear();
                    output = Some(frame);
                }
                let output = output.unwrap();
                let fill = ctx.style_of(ctx.theme()).visuals.panel_fill;
                let menu = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == fill && rect.rect.top() == 0.0 && rect.rect.width() > 600.0 =>
                        Some((rect.rect.bottom(), shape.clip_rect.bottom())),
                    _ => None,
                }).unwrap();
                let status = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == fill && rect.rect.bottom() == 700.0 && rect.rect.width() > 600.0 =>
                        Some((shape.clip_rect.top(), rect.rect.top())),
                    _ => None,
                }).unwrap();
                let ppp = output.pixels_per_point;
                let primitives = ctx.tessellate(output.shapes, ppp);
                for (start, end) in [menu, status] {
                    let first = (start * ppp).floor() as i32;
                    let last = (end * ppp).ceil() as i32;
                    for pixel in first..last {
                        let point = egui::pos2(700.0, (pixel as f32 + 0.5) / ppp);
                        assert!(opaque_at(&primitives, point),
                            "transparent panel seam: zoom={zoom} browser={browser} point={point:?}");
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn view_transparency_does_not_fade_text_or_other_panels() {
        fn apply_shape(alpha: &mut f32, shape: &egui::Shape, point: egui::Pos2) {
            let source = match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        apply_shape(alpha, shape, point);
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

        for with_image in [false, true] {
            for wrapped in [false, true] {
                for transparency in [50, 95] {
                    let ctx = egui::Context::default();
                    let mut app = crate::tests::test_app();
                    app.transparency.set_for_test(transparency);
                    if with_image {
                        app.background.texture = Some(ctx.load_texture(
                            "test-background", egui::ColorImage::filled([8, 4], egui::Color32::WHITE),
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                    app.tabs[0].word_wrap = wrapped;
                    app.tabs[0].filter_open = true;
                    app.tabs[0].filter_text = "abc".into();
                    app.apply_search();
                    for _ in 0..2 {
                        let mut output = ctx.run_ui(egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 700.0))),
                            ..Default::default()
                        }, |ui| app.show_ui(ui));
                        output.textures_delta.clear();
                        let expected = app.view_opacity();
                        let views: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                            egui::Shape::Rect(rect) if !with_image && rect.fill.a() == expected && rect.rect.width() > 200.0 =>
                                Some(rect.rect.intersect(shape.clip_rect)),
                            egui::Shape::Mesh(mesh) if with_image && mesh.texture_id == app.background.texture.as_ref().unwrap().id() =>
                                Some(shape.clip_rect),
                            _ => None,
                        }).collect();
                        assert_eq!(views.len(), 2, "image={with_image} wrap={wrapped}: {views:?}");
                        for view in views {
                            for point in [
                                egui::pos2(view.right() - 50.0, view.bottom() - 20.0),
                                egui::pos2(view.left() + 10.0, view.bottom() - 20.0),
                            ] {
                                let mut alpha = 0.0;
                                for shape in &output.shapes {
                                    if shape.clip_rect.contains(point) {
                                        apply_shape(&mut alpha, &shape.shape, point);
                                    }
                                }
                                assert!((alpha - f32::from(expected) / 255.0).abs() < 0.01,
                                    "image={with_image} wrap={wrapped} transparency={transparency} point={point:?} alpha={alpha}");
                            }
                        }
                        let find_label = output.shapes.iter().find_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if text.galley.job.text == "Find:" =>
                                Some(text.pos + text.galley.rect.center().to_vec2()),
                            _ => None,
                        }).expect("Find controls");
                        for point in [egui::pos2(700.0, 10.0), egui::pos2(700.0, 690.0), find_label] {
                            let mut alpha = 0.0;
                            for shape in &output.shapes {
                                if shape.clip_rect.contains(point) {
                                    apply_shape(&mut alpha, &shape.shape, point);
                                }
                            }
                            assert!((alpha - 1.0).abs() < 0.01, "control point {point:?}: alpha={alpha}");
                        }
                        let text: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if text.galley.job.text.contains("abcdefghij") => Some(text),
                            _ => None,
                        }).collect();
                        assert!(text.iter().any(|text| text.galley.job.text == "abcdefghij"));
                        assert!(text.iter().any(|text| text.galley.job.text.contains("  abcdefghij")));
                        assert!(text.iter().all(|text| text.galley.job.sections.iter().all(|section| {
                            let color = text.override_text_color.unwrap_or_else(|| {
                                if section.format.color == egui::Color32::PLACEHOLDER {
                                    text.fallback_color
                                } else {
                                    section.format.color
                                }
                            });
                            color.a() == 255
                        })));
                    }
                }
            }
        }
    }
}
