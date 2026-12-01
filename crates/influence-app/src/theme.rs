use influence_core::ColorRgb;
use macroquad::prelude::*;

pub const BG_VOID: Color = Color::new(0.012, 0.016, 0.024, 1.0);
pub const PANEL_BG: Color = Color::new(0.018, 0.024, 0.036, 0.94);
pub const PANEL_BG_SOLID: Color = Color::new(0.022, 0.030, 0.044, 0.98);
pub const PANEL_BORDER: Color = Color::new(0.20, 0.28, 0.40, 0.72);
pub const PANEL_HIGHLIGHT: Color = Color::new(1.0, 1.0, 1.0, 0.05);

pub const ACCENT_CYAN: Color = Color::new(0.169, 0.875, 1.0, 1.0);
pub const ACCENT_GREEN: Color = Color::new(0.0, 0.902, 0.463, 1.0);
pub const ACCENT_RED: Color = Color::new(1.0, 0.231, 0.188, 1.0);
pub const ACCENT_AMBER: Color = Color::new(1.0, 0.702, 0.0, 1.0);

pub const TEXT_PRIMARY: Color = Color::new(0.95, 0.97, 1.0, 1.0);
pub const TEXT_MUTED: Color = Color::new(0.62, 0.69, 0.78, 1.0);
pub const NEUTRAL_BASE: Color = Color::new(0.38, 0.41, 0.47, 1.0);

#[inline]
pub const fn is_mobile() -> bool {
    cfg!(target_os = "android")
}

/// Responsive UI scale factor for menus and settings screens.
#[inline]
pub fn ui_scale_for(sw: f32, sh: f32, mobile: bool) -> f32 {
    if mobile {
        if sw < sh {
            (sw / 400.0).clamp(0.95, 4.50)
        } else {
            (sh / 440.0).clamp(0.90, 4.00)
        }
    } else if sw >= sh {
        ((sw - 48.0) / 1180.0)
            .min((sh - 48.0) / 720.0)
            .clamp(0.88, 2.20)
    } else {
        (sw / 430.0).clamp(0.88, 1.45)
    }
}

/// Responsive UI scale factor for menus and settings screens.
#[inline]
pub fn ui_scale() -> f32 {
    ui_scale_for(screen_width(), screen_height(), is_mobile())
}

/// Slightly restrained scale factor for in-game HUD & Map Editor toolbars so the board stays spacious.
#[inline]
pub fn hud_scale_for(sw: f32, sh: f32, mobile: bool) -> f32 {
    if mobile {
        if sw < sh {
            (sw / 415.0).clamp(0.95, 4.30)
        } else {
            (sh / 470.0).clamp(0.90, 3.80)
        }
    } else if sw >= sh {
        ((sw - 48.0) / 1180.0)
            .min((sh - 48.0) / 720.0)
            .clamp(0.90, 1.60)
    } else {
        (sw / 430.0).clamp(0.88, 1.35)
    }
}

/// Slightly restrained scale factor for in-game HUD & Map Editor toolbars so the board stays spacious.
#[inline]
pub fn hud_scale() -> f32 {
    hud_scale_for(screen_width(), screen_height(), is_mobile())
}

/// Scales a base font size by `scale` safely.
#[inline]
pub fn sf_for(base: u16, scale: f32, mobile: bool) -> u16 {
    let (min_sz, max_sz) = if mobile { (14.0, 180.0) } else { (11.0, 96.0) };
    (base as f32 * scale).round().clamp(min_sz, max_sz) as u16
}

/// Scales a base font size by `scale` safely.
#[inline]
pub fn sf(base: u16, scale: f32) -> u16 {
    sf_for(base, scale, is_mobile())
}

/// Finds the largest font size in `[min_size, max_size]` whose measured width fits within `max_width`.
pub fn fit_font_size_with<F>(
    max_size: u16,
    min_size: u16,
    max_width: f32,
    mut measure_width: F,
) -> u16
where
    F: FnMut(u16) -> f32,
{
    let min_size = min_size.min(max_size);
    if max_size <= min_size || max_width <= 0.0 || measure_width(max_size) <= max_width {
        return max_size;
    }
    if measure_width(min_size) > max_width {
        return min_size;
    }

    let mut lo = min_size;
    let mut hi = max_size;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if measure_width(mid) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// Estimates the largest integer font size in `[min_size, max_size]` from a single
/// width measurement at `max_size`, avoiding multi-size glyph rasterization in the atlas.
pub fn estimate_fitted_font_size(
    max_size: u16,
    min_size: u16,
    max_width: f32,
    width_at_max: f32,
) -> u16 {
    let min_size = min_size.min(max_size);
    if max_size <= min_size
        || max_width <= 0.0
        || width_at_max <= max_width
        || width_at_max <= 0.0
    {
        return max_size;
    }
    let scaled = ((max_size as f32) * (max_width / width_at_max)).floor() as u16;
    scaled.clamp(min_size, max_size)
}

/// Finds the largest font size in `[min_size, max_size]` so `text` fits within `max_width`.
pub fn fit_font_size(
    font: &Font,
    text: &str,
    max_size: u16,
    min_size: u16,
    max_width: f32,
) -> u16 {
    let min_size = min_size.min(max_size);
    if max_size <= min_size || max_width <= 0.0 || text.is_empty() {
        return max_size;
    }
    let width_at_max = measure_text(text, Some(font), max_size, 1.0).width;
    estimate_fitted_font_size(max_size, min_size, max_width, width_at_max)
}

/// Finds the largest font size in `[min_size, max_size]` so `left + right` fits within `max_width`.
pub fn fit_two_tone_font_size(
    font: &Font,
    left: &str,
    right: &str,
    max_size: u16,
    min_size: u16,
    max_width: f32,
) -> u16 {
    let min_size = min_size.min(max_size);
    if max_size <= min_size || max_width <= 0.0 || (left.is_empty() && right.is_empty()) {
        return max_size;
    }
    let width_at_max = measure_text(left, Some(font), max_size, 1.0).width
        + measure_text(right, Some(font), max_size, 1.0).width;
    estimate_fitted_font_size(max_size, min_size, max_width, width_at_max)
}

#[inline]
pub fn color_from_rgb(rgb: ColorRgb, alpha: f32) -> Color {
    Color::new(
        rgb.r as f32 / 255.0,
        rgb.g as f32 / 255.0,
        rgb.b as f32 / 255.0,
        alpha.clamp(0.0, 1.0),
    )
}

#[inline]
pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::new(c.r, c.g, c.b, alpha.clamp(0.0, 1.0))
}

#[inline]
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

#[inline]
pub fn scale_rgb(c: Color, factor: f32, alpha: f32) -> Color {
    Color::new(
        (c.r * factor).clamp(0.0, 1.0),
        (c.g * factor).clamp(0.0, 1.0),
        (c.b * factor).clamp(0.0, 1.0),
        alpha.clamp(0.0, 1.0),
    )
}

pub fn draw_text_centered(font: &Font, text: &str, cx: f32, cy: f32, size: u16, color: Color) {
    let dims = measure_text(text, Some(font), size, 1.0);
    let x = cx - dims.width * 0.5;
    let y = cy + dims.offset_y * 0.5;
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

pub fn draw_text_left(font: &Font, text: &str, x: f32, cy: f32, size: u16, color: Color) {
    let dims = measure_text(text, Some(font), size, 1.0);
    let y = cy + dims.offset_y * 0.5;
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

pub fn draw_text_right(font: &Font, text: &str, right_x: f32, cy: f32, size: u16, color: Color) {
    let dims = measure_text(text, Some(font), size, 1.0);
    let x = right_x - dims.width;
    let y = cy + dims.offset_y * 0.5;
    draw_text_ex(
        text,
        x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color,
            ..Default::default()
        },
    );
}

/// Draws a two-color line centered at `(cx, cy)` — used in the HUD prompt bar.
#[allow(clippy::too_many_arguments)]
pub fn draw_two_tone_centered(
    font: &Font,
    left_text: &str,
    left_col: Color,
    right_text: &str,
    right_col: Color,
    cx: f32,
    cy: f32,
    size: u16,
) {
    let d1 = measure_text(left_text, Some(font), size, 1.0);
    let d2 = measure_text(right_text, Some(font), size, 1.0);
    let total_w = d1.width + d2.width;
    let start_x = cx - total_w * 0.5;
    let offset_y = d1.offset_y.max(d2.offset_y);
    let y = cy + offset_y * 0.5;

    draw_text_ex(
        left_text,
        start_x,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color: left_col,
            ..Default::default()
        },
    );
    draw_text_ex(
        right_text,
        start_x + d1.width,
        y,
        TextParams {
            font: Some(font),
            font_size: size,
            color: right_col,
            ..Default::default()
        },
    );
}

/// Draws a dark hexagonal honeycomb wireframe pattern across the screen (matching Image 2).
pub fn draw_hex_backdrop(time: f32) {
    let sw = screen_width();
    let sh = screen_height();
    let s = ui_scale();
    let r = 24.0_f32 * s;
    let dx = r * 1.5;
    let dy = r * 3.0_f32.sqrt();
    let cols = (sw / dx) as i32 + 3;
    let rows = (sh / dy) as i32 + 3;

    let drift_x = (time * 4.0).sin() * 6.0 * s;
    let drift_y = (time * 3.0).cos() * 4.0 * s;
    let center = vec2(sw * 0.5, sh * 0.45);
    let max_dist = (sw * 0.55).hypot(sh * 0.55).max(1.0);
    let line_w = (1.0 * s.sqrt()).clamp(1.0, 2.0);

    for col in -1..=cols {
        for row in -1..=rows {
            let cx = col as f32 * dx + drift_x;
            let cy = row as f32 * dy + if col % 2 != 0 { dy * 0.5 } else { 0.0 } + drift_y;
            let d = vec2(cx, cy).distance(center) / max_dist;
            let alpha = ((1.0 - d * 0.72) * 0.14).clamp(0.02, 0.15);
            draw_poly_lines(
                cx,
                cy,
                6,
                r - 1.5 * s,
                0.0,
                line_w,
                Color::new(0.14, 0.24, 0.36, alpha),
            );
        }
    }
}

/// Wraps `text` so that each returned line measures at most `max_width` using `measure_width`.
///
/// Splits at whitespace boundaries where possible and breaks overlong words by character
/// so no single line exceeds `max_width` (unless a single character already exceeds it).
pub fn wrap_text_with<F>(text: &str, max_width: f32, mut measure_width: F) -> Vec<String>
where
    F: FnMut(&str) -> f32,
{
    let max_width = max_width.max(1.0);
    let mut lines = Vec::new();

    for paragraph in text.split('\n') {
        let mut current = String::new();
        let mut has_words = false;

        for word in paragraph.split_whitespace() {
            has_words = true;
            if current.is_empty() {
                if measure_width(word) <= max_width {
                    current.push_str(word);
                } else {
                    push_broken_word(word, max_width, &mut measure_width, &mut current, &mut lines);
                }
            } else {
                let candidate = format!("{current} {word}");
                if measure_width(&candidate) <= max_width {
                    current = candidate;
                } else {
                    lines.push(std::mem::take(&mut current));
                    if measure_width(word) <= max_width {
                        current.push_str(word);
                    } else {
                        push_broken_word(
                            word,
                            max_width,
                            &mut measure_width,
                            &mut current,
                            &mut lines,
                        );
                    }
                }
            }
        }

        if !current.is_empty() || !has_words {
            lines.push(current);
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn push_broken_word<F>(
    word: &str,
    max_width: f32,
    measure_width: &mut F,
    current: &mut String,
    lines: &mut Vec<String>,
) where
    F: FnMut(&str) -> f32,
{
    for ch in word.chars() {
        let mut candidate = current.clone();
        candidate.push(ch);
        if !current.is_empty() && measure_width(&candidate) > max_width {
            lines.push(std::mem::take(current));
        }
        current.push(ch);
    }
}

/// Wraps `text` using Macroquad's `measure_text` with the supplied `font` and `size`.
pub fn wrap_text(font: &Font, text: &str, size: u16, max_width: f32) -> Vec<String> {
    wrap_text_with(text, max_width, |s| {
        measure_text(s, Some(font), size, 1.0).width
    })
}

#[cfg(test)]
mod tests {
    use super::{
        estimate_fitted_font_size, fit_font_size_with, hud_scale_for, sf_for, ui_scale_for,
        wrap_text_with,
    };

    fn char_width_10px(s: &str) -> f32 {
        s.chars().count() as f32 * 10.0
    }

    #[test]
    fn short_text_stays_single_line() {
        let lines = wrap_text_with("Усиленная • Ур. 12/12", 300.0, char_width_10px);
        assert_eq!(lines, vec!["Усиленная • Ур. 12/12"]);
    }

    #[test]
    fn long_russian_description_wraps_at_word_boundaries() {
        let text = "Повышенная вместимость энергии: максимум 12 уровня.";
        let max_w = 220.0;
        let lines = wrap_text_with(text, max_w, char_width_10px);
        assert!(lines.len() >= 2);
        for line in &lines {
            assert!(
                char_width_10px(line) <= max_w,
                "line exceeded max_w: {line}"
            );
        }
        assert_eq!(lines.join(" "), text);
    }

    #[test]
    fn overlong_single_word_splits_by_characters() {
        let word = "СверхдлинноеСловоБезПробелов";
        let max_w = 80.0;
        let lines = wrap_text_with(word, max_w, char_width_10px);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(
                char_width_10px(line) <= max_w,
                "line exceeded max_w: {line}"
            );
        }
        assert_eq!(lines.concat(), word);
    }

    #[test]
    fn empty_text_returns_single_empty_line() {
        let lines = wrap_text_with("", 120.0, char_width_10px);
        assert_eq!(lines, vec![String::new()]);
    }

    #[test]
    fn desktop_scale_remains_unchanged() {
        assert!((ui_scale_for(1280.0, 780.0, false) - 1.0166667).abs() < 1e-4);
        assert!((ui_scale_for(1920.0, 1080.0, false) - 1.4333333).abs() < 1e-4);
        assert!((ui_scale_for(2560.0, 1440.0, false) - 1.9333333).abs() < 1e-4);

        assert!((hud_scale_for(1280.0, 780.0, false) - 1.0166667).abs() < 1e-4);
        assert!((hud_scale_for(1920.0, 1080.0, false) - 1.4333333).abs() < 1e-4);
        assert!((hud_scale_for(2560.0, 1440.0, false) - 1.60).abs() < 1e-4);
        assert_eq!(sf_for(20, 1.0, false), 20);
        assert_eq!(sf_for(100, 1.5, false), 96);
    }

    #[test]
    fn mobile_portrait_and_landscape_scales_match_logical_dp_targets() {
        for (sw, sh) in [(720.0, 1520.0), (1080.0, 2220.0), (1440.0, 3040.0)] {
            let us = ui_scale_for(sw, sh, true);
            let hs = hud_scale_for(sw, sh, true);
            assert!(((sw / us) - 400.0).abs() < 0.01, "portrait ui {sw}x{sh} -> {us}");
            assert!(((sw / hs) - 415.0).abs() < 0.01, "portrait hud {sw}x{sh} -> {hs}");
        }

        for (sw, sh) in [(1520.0, 720.0), (2220.0, 1080.0), (3040.0, 1440.0)] {
            let us = ui_scale_for(sw, sh, true);
            let hs = hud_scale_for(sw, sh, true);
            assert!(((sh / us) - 440.0).abs() < 0.01, "landscape ui {sw}x{sh} -> {us}");
            assert!(((sh / hs) - 470.0).abs() < 0.01, "landscape hud {sw}x{sh} -> {hs}");
        }

        assert_eq!(sf_for(40, 3.0, true), 120);
        assert_eq!(sf_for(10, 1.0, true), 14);
    }

    #[test]
    fn fit_font_size_keeps_fitting_text_and_shrinks_overflow() {
        let sz_fit = fit_font_size_with(32, 14, 200.0, |sz| sz as f32 * 5.0);
        assert_eq!(sz_fit, 32);

        let sz_shrink = fit_font_size_with(40, 14, 150.0, |sz| sz as f32 * 6.0);
        assert_eq!(sz_shrink, 25);

        let sz_floor = fit_font_size_with(36, 16, 40.0, |sz| sz as f32 * 6.0);
        assert_eq!(sz_floor, 16);
    }

    #[test]
    fn estimate_fitted_font_size_matches_linear_fit() {
        assert_eq!(estimate_fitted_font_size(32, 14, 200.0, 160.0), 32);
        assert_eq!(estimate_fitted_font_size(40, 14, 150.0, 240.0), 25);
        assert_eq!(estimate_fitted_font_size(36, 16, 40.0, 216.0), 16);
        assert_eq!(estimate_fitted_font_size(24, 12, 100.0, 0.0), 24);
        assert_eq!(estimate_fitted_font_size(24, 12, 0.0, 120.0), 24);
    }
}
