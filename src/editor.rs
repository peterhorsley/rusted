use crate::app::Tab;
use eframe::egui::{self, Color32, Key};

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
