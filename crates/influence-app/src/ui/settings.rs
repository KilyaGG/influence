use std::f32::consts::PI;
use std::sync::Arc;

use influence_core::{
    behaviors::BUILTIN_MODS, Board, BotKindId, BotRegistry, CellRegistry, GameSettings,
    MapGenerator, MapShape, ModFlags, NoiseSettings, TopologyKind, MAX_MAP_RADIUS, MIN_MAP_RADIUS,
    PLAYER_PALETTE,
};
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

use crate::theme::{
    color_from_rgb, draw_hex_backdrop, draw_text_centered, draw_text_left, fit_font_size,
    is_mobile, sf, ui_scale, with_alpha, wrap_text, ACCENT_AMBER, ACCENT_CYAN, ACCENT_GREEN,
    PANEL_BORDER, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::{
    draw_glass_panel, ui_button, ui_chip, ui_slider_row, ui_split_play_button, ui_stepper_row,
    ui_toggle_row,
};

pub enum SettingsAction {
    None,
    SaveAndBack,
    SaveAndPlay,
}

#[derive(Clone, Eq, PartialEq)]
struct PreviewKey {
    topology: TopologyKind,
    map_shape: MapShape,
    map_radius: u32,
    players_count: usize,
    cut_strength: u32,
    noise: NoiseSettings,
    mods: ModFlags,
    preview_seed: u64,
}

impl PreviewKey {
    fn from(settings: &GameSettings, preview_seed: u64) -> Self {
        Self {
            topology: settings.topology,
            map_shape: settings.map_shape,
            map_radius: settings.map_radius,
            players_count: settings.players_count,
            cut_strength: settings.cut_strength,
            noise: settings.noise.clone(),
            mods: settings.mods.clone(),
            preview_seed,
        }
    }
}

/// Interactive Settings & World Generator screen with live approximate preview.
pub struct SettingsScreen {
    registry: Arc<CellRegistry>,
    bot_registry: Arc<BotRegistry>,
    preview_seed: u64,
    preview_board: Board,
    last_key: Option<PreviewKey>,
    pending_key: Option<PreviewKey>,
    pending_since: f64,
    preview_generation: u64,
    cached_mesh_key: Option<(u64, i32, i32, i32, i32)>,
    cached_meshes: Vec<Mesh>,
    scroll_y: f32,
    content_height: f32,
    scroll_touch_id: Option<u64>,
    scroll_start_pos: Vec2,
    scroll_last_y: f32,
    scroll_dragging: bool,
    scroll_locked_horizontal: bool,
}

impl SettingsScreen {
    pub fn new(
        settings: &GameSettings,
        registry: Arc<CellRegistry>,
        bot_registry: Arc<BotRegistry>,
    ) -> Self {
        let preview_seed = 918_273;
        let preview_board = build_preview_board(settings, preview_seed, &registry);
        let last_key = Some(PreviewKey::from(settings, preview_seed));
        Self {
            registry,
            bot_registry,
            preview_seed,
            preview_board,
            last_key,
            pending_key: None,
            pending_since: 0.0,
            preview_generation: 1,
            cached_mesh_key: None,
            cached_meshes: Vec::new(),
            scroll_y: 0.0,
            content_height: 0.0,
            scroll_touch_id: None,
            scroll_start_pos: Vec2::ZERO,
            scroll_last_y: 0.0,
            scroll_dragging: false,
            scroll_locked_horizontal: false,
        }
    }

    pub fn reroll_preview(&mut self) {
        self.preview_seed = (macroquad::rand::gen_range(1000_i32, 999_999_i32) as u64)
            ^ ((get_time() * 100_000.0) as u64);
        self.last_key = None;
        self.pending_key = None;
    }

    fn sync_preview(&mut self, settings: &GameSettings) {
        let key = PreviewKey::from(settings, self.preview_seed);
        if self.last_key.as_ref() == Some(&key) {
            self.pending_key = None;
            return;
        }
        if self.last_key.is_none() {
            self.preview_board = build_preview_board(settings, self.preview_seed, &self.registry);
            self.last_key = Some(key);
            self.pending_key = None;
            self.preview_generation = self.preview_generation.wrapping_add(1);
            return;
        }
        let now = get_time();
        if self.pending_key.as_ref() != Some(&key) {
            self.pending_key = Some(key);
            self.pending_since = now;
        } else if now - self.pending_since >= 0.12 {
            self.preview_board = build_preview_board(settings, self.preview_seed, &self.registry);
            self.last_key = Some(key);
            self.pending_key = None;
            self.preview_generation = self.preview_generation.wrapping_add(1);
        }
    }

    fn update_touch_scroll(&mut self, viewport: Rect, max_scroll: f32, s: f32) -> bool {
        let current_touches = touches();
        let drag_slop = (10.0 * s).clamp(12.0, 36.0);

        if let Some(tid) = self.scroll_touch_id {
            if let Some(t) = current_touches.iter().find(|t| t.id == tid) {
                match t.phase {
                    TouchPhase::Moved | TouchPhase::Stationary => {
                        if !self.scroll_dragging && !self.scroll_locked_horizontal {
                            let dx = (t.position.x - self.scroll_start_pos.x).abs();
                            let dy = (t.position.y - self.scroll_start_pos.y).abs();
                            if dy > drag_slop && dy >= dx * 1.15 && max_scroll > 0.5 {
                                self.scroll_dragging = true;
                            } else if dx > drag_slop && dx > dy * 1.15 {
                                self.scroll_locked_horizontal = true;
                            }
                        }
                        if self.scroll_dragging {
                            let delta_y = t.position.y - self.scroll_last_y;
                            self.scroll_y = (self.scroll_y - delta_y).clamp(0.0, max_scroll);
                        }
                        self.scroll_last_y = t.position.y;
                        return !self.scroll_dragging;
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let was_dragging = self.scroll_dragging;
                        self.scroll_touch_id = None;
                        self.scroll_dragging = false;
                        self.scroll_locked_horizontal = false;
                        return !was_dragging;
                    }
                    TouchPhase::Started => {
                        self.scroll_start_pos = t.position;
                        self.scroll_last_y = t.position.y;
                        self.scroll_dragging = false;
                        self.scroll_locked_horizontal = false;
                    }
                }
            } else {
                self.scroll_touch_id = None;
                self.scroll_dragging = false;
                self.scroll_locked_horizontal = false;
            }
            return true;
        }

        if let Some(t) = current_touches
            .iter()
            .find(|t| matches!(t.phase, TouchPhase::Started) && viewport.contains(t.position))
        {
            self.scroll_touch_id = Some(t.id);
            self.scroll_start_pos = t.position;
            self.scroll_last_y = t.position.y;
            self.scroll_dragging = false;
            self.scroll_locked_horizontal = false;
        }
        true
    }

    pub fn draw(&mut self, settings: &mut GameSettings, font: &Font, time: f32) -> SettingsAction {
        draw_hex_backdrop(time);
        self.sync_preview(settings);

        let sw = screen_width();
        let sh = screen_height();
        let mobile = is_mobile();
        let s = ui_scale();
        let wide = if mobile { sw >= sh } else { sw >= 880.0 };

        let card = if mobile {
            let margin = 8.0 * s;
            Rect::new(margin, margin, (sw - margin * 2.0).max(200.0), (sh - margin * 2.0).max(200.0))
        } else {
            let card_w = (sw - 32.0).min(1140.0 * s).max(300.0);
            let card_h = (sh - 32.0).min(706.0 * s).max(400.0);
            Rect::new((sw - card_w) * 0.5, (sh - card_h) * 0.5, card_w, card_h)
        };

        draw_glass_panel(card, with_alpha(ACCENT_CYAN, 0.72));

        let header_h = if mobile { 40.0 * s } else { 46.0 * s };
        let header_title = "НАСТРОЙКИ МИРА И ГЕНЕРАТОРА";
        let header_font_sz = if mobile {
            fit_font_size(
                font,
                header_title,
                sf(20, s),
                sf(12, s),
                (card.w - 24.0 * s).max(100.0),
            )
        } else {
            sf(if sw < 520.0 { 18 } else { 22 }, s)
        };
        draw_text_centered(
            font,
            header_title,
            card.x + card.w * 0.5,
            card.y + header_h * 0.52,
            header_font_sz,
            ACCENT_CYAN,
        );

        let pad = if mobile { 12.0 * s } else { 16.0 * s };
        let body_top = card.y + header_h + 4.0 * s;
        let footer_h = if mobile { 62.0 * s } else { 58.0 * s };
        let body_h = (card.h - header_h - footer_h - 4.0 * s).max(140.0);

        let mut action = SettingsAction::None;

        if wide {
            let gap = if mobile { 12.0 * s } else { 16.0 * s };
            let right_w = if mobile {
                (card.w * 0.36).clamp(180.0 * s, 360.0 * s)
            } else {
                (card.w * 0.39).clamp(300.0, 440.0 * s)
            };
            let left_w = (card.w - pad * 2.0 - gap - right_w).max(160.0);
            let left_rect = Rect::new(card.x + pad, body_top, left_w, body_h);
            let right_rect = Rect::new(left_rect.x + left_w + gap, body_top, right_w, body_h);

            let max_scroll = (self.content_height - left_rect.h).max(0.0);
            let (mx, my) = mouse_position();
            let (_, wy) = mouse_wheel();
            if wy.abs() > 0.01 && left_rect.contains(vec2(mx, my)) {
                self.scroll_y = (self.scroll_y - wy * 28.0 * s).clamp(0.0, max_scroll);
            } else {
                self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
            }
            let allow_widget_input = self.update_touch_scroll(left_rect, max_scroll, s);
            let scrollbar_reserve = if max_scroll > 2.0 { 8.0 * s } else { 0.0 };

            let mut drawn_h = 0.0;
            with_scissor(left_rect, || {
                drawn_h = self.draw_controls_column(
                    Rect::new(
                        left_rect.x,
                        left_rect.y - self.scroll_y,
                        (left_rect.w - scrollbar_reserve).max(100.0),
                        left_rect.h,
                    ),
                    left_rect,
                    allow_widget_input,
                    settings,
                    font,
                    s,
                );
            });
            self.content_height = drawn_h;
            draw_scrollbar(left_rect, self.scroll_y, self.content_height, s);

            self.draw_preview_panel(right_rect, settings, font, time, s);
        } else {
            let prev_h = if mobile {
                (body_h * 0.29).clamp(165.0 * s, 235.0 * s)
            } else {
                (body_h * 0.34).clamp(150.0, 240.0 * s)
            };
            let prev_rect = Rect::new(card.x + pad, body_top, card.w - pad * 2.0, prev_h);
            let ctrl_gap = if mobile { 8.0 * s } else { 10.0 * s };
            let ctrl_rect = Rect::new(
                card.x + pad,
                prev_rect.y + prev_h + ctrl_gap,
                card.w - pad * 2.0,
                (body_h - prev_h - ctrl_gap).max(100.0),
            );
            let max_scroll = (self.content_height - ctrl_rect.h).max(0.0);
            let (_, wy) = mouse_wheel();
            if wy.abs() > 0.01 {
                self.scroll_y = (self.scroll_y - wy * 28.0 * s).clamp(0.0, max_scroll);
            } else {
                self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
            }
            let allow_widget_input = self.update_touch_scroll(ctrl_rect, max_scroll, s);
            let scrollbar_reserve = if max_scroll > 2.0 { 8.0 * s } else { 0.0 };

            let mut drawn_h = 0.0;
            with_scissor(ctrl_rect, || {
                drawn_h = self.draw_controls_column(
                    Rect::new(
                        ctrl_rect.x,
                        ctrl_rect.y - self.scroll_y,
                        (ctrl_rect.w - scrollbar_reserve).max(100.0),
                        ctrl_rect.h,
                    ),
                    ctrl_rect,
                    allow_widget_input,
                    settings,
                    font,
                    s,
                );
            });
            self.content_height = drawn_h;
            draw_scrollbar(ctrl_rect, self.scroll_y, self.content_height, s);

            self.draw_preview_panel(prev_rect, settings, font, time, s);
        }

        // Footer buttons
        let btn_h = if mobile { 48.0 * s } else { 44.0 * s };
        let foot_y = if mobile {
            card.y + card.h - footer_h + (footer_h - btn_h) * 0.5
        } else {
            card.y + card.h - footer_h + 6.0 * s
        };
        let inner_w = card.w - pad * 2.0;
        let btn_gap = if mobile { 10.0 * s } else { 14.0 * s };
        let btn_w = (inner_w - btn_gap) * 0.5;
        draw_rectangle(
            card.x + 2.0,
            card.y + card.h - footer_h,
            card.w - 4.0,
            footer_h - 2.0,
            Color::new(0.016, 0.022, 0.034, 0.98),
        );

        if ui_button(
            Rect::new(card.x + pad, foot_y, btn_w, btn_h),
            "Сохранить и в меню",
            ACCENT_CYAN,
            true,
            font,
            sf(if mobile { 15 } else { 17 }, s),
        ) {
            action = SettingsAction::SaveAndBack;
        }
        if ui_split_play_button(
            Rect::new(card.x + pad + btn_w + btn_gap, foot_y, btn_w, btn_h),
            "Играть",
            ACCENT_GREEN,
            font,
            sf(if mobile { 17 } else { 18 }, s),
        ) {
            action = SettingsAction::SaveAndPlay;
        }

        action
    }

    fn draw_controls_column(
        &self,
        area: Rect,
        viewport: Rect,
        allow_widget_input: bool,
        settings: &mut GameSettings,
        font: &Font,
        s: f32,
    ) -> f32 {
        let mobile = is_mobile();
        let x0 = area.x;
        let w = area.w;
        let mut y = area.y;
        let gap = if mobile { 8.0 * s } else { 6.0 * s };
        let (mx, my) = mouse_position();
        let ptr_in_view = viewport.contains(vec2(mx, my))
            || touches().iter().any(|t| viewport.contains(t.position));
        let allow_input = ptr_in_view && allow_widget_input;
        let two_col = if mobile { w / s >= 440.0 } else { w >= 400.0 };

        let section_lbl_sz = sf(if mobile { 14 } else { 13 }, s);
        let section_lbl_h = if mobile { 20.0 * s } else { 18.0 * s };
        let chip_h = if mobile { 42.0 * s } else { 30.0 * s };
        let chip_font_sz = sf(if mobile { 14 } else { 13 }, s);

        // 1. Topology
        draw_text_left(
            font,
            "Сетка поля (число соседей)",
            x0,
            y + section_lbl_h * 0.4,
            section_lbl_sz,
            TEXT_MUTED,
        );
        y += section_lbl_h;
        let topos = TopologyKind::all();
        if mobile && !two_col {
            let cols = 2usize;
            let rows = (topos.len() + cols - 1) / cols;
            let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
            for (i, &t) in topos.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let r = Rect::new(
                    x0 + col as f32 * (tw + gap),
                    y + row as f32 * (chip_h + gap),
                    tw,
                    chip_h,
                );
                if ui_chip(r, t.display_name_ru(), settings.topology == t, ACCENT_CYAN, font, chip_font_sz)
                    && allow_input
                {
                    settings.topology = t;
                }
            }
            y += rows as f32 * chip_h + (rows.saturating_sub(1) as f32) * gap + gap;
        } else {
            let tw = (w - gap * (topos.len() as f32 - 1.0)) / topos.len() as f32;
            for (i, &t) in topos.iter().enumerate() {
                let r = Rect::new(x0 + i as f32 * (tw + gap), y, tw, chip_h);
                if ui_chip(r, t.display_name_ru(), settings.topology == t, ACCENT_CYAN, font, chip_font_sz)
                    && allow_input
                {
                    settings.topology = t;
                }
            }
            y += chip_h + 6.0 * s;
        }

        // 2. Map Shape (2 rows x 3 cols)
        draw_text_left(
            font,
            "Форма генерации",
            x0,
            y + section_lbl_h * 0.4,
            section_lbl_sz,
            TEXT_MUTED,
        );
        y += section_lbl_h;
        let shapes = MapShape::all();
        let cols = 3usize;
        let rows = (shapes.len() + cols - 1) / cols;
        let sw_chip = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        for (i, &sh) in shapes.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = Rect::new(
                x0 + col as f32 * (sw_chip + gap),
                y + row as f32 * (chip_h + gap),
                sw_chip,
                chip_h,
            );
            if ui_chip(r, sh.display_name_ru(), settings.map_shape == sh, ACCENT_CYAN, font, chip_font_sz)
                && allow_input
            {
                settings.map_shape = sh;
            }
        }
        y += rows as f32 * chip_h + (rows.saturating_sub(1) as f32) * gap + gap;

        // 3. Radius slider + Players & Bots steppers
        let col_w = if two_col { (w - 8.0 * s) * 0.5 } else { w };
        let step_h = if mobile { 48.0 * s } else { 35.0 * s };
        let rad_slider_h = if mobile { 56.0 * s } else { 38.0 * s };
        let row_gap = if mobile { 7.0 * s } else { 5.0 * s };
        if let Some(v) = ui_slider_row(
            Rect::new(x0, y, w, rad_slider_h),
            "Радиус карты",
            &settings.map_radius.to_string(),
            settings.map_radius,
            MIN_MAP_RADIUS,
            MAX_MAP_RADIUS,
            ACCENT_CYAN,
            font,
        ) {
            if allow_input {
                settings.map_radius = v.clamp(MIN_MAP_RADIUS, MAX_MAP_RADIUS);
            }
        }
        y += rad_slider_h + row_gap;

        if let Some(d) = ui_stepper_row(
            Rect::new(x0, y, col_w, step_h),
            "Игроки",
            &settings.players_count.to_string(),
            settings.players_count > 2,
            settings.players_count < PLAYER_PALETTE.len(),
            font,
        ) {
            if allow_input {
                settings.players_count =
                    (settings.players_count as i32 + d).clamp(2, PLAYER_PALETTE.len() as i32) as usize;
                settings.bots_count = settings.bots_count.min(settings.players_count);
            }
        }
        settings.bots_count = settings.bots_count.min(settings.players_count);
        let bots_rect = if two_col {
            Rect::new(x0 + col_w + 8.0 * s, y, col_w, step_h)
        } else {
            y += step_h + row_gap;
            Rect::new(x0, y, col_w, step_h)
        };
        if let Some(d) = ui_stepper_row(
            bots_rect,
            "Боты",
            &settings.bots_count.to_string(),
            settings.bots_count > 0,
            settings.bots_count < settings.players_count,
            font,
        ) {
            if allow_input {
                settings.bots_count =
                    (settings.bots_count as i32 + d).clamp(0, settings.players_count as i32) as usize;
            }
        }
        y += step_h + row_gap;

        let humans_count = settings.players_count - settings.bots_count;
        let comp_text = if settings.bots_count == 0 {
            "только люди".to_string()
        } else if humans_count == 0 {
            format!("наблюдение: {} ботов", settings.bots_count)
        } else {
            format!("{} чел. • {} бот.", humans_count, settings.bots_count)
        };

        // Player neon color dots (circle = human, diamond = bot)
        let mut dot_x = x0 + 6.0 * s;
        let dot_cy = y + (if mobile { 11.0 } else { 8.0 }) * s;
        draw_text_left(font, "Состав:", dot_x, dot_cy, sf(if mobile { 13 } else { 12 }, s), TEXT_MUTED);
        dot_x += 62.0 * s;
        for (idx, &rgb) in PLAYER_PALETTE.iter().take(settings.players_count).enumerate() {
            let c = color_from_rgb(rgb, 1.0);
            let is_bot = idx >= humans_count;
            if is_bot {
                draw_poly(dot_x, dot_cy, 4, 7.0 * s, 45.0, c);
                draw_poly_lines(
                    dot_x,
                    dot_cy,
                    4,
                    7.5 * s,
                    45.0,
                    1.2,
                    Color::new(1.0, 0.88, 0.45, 0.85),
                );
            } else {
                draw_circle(dot_x, dot_cy, 6.2 * s, c);
                draw_circle_lines(dot_x, dot_cy, 6.8 * s, 1.1, Color::new(1.0, 1.0, 1.0, 0.45));
            }
            dot_x += 20.0 * s;
        }
        let comp_sz = sf(if mobile { 12 } else { 11 }, s);
        let comp_col = if settings.bots_count > 0 { ACCENT_AMBER } else { TEXT_MUTED };
        let comp_w = measure_text(&comp_text, Some(font), comp_sz, 1.0).width;
        if mobile && dot_x + 6.0 * s + comp_w > x0 + w {
            y += 20.0 * s;
            draw_text_left(font, &comp_text, x0 + 6.0 * s, y + 8.0 * s, comp_sz, comp_col);
            y += 20.0 * s;
        } else {
            draw_text_left(font, &comp_text, dot_x + 6.0 * s, dot_cy, comp_sz, comp_col);
            y += if mobile { 24.0 * s } else { 20.0 * s };
        }

        // 4. Bot difficulty / type selector (extensible via BotRegistry)
        draw_text_left(
            font,
            "Тип и сложность ботов",
            x0,
            y + section_lbl_h * 0.4,
            section_lbl_sz,
            TEXT_MUTED,
        );
        y += section_lbl_h;
        let all_bots = self.bot_registry.all_bots();
        let bw_chip = (w - gap * (all_bots.len().max(1) as f32 - 1.0)) / all_bots.len().max(1) as f32;
        for (i, bot) in all_bots.iter().enumerate() {
            let r = Rect::new(x0 + i as f32 * (bw_chip + gap), y, bw_chip, chip_h);
            let selected = settings.bot_kind.as_str() == bot.kind_id();
            let accent = if settings.bots_count > 0 {
                ACCENT_AMBER
            } else {
                ACCENT_CYAN
            };
            if ui_chip(r, bot.display_name(), selected, accent, font, chip_font_sz) && allow_input {
                settings.bot_kind = BotKindId::new(bot.kind_id());
            }
        }
        y += chip_h + 4.0 * s;
        let active_bot_desc = self
            .bot_registry
            .get(settings.bot_kind.as_str())
            .description();
        if mobile {
            let desc_sz = sf(12, s);
            let lines = wrap_text(font, active_bot_desc, desc_sz, (w - 4.0 * s).max(80.0));
            let line_h = desc_sz as f32 * 1.32;
            for line in lines {
                draw_text_left(font, &line, x0 + 2.0 * s, y + line_h * 0.5, desc_sz, TEXT_MUTED);
                y += line_h;
            }
            y += 4.0 * s;
        } else {
            draw_text_left(font, active_bot_desc, x0 + 2.0 * s, y + 7.0 * s, sf(11, s), TEXT_MUTED);
            y += 17.0 * s;
        }

        // 5. Noise Generator Sliders
        draw_text_left(
            font,
            "Параметры шума генератора",
            x0,
            y + section_lbl_h * 0.4,
            section_lbl_sz,
            TEXT_MUTED,
        );
        y += section_lbl_h;

        let s_col_w = if two_col { (w - 8.0 * s) * 0.5 } else { w };
        let slider_h = if mobile { 56.0 * s } else { 39.0 * s };
        let slider_gap = if mobile { 6.0 * s } else { 4.0 * s };
        if let Some(v) = ui_slider_row(
            Rect::new(x0, y, s_col_w, slider_h),
            "Масштаб шума",
            &format!("{:.1}", settings.noise.scale_x10 as f32 / 10.0),
            settings.noise.scale_x10,
            8,
            45,
            ACCENT_CYAN,
            font,
        ) {
            if allow_input {
                settings.noise.scale_x10 = v;
            }
        }

        let oct_rect = if two_col {
            Rect::new(x0 + s_col_w + 8.0 * s, y, s_col_w, slider_h)
        } else {
            y += slider_h + slider_gap;
            Rect::new(x0, y, s_col_w, slider_h)
        };
        if let Some(v) = ui_slider_row(
            oct_rect,
            "Детали (октавы)",
            &settings.noise.octaves.to_string(),
            settings.noise.octaves,
            1,
            5,
            ACCENT_CYAN,
            font,
        ) {
            if allow_input {
                settings.noise.octaves = v;
            }
        }
        y += slider_h + slider_gap;

        if let Some(v) = ui_slider_row(
            Rect::new(x0, y, s_col_w, slider_h),
            "Плотность суши",
            &format!("{}%", settings.noise.density_pct),
            settings.noise.density_pct,
            25,
            85,
            ACCENT_GREEN,
            font,
        ) {
            if allow_input {
                settings.noise.density_pct = v;
            }
        }

        let hole_rect = if two_col {
            Rect::new(x0 + s_col_w + 8.0 * s, y, s_col_w, slider_h)
        } else {
            y += slider_h + slider_gap;
            Rect::new(x0, y, s_col_w, slider_h)
        };
        if let Some(v) = ui_slider_row(
            hole_rect,
            "Пустоты (дыры)",
            &format!("{}%", settings.noise.holes_pct),
            settings.noise.holes_pct,
            0,
            60,
            ACCENT_AMBER,
            font,
        ) {
            if allow_input {
                settings.noise.holes_pct = v;
            }
        }
        y += slider_h + 6.0 * s;

        if settings.map_shape == MapShape::ClassicCut {
            let cut_h = if mobile { 56.0 * s } else { 38.0 * s };
            if let Some(v) = ui_slider_row(
                Rect::new(x0, y, w, cut_h),
                "Обрезка краёв",
                &settings.cut_strength.to_string(),
                settings.cut_strength,
                1,
                5,
                ACCENT_CYAN,
                font,
            ) {
                if allow_input {
                    settings.cut_strength = v;
                }
            }
            y += cut_h + row_gap;
        }

        // 6. Fog + Mods
        draw_text_left(
            font,
            "Правила и модификации",
            x0,
            y + section_lbl_h * 0.4,
            section_lbl_sz,
            TEXT_MUTED,
        );
        y += section_lbl_h;

        let toggle_h = if mobile { 56.0 * s } else { 40.0 * s };
        let toggle_gap = if mobile { 6.0 * s } else { 4.0 * s };
        if ui_toggle_row(
            Rect::new(x0, y, w, toggle_h),
            "Туман войны",
            "Скрывает дальние клетки карты",
            settings.fog_of_war,
            font,
        ) && allow_input
        {
            settings.fog_of_war = !settings.fog_of_war;
        }
        y += toggle_h + toggle_gap;

        let mod_h = if mobile { 56.0 * s } else { 40.0 * s };
        for mod_desc in BUILTIN_MODS {
            let current = settings.mods.is_enabled(mod_desc.id);
            if ui_toggle_row(
                Rect::new(x0, y, w, mod_h),
                mod_desc.name_ru,
                mod_desc.description_ru,
                current,
                font,
            ) && allow_input
            {
                settings.mods.set(mod_desc.id, !current);
            }
            y += mod_h + toggle_gap;
        }

        y - area.y
    }

    fn draw_preview_panel(
        &mut self,
        area: Rect,
        settings: &GameSettings,
        font: &Font,
        time: f32,
        s: f32,
    ) {
        let mobile = is_mobile();
        draw_glass_panel(area, with_alpha(ACCENT_CYAN, 0.45));

        let compact_preview = mobile && area.h < 250.0 * s;
        let top_reserved = if compact_preview {
            draw_text_centered(
                font,
                "ПРИМЕР БУДУЩЕЙ КАРТЫ",
                area.x + area.w * 0.5,
                area.y + 15.0 * s,
                sf(14, s),
                ACCENT_CYAN,
            );
            28.0 * s
        } else {
            draw_text_centered(
                font,
                "ПРИМЕР БУДУЩЕЙ КАРТЫ",
                area.x + area.w * 0.5,
                area.y + 18.0 * s,
                sf(15, s),
                ACCENT_CYAN,
            );
            draw_text_centered(
                font,
                "Оценочный силуэт • в матче будет другой сид",
                area.x + area.w * 0.5,
                area.y + 36.0 * s,
                sf(11, s),
                TEXT_MUTED,
            );
            48.0 * s
        };

        let bottom_bar_h = if mobile { 46.0 * s } else { 46.0 * s };
        let canvas_top = area.y + top_reserved;
        let canvas = Rect::new(
            area.x + 10.0 * s,
            canvas_top,
            (area.w - 20.0 * s).max(40.0),
            (area.h - top_reserved - bottom_bar_h - 6.0 * s).max(40.0),
        );
        draw_rectangle(canvas.x, canvas.y, canvas.w, canvas.h, Color::new(0.008, 0.012, 0.020, 1.0));
        draw_rectangle_lines(canvas.x, canvas.y, canvas.w, canvas.h, 1.0, with_alpha(PANEL_BORDER, 0.6));

        let _ = time;
        let mesh_key = (
            self.preview_generation,
            canvas.x.round() as i32,
            canvas.y.round() as i32,
            canvas.w.round() as i32,
            canvas.h.round() as i32,
        );
        if self.cached_mesh_key != Some(mesh_key) {
            self.cached_meshes = build_preview_meshes(&self.preview_board, &self.registry, canvas);
            self.cached_mesh_key = Some(mesh_key);
        }
        for mesh in &self.cached_meshes {
            draw_mesh(mesh);
        }

        let info_y = area.y + area.h - bottom_bar_h + 4.0 * s;
        let reroll_w = if mobile {
            (136.0 * s).min(area.w * 0.48)
        } else {
            (128.0 * s).min(area.w * 0.46)
        };
        let reroll_h = if mobile { 36.0 * s } else { 34.0 * s };
        let info_text = format!(
            "~{} кл. • {}",
            self.preview_board.len(),
            settings.map_shape.display_name_ru()
        );
        let info_sz = if mobile {
            let max_info_w = (area.w - reroll_w - 28.0 * s).max(60.0);
            fit_font_size(font, &info_text, sf(13, s), sf(10, s), max_info_w)
        } else {
            sf(13, s)
        };
        draw_text_left(
            font,
            &info_text,
            area.x + 12.0 * s,
            info_y + reroll_h * 0.5,
            info_sz,
            TEXT_PRIMARY,
        );

        if ui_button(
            Rect::new(area.x + area.w - reroll_w - 10.0 * s, info_y + 2.0 * s, reroll_w, reroll_h),
            "Другой пример",
            ACCENT_AMBER,
            true,
            font,
            sf(13, s),
        ) {
            self.reroll_preview();
        }
    }
}

fn with_scissor<F: FnOnce()>(viewport: Rect, f: F) {
    let dpi = screen_dpi_scale().max(1.0);
    let x = (viewport.x * dpi).floor().max(0.0) as i32;
    let y = (viewport.y * dpi).floor().max(0.0) as i32;
    let w = (viewport.w * dpi).ceil().max(1.0) as i32;
    let h = (viewport.h * dpi).ceil().max(1.0) as i32;
    unsafe {
        get_internal_gl().quad_gl.scissor(Some((x, y, w, h)));
    }
    f();
    unsafe {
        get_internal_gl().quad_gl.scissor(None);
    }
}

fn draw_scrollbar(viewport: Rect, scroll_y: f32, content_height: f32, s: f32) {
    if content_height <= viewport.h + 2.0 {
        return;
    }
    let track_w = (3.5 * s).clamp(3.0, 8.0);
    let track_x = viewport.x + viewport.w - track_w - 1.0 * s;
    draw_rectangle(
        track_x,
        viewport.y + 2.0 * s,
        track_w,
        (viewport.h - 4.0 * s).max(8.0),
        Color::new(0.10, 0.14, 0.22, 0.45),
    );
    let track_h = (viewport.h - 4.0 * s).max(8.0);
    let ratio = (viewport.h / content_height).clamp(0.10, 1.0);
    let thumb_h = (track_h * ratio).max(20.0 * s).min(track_h);
    let max_scroll = (content_height - viewport.h).max(1.0);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = viewport.y + 2.0 * s + (track_h - thumb_h) * frac;
    draw_rectangle(
        track_x,
        thumb_y,
        track_w,
        thumb_h,
        with_alpha(ACCENT_CYAN, 0.72),
    );
}

fn build_preview_board(
    settings: &GameSettings,
    preview_seed: u64,
    registry: &CellRegistry,
) -> Board {
    let mut s = settings.clone().clamped();
    s.seed = preview_seed.max(1);
    MapGenerator::generate_neutral_board(&s, registry)
}

/// Builds batched static preview meshes fitted strictly inside `rect` whenever preview or canvas changes.
fn build_preview_meshes(board: &Board, registry: &CellRegistry, rect: Rect) -> Vec<Mesh> {
    if board.is_empty() {
        return Vec::new();
    }
    let (bmin, bmax) = board.bounds();
    let span_x = (bmax.x - bmin.x + 1.4).max(2.0);
    let span_y = (bmax.y - bmin.y + 1.4).max(2.0);
    let scale = ((rect.w - 14.0) / span_x).min((rect.h - 14.0) / span_y);
    let world_cx = (bmin.x + bmax.x) * 0.5;
    let world_cy = (bmin.y + bmax.y) * 0.5;
    let rect_cx = rect.x + rect.w * 0.5;
    let rect_cy = rect.y + rect.h * 0.5;

    let to_px = |wx: f32, wy: f32| -> Vec2 {
        vec2(
            rect_cx + (wx - world_cx) * scale,
            rect_cy + (wy - world_cy) * scale,
        )
    };

    const MAX_PREVIEW_VERTICES: usize = 8_000;
    const MAX_PREVIEW_INDICES: usize = 4_500;

    let mut meshes: Vec<Mesh> = Vec::new();
    let mut cur = Mesh {
        vertices: Vec::with_capacity(4096),
        indices: Vec::with_capacity(4096),
        texture: None,
    };
    let flush_if_needed = |cur: &mut Mesh,
                           meshes: &mut Vec<Mesh>,
                           need_verts: usize,
                           need_indices: usize| {
        if (cur.vertices.len() + need_verts >= MAX_PREVIEW_VERTICES
            || cur.indices.len() + need_indices >= MAX_PREVIEW_INDICES)
            && !cur.indices.is_empty()
        {
            meshes.push(std::mem::replace(
                cur,
                Mesh {
                    vertices: Vec::with_capacity(4096),
                    indices: Vec::with_capacity(4096),
                    texture: None,
                },
            ));
        }
    };

    let bridge_col = Color::new(0.18, 0.34, 0.48, 0.45);
    let bridge_half = (scale * 0.055).clamp(0.8, 2.2) * 0.5;
    for &(a_id, b_id) in board.edges_cached() {
        let ca = board.get(a_id).unwrap();
        let cb = board.get(b_id).unwrap();
        let pa = to_px(ca.pos.x, ca.pos.y);
        let pb = to_px(cb.pos.x, cb.pos.y);
        let d = pb - pa;
        let len = d.length();
        if len <= 1e-4 {
            continue;
        }
        let nx = (-d.y / len) * bridge_half;
        let ny = (d.x / len) * bridge_half;
        flush_if_needed(&mut cur, &mut meshes, 4, 6);
        let base = cur.vertices.len() as u16;
        cur.vertices
            .push(Vertex::new(pa.x + nx, pa.y + ny, 0.0, 0.0, 0.0, bridge_col));
        cur.vertices
            .push(Vertex::new(pa.x - nx, pa.y - ny, 0.0, 0.0, 0.0, bridge_col));
        cur.vertices
            .push(Vertex::new(pb.x - nx, pb.y - ny, 0.0, 0.0, 0.0, bridge_col));
        cur.vertices
            .push(Vertex::new(pb.x + nx, pb.y + ny, 0.0, 0.0, 0.0, bridge_col));
        cur.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let cell_r = (scale * 0.30).clamp(2.5, 22.0);
    let border_half = (scale * 0.035).clamp(0.9, 2.0) * 0.5;
    for cell in &board.cells {
        let p = to_px(cell.pos.x, cell.pos.y);
        let style = registry.get(cell.kind.as_str()).visual_style(cell);
        let (fill, border) = if let Some(accent) = style.accent_ring {
            let ac = color_from_rgb(accent, 1.0);
            (with_alpha(ac, 0.24), with_alpha(ac, 0.90))
        } else {
            (
                Color::new(0.08, 0.12, 0.18, 0.92),
                Color::new(0.32, 0.46, 0.62, 0.78),
            )
        };

        let sides = cell.polygon_sides.max(3) as usize;
        let r = cell_r * style.scale;
        let inner_r = (r - border_half).max(0.0);
        let outer_r = r + border_half;
        flush_if_needed(&mut cur, &mut meshes, 1 + sides * 3, sides * 9);

        let f_base = cur.vertices.len() as u16;
        cur.vertices
            .push(Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, fill));
        for i in 0..sides {
            let a = cell.polygon_rotation + (i as f32 / sides as f32) * 2.0 * PI;
            let (sa, ca) = a.sin_cos();
            cur.vertices.push(Vertex::new(
                p.x + ca * r,
                p.y + sa * r,
                0.0,
                0.0,
                0.0,
                fill,
            ));
        }
        for i in 0..sides {
            let next = (i + 1) % sides;
            cur.indices
                .extend_from_slice(&[f_base, f_base + 1 + i as u16, f_base + 1 + next as u16]);
        }

        let b_base = cur.vertices.len() as u16;
        for i in 0..sides {
            let a = cell.polygon_rotation + (i as f32 / sides as f32) * 2.0 * PI;
            let (sa, ca) = a.sin_cos();
            cur.vertices.push(Vertex::new(
                p.x + ca * inner_r,
                p.y + sa * inner_r,
                0.0,
                0.0,
                0.0,
                border,
            ));
            cur.vertices.push(Vertex::new(
                p.x + ca * outer_r,
                p.y + sa * outer_r,
                0.0,
                0.0,
                0.0,
                border,
            ));
        }
        for i in 0..sides {
            let next = (i + 1) % sides;
            let i0 = b_base + (i * 2) as u16;
            let o0 = b_base + (i * 2 + 1) as u16;
            let i1 = b_base + (next * 2) as u16;
            let o1 = b_base + (next * 2 + 1) as u16;
            cur.indices.extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
        }
    }

    if !cur.indices.is_empty() {
        meshes.push(cur);
    }
    meshes
}
