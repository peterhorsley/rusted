use crate::app::*;
use crate::editor::*;
use crate::search::*;
use crate::settings::*;
use eframe::egui::{self, Color32, FontId, Key, RichText, TextEdit};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

pub(crate) fn history_menu(ui: &mut egui::Ui, history: &[String], tooltip: &str) -> Option<String> {
    let mut selected = None;
    ui.add_enabled_ui(!history.is_empty(), |ui| {
        let arrow = egui::Atom::paint(egui::vec2(12.0, 12.0), |ui, args| {
            ui.painter().add(egui::Shape::rotated_triangle(
                egui::Rect::from_center_size(args.rect.center(), egui::vec2(8.0, 6.0)),
                0.0,
                args.fallback_text_color,
            ));
        });
        ui.menu_button(arrow, |ui| {
            for entry in history {
                if ui.button(entry).clicked() {
                    selected = Some(entry.clone());
                    ui.close();
                }
            }
        }).response.on_hover_text(tooltip);
    });
    selected
}

pub(crate) struct ToolbarIcons {
    pub(crate) find: egui::TextureHandle,
    pub(crate) wrap: egui::TextureHandle,
    pub(crate) hidden: egui::TextureHandle,
    pub(crate) tail: egui::TextureHandle,
    pub(crate) format_json: egui::TextureHandle,
}

pub(crate) enum EditAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    DeleteLine,
}

pub(crate) fn clipboard_has_text() -> Result<bool, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    match clipboard.get_text() {
        Ok(text) => Ok(!text.is_empty()),
        Err(arboard::Error::ContentNotAvailable) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

pub(crate) fn load_icon(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Result<egui::TextureHandle, String> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|error| format!("Cannot load {name} icon: {error}"))?
        .into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Ok(ctx.load_texture(name, color, egui::TextureOptions::LINEAR))
}

impl ToolbarIcons {
    pub(crate) fn load(ctx: &egui::Context) -> Result<Self, String> {
        Ok(Self {
            find: load_icon(ctx, "find", include_bytes!("assets/find.png"))?,
            wrap: load_icon(ctx, "wordwrap", include_bytes!("assets/wordwrap.png"))?,
            hidden: load_icon(ctx, "hidden", include_bytes!("assets/hidden-characters.png"))?,
            tail: load_icon(ctx, "tail", include_bytes!("assets/tail.png"))?,
            format_json: load_icon(ctx, "format-json", include_bytes!("assets/copy.png"))?,
        })
    }
}

fn active_button_color(light: bool) -> Color32 {
    if light { Color32::from_rgb(190, 230, 255) } else { Color32::from_rgb(0, 70, 100) }
}

pub(crate) fn toolbar_button(icon: &egui::TextureHandle, label: &str, selected: bool, light: bool) -> egui::Button<'static> {
    let native = icon.size_vec2();
    let size = native * (20.0 / native.x.max(native.y));
    let image = egui::Image::new((icon.id(), size));
    let button = egui::Button::image_and_text(image, label.to_owned()).selected(selected);
    if selected { button.fill(active_button_color(light)) } else { button }
}

pub(crate) fn filter_result_label(line: usize, text: &str, terminated: bool, hidden: bool) -> String {
    let text = if hidden {
        let mut shown = text.replace(' ', "·").replace('\t', "───→");
        if terminated {
            shown.push('¶');
        }
        shown
    } else {
        text.to_owned()
    };
    format!("{:>6}  {}", line + 1, text)
}

// "Live" indicator at the left edge of a tab label: a solid dot with a ring that expands and fades.
pub(crate) fn paint_spinner(ui: &egui::Ui, label: &egui::Response, light_theme: bool) {
    let size = egui::TextStyle::Body.resolve(ui.style()).size * 0.8;
    let center = egui::pos2(
        label.rect.left() + ui.spacing().button_padding.x + size / 2.0,
        label.rect.center().y,
    );
    let color = if light_theme { Color32::from_rgb(0, 120, 55) } else { Color32::from_rgb(90, 200, 120) };
    let phase = (ui.input(|i| i.time) % 1.4 / 1.4) as f32;
    let painter = ui.painter();
    painter.circle_filled(center, size * 0.22, color);
    painter.circle_stroke(
        center,
        size * (0.22 + 0.28 * phase),
        egui::Stroke::new(1.5, color.gamma_multiply(1.0 - phase)),
    );
}

#[derive(Clone)]
struct TabFileMetadata {
    path: PathBuf,
    checked: Instant,
    details: String,
}

fn tab_file_metadata(path: &std::path::Path) -> String {
    match std::fs::metadata(path) {
        Ok(metadata) => {
            let modified = match metadata.modified() {
                Ok(time) => chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S %:z").to_string(),
                Err(error) => format!("Unavailable: {error}"),
            };
            format!("Last modified: {modified}\nSize: {} bytes", metadata.len())
        }
        Err(error) => format!("File metadata unavailable: {error}"),
    }
}

impl App {
    pub(crate) fn goto_ui(&mut self, ui: &mut egui::Ui) {
        let tab = &mut self.tabs[self.active];
        let mut go = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.label("Line:");
            let response = ui.add(TextEdit::singleline(&mut tab.goto_text)
                .id(egui::Id::unique(("goto_input", tab.id))).desired_width(100.0));
            if std::mem::take(&mut tab.focus_goto) {
                response.request_focus();
            }
            go |= response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            go |= ui.button("Go").clicked();
            cancel |= ui.button("Cancel").clicked();
        });
        if go && !tab.goto_text.is_empty() && tab.goto_text.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(line) = tab.goto_text.parse::<usize>() {
                if let Some(target) = line.checked_sub(1).filter(|&line| line < tab.text.line_count()) {
                    tab.goto_line = Some(line - 1);
                    tab.preview.selection.move_to_line(tab.text.revision(), target);
                    tab.scroll_to_goto = Some(line - 1);
                    tab.scroll_to_highlight = false;
                    tab.scroll_to_end = false;
                    tab.goto_open = false;
                    self.focus_editor = true;
                }
            }
        }
        if cancel {
            tab.goto_open = false;
            self.focus_editor = true;
        }
    }

    pub(crate) fn filter_ui(&mut self, ui: &mut egui::Ui) {
        let opacity = self.view_opacity();
        let surround = crate::background::begin_view(ui, opacity);
        let mut search = false;
        let mut replace = None;
        let history = &self.filter_history;
        let replace_history = &self.replace_history;
        let tab = &mut self.tabs[self.active];
        let label_font = egui::TextStyle::Body.resolve(ui.style());
        let label_width = ui.fonts_mut(|fonts| {
            ["Find:", "Replace:"].iter()
                .map(|label| fonts.layout_no_wrap((*label).to_owned(), label_font.clone(), Color32::WHITE).size().x)
                .fold(0.0_f32, f32::max)
        });
        ui.horizontal(|ui| {
            let (_, label_rect) = ui.allocate_space(egui::vec2(label_width, 0.0));
            let r = ui.add(TextEdit::singleline(&mut tab.filter_text).desired_width(320.0));
            let label_rect = egui::Rect::from_min_max(
                egui::pos2(label_rect.left(), r.rect.top()),
                egui::pos2(label_rect.right(), r.rect.bottom()),
            );
            ui.new_child(egui::UiBuilder::new().max_rect(label_rect).layout(egui::Layout::right_to_left(egui::Align::Center)))
                .label("Find:");
            if std::mem::take(&mut tab.focus_filter) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                search = true;
            }
            if let Some(entry) = history_menu(ui, history, "Find history") {
                tab.filter_text = entry;
                search = true;
            }
            if ui.button("Search").clicked() {
                search = true;
            }
            if ui.checkbox(&mut tab.case_sensitive, "Case sensitive").changed() {
                search = true;
            }
            ui.scope(|ui| {
                let light = self.light_theme;
                let text_color = if light { Color32::from_gray(30) } else { Color32::WHITE };
                let selected = tab.highlight_color.themed(light);
                let widgets = &mut ui.visuals_mut().widgets;
                for visuals in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                    visuals.bg_fill = selected;
                    visuals.weak_bg_fill = selected;
                }
                egui::ComboBox::from_id_salt(("highlight_color", tab.id))
                    .selected_text(RichText::new(tab.highlight_color.label(light)).color(text_color))
                    .show_ui(ui, |ui| {
                        for color in HighlightColor::ALL {
                            egui::Frame::NONE.fill(color.themed(light)).show(ui, |ui| {
                                ui.set_min_width(105.0);
                                ui.visuals_mut().selection.bg_fill = color.themed(light);
                                if ui.selectable_label(tab.highlight_color == color, RichText::new(color.label(light)).color(text_color)).clicked() {
                                    tab.highlight_color = color;
                                    ui.close();
                                }
                            });
                        }
                    });
            });
        });
        ui.horizontal(|ui| {
            let (_, label_rect) = ui.allocate_space(egui::vec2(label_width, 0.0));
            let r = ui.add(TextEdit::singleline(&mut tab.replace_text).desired_width(320.0));
            let label_rect = egui::Rect::from_min_max(
                egui::pos2(label_rect.left(), r.rect.top()),
                egui::pos2(label_rect.right(), r.rect.bottom()),
            );
            ui.new_child(egui::UiBuilder::new().max_rect(label_rect).layout(egui::Layout::right_to_left(egui::Align::Center)))
                .label("Replace:");
            if let Some(entry) = history_menu(ui, replace_history, "Replace history") {
                tab.replace_text = entry;
            }
            let response = ui.add_enabled(!tab.tail, egui::Button::new("Replace all"));
            if response.clicked() {
                replace = Some(response.clicked_by(egui::PointerButton::Primary));
            }
        });
        if search {
            self.apply_search();
        }
        if let Some(pointer_click) = replace {
            self.replace_all();
            if !pointer_click {
                // Keep keyboard activation on the button, not in the editor.
                self.focus_editor = false;
            }
        }
        ui.separator();

        self.background.paint(ui, opacity, surround, egui::vec2(8.0, 2.0));
        let font = FontId::monospace(self.font_size);
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + ui.spacing().item_spacing.y;
        let tab = &mut self.tabs[self.active];
        if tab.tail && user_interacted(ui, ui.available_rect_before_wrap()) {
            tab.tail = false;
        }
        if tab.word_wrap {
            if let Some(line) = crate::virtual_filter::show_wrapped_results(ui, &mut tab.filter, tab.id, tab.tail, &font, tab.hidden_chars) {
                tab.highlight = Some(line);
                tab.preview.selection.move_to_line(tab.text.revision(), line);
                tab.scroll_to_highlight = true;
                tab.scroll_to_end = false;
                tab.tail = false;
            }
            return;
        }
        let mut jump = None;
        let results = &tab.filter.results;
        let hidden = tab.hidden_chars;
        let mut selected = tab.filter.selected;
        let mut draw_rows = |ui: &mut egui::Ui, range: std::ops::Range<usize>| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for i in range {
                    let (line, text, terminated) = &results[i];
                    let label = RichText::new(filter_result_label(*line, text, *terminated, hidden)).font(font.clone());
                    let r = ui.selectable_label(selected == Some(i), label);
                    if r.clicked() {
                        selected = Some(i);
                    }
                    if r.double_clicked() {
                        selected = Some(i);
                        jump = Some(*line);
                    }
                }
            });
        };
        let scroll = egui::ScrollArea::both()
            .id_salt(("filter_results", tab.id))
            .auto_shrink([false, false])
            .stick_to_bottom(tab.tail);
        scroll.show_rows(ui, row_h, results.len(), &mut draw_rows);
        tab.filter.selected = selected;
        if let Some(line) = jump {
            tab.highlight = Some(line);
            tab.preview.selection.move_to_line(tab.text.revision(), line);
            tab.scroll_to_highlight = true;
            tab.scroll_to_end = false;
            tab.tail = false;
        }
    }

    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("New").shortcut_text("Ctrl+N")).clicked() {
                    self.browser = None;
                    self.new_tab(None, String::new(), false, 0);
                    ui.close();
                }
                if ui.add(egui::Button::new("Open").shortcut_text("Ctrl+O")).clicked() {
                    self.open_browser();
                    ui.close();
                }
                ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                    ui.menu_button("Open Recent", |ui| {
                        let mut chosen = None;
                        for p in &self.recent {
                            if ui.button(p.to_string_lossy()).clicked() {
                                chosen = Some(p.clone());
                                ui.close();
                            }
                        }
                        if let Some(p) = chosen {
                            self.browser = None;
                            self.open_path(p);
                        }
                    });
                });
                if ui.add(egui::Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
                    self.save();
                    ui.close();
                }
                if ui.button("Save As").clicked() {
                    self.save_as();
                    ui.close();
                }
                if ui.add_enabled(self.browser.is_none(), egui::Button::new("Close").shortcut_text("Ctrl+W")).clicked() {
                    self.close_tab(self.active);
                    ui.close();
                }
                if ui.add(egui::Button::new("Reload").shortcut_text("F5 / Ctrl+R")).clicked() {
                    self.reload();
                    ui.close();
                }
                if ui.add(egui::Button::new("Find / Replace").shortcut_text("F4 / Ctrl+F")).clicked() {
                    self.toggle_filter();
                    ui.close();
                }
                if ui.add_enabled(self.browser.is_none(), egui::Button::new("Go to line").shortcut_text("Ctrl+G")).clicked() {
                    self.open_goto();
                    ui.close();
                }
            });
            let editable = self.browser.is_none() && !self.tabs[self.active].tail;
            let mut action = None;
            let menu = ui.menu_button("Edit", |ui| {
                let tab = &self.tabs[self.active];
                let (can_undo, can_redo) = tab.preview.selection.history_availability(tab.text.revision());
                let selected = tab.preview.selection.has_selection();
                if !self.edit_menu_open {
                    #[cfg(test)]
                    let status = self.clipboard_test_status.clone().unwrap_or_else(clipboard_has_text);
                    #[cfg(not(test))]
                    let status = clipboard_has_text();
                    self.clipboard_status = status;
                }
                self.edit_menu_open = true;
                for (label, shortcut, enabled, command) in [
                    ("Undo", "Ctrl+Z", editable && can_undo, EditAction::Undo),
                    ("Redo", "Ctrl+Y", editable && can_redo, EditAction::Redo),
                    ("Cut", "Ctrl+X", editable && selected, EditAction::Cut),
                    ("Copy", "Ctrl+C", self.browser.is_none() && selected, EditAction::Copy),
                    ("Paste", "Ctrl+V", editable && matches!(self.clipboard_status, Ok(true)), EditAction::Paste),
                ] {
                    if ui.add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut)).clicked() {
                        action = Some(command);
                        ui.close();
                    }
                    if label == "Redo" {
                        ui.separator();
                    }
                }
                if let Err(error) = &self.clipboard_status {
                    ui.colored_label(Color32::LIGHT_RED, format!("Clipboard unavailable: {error}"));
                }
                ui.separator();
                if ui.add_enabled(editable, egui::Button::new("Delete line").shortcut_text("Ctrl+K")).clicked() {
                    action = Some(EditAction::DeleteLine);
                    ui.close();
                }
            });
            if menu.inner.is_none() {
                self.edit_menu_open = false;
            }
            if let Some(action) = action {
                if matches!(action, EditAction::Copy) {
                    self.tabs[self.active].preview.selection.request_copy();
                } else {
                    self.tabs[self.active].preview.selection.request_edit(action);
                }
                self.focus_editor = true;
                ui.ctx().request_repaint();
            }
            ui.menu_button("Program", |ui| {
                if ui.button(if self.light_theme { "Dark theme" } else { "Light theme" }).clicked() {
                    self.light_theme = !self.light_theme;
                    ui.ctx().set_visuals(theme_visuals(self.light_theme));
                    save_light_theme(self.light_theme);
                    ui.close();
                }
                if !crate::background::BACKGROUNDS.is_empty() {
                    ui.menu_button("Background", |ui| {
                        if ui.selectable_label(self.background.selected().is_none(), "None").clicked() {
                            self.message = None;
                            if let Err(error) = self.background.select(ui.ctx(), None) {
                                self.message = Some(format!("Cannot save background: {error}"));
                            }
                            ui.close();
                        }
                        for &(name, _) in crate::background::BACKGROUNDS {
                            let label = crate::background::friendly_name(name);
                            if ui.selectable_label(self.background.selected() == Some(name), label).clicked() {
                                self.message = None;
                                if let Err(error) = self.background.select(ui.ctx(), Some(name)) {
                                    self.message = Some(format!("Cannot set background: {error}"));
                                }
                                ui.close();
                            }
                        }
                    });
                }
                #[cfg(windows)]
                if ui.button("Transparency").clicked() {
                    self.transparency.open();
                    ui.close();
                }
                if ui.button("About").clicked() {
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    pub(crate) fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let icon = self.about_icon.get_or_insert_with(|| load_icon(ctx, "application", APP_ICON));
        let max_height = (ctx.content_rect().height() - 80.0).max(100.0);
        egui::Window::new("About")
            .id(egui::Id::unique("about_dialog"))
            .open(&mut self.about_open)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width((ctx.content_rect().width() - 40.0).clamp(100.0, 580.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.horizontal(|ui| {
                        match icon {
                            Ok(icon) => { ui.image((icon.id(), egui::vec2(48.0, 48.0))); }
                            Err(error) => { ui.colored_label(Color32::LIGHT_RED, error.as_str()); }
                        }
                        ui.heading("RustEd");
                    });
                    ui.label(concat!("Version ", env!("RUSTED_VERSION")));
                    ui.add(egui::Label::new("A lightweight text editor with search, filtering, and tailing.").extend());
                    ui.hyperlink("https://github.com/peterhorsley/rusted");
                    ui.separator();
                    ui.heading("Command-line usage");
                    ui.label(RichText::new("RustEd.exe [file] [-t]").monospace());
                    ui.label("file: Optional file to open");
                    ui.label("-t: Tail the file");
                    ui.separator();
                    ui.heading("Shortcuts");
                    egui::Grid::new("about_shortcuts").num_columns(2).striped(false).show(ui, |ui| {
                        for (keys, description) in [
                            ("Alt + drag", "Select a rectangular block of text in the editor"),
                            ("Ctrl + mouse wheel", "Zoom editor text"),
                            ("Ctrl+ / Ctrl- / Ctrl+0", "Zoom in / out / reset the whole UI"),
                            ("Ctrl+S", "Save current document"),
                            ("Ctrl+Q", "Quit"),
                            ("Ctrl+W", "Close current document"),
                            ("Ctrl+R /F5", "Reload file"),
                            ("Ctrl+F", "Find / Replace"),
                            ("Ctrl+G", "Go to line"),
                            ("Ctrl+K", "Delete current line"),
                            ("Ctrl+D", "Toggle word wrap"),
                            ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous file tab"),
                            ("Ctrl+T", "Toggle tail"),
                            ("Ctrl+E", "Toggle hidden characters"),
                        ] {
                            ui.label(keys);
                            ui.label(description);
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    ui.heading("Unsaved edits");
                    ui.horizontal_top(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![rect.center_top(), rect.right_bottom(), rect.left_bottom()],
                            Color32::from_rgb(255, 193, 7),
                            egui::Stroke::NONE,
                        ));
                        ui.painter().line_segment(
                            [rect.center_top() + egui::vec2(0.0, 10.0), rect.center_top() + egui::vec2(0.0, 21.0)],
                            egui::Stroke::new(3.0, Color32::BLACK),
                        );
                        ui.painter().circle_filled(rect.center_top() + egui::vec2(0.0, 26.0), 1.5, Color32::BLACK);
                        ui.add(egui::Label::new("RustEd is designed for power users.  When closing a file or quitting the program, all unsaved local edits are automatically discarded, you will not be prompted to 'Save changes'.  Use Ctrl+S to save your changes whenever needed.").wrap());
                    });
                    ui.separator();
                    ui.heading("Total Commander integration");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label("If you use ");
                        ui.hyperlink_to("Total Commander", "https://www.ghisler.com/");
                        ui.add(egui::Label::new(", open:").wrap());
                    });
                    ui.add(egui::Label::new("\nConfiguration > Options > Edit/View").extend());
                    ui.label("\nSet External Viewer to C:\\path\\to\\rusted.exe \"%1\", allowing F3 to launch RustEd.");
                    ui.label("Set Editor to C:\\path\\to\\rusted.exe \"%1\" -t, allowing F4 to launch RustEd with tailing enabled.");
                });
            });
    }

    pub(crate) fn view_toolbar(&mut self, ui: &mut egui::Ui) {
        let icons = self.toolbar_icons.get_or_insert_with(|| ToolbarIcons::load(ui.ctx()));
        let icons = match icons {
            Ok(icons) => icons,
            Err(error) => {
                ui.colored_label(Color32::LIGHT_RED, error.as_str());
                return;
            }
        };
        let mut toggle_tail = false;
        let mut toggle_filter = false;
        let mut format_json = None;
        let tab = &mut self.tabs[self.active];
        let is_json = tab.path.as_ref().and_then(|path| path.extension())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        ui.horizontal(|ui| {
            if ui.add_enabled(self.browser.is_none(), toolbar_button(&icons.find, "Find", tab.filter_open, self.light_theme))
                .on_hover_text("Find (F4 / Ctrl+F)")
                .clicked()
            {
                toggle_filter = true;
            }
            if ui.add(toolbar_button(&icons.wrap, "Word wrap", tab.word_wrap, self.light_theme))
                .on_hover_text("Toggle word wrap (Ctrl+D)")
                .clicked()
            {
                tab.word_wrap = !tab.word_wrap;
            }
            if ui.add(toolbar_button(&icons.hidden, "Hidden characters", tab.hidden_chars, self.light_theme))
                .on_hover_text("Toggle hidden characters (Ctrl+E)")
                .clicked()
            {
                tab.hidden_chars = !tab.hidden_chars;
            }
            if ui.add(toolbar_button(&icons.tail, "Tail", tab.tail, self.light_theme))
                .on_hover_text("Toggle file tailing (Ctrl+T)")
                .clicked()
            {
                toggle_tail = true;
            }
            if is_json {
                let response = ui.add_enabled(
                    self.browser.is_none() && !tab.tail,
                    toolbar_button(&icons.format_json, "Format JSON", false, self.light_theme),
                ).on_hover_text("Format JSON with two-space indentation");
                if response.clicked() {
                    format_json = Some(response.clicked_by(egui::PointerButton::Primary));
                }
            }
        });
        if toggle_filter {
            self.toggle_filter();
        }
        if toggle_tail {
            self.toggle_tail();
        }
        if let Some(pointer_click) = format_json {
            self.format_current_json();
            if !pointer_click {
                self.focus_editor = false;
            }
        }
    }

    pub(crate) fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let mut select = None;
            let mut close = None;
            let mut close_others = None;
            for (i, t) in self.tabs.iter().enumerate() {
                let title = if t.tail {
                    // Leave room for the spinner painted over the start of the label.
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let space_w = ui.fonts_mut(|f| f.glyph_width(&body, ' ')).max(1.0);
                    let n = (body.size / space_w).ceil() as usize + 1;
                    format!("{}{}", " ".repeat(n), t.tab_title())
                } else {
                    t.tab_title()
                };
                let selected = self.browser.is_none() && i == self.active;
                let button = egui::Button::selectable(selected, title);
                let button = if selected { button.fill(active_button_color(self.light_theme)) } else { button };
                let r = ui.add(button)
                    .on_hover_ui(|ui| {
                        ui.set_max_width(ui.spacing().tooltip_width);
                        ui.label(t.tooltip());
                        if let Some(path) = &t.path {
                            let id = egui::Id::unique(("tab_file_metadata", t.id));
                            let cached = ui.ctx().data(|data| data.get_temp::<TabFileMetadata>(id));
                            let metadata = match cached {
                                Some(metadata) if metadata.path == *path && metadata.checked.elapsed() < Duration::from_secs(1) => metadata,
                                _ => {
                                    let metadata = TabFileMetadata {
                                        path: path.clone(),
                                        checked: Instant::now(),
                                        details: tab_file_metadata(path),
                                    };
                                    ui.ctx().data_mut(|data| data.insert_temp(id, metadata.clone()));
                                    metadata
                                }
                            };
                            ui.label(metadata.details);
                            ui.ctx().request_repaint_after(Duration::from_secs(1));
                        }
                    });
                if t.tail {
                    paint_spinner(ui, &r, self.light_theme);
                }
                egui::Popup::context_menu(&r).id(ui.make_persistent_id(("tab_context", t.id))).show(|ui| {
                    if ui.button("Close").clicked() {
                        close = Some(i);
                        ui.close();
                    }
                    if ui.button("Close all others").clicked() {
                        close_others = Some(i);
                        ui.close();
                    }
                    if ui.add_enabled(t.path.is_some(), egui::Button::new("Copy file path")).clicked() {
                        if let Some(path) = &t.path {
                            ui.ctx().copy_text(path.to_string_lossy().into_owned());
                        }
                        ui.close();
                    }
                });
                if r.clicked() {
                    select = Some(i);
                }
                if r.middle_clicked() {
                    close = Some(i);
                }
            }
            if let Some(i) = close {
                self.close_tab(i);
            } else if let Some(i) = close_others {
                let keep = self.tabs.remove(i);
                self.tabs.clear();
                self.tabs.push(keep);
                self.active = 0;
                self.browser = None;
                self.focus_editor = true;
            } else if let Some(i) = select {
                self.select_tab(i);
            }
        });
    }

    pub(crate) fn browser_ui(&mut self, ui: &mut egui::Ui) {
        let mut b = self.browser.take().unwrap();
        let mut cancel = false;
        let mut open_file: Option<PathBuf> = None;
        let mut nav: Option<PathBuf> = None;
        let mut activate: Option<usize> = None;
        let mut keyboard_activate = false;
        let mut path_changed = false;
        let path_id = egui::Id::unique("browser_path");
        let table_id = egui::Id::unique("browser_table");
        let mut focus_table = false;
        let mut focus_clicked_entry = false;
        let sort_id = egui::Id::unique("browser_sort");
        if !b.sort_initialized {
            if let Some((column, direction)) = ui.ctx().data(|data| data.get_temp::<(SortColumn, SortDirection)>(sort_id)) {
                b.sort_column = column;
                b.sort_direction = direction;
                b.sort_entries();
            }
            b.sort_initialized = true;
        }

        ui.horizontal(|ui| {
            if ui.button("Top").clicked() {
                b.top();
            }
            if ui.button("Up").clicked() {
                b.up();
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });

        if ui.memory(|memory| memory.has_focus(table_id))
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, Key::Tab))
        {
            ui.memory_mut(|memory| {
                memory.move_focus(egui::FocusDirection::None);
                memory.request_focus(path_id);
            });
        }

        ui.horizontal(|ui| {
            ui.label("Path:");
            if b.focus_path > 0 {
                ui.memory_mut(|memory| memory.request_focus(path_id));
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), path_id).unwrap_or_default();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(b.dir_input.chars().count()),
                )));
                state.store(ui.ctx(), path_id);
                b.focus_path -= 1;
                if b.focus_path > 0 {
                    ui.ctx().request_repaint();
                }
            }
            if ui.memory(|memory| memory.has_focus(path_id) || memory.had_focus_last_frame(path_id)) {
                focus_table = ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, Key::Tab)
                        || input.consume_key(egui::Modifiers::NONE, Key::Enter)
                });
                if focus_table {
                    ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                }
            }
            let output = TextEdit::singleline(&mut b.dir_input)
                .id(path_id)
                .lock_focus(true)
                .desired_width(ui.available_width())
                .show(ui);
            if output.response.has_focus() && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, Key::Tab)) {
                ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::Previous));
            }
            path_changed = output.response.changed();
            if path_changed {
                b.focus_path = 0;
            }
        });

        if path_changed && !b.dir_input.is_empty() {
            let new_path = PathBuf::from(&b.dir_input);
            if new_path.is_dir() {
                b.go(new_path);
            }
        }

        if ui.memory(|memory| memory.has_focus(table_id)) {
            ui.memory_mut(|memory| memory.set_focus_lock_filter(table_id, egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            }));
            let (time, typed) = ui.input(|input| {
                let typed: String = input.events.iter().filter_map(|event| match event {
                    egui::Event::Text(text) => Some(text.as_str()),
                    _ => None,
                }).flat_map(str::chars).filter(|c| !c.is_control()).collect();
                (input.time, typed)
            });
            if b.typeahead_time.is_some_and(|last| time - last >= 0.5) {
                b.typeahead.clear();
                b.typeahead_time = None;
            }
            if !typed.is_empty() {
                b.typeahead.push_str(&typed.to_lowercase());
                b.typeahead_time = Some(time);
                if let Some(index) = b.entries.iter().position(|entry| entry.name.to_lowercase().starts_with(&b.typeahead)) {
                    b.selected_entry = Some(index);
                    b.scroll_to_entry = true;
                }
            }
            if let Some(last) = b.typeahead_time {
                ui.ctx().request_repaint_after(Duration::from_secs_f64((0.5 - (time - last)).max(0.0)));
            }
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
                let previous = b.dir.clone();
                if !previous.as_os_str().is_empty() {
                    b.up();
                }
                if b.dir != previous {
                    b.selected_entry = (!b.entries.is_empty()).then_some(0);
                }
            }
            let down = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
            let up = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
            if !b.entries.is_empty() && (up || down) {
                ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                b.selected_entry = Some(match b.selected_entry {
                    Some(index) if down => (index + 1).min(b.entries.len() - 1),
                    Some(index) => index.saturating_sub(1),
                    None => 0,
                });
                b.scroll_to_entry = true;
            }
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                activate = b.selected_entry;
                keyboard_activate = true;
            }
        } else {
            b.typeahead.clear();
            b.typeahead_time = None;
        }
        if focus_table {
            b.selected_entry = (!b.entries.is_empty()).then_some(0);
            b.scroll_to_entry = true;
            b.focus_path = 0;
            ui.memory_mut(|memory| {
                memory.move_focus(egui::FocusDirection::None);
                memory.request_focus(table_id);
            });
        }

        if b.mode == BrowserMode::SaveAs {
            ui.horizontal(|ui| {
                ui.label("Name:");
                let r = ui.add(TextEdit::singleline(&mut b.name).desired_width(300.0));
                if b.focus_name {
                    r.request_focus();
                    b.focus_name = false;
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.button("Save").clicked() || enter)
                    && !b.name.trim().is_empty()
                    && !b.dir.as_os_str().is_empty()
                {
                    open_file = Some(b.dir.join(b.name.trim()));
                }
            });
        }

        if let Some(e) = &b.error {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        if PathBuf::from(&b.dir_input) != b.dir {
            ui.label(format!("Showing: {}", b.dir.display()));
        }

        ui.separator();
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y + 4.0;
        let table_width = (ui.available_width() - 24.0).max(3.0);
        let widths_id = egui::Id::unique("browser_column_widths");
        let mut fractions = ui.ctx().data(|data| data.get_temp::<[f32; 2]>(widths_id)).unwrap_or([0.55, 0.72]);
        let min_gap = (60.0 / table_width).min(0.25);
        fractions[0] = fractions[0].clamp(min_gap, 1.0 - 2.0 * min_gap);
        fractions[1] = fractions[1].clamp(fractions[0] + min_gap, 1.0 - min_gap);
        let (header, _) = ui.allocate_exact_size(egui::vec2(table_width, row_h), egui::Sense::hover());
        for (index, column) in [SortColumn::Name, SortColumn::Size, SortColumn::Date].into_iter().enumerate() {
            let left = if index == 0 { 0.0 } else { fractions[index - 1] };
            let right = if index == 2 { 1.0 } else { fractions[index] };
            let rect = egui::Rect::from_min_max(
                egui::pos2(header.left() + left * table_width + if index > 0 { 4.0 } else { 0.0 }, header.top()),
                egui::pos2(header.left() + right * table_width - if index < 2 { 4.0 } else { 0.0 }, header.bottom()),
            );
            let name = match column { SortColumn::Name => "Name", SortColumn::Size => "Size", SortColumn::Date => "Date" };
            let indicator = if b.sort_column == column {
                let direction = b.sort_direction;
                egui::Atom::paint(egui::vec2(10.0, 10.0), move |ui, args| {
                    let rotation = if direction == SortDirection::Ascending { std::f32::consts::PI } else { 0.0 };
                    ui.painter().add(egui::Shape::rotated_triangle(
                        egui::Rect::from_center_size(args.rect.center(), egui::vec2(8.0, 6.0)),
                        rotation,
                        args.fallback_text_color,
                    ));
                })
            } else {
                egui::Atom::default()
            };
            if ui.put(rect, egui::Button::new((name, indicator, egui::Atom::grow())).truncate()).clicked() {
                b.set_sort(column);
                ui.ctx().data_mut(|data| data.insert_temp(sort_id, (b.sort_column, b.sort_direction)));
            }
        }
        for index in 0..2 {
            let x = header.left() + fractions[index] * table_width;
            let handle = egui::Rect::from_min_max(egui::pos2(x - 4.0, header.top()), egui::pos2(x + 4.0, header.bottom()));
            let response = ui.interact(handle, widths_id.with(index), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            ui.painter().line_segment([egui::pos2(x, header.top()), egui::pos2(x, header.bottom())], ui.visuals().widgets.noninteractive.bg_stroke);
            if response.dragged() {
                let min = if index == 0 { min_gap } else { fractions[0] + min_gap };
                let max = if index == 0 { fractions[1] - min_gap } else { 1.0 - min_gap };
                fractions[index] = (fractions[index] + ui.input(|input| input.pointer.delta().x) / table_width).clamp(min, max);
                ui.ctx().data_mut(|data| data.insert_temp(widths_id, fractions));
                ui.ctx().request_repaint();
            }
        }
        let scroll = egui::ScrollArea::vertical().id_salt("browser_entries").auto_shrink([false, false]).show_rows(
            ui,
            row_h,
            b.entries.len(),
            |ui, range| {
                if b.scroll_to_entry {
                    let index = b.selected_entry.unwrap_or(0);
                    let y = ui.max_rect().top() + (index as f32 - range.start as f32) * (row_h + ui.spacing().item_spacing.y);
                    let rect = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), y), egui::vec2(1.0, row_h));
                    ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
                    b.scroll_to_entry = false;
                }
                for i in range {
                    let entry = &b.entries[i];
                    let label = if entry.is_dir { format!("[{}]", entry.name) } else { entry.name.clone() };
                    let size = entry.size.map(format_size).unwrap_or_default();
                    let date = entry.modified.map(format_date).unwrap_or_default();
                    let (row, _) = ui.allocate_exact_size(egui::vec2(table_width, row_h), egui::Sense::hover());
                    let name_rect = egui::Rect::from_min_max(row.min, egui::pos2(row.left() + fractions[0] * table_width - 4.0, row.bottom()));
                    let size_rect = egui::Rect::from_min_max(egui::pos2(row.left() + fractions[0] * table_width + 4.0, row.top()), egui::pos2(row.left() + fractions[1] * table_width - 4.0, row.bottom()));
                    let date_rect = egui::Rect::from_min_max(egui::pos2(row.left() + fractions[1] * table_width + 4.0, row.top()), row.max);
                    let name_response = ui.put(name_rect, egui::Button::selectable(b.selected_entry == Some(i), (label.as_str(), egui::Atom::grow())).truncate());
                    ui.new_child(egui::UiBuilder::new().max_rect(size_rect).layout(egui::Layout::left_to_right(egui::Align::Center)))
                        .add(egui::Label::new(size).truncate());
                    ui.new_child(egui::UiBuilder::new().max_rect(date_rect).layout(egui::Layout::left_to_right(egui::Align::Center)))
                        .add(egui::Label::new(date).truncate());
                    let details_rect = egui::Rect::from_min_max(egui::pos2(name_rect.right(), row.top()), row.max);
                    let details_response = ui.interact(details_rect, ui.make_persistent_id(("browser_row_details", i)), egui::Sense::click());
                    let response = name_response | details_response;
                    if response.clicked() {
                        b.selected_entry = Some(i);
                        focus_clicked_entry = true;
                    }
                    if response.double_clicked() {
                        activate = Some(i);
                    }
                }
            },
        );
        ui.interact(scroll.inner_rect, table_id, egui::Sense::focusable_noninteractive());
        if focus_clicked_entry {
            ui.memory_mut(|memory| memory.request_focus(table_id));
        }

        if let Some(entry) = activate.and_then(|index| b.entries.get(index)) {
            if entry.is_dir && entry.name == ".." {
                b.up();
                if keyboard_activate {
                    b.selected_entry = (!b.entries.is_empty()).then_some(0);
                }
            } else if entry.is_dir {
                nav = Some(if b.dir.as_os_str().is_empty() {
                    PathBuf::from(&entry.name)
                } else {
                    b.dir.join(&entry.name)
                });
            } else if b.mode == BrowserMode::Open {
                open_file = Some(b.dir.join(&entry.name));
            } else {
                b.name = entry.name.clone();
            }
        }

        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            cancel = true;
        }

        if let Some(d) = nav {
            b.go(d);
            if keyboard_activate {
                b.selected_entry = (!b.entries.is_empty()).then_some(0);
            }
        }
        if cancel {
            self.close_browser();
        } else if let Some(p) = open_file {
            match b.mode {
                BrowserMode::Open => self.open_path(p),
                BrowserMode::SaveAs => self.write_tab(self.active, p),
            }
            self.close_browser();
        } else {
            self.browser = Some(b);
        }
    }
}

pub(crate) fn format_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "K", "M", "G", "T", "P", "E"];
    let mut size = bytes as f64;
    let mut unit_idx = 0;
    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }
    format!("{:.1} {}", size, UNITS[unit_idx])
}

pub(crate) fn format_date(time: SystemTime) -> String {
    let date: chrono::DateTime<chrono::Local> = time.into();
    date.format("%Y-%m-%d %H:%M").to_string()
}
