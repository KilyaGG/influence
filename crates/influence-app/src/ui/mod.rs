pub mod hud;
pub mod map_editor;
pub mod menu;
pub mod settings;

use macroquad::prelude::*;

use crate::theme::{
    draw_text_centered, draw_text_left, fit_font_size, is_mobile, lerp_color, sf, ui_scale,
    with_alpha, ACCENT_CYAN, PANEL_BG, PANEL_BORDER, TEXT_MUTED, TEXT_PRIMARY,
};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CircleIcon {
    OverviewArrows,
    Gear,
    Grid,
    Power,
    CenterDot,
}

pub fn draw_glass_panel(rect: Rect, border_color: Color) {
    let mobile = is_mobile();
    let s = ui_scale();
    let lw = (1.6 * s.sqrt()).clamp(1.2, if mobile { 4.5 } else { 3.0 });
    draw_rectangle(rect.x, rect.y, rect.w, rect.h, PANEL_BG);
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, border_color);
}

pub fn rect_hovered(rect: Rect) -> bool {
    if !touches().is_empty() {
        return false;
    }
    let (mx, my) = mouse_position();
    rect.contains(vec2(mx, my))
}

pub fn rect_clicked(rect: Rect) -> bool {
    let (mx, my) = mouse_position();
    if is_mouse_button_released(MouseButton::Left) && rect.contains(vec2(mx, my)) {
        return true;
    }
    for t in touches() {
        if matches!(t.phase, TouchPhase::Ended) && rect.contains(t.position) {
            return true;
        }
    }
    false
}

pub fn rect_down(rect: Rect) -> bool {
    let (mx, my) = mouse_position();
    if is_mouse_button_down(MouseButton::Left) && rect.contains(vec2(mx, my)) {
        return true;
    }
    touches()
        .iter()
        .any(|t| rect.contains(t.position) && !matches!(t.phase, TouchPhase::Ended))
}

/// Crisp dark wireframe neon button matching the reference menu aesthetic.
pub fn ui_button(
    rect: Rect,
    label: &str,
    accent: Color,
    enabled: bool,
    font: &Font,
    font_size: u16,
) -> bool {
    let hovered = enabled && rect_hovered(rect);
    let pressed = enabled && rect_down(rect);
    let mobile = is_mobile();
    let s = ui_scale();
    let lw = (1.7 * s.sqrt()).clamp(1.3, if mobile { 4.5 } else { 3.0 });

    let bg = if !enabled {
        Color::new(0.02, 0.03, 0.05, 0.72)
    } else if pressed {
        with_alpha(accent, 0.24)
    } else if hovered {
        with_alpha(accent, 0.13)
    } else {
        Color::new(0.015, 0.022, 0.034, 0.92)
    };

    let border = if !enabled {
        with_alpha(PANEL_BORDER, 0.38)
    } else if hovered || pressed {
        lerp_color(accent, WHITE, 0.22)
    } else {
        with_alpha(accent, 0.85)
    };

    draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg);
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, border);

    let text_col = if enabled {
        lerp_color(accent, TEXT_PRIMARY, 0.42)
    } else {
        with_alpha(TEXT_MUTED, 0.55)
    };
    let draw_size = if mobile {
        fit_font_size(
            font,
            label,
            font_size,
            sf(9, s).min(font_size),
            (rect.w - 10.0 * s).max(20.0),
        )
    } else {
        font_size
    };
    draw_text_centered(
        font,
        label,
        rect.x + rect.w * 0.5,
        rect.y + rect.h * 0.5,
        draw_size,
        text_col,
    );

    enabled && rect_clicked(rect)
}

/// Iconic split `"Новая игра" | [ ▶ ]` wireframe button from the reference menu.
pub fn ui_split_play_button(
    rect: Rect,
    label: &str,
    accent: Color,
    font: &Font,
    font_size: u16,
) -> bool {
    let hovered = rect_hovered(rect);
    let pressed = rect_down(rect);
    let mobile = is_mobile();
    let s = ui_scale();
    let ms = if mobile { s.max(1.0) } else { 1.0 };
    let gap = (rect.h * 0.14).clamp(6.0, 14.0 * ms);
    let icon_w = rect.h;
    let main_rect = Rect::new(rect.x, rect.y, (rect.w - icon_w - gap).max(40.0), rect.h);
    let icon_rect = Rect::new(main_rect.x + main_rect.w + gap, rect.y, icon_w, rect.h);
    let lw = (1.8 * s.sqrt()).clamp(1.4, if mobile { 4.8 } else { 3.2 });

    let bg = if pressed {
        with_alpha(accent, 0.25)
    } else if hovered {
        with_alpha(accent, 0.14)
    } else {
        Color::new(0.015, 0.022, 0.034, 0.92)
    };
    let border = if hovered || pressed {
        lerp_color(accent, WHITE, 0.22)
    } else {
        with_alpha(accent, 0.88)
    };

    draw_rectangle(main_rect.x, main_rect.y, main_rect.w, main_rect.h, bg);
    draw_rectangle_lines(main_rect.x, main_rect.y, main_rect.w, main_rect.h, lw, border);
    draw_rectangle(icon_rect.x, icon_rect.y, icon_rect.w, icon_rect.h, bg);
    draw_rectangle_lines(icon_rect.x, icon_rect.y, icon_rect.w, icon_rect.h, lw, border);

    let text_col = lerp_color(accent, TEXT_PRIMARY, 0.38);
    let draw_size = if mobile {
        fit_font_size(
            font,
            label,
            font_size,
            sf(9, s).min(font_size),
            (main_rect.w - 10.0 * s).max(20.0),
        )
    } else {
        font_size
    };
    draw_text_centered(
        font,
        label,
        main_rect.x + main_rect.w * 0.5,
        main_rect.y + main_rect.h * 0.5,
        draw_size,
        text_col,
    );

    let cx = icon_rect.x + icon_rect.w * 0.5;
    let cy = icon_rect.y + icon_rect.h * 0.5;
    let r = (icon_rect.h * 0.22).clamp(6.0, 18.0 * ms);
    draw_triangle(
        vec2(cx - r * 0.65, cy - r),
        vec2(cx - r * 0.65, cy + r),
        vec2(cx + r * 1.0, cy),
        accent,
    );

    rect_clicked(rect)
}

/// Thin circular wireframe icon button (used in the game dock and menu footer).
pub fn ui_circle_icon_button(cx: f32, cy: f32, radius: f32, accent: Color, icon: CircleIcon) -> bool {
    ui_circle_icon_button_enabled(cx, cy, radius, accent, icon, true)
}

/// Thin circular wireframe icon button with explicit enabled/disabled state.
pub fn ui_circle_icon_button_enabled(
    cx: f32,
    cy: f32,
    radius: f32,
    accent: Color,
    icon: CircleIcon,
    enabled: bool,
) -> bool {
    let (mx, my) = mouse_position();
    let ptr_dist = vec2(mx, my).distance(vec2(cx, cy));
    let hovered = enabled && touches().is_empty() && ptr_dist <= radius;
    let pressed = enabled
        && ((is_mouse_button_down(MouseButton::Left) && hovered)
            || touches()
                .iter()
                .any(|t| t.position.distance(vec2(cx, cy)) <= radius && !matches!(t.phase, TouchPhase::Ended)));

    let fill = if !enabled {
        Color::new(0.02, 0.03, 0.05, 0.72)
    } else if pressed {
        with_alpha(accent, 0.24)
    } else if hovered {
        with_alpha(accent, 0.13)
    } else {
        Color::new(0.015, 0.022, 0.034, 0.90)
    };
    let ring = if !enabled {
        with_alpha(PANEL_BORDER, 0.38)
    } else if hovered || pressed {
        lerp_color(accent, WHITE, 0.25)
    } else {
        with_alpha(accent, 0.85)
    };
    let icon_col = if enabled {
        ring
    } else {
        with_alpha(TEXT_MUTED, 0.45)
    };

    let lw = (1.8 * (radius / 24.0).clamp(0.85, if is_mobile() { 2.8 } else { 1.8 }))
        .clamp(1.4, if is_mobile() { 5.0 } else { 3.0 });
    draw_circle(cx, cy, radius, fill);
    draw_circle_lines(cx, cy, radius, lw, ring);
    draw_circle_icon(cx, cy, radius, icon_col, icon);

    if !enabled {
        return false;
    }

    let mouse_click = is_mouse_button_released(MouseButton::Left) && ptr_dist <= radius;
    let touch_click = touches()
        .iter()
        .any(|t| matches!(t.phase, TouchPhase::Ended) && t.position.distance(vec2(cx, cy)) <= radius);
    mouse_click || touch_click
}

fn draw_circle_icon(cx: f32, cy: f32, radius: f32, col: Color, icon: CircleIcon) {
    let s = radius * 0.44;
    let lw = (1.6 * (radius / 24.0).clamp(0.85, if is_mobile() { 2.8 } else { 1.8 }))
        .clamp(1.2, if is_mobile() { 4.5 } else { 2.8 });
    match icon {
        CircleIcon::OverviewArrows => {
            for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let tip = vec2(cx + sx * s * 0.28, cy + sy * s * 0.28);
                let tail = vec2(cx + sx * s * 0.92, cy + sy * s * 0.92);
                draw_line(tip.x, tip.y, tail.x, tail.y, lw, col);
                draw_line(tip.x, tip.y, tip.x + sx * s * 0.38, tip.y, lw, col);
                draw_line(tip.x, tip.y, tip.x, tip.y + sy * s * 0.38, lw, col);
            }
        }
        CircleIcon::Gear => {
            draw_circle_lines(cx, cy, s * 0.48, lw, col);
            for i in 0..8 {
                let a = (i as f32 / 8.0) * std::f32::consts::TAU;
                let (sa, ca) = a.sin_cos();
                draw_line(
                    cx + ca * s * 0.56,
                    cy + sa * s * 0.56,
                    cx + ca * s * 0.90,
                    cy + sa * s * 0.90,
                    lw * 1.15,
                    col,
                );
            }
        }
        CircleIcon::Grid => {
            draw_poly_lines(cx, cy, 6, s * 0.85, 0.0, lw, col);
            draw_circle(cx, cy, s * 0.22, col);
        }
        CircleIcon::Power => {
            draw_circle_lines(cx, cy + s * 0.08, s * 0.65, lw, col);
            draw_line(cx, cy - s * 0.85, cx, cy + s * 0.05, lw * 1.1, col);
        }
        CircleIcon::CenterDot => {
            draw_circle_lines(cx, cy, s * 0.65, lw, col);
            draw_circle(cx, cy, s * 0.24, col);
        }
    }
}

/// High-contrast selectable wireframe chip.
pub fn ui_chip(
    rect: Rect,
    label: &str,
    selected: bool,
    accent: Color,
    font: &Font,
    font_size: u16,
) -> bool {
    let hovered = rect_hovered(rect);
    let bg = if selected {
        with_alpha(accent, 0.20)
    } else if hovered {
        with_alpha(accent, 0.10)
    } else {
        Color::new(0.020, 0.028, 0.042, 0.92)
    };
    let border = if selected {
        accent
    } else if hovered {
        with_alpha(accent, 0.72)
    } else {
        with_alpha(PANEL_BORDER, 0.85)
    };
    let text_col = if selected {
        TEXT_PRIMARY
    } else if hovered {
        lerp_color(TEXT_PRIMARY, accent, 0.25)
    } else {
        Color::new(0.84, 0.89, 0.96, 0.96)
    };

    let mobile = is_mobile();
    let s = ui_scale();
    let lw = if selected { 1.8 } else { 1.3 }
        * s.sqrt().clamp(0.95, if mobile { 2.2 } else { 1.5 });
    draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg);
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, border);
    let draw_size = if mobile {
        fit_font_size(
            font,
            label,
            font_size,
            sf(9, s).min(font_size),
            (rect.w - 8.0 * s).max(16.0),
        )
    } else {
        font_size
    };
    draw_text_centered(
        font,
        label,
        rect.x + rect.w * 0.5,
        rect.y + rect.h * 0.5,
        draw_size,
        text_col,
    );
    rect_clicked(rect)
}

pub fn ui_toggle_row(
    rect: Rect,
    title: &str,
    subtitle: &str,
    value: bool,
    font: &Font,
) -> bool {
    let mobile = is_mobile();
    let s = ui_scale();
    let ms = if mobile { s.max(1.0) } else { 1.0 };
    let hovered = rect_hovered(rect);
    let bg = if hovered {
        Color::new(0.04, 0.06, 0.09, 0.94)
    } else {
        Color::new(0.018, 0.024, 0.036, 0.90)
    };
    let border = if value {
        with_alpha(ACCENT_CYAN, 0.78)
    } else {
        with_alpha(PANEL_BORDER, 0.80)
    };
    let lw = (1.3 * s.sqrt()).clamp(1.1, if mobile { 4.0 } else { 2.4 });

    draw_rectangle(rect.x, rect.y, rect.w, rect.h, bg);
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, border);

    let pad_x = (rect.h * 0.28).clamp(10.0, 22.0 * ms);
    let text_x = rect.x + pad_x;
    let sw_h = (rect.h * 0.48).clamp(20.0, 38.0 * ms);
    let sw_w = sw_h * 2.05;
    let sw_x = rect.x + rect.w - sw_w - pad_x;
    let sw_y = rect.y + (rect.h - sw_h) * 0.5;
    let max_text_w = (sw_x - text_x - pad_x * 0.5).max(40.0);

    if subtitle.is_empty() {
        let base_sz = if mobile {
            (rect.h * 0.34).round().clamp(14.0, 32.0 * ms) as u16
        } else {
            (rect.h * 0.40).round().clamp(14.0, 32.0) as u16
        };
        let title_sz = if mobile {
            fit_font_size(font, title, base_sz, sf(10, s).min(base_sz), max_text_w)
        } else {
            base_sz
        };
        draw_text_left(font, title, text_x, rect.y + rect.h * 0.5, title_sz, TEXT_PRIMARY);
    } else if mobile {
        let base_title = (rect.h * 0.31).round().clamp(14.0, 30.0 * ms) as u16;
        let base_sub = (rect.h * 0.22).round().clamp(11.0, 24.0 * ms) as u16;
        let title_sz = fit_font_size(font, title, base_title, sf(10, s).min(base_title), max_text_w);
        let sub_sz = fit_font_size(font, subtitle, base_sub, sf(9, s).min(base_sub), max_text_w);
        draw_text_left(font, title, text_x, rect.y + rect.h * 0.33, title_sz, TEXT_PRIMARY);
        draw_text_left(font, subtitle, text_x, rect.y + rect.h * 0.72, sub_sz, TEXT_MUTED);
    } else {
        let title_sz = (rect.h * 0.35).round().clamp(14.0, 30.0) as u16;
        let sub_sz = (rect.h * 0.27).round().clamp(11.0, 24.0) as u16;
        draw_text_left(font, title, text_x, rect.y + rect.h * 0.34, title_sz, TEXT_PRIMARY);
        draw_text_left(font, subtitle, text_x, rect.y + rect.h * 0.72, sub_sz, TEXT_MUTED);
    }

    let track_col = if value {
        with_alpha(ACCENT_CYAN, 0.25)
    } else {
        Color::new(0.05, 0.07, 0.11, 1.0)
    };
    draw_rectangle(sw_x, sw_y, sw_w, sw_h, track_col);
    draw_rectangle_lines(sw_x, sw_y, sw_w, sw_h, lw, border);
    let inset = (sw_h * 0.14).clamp(3.0, 5.0 * ms);
    let knob_s = sw_h - inset * 2.0;
    let knob_x = if value {
        sw_x + sw_w - knob_s - inset
    } else {
        sw_x + inset
    };
    draw_rectangle(
        knob_x,
        sw_y + inset,
        knob_s,
        knob_s,
        if value { ACCENT_CYAN } else { TEXT_MUTED },
    );

    rect_clicked(rect)
}

pub fn ui_stepper_row(
    rect: Rect,
    label: &str,
    value_text: &str,
    can_dec: bool,
    can_inc: bool,
    font: &Font,
) -> Option<i32> {
    let mobile = is_mobile();
    let s = ui_scale();
    let ms = if mobile { s.max(1.0) } else { 1.0 };
    let lw = (1.3 * s.sqrt()).clamp(1.1, if mobile { 4.0 } else { 2.4 });
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::new(0.018, 0.024, 0.036, 0.90),
    );
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, PANEL_BORDER);

    let pad_x = (rect.h * 0.28).clamp(10.0, 22.0 * ms);
    let base_label_sz = (rect.h * 0.40).round().clamp(14.0, 32.0 * ms) as u16;
    let val_sz = (rect.h * 0.43).round().clamp(15.0, 34.0 * ms) as u16;

    let btn_size = (rect.h - 10.0 * ms).max(24.0 * ms);
    let right = rect.x + rect.w - (pad_x * 0.7).max(6.0);
    let inc_rect = Rect::new(right - btn_size, rect.y + (rect.h - btn_size) * 0.5, btn_size, btn_size);
    let val_w = (btn_size * 1.45).clamp(40.0 * ms, 76.0 * ms);
    let dec_rect = Rect::new(
        inc_rect.x - val_w - btn_size,
        inc_rect.y,
        btn_size,
        btn_size,
    );

    let label_sz = if mobile {
        let max_label_w = (dec_rect.x - (rect.x + pad_x) - 6.0 * s).max(30.0);
        fit_font_size(font, label, base_label_sz, sf(10, s).min(base_label_sz), max_label_w)
    } else {
        base_label_sz
    };
    draw_text_left(font, label, rect.x + pad_x, rect.y + rect.h * 0.5, label_sz, TEXT_PRIMARY);

    draw_text_centered(
        font,
        value_text,
        dec_rect.x + btn_size + val_w * 0.5,
        rect.y + rect.h * 0.5,
        val_sz,
        ACCENT_CYAN,
    );

    let btn_font = (btn_size * 0.62).round().clamp(16.0, 34.0 * ms) as u16;
    if ui_button(dec_rect, "-", ACCENT_CYAN, can_dec, font, btn_font) {
        return Some(-1);
    }
    if ui_button(inc_rect, "+", ACCENT_CYAN, can_inc, font, btn_font) {
        return Some(1);
    }
    None
}

/// Interactive wireframe slider supporting click and drag for noise tuning.
#[allow(clippy::too_many_arguments)]
pub fn ui_slider_row(
    rect: Rect,
    label: &str,
    value_text: &str,
    value: u32,
    min: u32,
    max: u32,
    accent: Color,
    font: &Font,
) -> Option<u32> {
    let mobile = is_mobile();
    let s = ui_scale();
    let ms = if mobile { s.max(1.0) } else { 1.0 };
    let lw = (1.3 * s.sqrt()).clamp(1.1, if mobile { 4.0 } else { 2.4 });
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::new(0.018, 0.024, 0.036, 0.90),
    );
    draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, lw, PANEL_BORDER);

    let pad_x = (rect.h * 0.28).clamp(10.0, 22.0 * ms);
    let font_sz = (rect.h * 0.32).round().clamp(13.0, 28.0 * ms) as u16;
    let label_y = rect.y + rect.h * 0.34;
    let val_dims = measure_text(value_text, Some(font), font_sz, 1.0);
    let label_sz = if mobile {
        let max_label_w = (rect.w - pad_x * 2.0 - val_dims.width - 8.0 * s).max(40.0);
        fit_font_size(font, label, font_sz, sf(10, s).min(font_sz), max_label_w)
    } else {
        font_sz
    };
    draw_text_left(font, label, rect.x + pad_x, label_y, label_sz, TEXT_PRIMARY);

    draw_text_ex(
        value_text,
        rect.x + rect.w - val_dims.width - pad_x,
        label_y + val_dims.offset_y * 0.5,
        TextParams {
            font: Some(font),
            font_size: font_sz,
            color: accent,
            ..Default::default()
        },
    );

    let track_x = rect.x + pad_x;
    let track_w = (rect.w - pad_x * 2.0).max(40.0);
    let track_y = rect.y + rect.h * 0.74;
    let track_h = (rect.h * 0.09).clamp(3.5, 8.0 * ms);
    let knob_r = (rect.h * 0.15).clamp(6.0, 12.0 * ms);
    let span = (max.saturating_sub(min)).max(1) as f32;
    let frac = ((value.clamp(min, max) - min) as f32 / span).clamp(0.0, 1.0);

    draw_rectangle(
        track_x,
        track_y - track_h * 0.5,
        track_w,
        track_h,
        Color::new(0.10, 0.14, 0.22, 1.0),
    );
    draw_rectangle(
        track_x,
        track_y - track_h * 0.5,
        track_w * frac,
        track_h,
        with_alpha(accent, 0.85),
    );

    let knob_x = track_x + track_w * frac;
    draw_circle(knob_x, track_y, knob_r, Color::new(0.02, 0.03, 0.05, 1.0));
    draw_circle_lines(knob_x, track_y, knob_r, lw * 1.25, accent);

    let hit = if mobile {
        Rect::new(
            track_x - knob_r * 1.4,
            rect.y,
            track_w + knob_r * 2.8,
            rect.h,
        )
    } else {
        Rect::new(
            track_x - knob_r,
            rect.y + rect.h * 0.42,
            track_w + knob_r * 2.0,
            rect.h * 0.58,
        )
    };
    let pointer_x = if is_mouse_button_down(MouseButton::Left) {
        let (mx, my) = mouse_position();
        if hit.contains(vec2(mx, my)) {
            Some(mx)
        } else {
            None
        }
    } else {
        touches()
            .iter()
            .find(|t| hit.contains(t.position) && !matches!(t.phase, TouchPhase::Ended))
            .map(|t| t.position.x)
    };

    if let Some(px) = pointer_x {
        let t = ((px - track_x) / track_w).clamp(0.0, 1.0);
        let new_val = min + (t * span).round() as u32;
        if new_val != value {
            return Some(new_val);
        }
    }
    None
}
