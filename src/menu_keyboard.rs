use eframe::egui::{self, Key};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Menu {
    #[default]
    File,
    Edit,
    Program,
}

impl Menu {
    fn adjacent(self, next: bool) -> Self {
        match (self, next) {
            (Self::File, true) | (Self::Program, false) => Self::Edit,
            (Self::Edit, true) | (Self::File, false) => Self::Program,
            (Self::Program, true) | (Self::Edit, false) => Self::File,
        }
    }

    fn from_key(key: Key) -> Option<Self> {
        match key {
            Key::F => Some(Self::File),
            Key::E => Some(Self::Edit),
            Key::P => Some(Self::Program),
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct MenuKeyboard {
    active: bool,
    alt_down: bool,
    alt_used: bool,
    current: Option<Menu>,
    selected: Menu,
    pending: Option<Menu>,
    focus_top: bool,
    pub(crate) focus_first: bool,
    pub(crate) key: Option<Key>,
    previous_focus: Option<egui::Id>,
    closed: bool,
}

impl MenuKeyboard {
    pub(crate) fn begin(ctx: &egui::Context) -> Self {
        let id = egui::Id::unique("main_menu_keyboard");
        let mut state = ctx.data(|data| data.get_temp::<Self>(id)).unwrap_or_default();
        state.key = None;
        state.closed = false;
        let focus = ctx.memory(|memory| memory.focused());
        let pointer_down = ctx.input(|input| input.pointer.any_down());
        let mut close = false;
        let mut restore = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                match event {
                    egui::Event::WindowFocused(false) => {
                        close = state.active || state.current.is_some();
                        state = Self::default();
                    }
                    egui::Event::ModifiersChanged(modifiers) => {
                        if modifiers.alt && !state.alt_down {
                            state.alt_down = true;
                            state.alt_used = pointer_down || modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.shift;
                        } else if !modifiers.alt && state.alt_down {
                            state.alt_down = false;
                            if !state.alt_used {
                                if state.active {
                                    state.active = false;
                                    state.current = None;
                                    state.pending = None;
                                    close = true;
                                    restore = true;
                                } else {
                                    state.active = true;
                                    state.previous_focus = focus;
                                    state.selected = Menu::File;
                                    state.focus_top = true;
                                }
                            }
                        }
                        if state.alt_down && (modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.shift) {
                            state.alt_used = true;
                        }
                    }
                    egui::Event::PointerButton { pressed: true, .. } if state.alt_down => {
                        state.alt_used = true;
                    }
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        if (state.alt_down || modifiers.alt) && !matches!(key, Key::AltLeft | Key::AltRight) {
                            state.alt_used = true;
                        }
                        if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                            return true;
                        }
                        if modifiers.alt {
                            if let Some(menu) = Menu::from_key(*key) {
                                if !state.active {
                                    state.previous_focus = focus;
                                }
                                state.active = true;
                                state.open(menu);
                                return false;
                            }
                            if state.current.is_some() && key.name().len() == 1
                                && key.name().chars().all(|c| c.is_ascii_alphanumeric())
                            {
                                if !state.active {
                                    state.previous_focus = focus;
                                }
                                state.active = true;
                                state.key = Some(*key);
                                return false;
                            }
                        } else if state.active || state.current.is_some() {
                            if *key == Key::Escape {
                                state.active = false;
                                state.current = None;
                                state.pending = None;
                                close = true;
                                restore = true;
                                return false;
                            }
                            if state.current.is_none() {
                                if let Some(menu) = Menu::from_key(*key) {
                                    state.open(menu);
                                    return false;
                                }
                                match key {
                                    Key::ArrowLeft | Key::ArrowRight => {
                                        state.selected = state.selected.adjacent(*key == Key::ArrowRight);
                                        state.focus_top = true;
                                        return false;
                                    }
                                    Key::ArrowDown | Key::Enter | Key::Space => {
                                        state.open(state.selected);
                                        return false;
                                    }
                                    _ => {}
                                }
                            } else if key.name().len() == 1 && key.name().chars().all(|c| c.is_ascii_alphanumeric()) {
                                if !state.active {
                                    state.previous_focus = focus;
                                }
                                state.active = true;
                                state.key = Some(*key);
                                return false;
                            }
                        }
                    }
                    egui::Event::Text(_) if state.active || (state.alt_down && !state.alt_used) => return false,
                    _ => {}
                }
                true
            });
        });
        if close {
            egui::Popup::close_all(ctx);
        }
        if restore {
            if let Some(id) = state.previous_focus.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
        state
    }

    fn open(&mut self, menu: Menu) {
        self.selected = menu;
        self.current = Some(menu);
        self.pending = Some(menu);
        self.focus_first = true;
        self.focus_top = false;
    }

    pub(crate) fn before_menu(&mut self, ui: &egui::Ui, menu: Menu) {
        if self.pending == Some(menu) {
            egui::Popup::open_id(ui.ctx(), ui.next_auto_id().with("popup"));
            self.pending = None;
        }
    }

    pub(crate) fn top_response(&mut self, response: &egui::Response, menu: Menu) {
        if self.focus_top && self.selected == menu {
            response.request_focus();
            self.focus_top = false;
        }
    }

    pub(crate) fn show_underlines(&self) -> bool {
        self.active || self.alt_down
    }

    pub(crate) fn activated(&mut self) {
        self.active = false;
        self.current = None;
        self.pending = None;
        self.focus_first = false;
        self.closed = true;
    }

    pub(crate) fn finish(mut self, ctx: &egui::Context, shown: Option<Menu>) {
        if self.closed {
            if let Some(id) = self.previous_focus.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        } else {
            if let Some(menu) = shown {
                self.current = Some(menu);
            } else if self.current.is_some() && self.pending.is_none() {
                self.active = false;
                self.current = None;
                self.previous_focus = None;
                self.focus_first = false;
            }
        }
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("main_menu_keyboard"), self));
    }
}

pub(crate) fn label(ui: &egui::Ui, text: &str, mnemonic: char, underline: bool) -> egui::WidgetText {
    if underline {
        if let Some((index, character)) = text.char_indices().find(|(_, c)| c.eq_ignore_ascii_case(&mnemonic)) {
            let end = index + character.len_utf8();
            return egui::WidgetText::concat(ui, [
                egui::RichText::new(&text[..index]),
                egui::RichText::new(&text[index..end]).underline(),
                egui::RichText::new(&text[end..]),
            ]);
        }
    }
    text.to_owned().into()
}

pub(crate) fn entry_label(index: usize, text: &str) -> (String, Option<char>) {
    let mnemonic = "1234567890ABCDEFGHIJKLMOPQRSTUVWXYZ".chars().nth(index);
    match mnemonic {
        Some(character) => (format!("{character}  {text}"), Some(character)),
        None => (text.to_owned(), None),
    }
}

pub(crate) fn item(
    ui: &mut egui::Ui,
    keyboard: &mut MenuKeyboard,
    text: &str,
    mnemonic: char,
    shortcut: &str,
    enabled: bool,
    key: Option<Key>,
) -> bool {
    let button = egui::Button::new(label(ui, text, mnemonic, true)).shortcut_text(shortcut);
    let response = ui.add_enabled(enabled, button);
    if keyboard.focus_first && enabled && !ui.is_sizing_pass() {
        response.request_focus();
        keyboard.focus_first = false;
    }
    enabled && (clicked(ui, &response) || key == Key::from_name(&mnemonic.to_string()))
}

pub(crate) fn clicked(ui: &egui::Ui, response: &egui::Response) -> bool {
    let clicked = response.clicked();
    if clicked && !response.clicked_by(egui::PointerButton::Primary) && response.has_focus() {
        ui.input_mut(|input| {
            let space = input.events.iter().any(|event| matches!(
                event, egui::Event::Key { key: Key::Space, pressed: true, .. }
            ));
            input.events.retain(|event| !matches!(
                event, egui::Event::Key { key: Key::Enter | Key::Space, pressed: true, .. }
            ) && !(space && matches!(event, egui::Event::Text(text) if text == " ")));
        });
    }
    clicked
}

pub(crate) fn open_submenu(ui: &egui::Ui, keyboard: &mut MenuKeyboard, key: Option<Key>, mnemonic: Key, enabled: bool) {
    if enabled && key == Some(mnemonic) {
        let id = ui.next_auto_id();
        ui.memory_mut(|memory| {
            memory.request_focus(id);
            memory.move_focus(egui::FocusDirection::Right);
        });
        keyboard.key = None;
    }
}

pub(crate) fn root_key(ui: &egui::Ui, keyboard: &MenuKeyboard) -> Option<Key> {
    let child_open = egui::containers::menu::MenuState::from_ui(ui, |state, _| state.open_item.is_some());
    if child_open { None } else { keyboard.key }
}
