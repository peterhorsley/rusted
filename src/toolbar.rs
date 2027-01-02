use crate::app::*;
use crate::editor::*;
use crate::menu_keyboard::{self, Menu, MenuKeyboard};
use crate::search::*;
use crate::settings::*;
use eframe::egui::{self, Color32, FontId, Key, RichText, TextEdit};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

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

fn about_heading(ui: &mut egui::Ui, text: &str) {
    let size = egui::TextStyle::Heading.resolve(ui.style()).size;
    ui.label(RichText::new(text).font(FontId::new(size, egui::FontFamily::Name("Ubuntu Bold".into()))));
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
pub(crate) fn paint_spinner(ui: &egui::Ui, label: &egui::Response, light_theme: bool, failed: bool) {
    let size = egui::TextStyle::Body.resolve(ui.style()).size * 0.8;
    let center = egui::pos2(
        label.rect.left() + ui.spacing().button_padding.x + size / 2.0,
        label.rect.center().y,
    );
    let color = if failed {
        Color32::LIGHT_RED
    } else if light_theme {
        Color32::from_rgb(0, 120, 55)
    } else {
        Color32::from_rgb(90, 200, 120)
    };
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
    details: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl TabFileMetadata {
    fn start(path: &std::path::Path, ctx: &egui::Context) -> Self {
        let details = std::sync::Arc::new(std::sync::Mutex::new(None));
        let result = details.clone();
        let worker_path = path.to_path_buf();
        let ctx = ctx.clone();
        let spawn = std::thread::Builder::new().name("file-metadata".into()).spawn(move || {
            let metadata = tab_file_metadata(&worker_path);
            match result.lock() {
                Ok(mut details) => *details = Some(metadata),
                Err(error) => app_log!("Cannot update file metadata: {error}"),
            }
            ctx.request_repaint();
        });
        if let Err(error) = spawn {
            *details.lock().expect("new metadata mutex is not poisoned") =
                Some(format!("File metadata unavailable: {error}"));
        }
        Self { path: path.to_path_buf(), details }
    }

    fn details(&self) -> String {
        match self.details.lock() {
            Ok(details) => details.clone().unwrap_or_else(|| "Loading file metadata...".to_owned()),
            Err(error) => format!("File metadata unavailable: {error}"),
        }
    }

}

pub(crate) fn format_byte_count(bytes: u64) -> String {
    let digits = bytes.to_string();
    let mut formatted = String::with_capacity(digits.len() + (digits.len() - 1) / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

fn tab_file_metadata(path: &std::path::Path) -> String {
    match std::fs::metadata(path) {
        Ok(metadata) => {
            let modified = match metadata.modified() {
                Ok(time) => chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M:%S %:z").to_string(),
                Err(error) => format!("Unavailable: {error}"),
            };
            format!("Last modified: {modified}\nSize: {} bytes", format_byte_count(metadata.len()))
        }
        Err(error) => format!("File metadata unavailable: {error}"),
    }
}

pub(crate) fn join_save_path(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir.ends_with(std::path::is_separator) {
        format!("{dir}{name}")
    } else {
        format!("{dir}{}{name}", std::path::MAIN_SEPARATOR)
    }
}

// Splits the edited path at its last separator; without one the text is only a name in the current directory.
pub(crate) fn split_save_path(text: &str, current_dir: &str) -> (String, String) {
    let Some(index) = text.rfind(std::path::is_separator) else {
        return (current_dir.to_owned(), text.to_owned());
    };
    let root = index == 0 || text[..index].ends_with(':');
    let dir = if root { &text[..=index] } else { &text[..index] };
    (dir.to_owned(), text[index + 1..].to_owned())
}

// Routes Tab / Shift+Tab between the find bar controls in a fixed order instead of layout order.
fn apply_tab_order(ui: &egui::Ui, order: &[Option<(egui::Id, bool)>]) {
    let order = order.iter().flatten().copied().collect::<Vec<_>>();
    let Some(index) = order.iter().position(|(id, _)| ui.memory(|memory| memory.has_focus(*id))) else { return };
    let (id, text_edit) = order[index];
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, egui::EventFilter {
        tab: true, horizontal_arrows: text_edit, vertical_arrows: text_edit, ..Default::default()
    }));
    let backward = ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, Key::Tab));
    if backward || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Tab)) {
        let next = if backward { (index + order.len() - 1) % order.len() } else { (index + 1) % order.len() };
        ui.memory_mut(|memory| memory.request_focus(order[next].0));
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
            go |= ui.is_enabled() && response.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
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
        let results_width = ui.available_width().min(ui.clip_rect().width()).max(0.0);
        let mut search = false;
        let mut replace = None;
        let mut tab_order = [None; 6];
        let history = &self.filter_history;
        let replace_history = &self.replace_history;
        let tab = &mut self.tabs[self.active];
        let label_font = egui::TextStyle::Body.resolve(ui.style());
        let label_width = ui.fonts_mut(|fonts| {
            ["Find:", "Replace:"].iter()
                .map(|label| fonts.layout_no_wrap((*label).to_owned(), label_font.clone(), Color32::WHITE).size().x)
                .fold(0.0_f32, f32::max)
        });
        let control_text_width = ui.fonts_mut(|fonts| {
            ["Search", "Replace all", "Options"].into_iter()
                .chain(HighlightColor::ALL.into_iter().flat_map(|color| [color.name()]))
                .map(|label| fonts.layout_no_wrap(label.to_owned(), label_font.clone(), Color32::WHITE).size().x)
                .fold(0.0_f32, f32::max)
        });
        let spacing = ui.spacing();
        let control_width = spacing.combo_width.max(
            (control_text_width + spacing.icon_width + spacing.icon_spacing + 2.0 * spacing.button_padding.x).ceil()
        );
        let row_spacing = spacing.item_spacing.y;
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            let (_, label_rect) = ui.allocate_space(egui::vec2(label_width, 0.0));
            let r = ui.add(TextEdit::singleline(&mut tab.filter_text).desired_width(320.0));
            tab_order[0] = Some((r.id, true));
            let label_rect = egui::Rect::from_min_max(
                egui::pos2(label_rect.left(), r.rect.top()),
                egui::pos2(label_rect.right(), r.rect.bottom()),
            );
            ui.new_child(egui::UiBuilder::new().max_rect(label_rect).layout(egui::Layout::right_to_left(egui::Align::Center)))
                .label("Find:");
            if std::mem::take(&mut tab.focus_filter) {
                r.request_focus();
            }
            if ui.is_enabled() && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                search = true;
            }
            if let Some(entry) = history_menu(ui, history, "Find history") {
                tab.filter_text = entry;
                search = true;
            }
            let search_button = ui.add(egui::Button::new("Search").min_size(egui::vec2(control_width, 0.0)));
            tab_order[2] = Some((search_button.id, false));
            if search_button.clicked() {
                search = true;
            }
            let options = egui::ComboBox::from_id_salt(("search_options", tab.id))
                .width(control_width)
                .selected_text("Options")
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    if ui.checkbox(&mut tab.case_sensitive, "Case sensitive").changed() {
                        search = true;
                    }
                    if ui.checkbox(&mut tab.special_chars, "Special chars")
                        .on_hover_text("^ matches line start\n$ matches line end")
                        .changed()
                    {
                        search = true;
                    }
                });
            tab_order[4] = Some((options.response.id, false));
            let highlight_id = ui.scope(|ui| {
                let light = self.light_theme;
                let text_color = if light { Color32::from_gray(30) } else { Color32::WHITE };
                let selected = tab.highlight_color.themed(light);
                let widgets = &mut ui.visuals_mut().widgets;
                for visuals in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
                    visuals.bg_fill = selected;
                    visuals.weak_bg_fill = selected;
                }
                egui::ComboBox::from_id_salt(("highlight_color", tab.id))
                    .width(control_width)
                    .selected_text(RichText::new(tab.highlight_color.name()).color(text_color))
                    .show_ui(ui, |ui| {
                        for color in HighlightColor::ALL {
                            egui::Frame::NONE.fill(color.themed(light)).show(ui, |ui| {
                                ui.set_min_width(105.0);
                                ui.visuals_mut().selection.bg_fill = color.themed(light);
                                if ui.selectable_label(tab.highlight_color == color, RichText::new(color.name()).color(text_color)).clicked() {
                                    tab.highlight_color = color;
                                    ui.close();
                                }
                            });
                        }
                    })
            }).inner.response.id;
            tab_order[5] = Some((highlight_id, false));
        });
        ui.horizontal(|ui| {
            let (_, label_rect) = ui.allocate_space(egui::vec2(label_width, 0.0));
            let r = ui.add(TextEdit::singleline(&mut tab.replace_text).desired_width(320.0));
            tab_order[1] = Some((r.id, true));
            if ui.is_enabled() && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                && !tab.tail && tab.file_ready()
            {
                replace = Some(false);
            }
            let label_rect = egui::Rect::from_min_max(
                egui::pos2(label_rect.left(), r.rect.top()),
                egui::pos2(label_rect.right(), r.rect.bottom()),
            );
            ui.new_child(egui::UiBuilder::new().max_rect(label_rect).layout(egui::Layout::right_to_left(egui::Align::Center)))
                .label("Replace:");
            if let Some(entry) = history_menu(ui, replace_history, "Replace history") {
                tab.replace_text = entry;
            }
            let response = ui.add_enabled(!tab.tail && tab.file_ready(), egui::Button::new("Replace all").min_size(egui::vec2(control_width, 0.0)));
            if response.enabled() {
                tab_order[3] = Some((response.id, false));
            }
            if response.clicked() {
                replace = Some(response.clicked_by(egui::PointerButton::Primary));
            }
        });
        apply_tab_order(ui, &tab_order);
        ui.spacing_mut().item_spacing.y = row_spacing;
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
        let tab = &mut self.tabs[self.active];
        if tab.tail && user_interacted(ui, ui.available_rect_before_wrap()) {
            tab.tail = false;
        }
        let spacing = ui.spacing().clone();
        ui.style_mut().spacing.button_padding.y = 0.0;
        ui.style_mut().spacing.item_spacing.y = 0.0;
        ui.style_mut().spacing.interact_size.y = 0.0;
        if tab.word_wrap {
            let jump = crate::virtual_filter::show_wrapped_results(ui, &mut tab.filter, tab.id, tab.tail, &font, tab.hidden_chars, results_width);
            ui.style_mut().spacing = spacing;
            if let Some(line) = jump {
                tab.highlight = Some(line);
                tab.goto_line = Some(line);
                tab.preview.selection.move_to_line(tab.text.revision(), line);
                tab.scroll_to_highlight = true;
                tab.scroll_to_end = false;
                tab.tail = false;
                self.focus_editor = true;
            }
            return;
        }
        let row_h = ui.fonts_mut(|f| f.layout_no_wrap(" ".to_owned(), font.clone(), Color32::TRANSPARENT).size().y);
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
            .max_width(results_width)
            .auto_shrink([false, false])
            .stick_to_bottom(tab.tail);
        scroll.show_rows(ui, row_h, results.len(), &mut draw_rows);
        ui.style_mut().spacing = spacing;
        tab.filter.selected = selected;
        if let Some(line) = jump {
            tab.highlight = Some(line);
            tab.goto_line = Some(line);
            tab.preview.selection.move_to_line(tab.text.revision(), line);
            tab.scroll_to_highlight = true;
            tab.scroll_to_end = false;
            tab.tail = false;
            self.focus_editor = true;
        }
    }

    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut keyboard = if ui.is_enabled() { MenuKeyboard::begin(ui.ctx()) } else { MenuKeyboard::default() };
        let mut shown = None;
        egui::MenuBar::new().ui(ui, |ui| {
            keyboard.before_menu(ui, Menu::File);
            let file_label = menu_keyboard::label(ui, "File", 'F', keyboard.show_underlines());
            let file = ui.menu_button(file_label, |ui| {
                let key = menu_keyboard::root_key(ui, &keyboard);
                if menu_keyboard::item(ui, &mut keyboard, "New", 'N', "Ctrl+N", true, key) {
                    self.browser = None;
                    self.new_tab(None, String::new(), false, 0);
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Open", 'O', "Ctrl+O", true, key) {
                    self.open_browser();
                    keyboard.activated();
                    ui.close();
                }
                ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                    menu_keyboard::open_submenu(ui, &mut keyboard, key, Key::R, !self.recent.is_empty());
                    let label = menu_keyboard::label(ui, "Open Recent", 'R', true);
                    ui.menu_button(label, |ui| {
                        let mut chosen = None;
                        for (index, p) in self.recent.iter().enumerate() {
                            let (label, mnemonic) = menu_keyboard::entry_label(index, &p.to_string_lossy());
                            let key = keyboard.key;
                            if menu_keyboard::item(ui, &mut keyboard, &label, mnemonic.expect("recent files are limited to ten"), "", true, key) {
                                chosen = Some(p.clone());
                                keyboard.activated();
                                ui.close();
                            }
                        }
                        if let Some(p) = chosen {
                            self.browser = None;
                            self.open_path(p);
                        }
                    });
                });
                if menu_keyboard::item(ui, &mut keyboard, "Save", 'S', "Ctrl+S", true, key) {
                    self.save();
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Save As", 'A', "", true, key) {
                    self.save_as();
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Close", 'C', "Ctrl+W", self.browser.is_none(), key) {
                    self.request_close_tab(self.active);
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Reload", 'E', "F5 / Ctrl+R", true, key) {
                    self.request_reload();
                    keyboard.activated();
                    ui.close();
                }
            });
            keyboard.top_response(&file.response, Menu::File);
            if file.inner.is_some() { shown = Some(Menu::File); }
            let editable = self.browser.is_none() && !self.tabs[self.active].tail && self.tabs[self.active].file_ready();
            let mut action = None;
            keyboard.before_menu(ui, Menu::Edit);
            let edit_label = menu_keyboard::label(ui, "Edit", 'E', keyboard.show_underlines());
            let menu = ui.menu_button(edit_label, |ui| {
                let key = menu_keyboard::root_key(ui, &keyboard);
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
                for (label, mnemonic, shortcut, enabled, command) in [
                    ("Undo", 'U', "Ctrl+Z", editable && can_undo, EditAction::Undo),
                    ("Redo", 'R', "Ctrl+Y", editable && can_redo, EditAction::Redo),
                    ("Cut", 'T', "Ctrl+X", editable && selected, EditAction::Cut),
                    ("Copy", 'C', "Ctrl+C", self.browser.is_none() && selected, EditAction::Copy),
                    ("Paste", 'P', "Ctrl+V", editable && matches!(self.clipboard_status, Ok(true)), EditAction::Paste),
                ] {
                    if menu_keyboard::item(ui, &mut keyboard, label, mnemonic, shortcut, enabled, key) {
                        action = Some(command);
                        keyboard.activated();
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
                if menu_keyboard::item(ui, &mut keyboard, "Find / Replace", 'F', "F4 / Ctrl+F", true, key) {
                    self.toggle_filter();
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Go to line", 'G', "Ctrl+G", self.browser.is_none(), key) {
                    self.open_goto();
                    keyboard.activated();
                    ui.close();
                }
                if menu_keyboard::item(ui, &mut keyboard, "Delete line", 'D', "Ctrl+K", editable, key) {
                    action = Some(EditAction::DeleteLine);
                    keyboard.activated();
                    ui.close();
                }
            });
            keyboard.top_response(&menu.response, Menu::Edit);
            if menu.inner.is_some() { shown = Some(Menu::Edit); }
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
            keyboard.before_menu(ui, Menu::Program);
            let program_label = menu_keyboard::label(ui, "Program", 'P', keyboard.show_underlines());
            let program = ui.menu_button(program_label, |ui| {
                let key = menu_keyboard::root_key(ui, &keyboard);
                if menu_keyboard::item(ui, &mut keyboard, if self.light_theme { "Dark theme" } else { "Light theme" }, 'M', "", true, key) {
                    self.light_theme = !self.light_theme;
                    ui.ctx().set_visuals(theme_visuals(self.light_theme));
                    save_light_theme(self.light_theme);
                    keyboard.activated();
                    ui.close();
                }
                if !crate::background::BACKGROUNDS.is_empty() {
                    menu_keyboard::open_submenu(ui, &mut keyboard, key, Key::B, true);
                    let label = menu_keyboard::label(ui, "Background", 'B', true);
                    ui.menu_button(label, |ui| {
                        let label = menu_keyboard::label(ui, "None", 'N', true);
                        let response = ui.selectable_label(self.background.selected().is_none(), label);
                        if menu_keyboard::clicked(ui, &response) || keyboard.key == Some(Key::N) {
                            self.message = None;
                            if let Err(error) = self.background.select(ui.ctx(), None) {
                                self.message = Some(format!("Cannot save background: {error}"));
                            }
                            keyboard.activated();
                            ui.close();
                        }
                        for (index, &(name, _)) in crate::background::BACKGROUNDS.iter().enumerate() {
                            let (text, mnemonic) = menu_keyboard::entry_label(index, &crate::background::friendly_name(name));
                            let label = match mnemonic {
                                Some(character) => menu_keyboard::label(ui, &text, character, true),
                                None => text.into(),
                            };
                            let response = ui.selectable_label(self.background.selected() == Some(name), label);
                            if menu_keyboard::clicked(ui, &response)
                                || mnemonic.is_some_and(|character| keyboard.key == Key::from_name(&character.to_string()))
                            {
                                self.message = None;
                                if let Err(error) = self.background.select(ui.ctx(), Some(name)) {
                                    self.message = Some(format!("Cannot set background: {error}"));
                                }
                                keyboard.activated();
                                ui.close();
                            }
                        }
                    });
                }
                #[cfg(windows)]
                if menu_keyboard::item(ui, &mut keyboard, "Transparency", 'T', "", true, key) {
                    self.transparency.open();
                    keyboard.activated();
                    ui.close();
                }
                menu_keyboard::open_submenu(ui, &mut keyboard, key, Key::U, true);
                let label = menu_keyboard::label(ui, "Unsaved edits", 'U', true);
                ui.menu_button(label, |ui| {
                    for (choice, text, mnemonic, key) in [
                        (UnsavedEdits::AutoDiscard, "Auto discard", 'A', Key::A),
                        (UnsavedEdits::PromptToSave, "Prompt to save", 'P', Key::P),
                    ] {
                        let mut checked = self.unsaved_edits == choice;
                        let response = ui.checkbox(&mut checked, menu_keyboard::label(ui, text, mnemonic, true));
                        if menu_keyboard::clicked(ui, &response) || keyboard.key == Some(key) {
                            if self.unsaved_edits != choice {
                                self.set_unsaved_edits(choice);
                            }
                            keyboard.activated();
                            ui.close();
                        }
                    }
                });
                #[cfg(windows)]
                {
                    let mut enabled = self.shell_menu;
                    let label = menu_keyboard::label(ui, "Shell integration", 'S', true);
                    let response = ui.checkbox(&mut enabled, label)
                        .on_hover_text("Add 'Edit in RustEd' to file context menus.");
                    if menu_keyboard::clicked(ui, &response) || key == Some(Key::S) {
                        self.set_shell_menu(!self.shell_menu);
                        keyboard.activated();
                        ui.close();
                    }
                }
                #[cfg(windows)]
                {
                    let mut enabled = self.auto_update;
                    let label = menu_keyboard::label(ui, "Check for updates", 'C', true);
                    let response = ui.checkbox(&mut enabled, label);
                    if menu_keyboard::clicked(ui, &response) || key == Some(Key::C) {
                        self.set_auto_update(!self.auto_update);
                        keyboard.activated();
                        ui.close();
                    }
                }
                if menu_keyboard::item(ui, &mut keyboard, "About", 'A', "", true, key) {
                    self.about_open = true;
                    keyboard.activated();
                    ui.close();
                }
            });
            keyboard.top_response(&program.response, Menu::Program);
            if program.inner.is_some() { shown = Some(Menu::Program); }
        });
        keyboard.finish(ui.ctx(), shown);
    }

    pub(crate) fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let family = egui::FontFamily::Name("Ubuntu Bold".into());
        if !ctx.fonts(|fonts| fonts.families().contains(&family)) {
            ctx.add_font(egui::FontInsert::new(
                "Ubuntu Bold",
                egui::FontData::from_static(include_bytes!("assets/Ubuntu-Bold.ttf")),
                vec![egui::InsertFontFamily { family, priority: egui::FontPriority::Highest }],
            ));
            ctx.request_repaint();
            return;
        }
        let icon = self.about_icon.get_or_insert_with(|| load_icon(ctx, "application", APP_ICON));
        let warning = self.warning_icon.get_or_insert_with(|| {
            load_icon(ctx, "warning", include_bytes!("assets/warning.png"))
        });
        let max_height = (ctx.content_rect().height() - 100.0).max(100.0);
        let mut close = false;
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(0);
        let modal = egui::Modal::new(egui::Id::unique("about_dialog")).frame(frame).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 40.0).clamp(100.0, 493.0));
            ui.set_max_height(max_height + 50.0);
            if ui.visuals().dark_mode {
                let visuals = ui.visuals_mut();
                visuals.override_text_color = Some(visuals.strong_text_color());
                visuals.hyperlink_color = Color32::from_rgb(160, 210, 255);
            }
            egui::Frame::NONE
                .fill(ui.visuals().widgets.open.weak_bg_fill)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    let size = egui::TextStyle::Heading.resolve(ui.style()).size * 1.3;
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), size + 4.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            about_heading(ui, "About");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close = ui.add(egui::Button::new(RichText::new("×").size(size))
                                    .frame(false).min_size(egui::vec2(size + 4.0, size + 4.0)))
                                    .on_hover_text("Close").clicked();
                            });
                        },
                    );
                });
            egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(max_height).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        match icon {
                            Ok(icon) => { ui.image((icon.id(), egui::vec2(48.0, 48.0))); }
                            Err(error) => { ui.colored_label(Color32::LIGHT_RED, error.as_str()); }
                        }
                        about_heading(ui, "RustEd");
                    });
                    ui.label(concat!("Version ", env!("RUSTED_VERSION")));
                    ui.add(egui::Label::new("A lightweight text editor with search, filtering, and tailing.").wrap());
                    ui.hyperlink("https://github.com/peterhorsley/rusted");
                    ui.separator();
                    about_heading(ui, "Command-line usage");
                    ui.label(RichText::new("RustEd.exe [file] [-t]").monospace());
                    ui.label("file: Optional file to open");
                    ui.label("-t: Tail the file");
                    ui.separator();
                    about_heading(ui, "Shortcuts");
                    let column_width = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(0.0);
                    egui::Grid::new("about_shortcuts").num_columns(2).striped(false).max_col_width(column_width).show(ui, |ui| {
                        for (keys, description) in [
                            ("Alt + drag", "Select a rectangular block of text"),
                            ("Ctrl + mouse wheel", "Zoom editor text"),
                            ("Ctrl+ / Ctrl- / Ctrl+0", "Zoom in / out / reset the whole UI"),
                            ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous file tab"),
                            ("Ctrl+S", "Save current document"),
                             ("Ctrl+F", "Find / Replace"),
                            ("Ctrl+G", "Go to line"),
                            ("Ctrl+K", "Delete current line"),
                            ("Ctrl+D", "Toggle word wrap"),
                            ("Ctrl+T", "Toggle tail"),
                            ("Ctrl+E", "Toggle hidden characters"),
                            ("Ctrl+W", "Close current document"),
                            ("Ctrl+R / F5", "Reload file"),
                            ("Ctrl+Q", "Quit"),
                        ] {
                            ui.label(keys);
                            ui.label(description);
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    about_heading(ui, "Unsaved edits");
                    ui.horizontal_top(|ui| {
                        match warning {
                            Ok(icon) => {
                                let native = icon.size_vec2();
                                ui.image((icon.id(), native * (32.0 / native.x.max(native.y))));
                            }
                            Err(error) => { ui.colored_label(Color32::LIGHT_RED, error.as_str()); }
                        }
                        ui.add(egui::Label::new("RustEd is designed for power users.  When closing a file or quitting the program, by default, all unsaved local edits are automatically discarded, you will not be prompted to 'Save changes'.  Use Ctrl+S to save your changes whenever needed or enable prompting in the Program menu.").wrap());
                    });
                    ui.separator();
                    about_heading(ui, "Total Commander integration");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label("If you use ");
                        ui.hyperlink_to("Total Commander", "https://www.ghisler.com/");
                        ui.add(egui::Label::new(", open:").wrap());
                    });
                    ui.add(egui::Label::new("\nConfiguration > Options > Edit/View").wrap());
                    ui.label("\nSet External Viewer to C:\\path\\to\\rusted.exe \"%1\", allowing F3 to launch RustEd.");
                    ui.label("Set Editor to C:\\path\\to\\rusted.exe \"%1\" -t, allowing F4 to launch RustEd with tailing enabled.");
                    ui.separator();
                    let size = egui::TextStyle::Heading.resolve(ui.style()).size;
                    egui::CollapsingHeader::new(RichText::new("Font licence")
                        .font(FontId::new(size, egui::FontFamily::Name("Ubuntu Bold".into()))))
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(include_str!("assets/Ubuntu-Font-Licence.txt")).wrap());
                        });
                }).id
            }).inner
        });
        if close || ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            egui::scroll_area::State::default().store(ctx, modal.inner);
            self.about_open = false;
            self.focus_editor = self.browser.is_none();
        }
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
            if ui.add(toolbar_button(&icons.tail, "Tail", tab.tail_requested(), self.light_theme))
                .on_hover_text("Toggle file tailing (Ctrl+T)")
                .clicked()
            {
                toggle_tail = true;
            }
            if is_json {
                let response = ui.add_enabled(
                    self.browser.is_none() && !tab.tail && tab.file_ready(),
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
                let id = egui::Id::unique(("tab_file_metadata", t.id));
                let mut tooltip_shown = false;
                let r = ui.add(button)
                    .on_hover_ui(|ui| {
                        tooltip_shown = true;
                        ui.set_max_width(ui.spacing().tooltip_width);
                        ui.label(t.tooltip());
                        if let Some(path) = &t.path && t.file_ready() {
                            let cached = ui.ctx().data(|data| data.get_temp::<TabFileMetadata>(id));
                            let metadata = match cached {
                                Some(metadata) if metadata.path == *path => metadata,
                                _ => {
                                    let metadata = TabFileMetadata::start(path, ui.ctx());
                                    ui.ctx().data_mut(|data| data.insert_temp(id, metadata.clone()));
                                    metadata
                                }
                            };
                            ui.label(metadata.details());
                        }
                        if t.tail && let Some(error) = &t.tail_error {
                            ui.colored_label(Color32::LIGHT_RED, format!("Cannot tail: {error}"));
                        }
                    });
                if !tooltip_shown {
                    ui.ctx().data_mut(|data| data.remove::<TabFileMetadata>(id));
                }
                if t.tail {
                    paint_spinner(ui, &r, self.light_theme, t.tail_error.is_some());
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
                self.request_close_tab(i);
            } else if let Some(i) = close_others {
                self.request_close_other_tabs(i);
            } else if let Some(i) = select {
                self.select_tab(i);
            }
        });
    }

    pub(crate) fn browser_ui(&mut self, ui: &mut egui::Ui) {
        let mut b = self.browser.take().unwrap();
        b.poll_directory(ui.ctx());
        let mut cancel = false;
        let mut open_file: Option<PathBuf> = None;
        let mut nav: Option<PathBuf> = None;
        let mut activate: Option<usize> = None;
        let mut keyboard_activate = false;
        let mut path_changed = false;
        let path_id = egui::Id::unique("browser_path");
        let table_id = egui::Id::unique("browser_table");
        let mut focus_table = false;
        let mut path_enter = false;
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
            if b.mode == BrowserMode::SaveAs
                && ui.add_enabled(b.dir_valid && !b.dir_input.is_empty() && Path::new(&b.dir_input) == b.dir, egui::Button::new("New folder")).clicked()
            {
                b.new_folder = Some(NewFolderPrompt {
                    parent: PathBuf::from(&b.dir_input),
                    name: String::new(),
                    error: None,
                    needs_focus: true,
                    creating: None,
                });
            }
        });

        if b.mode == BrowserMode::Open && ui.is_enabled() && ui.memory(|memory| memory.has_focus(table_id))
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, Key::Tab))
        {
            ui.memory_mut(|memory| {
                memory.move_focus(egui::FocusDirection::None);
                memory.request_focus(path_id);
            });
        }

        if ui.is_enabled() && ui.memory(|memory| memory.has_focus(table_id)) {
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
                    b.selected_entry = (!b.entries.is_empty() || b.listing.is_some()).then_some(0);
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
        let table_height = (ui.available_height() - ui.spacing().interact_size.y - ui.spacing().item_spacing.y).max(0.0);
        let scroll = egui::ScrollArea::vertical().id_salt("browser_entries").max_height(table_height).auto_shrink([false, false]).show_rows(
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

        if b.mode == BrowserMode::Open {
            let mut open = false;
            let path_matches_file = |b: &Browser| b.file_target.as_deref() == Some(Path::new(&b.dir_input));
            let can_open = path_matches_file(&b) || b.selected_entry.is_some();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                open = ui.add_enabled(can_open, egui::Button::new("Open")).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label("Path:");
                    if ui.is_enabled() && b.focus_path > 0 {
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
                    if ui.is_enabled() && ui.memory(|memory| memory.has_focus(path_id) || memory.had_focus_last_frame(path_id)) {
                        ui.input_mut(|input| {
                            focus_table = input.consume_key(egui::Modifiers::NONE, Key::Tab);
                            if !focus_table {
                                path_enter = input.consume_key(egui::Modifiers::NONE, Key::Enter);
                            }
                        });
                        if focus_table || path_enter {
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
            });
            if path_changed {
                b.open_on_probe = false;
                if !b.dir_input.is_empty() {
                    b.path_changed();
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                }
            }
            if path_enter {
                let path = PathBuf::from(&b.dir_input);
                if path_matches_file(&b) {
                    open_file = Some(path);
                } else {
                    if !path.as_os_str().is_empty() && path != b.dir {
                        b.open_on_probe = true;
                        if b.probe.as_ref().is_none_or(|probe| probe.0 != path) {
                            b.probe_due = Some(std::time::Instant::now());
                        }
                    }
                    focus_table = true;
                }
            } else if open {
                if path_matches_file(&b) {
                    open_file = Some(PathBuf::from(&b.dir_input));
                } else {
                    activate = b.selected_entry;
                }
            }
            if b.open_on_probe && path_matches_file(&b) {
                b.open_on_probe = false;
                open_file = Some(PathBuf::from(&b.dir_input));
            }
            if focus_table {
                b.selected_entry = (!b.entries.is_empty() || b.listing.is_some()).then_some(0);
                b.scroll_to_entry = true;
                b.focus_path = 0;
                ui.memory_mut(|memory| {
                    memory.move_focus(egui::FocusDirection::None);
                    memory.request_focus(table_id);
                });
            }
        }

        if b.mode == BrowserMode::SaveAs {
            let synced = (b.dir_input.clone(), b.name.clone());
            if b.path_synced != synced {
                b.path_input = join_save_path(&synced.0, &synced.1);
                b.path_synced = synced;
            }
            let valid_dir = !b.dir_input.is_empty() && Path::new(&b.dir_input) == b.dir && b.dir_valid;
            let mut save = false;
            let mut enter = false;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                save = ui.add_enabled(valid_dir, egui::Button::new("Save")).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label("Path:");
                    let end = b.path_input.chars().count();
                    let select = if ui.is_enabled() && b.focus_path > 0 {
                        b.focus_path -= 1;
                        if b.focus_path > 0 {
                            ui.ctx().request_repaint();
                        }
                        Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end)))
                    } else if ui.is_enabled() && std::mem::take(&mut b.focus_name) {
                        Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end)))
                    } else {
                        None
                    };
                    if let Some(range) = select {
                        ui.memory_mut(|memory| memory.request_focus(path_id));
                        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), path_id).unwrap_or_default();
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), path_id);
                    }
                    let output = TextEdit::singleline(&mut b.path_input)
                        .id(path_id)
                        .desired_width(ui.available_width())
                        .show(ui);
                    enter = ui.is_enabled() && output.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if output.response.changed() {
                        b.focus_path = 0;
                        let (dir, name) = split_save_path(&b.path_input, &b.dir_input);
                        let dir_changed = dir != b.dir_input;
                        b.dir_input = dir;
                        b.name = name;
                        b.path_synced = (b.dir_input.clone(), b.name.clone());
                        if dir_changed && !b.dir_input.is_empty() {
                            b.path_changed();
                            ui.ctx().request_repaint_after(Duration::from_millis(250));
                        }
                    }
                });
            });
            let directory = Path::new(&b.dir_input);
            let valid_dir = !b.dir_input.is_empty() && directory == b.dir && b.dir_valid;
            if valid_dir && (save || enter) && !b.name.trim().is_empty() {
                open_file = Some(directory.join(b.name.trim()));
            }
        }

        if let Some(entry) = activate.and_then(|index| b.entries.get(index)) {
            if entry.is_dir && entry.name == ".." {
                b.up();
                if keyboard_activate {
                    b.selected_entry = (!b.entries.is_empty() || b.listing.is_some()).then_some(0);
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

        if ui.is_enabled() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            cancel = true;
        }

        if let Some(d) = nav {
            b.go(d);
            if keyboard_activate {
                b.selected_entry = (!b.entries.is_empty() || b.listing.is_some()).then_some(0);
            }
        }
        if b.listing.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if cancel {
            self.close_browser();
        } else if let Some(p) = open_file {
            match b.mode {
                BrowserMode::Open => self.open_path(p),
                BrowserMode::SaveAs => {
                    let close_after_save = self.close_after_save;
                    if !self.start_save(self.active, p, close_after_save.is_some()) {
                        b.error = self.tabs[self.active].message.clone();
                        self.browser = Some(b);
                        return;
                    }
                    if close_after_save.is_some() {
                        b.error = None;
                        self.browser = Some(b);
                    } else {
                        self.close_browser();
                    }
                    return;
                }
            }
            self.close_browser();
        } else {
            self.browser = Some(b);
        }
    }

    pub(crate) fn new_folder_ui(&mut self, ctx: &egui::Context) {
        let Some(browser) = self.browser.as_mut() else { return };
        let was_open = browser.new_folder.is_some();
        browser.poll_new_folder();
        if was_open && browser.new_folder.is_none() {
            ctx.request_repaint();
        }
        let Some(prompt) = browser.new_folder.as_mut() else { return };
        if prompt.creating.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if prompt.needs_focus {
            egui::Popup::close_all(ctx);
            ctx.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        let mut create = false;
        let mut cancel = false;
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(0);
        egui::Modal::new(egui::Id::unique("new_folder_prompt")).frame(frame).show(ctx, |ui| {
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
                            ui.heading("New folder");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let button = egui::Button::new(RichText::new("×").size(size))
                                    .frame(false).min_size(egui::vec2(size + 4.0, size + 4.0));
                                cancel |= ui.add(button).on_hover_text("Close").clicked();
                            });
                        },
                    );
                });
            egui::Frame::NONE.inner_margin(12).show(ui, |ui| {
                ui.label(format!("Create in: {}", prompt.parent.display()));
                ui.label("Folder name:");
                let response = ui.add_enabled(prompt.creating.is_none(), TextEdit::singleline(&mut prompt.name)
                    .id(egui::Id::unique("new_folder_name"))
                    .desired_width(ui.available_width()));
                if prompt.needs_focus {
                    response.request_focus();
                }
                create |= response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                if let Some(error) = &prompt.error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                if prompt.creating.is_some() {
                    ui.label("Creating folder; this may continue after closing the dialog.");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    create |= ui.add_enabled(prompt.creating.is_none(), egui::Button::new("Create")).clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
            });
        });
        prompt.needs_focus = false;
        if cancel || ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.cancel_new_folder();
        } else if create {
            let name = Path::new(&prompt.name);
            let mut components = name.components();
            if prompt.name.trim().is_empty()
                || !matches!(components.next(), Some(Component::Normal(_)))
                || components.next().is_some()
                || name.file_name() != Some(std::ffi::OsStr::new(&prompt.name))
            {
                prompt.error = Some("Enter a single folder name.".into());
                prompt.needs_focus = true;
                return;
            }
            let path = prompt.parent.join(name);
            let worker_path = path.clone();
            let worker_ctx = ctx.clone();
            let (sender, receiver) = std::sync::mpsc::channel();
            match std::thread::Builder::new().name("create-folder".into()).spawn(move || {
                let _ = sender.send(std::fs::create_dir(worker_path));
                worker_ctx.request_repaint();
            }) {
                Ok(_) => {
                    prompt.error = None;
                    prompt.creating = Some((path, receiver));
                }
                Err(error) => prompt.error = Some(format!("Cannot start folder creation: {error}")),
            }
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
