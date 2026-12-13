use crate::app::Tab;
use eframe::egui::{self, Color32, Key};

pub(crate) const BOTTOM_PADDING_ROWS: f32 = 2.0;

#[cfg(windows)]
pub(crate) fn configure_font(ctx: &egui::Context) -> std::io::Result<()> {
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "SystemRoot is not set"))?;
    load_consolas(ctx, &std::path::Path::new(&root).join("Fonts").join("consola.ttf"))
}

#[cfg(windows)]
fn load_consolas(ctx: &egui::Context, path: &std::path::Path) -> std::io::Result<()> {
    let bytes = std::fs::read(path)
        .map_err(|error| std::io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    ctx.add_font(egui::FontInsert::new(
        "Consolas",
        egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
            y_offset_factor: 0.1,
            ..Default::default()
        }),
        vec![egui::InsertFontFamily {
            family: egui::FontFamily::Monospace,
            priority: egui::FontPriority::Highest,
        }],
    ));
    Ok(())
}

pub(crate) fn paint_tab_marker(painter: &egui::Painter, x: f32, y: f32, advance_width: f32) {
    let stroke = egui::Stroke::new(1.0, Color32::from_gray(140));
    let cell = advance_width / 4.0;
    for i in 0..3 {
        let left = x + (i as f32 + 0.2) * cell;
        painter.line_segment([egui::pos2(left, y), egui::pos2(left + 0.6 * cell, y)], stroke);
    }
    let left = x + 3.15 * cell;
    let right = x + 3.8 * cell;
    let tip = egui::pos2(right, y);
    painter.line_segment([egui::pos2(left, y), tip], stroke);
    painter.line_segment([egui::pos2(right - 0.3 * cell, y - 0.25 * cell), tip], stroke);
    painter.line_segment([egui::pos2(right - 0.3 * cell, y + 0.25 * cell), tip], stroke);
}

pub(crate) fn user_interacted(ui: &egui::Ui, rect: egui::Rect) -> bool {
    let (pos, interacted) = ui.input(|i| {
        let Some(pos) = i.pointer.hover_pos() else { return (None, false) };
        (Some(pos), i.pointer.primary_pressed()
            || (!i.modifiers.command
                && i.raw.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))))
    });
    interacted && pos.is_some_and(|p| rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
}

pub(crate) fn stop_tail_on_editor_scroll(ui: &egui::Ui, tab: &mut Tab, focus_id: egui::Id) {
    if !tab.tail {
        return;
    }
    let rect = ui.available_rect_before_wrap();
    let focused = ui.memory(|memory| memory.has_focus(focus_id));
    let (pos, wheel, keyboard) = ui.input(|input| {
        let wheel = input.raw.events.iter().any(|event| matches!(
            event, egui::Event::MouseWheel { delta, modifiers, .. } if *delta != egui::Vec2::ZERO && !modifiers.command
        ));
        let keyboard = focused && input.events.iter().any(|event| matches!(
            event, egui::Event::Key { key: Key::PageUp | Key::PageDown, pressed: true, modifiers, .. }
                if !modifiers.alt && !modifiers.command
        ) || matches!(
            event, egui::Event::Key { key: Key::ArrowUp | Key::ArrowDown, pressed: true, modifiers, .. }
                if !modifiers.alt && !modifiers.command && !modifiers.shift
        ) || matches!(
            event, egui::Event::Key { key: Key::Home | Key::End, pressed: true, modifiers, .. }
                if modifiers.command && !modifiers.alt
        ) || matches!(
            event, egui::Event::Key { key: Key::ArrowUp | Key::ArrowDown, pressed: true, modifiers, .. }
                if modifiers.command && !modifiers.alt
        ));
        (input.pointer.hover_pos(), wheel, keyboard)
    });
    let wheel_over_editor = wheel && pos.is_some_and(|pos| {
        rect.contains(pos) && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
    });
    if wheel_over_editor || keyboard {
        tab.tail = false;
        tab.scroll_to_end = false;
    }
}

pub(crate) fn stop_tail_on_scrollbar(ui: &egui::Ui, tab: &mut Tab, scroll_id: egui::Id) {
    // egui derives each scrollbar's interaction ID from the scroll area and axis.
    if tab.tail && (0_usize..2).any(|axis| ui.ctx().read_response(scroll_id.with(axis))
        .is_some_and(|response| response.is_pointer_button_down_on()))
    {
        tab.tail = false;
        tab.scroll_to_end = false;
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn consolas_is_primary_monospace_and_keeps_fallbacks() {
        let ctx = egui::Context::default();
        let root = std::env::var_os("SystemRoot").expect("Windows provides SystemRoot");
        let path = std::path::Path::new(&root).join("Fonts").join("consola.ttf");
        let expected = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                assert_eq!(configure_font(&ctx).unwrap_err().kind(), error.kind());
                return;
            }
        };
        configure_font(&ctx).unwrap();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.ctx().fonts(|fonts| {
                let definitions = fonts.definitions();
                let monospace = &definitions.families[&egui::FontFamily::Monospace];
                assert_eq!(monospace[0], "Consolas");
                assert!(monospace.iter().any(|name| name == "Hack"));
                assert_eq!(definitions.font_data["Consolas"].bytes(), expected);
                assert_eq!(definitions.families[&egui::FontFamily::Proportional][0], "Ubuntu-Light");
            });
        });
        output.textures_delta.clear();
    }

    #[test]
    fn missing_consolas_reports_path() {
        let ctx = egui::Context::default();
        let path = std::env::temp_dir().join(format!(
            "rusted-missing-font-{}-{}.ttf", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
        ));
        let error = load_consolas(&ctx, &path).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert!(error.to_string().contains(&path.display().to_string()));
    }
}
