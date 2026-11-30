use std::sync::Arc;

use influence_core::{BotRegistry, CellRegistry, GameSettings};
use macroquad::prelude::*;

use crate::theme::{
    draw_hex_backdrop, draw_text_centered, draw_text_right, fit_font_size, is_mobile, sf,
    ui_scale, with_alpha, wrap_text, ACCENT_AMBER, ACCENT_CYAN, ACCENT_GREEN, ACCENT_RED,
    PANEL_BORDER, TEXT_MUTED,
};
use crate::ui::{ui_button, ui_circle_icon_button, ui_split_play_button, CircleIcon};

pub enum MenuAction {
    None,
    PlayNew,
    ContinueSave,
    OpenSettings,
    OpenEditor,
    Quit,
}

/// Wireframe neon main menu matching the reference Influence menu layout.
pub struct MenuScreen {
    bot_registry: Arc<BotRegistry>,
}

impl MenuScreen {
    pub fn new(_registry: Arc<CellRegistry>, bot_registry: Arc<BotRegistry>) -> Self {
        Self { bot_registry }
    }

    pub fn draw(
        &mut self,
        font: &Font,
        has_save: bool,
        settings: &GameSettings,
        time: f32,
    ) -> MenuAction {
        draw_hex_backdrop(time);

        let sw = screen_width();
        let sh = screen_height();
        let s = ui_scale();
        let mobile = is_mobile();
        let portrait = sw < sh;
        let cx = sw * 0.5;
        let compact = sh < 620.0;

        // --- STYLIZED LOGO HEADER (matching Image 2) ---
        let logo_y = if mobile {
            if portrait {
                (sh * 0.18).clamp(64.0 * s, 185.0 * s)
            } else {
                (sh * 0.13).max(46.0 * s)
            }
        } else if compact {
            70.0
        } else {
            (sh * 0.21).clamp(90.0, 210.0)
        };
        let title_size = if mobile {
            let max_base = if portrait { 34 } else { 28 };
            fit_font_size(
                font,
                "I N F L U E N C E",
                sf(max_base, s),
                sf(18, s),
                (sw - 78.0 * s).max(120.0),
            )
        } else {
            let base_title = if sw < 440.0 { 36 } else { 46 };
            sf(base_title, s)
        };
        let title_dims = measure_text("I N F L U E N C E", Some(font), title_size, 1.0);
        let left_edge = cx - title_dims.width * 0.5;
        let right_edge = cx + title_dims.width * 0.5;

        // Geometric neon chevron bracket to the left of INFLUENCE
        let bx = left_edge - 14.0 * s;
        let bh = title_size as f32 * 0.72;
        let lw = (2.0 * s.sqrt()).clamp(1.5, if mobile { 4.2 } else { 3.4 });
        draw_line(
            bx,
            logo_y - bh,
            bx - 16.0 * s,
            logo_y,
            lw,
            with_alpha(ACCENT_CYAN, 0.85),
        );
        draw_line(
            bx - 16.0 * s,
            logo_y,
            bx,
            logo_y + bh,
            lw,
            with_alpha(ACCENT_CYAN, 0.85),
        );
        draw_line(
            bx - 9.0 * s,
            logo_y - bh * 0.55,
            bx - 21.0 * s,
            logo_y,
            lw * 0.65,
            with_alpha(ACCENT_CYAN, 0.35),
        );
        draw_line(
            bx - 21.0 * s,
            logo_y,
            bx - 9.0 * s,
            logo_y + bh * 0.55,
            lw * 0.65,
            with_alpha(ACCENT_CYAN, 0.35),
        );

        let sub_top_sz = if mobile { sf(12, s) } else { sf(13, s) };
        let sub_bot_sz = if mobile { sf(13, s) } else { sf(14, s) };
        draw_text_right(
            font,
            "spread your",
            right_edge,
            logo_y - title_size as f32 * 0.52,
            sub_top_sz,
            with_alpha(ACCENT_CYAN, 0.80),
        );
        draw_text_centered(
            font,
            "I N F L U E N C E",
            cx,
            logo_y,
            title_size,
            with_alpha(ACCENT_CYAN, 0.96),
        );
        draw_text_centered(
            font,
            "and conquer all your enemies",
            cx + 8.0 * s,
            logo_y + title_size as f32 * 0.54,
            sub_bot_sz,
            with_alpha(ACCENT_CYAN, 0.75),
        );

        // --- FOOTER GEOMETRY (precomputed on mobile to guarantee no overlap) ---
        let icon_r = if mobile {
            (if portrait { 26.0 } else { 21.0 }) * s
        } else {
            (22.0 * s).clamp(18.0, 38.0)
        };
        let foot_y = if mobile {
            sh - ((if portrait { 24.0 } else { 14.0 }) * s + icon_r)
        } else {
            sh - (26.0 * s + icon_r)
        };
        let foot_line_y = foot_y - icon_r - (if mobile && !portrait { 10.0 } else { 14.0 }) * s;

        // --- WIREFRAME BUTTON STACK ---
        let (btn_w, btn_h, gap, summary_gap) = if mobile {
            if portrait {
                ((sw - 36.0 * s).min(360.0 * s).max(200.0), 56.0 * s, 14.0 * s, 18.0 * s)
            } else {
                ((sw * 0.48).min(360.0 * s).max(200.0), 42.0 * s, 10.0 * s, 14.0 * s)
            }
        } else {
            (
                (sw - 48.0).min(380.0 * s).max(240.0),
                (54.0 * s).clamp(44.0, 88.0),
                (15.0 * s).clamp(10.0, 26.0),
                20.0 * s,
            )
        };
        let stack_h = btn_h * 4.0 + gap * 3.0;
        let mut y = if mobile {
            let min_y = logo_y + title_size as f32 * 0.85 + 14.0 * s;
            let max_y = (foot_line_y - stack_h - summary_gap - 32.0 * s).max(min_y);
            ((sh - stack_h) * 0.5 + (if portrait { 12.0 } else { 4.0 }) * s).clamp(min_y, max_y)
        } else {
            ((sh - stack_h) * 0.5 + 20.0 * s).max(logo_y + title_size as f32 + 18.0)
        };
        let bx0 = cx - btn_w * 0.5;

        let mut action = MenuAction::None;

        if ui_split_play_button(
            Rect::new(bx0, y, btn_w, btn_h),
            "Новая игра",
            ACCENT_GREEN,
            font,
            sf(if mobile && !portrait { 18 } else { 20 }, s),
        ) {
            action = MenuAction::PlayNew;
        }
        y += btn_h + gap;

        if ui_button(
            Rect::new(bx0, y, btn_w, btn_h),
            if has_save { "Продолжить" } else { "Продолжить (нет сохр.)" },
            ACCENT_AMBER,
            has_save,
            font,
            sf(if mobile && !portrait { 17 } else { 19 }, s),
        ) {
            action = MenuAction::ContinueSave;
        }
        y += btn_h + gap;

        if ui_button(
            Rect::new(bx0, y, btn_w, btn_h),
            "Редактор карт",
            ACCENT_RED,
            true,
            font,
            sf(if mobile && !portrait { 17 } else { 19 }, s),
        ) {
            action = MenuAction::OpenEditor;
        }
        y += btn_h + gap;

        if ui_button(
            Rect::new(bx0, y, btn_w, btn_h),
            "Настройки мира",
            ACCENT_CYAN,
            true,
            font,
            sf(if mobile && !portrait { 17 } else { 19 }, s),
        ) {
            action = MenuAction::OpenSettings;
        }
        y += btn_h + summary_gap;

        let bot_summary = if settings.bots_count > 0 {
            let bot_name = self.bot_registry.get(settings.bot_kind.as_str()).display_name();
            format!(" ({} бот.: {})", settings.bots_count, bot_name)
        } else {
            String::new()
        };
        let preset_info = format!(
            "{}  •  {}  •  {} игр.{}  •  Шум {:.1}",
            settings.topology.display_name_ru(),
            settings.map_shape.display_name_ru(),
            settings.players_count,
            bot_summary,
            settings.noise.scale_x10 as f32 / 10.0
        );
        if mobile {
            let info_sz = sf(13, s);
            let lines = wrap_text(font, &preset_info, info_sz, btn_w);
            let line_h = info_sz as f32 * 1.32;
            for (idx, line) in lines.iter().enumerate() {
                let ly = y + idx as f32 * line_h;
                if ly + line_h * 0.5 < foot_line_y - 4.0 * s {
                    draw_text_centered(font, line, cx, ly, info_sz, TEXT_MUTED);
                }
            }
        } else {
            draw_text_centered(font, &preset_info, cx, y, sf(14, s), TEXT_MUTED);
        }

        // --- BOTTOM CIRCULAR WIREFRAME FOOTER (matching Image 2) ---
        draw_line(
            cx - btn_w * 0.5,
            foot_line_y,
            cx + btn_w * 0.5,
            foot_line_y,
            if mobile { (1.2 * s.sqrt()).clamp(1.2, 2.4) } else { 1.2 },
            with_alpha(PANEL_BORDER, 0.55),
        );

        let is_android = cfg!(target_os = "android");
        let icon_gap = if mobile {
            (if portrait { 88.0 } else { 76.0 }) * s
        } else {
            (62.0 * s).clamp(48.0, 110.0)
        };
        if is_android {
            if ui_circle_icon_button(cx - icon_gap * 0.5, foot_y, icon_r, ACCENT_AMBER, CircleIcon::Gear) {
                action = MenuAction::OpenSettings;
            }
            if ui_circle_icon_button(cx + icon_gap * 0.5, foot_y, icon_r, ACCENT_CYAN, CircleIcon::Grid) {
                action = MenuAction::OpenEditor;
            }
        } else {
            if ui_circle_icon_button(cx - icon_gap, foot_y, icon_r, ACCENT_AMBER, CircleIcon::Gear) {
                action = MenuAction::OpenSettings;
            }
            if ui_circle_icon_button(cx, foot_y, icon_r, ACCENT_CYAN, CircleIcon::Grid) {
                action = MenuAction::OpenEditor;
            }
            if ui_circle_icon_button(cx + icon_gap, foot_y, icon_r, ACCENT_RED, CircleIcon::Power) {
                action = MenuAction::Quit;
            }
        }

        action
    }
}
