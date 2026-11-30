use influence_core::{BotRegistry, GameEngine, GameStatus, PlayerControl, PlayerId, TurnPhase};
use macroquad::prelude::*;

use crate::camera::GameCamera;
use crate::theme::{
    color_from_rgb, draw_text_centered, draw_text_left, draw_text_right, draw_two_tone_centered,
    fit_font_size, fit_two_tone_font_size, hud_scale, is_mobile, lerp_color, sf, with_alpha,
    wrap_text, ACCENT_AMBER, ACCENT_CYAN, ACCENT_GREEN, ACCENT_RED, PANEL_BG, TEXT_MUTED,
    TEXT_PRIMARY,
};
use crate::ui::{
    draw_glass_panel, rect_clicked, ui_button, ui_circle_icon_button_enabled, CircleIcon,
};

pub enum HudAction {
    None,
    OpenMenu,
    SaveGame,
    SaveAndExit,
    FocusCurrentPlayer,
    AdvancePhase,
    PlayAgain,
}

pub struct HudOutput {
    pub action: HudAction,
    pub consumed_pointer: bool,
}

/// Draws the reference-inspired wireframe HUD scaled cleanly for both Desktop and Android.
pub fn draw_hud(
    engine: &GameEngine,
    camera: &GameCamera,
    bot_registry: &BotRegistry,
    perspective_player: Option<PlayerId>,
    font: &Font,
    toast: Option<(&str, f32)>,
    pause_open: &mut bool,
) -> HudOutput {
    let sw = screen_width();
    let sh = screen_height();
    let mobile = is_mobile();
    let portrait = sw < sh;
    let s = hud_scale();
    let (mx, my) = mouse_position();
    let pointer = vec2(mx, my);

    let mut consumed = false;
    let mut action = HudAction::None;
    let compact = if mobile {
        portrait || sw / s < 640.0
    } else {
        sw < 680.0
    };

    // --- MINIMAL TOP BAR ---
    let top_y = if mobile { 12.0 * s } else { 10.0 * s };
    let btn_h = if mobile {
        44.0 * s
    } else {
        (36.0 * s).clamp(32.0, 56.0)
    };
    let menu_w = if mobile {
        96.0 * s
    } else {
        (if compact { 72.0 } else { 94.0 }) * s
    };

    let top_left_bounds = Rect::new(10.0 * s, top_y, menu_w + 4.0 * s, btn_h);
    if pointer_hits(top_left_bounds, pointer) {
        consumed = true;
    }

    if ui_button(
        Rect::new(12.0 * s, top_y, menu_w, btn_h),
        "Меню",
        ACCENT_CYAN,
        true,
        font,
        sf(if mobile { 16 } else { 15 }, s),
    ) {
        *pause_open = !*pause_open;
    }

    let turn_label = if mobile {
        format!("Ход {} • {}%", engine.turn_number, camera.zoom_percent())
    } else if compact {
        format!("Х{}", engine.turn_number)
    } else {
        format!("Ход {} • {}%", engine.turn_number, camera.zoom_percent())
    };
    draw_text_right(
        font,
        &turn_label,
        sw - 12.0 * s,
        top_y + btn_h * 0.5,
        sf(14, s),
        TEXT_MUTED,
    );

    // --- SELECTED CELL INSPECTOR PILL ---
    let cur = engine.current_player();
    let is_bot_turn = cur.is_bot();
    let active_label = match &cur.control {
        PlayerControl::Human => cur.name.clone(),
        PlayerControl::Bot(kind) => {
            format!("{} ({})", cur.name, bot_registry.get(kind.as_str()).display_name())
        }
    };
    let p_col = color_from_rgb(cur.color, 1.0);
    let p_bright = lerp_color(p_col, WHITE, 0.20);

    if let Some(sel_id) = engine.selected_cell {
        let cell_visible = !engine.settings.fog_of_war
            || !is_bot_turn
            || perspective_player
                .and_then(|pid| engine.visible_cells_for_cached(pid))
                .is_none_or(|vis| vis.contains(&sel_id));
        if cell_visible {
            if let Some(cell) = engine.board.get(sel_id) {
                let beh = engine.registry.get(cell.kind.as_str());
                let pad_x = 12.0 * s;
                let pad_y = 10.0 * s;
                let max_panel_w = if mobile {
                    (sw - 24.0 * s).max(160.0).min(380.0 * s)
                } else {
                    (sw - 24.0 * s).max(160.0).min(420.0 * s)
                };
                let max_text_w = (max_panel_w - pad_x * 2.0).max(80.0);
                let title_sz = sf(15, s);
                let desc_sz = sf(12, s);
                let title = format!(
                    "{}  •  Ур. {}/{}",
                    beh.display_name(),
                    cell.level,
                    beh.max_level(cell)
                );
                let title_lines = wrap_text(font, &title, title_sz, max_text_w);
                let desc_lines = wrap_text(font, beh.description(), desc_sz, max_text_w);

                let max_title_w = title_lines
                    .iter()
                    .map(|l| measure_text(l, Some(font), title_sz, 1.0).width)
                    .fold(0.0_f32, f32::max);
                let max_desc_w = desc_lines
                    .iter()
                    .map(|l| measure_text(l, Some(font), desc_sz, 1.0).width)
                    .fold(0.0_f32, f32::max);
                let max_content_w = max_title_w.max(max_desc_w);
                let min_panel_w = (220.0 * s).min(max_panel_w);
                let insp_w = (max_content_w + pad_x * 2.0).clamp(min_panel_w, max_panel_w);

                let title_line_h = title_sz as f32 * 1.32;
                let desc_line_h = desc_sz as f32 * 1.40;
                let section_gap = 6.0 * s;
                let insp_h = pad_y * 2.0
                    + title_lines.len() as f32 * title_line_h
                    + section_gap
                    + desc_lines.len() as f32 * desc_line_h;
                let insp_rect = Rect::new(12.0 * s, top_y + btn_h + 10.0 * s, insp_w, insp_h);
                draw_glass_panel(insp_rect, with_alpha(p_col, 0.72));

                let mut line_y = insp_rect.y + pad_y + title_line_h * 0.5;
                for line in &title_lines {
                    draw_text_left(
                        font,
                        line,
                        insp_rect.x + pad_x,
                        line_y,
                        title_sz,
                        TEXT_PRIMARY,
                    );
                    line_y += title_line_h;
                }
                line_y += section_gap - title_line_h * 0.5 + desc_line_h * 0.5;
                for line in &desc_lines {
                    draw_text_left(
                        font,
                        line,
                        insp_rect.x + pad_x,
                        line_y,
                        desc_sz,
                        TEXT_MUTED,
                    );
                    line_y += desc_line_h;
                }
                if pointer_hits(insp_rect, pointer) {
                    consumed = true;
                }
            }
        }
    }

    // --- BOTTOM REFERENCE-STYLE DOCK ---
    let dock_h = if mobile {
        (if portrait { 96.0 } else { 80.0 }) * s
    } else {
        (if compact { 82.0 } else { 92.0 }) * s
    };
    let dock_y = sh - dock_h;
    let dock_rect = Rect::new(0.0, dock_y, sw, dock_h);

    if pointer_hits(dock_rect, pointer) {
        consumed = true;
    }

    let cham = 16.0 * s;
    let frame_col = Color::new(0.32, 0.38, 0.48, 0.55);
    let frame_lw = if mobile {
        (1.5 * s.sqrt()).clamp(1.5, 3.5)
    } else {
        1.5
    };
    draw_line(0.0, dock_y - 18.0 * s, cham, dock_y - 4.0 * s, frame_lw, frame_col);
    draw_line(cham, dock_y - 4.0 * s, sw - cham, dock_y - 4.0 * s, frame_lw, frame_col);
    draw_line(sw - cham, dock_y - 4.0 * s, sw, dock_y - 18.0 * s, frame_lw, frame_col);

    if engine.status == GameStatus::InProgress {
        let hint = if mobile {
            if is_bot_turn {
                "Ход бота • Камера и масштаб доступны"
            } else {
                match engine.phase {
                    TurnPhase::Expand => "Тап по своей клетке → по соседу • Панель: апгрейд",
                    TurnPhase::Upgrade => {
                        if cur.upgrade_points > 0 {
                            "Тап: +1 ур. • Удержание: макс. • Панель: конец хода"
                        } else {
                            "Тап: +1 ур. • Удержание: макс. • Панель: конец хода"
                        }
                    }
                }
            }
        } else if is_bot_turn {
            "Ход бота  •  Камера, масштаб и обзор доступны"
        } else {
            match engine.phase {
                TurnPhase::Expand => {
                    if compact {
                        "Тап по своей клетке → по соседу  |  Нижняя панель: апгрейд"
                    } else {
                        "Выберите клетку и атакуйте соседа  •  Нажмите на нижнюю панель или Пробел для апгрейда"
                    }
                }
                TurnPhase::Upgrade => {
                    if cur.upgrade_points > 0 {
                        if compact {
                            "Тап: +1 ур.  |  Удержание: макс.  |  Панель: авто-прокачка и конец хода"
                        } else {
                            "Тап: +1 ур.  •  Удержание / Shift+клик: макс.  •  Нажмите на панель: авто-прокачка границы и конец хода"
                        }
                    } else if compact {
                        "Тап: +1 ур.  |  Удержание: макс.  |  Панель: конец хода"
                    } else {
                        "Тап: +1 ур.  •  Удержание / Shift+клик: макс.  •  Нажмите на панель для завершения хода"
                    }
                }
            }
        };
        let hint_sz = if mobile {
            fit_font_size(font, hint, sf(12, s), sf(9, s), (sw - 24.0 * s).max(80.0))
        } else {
            sf(if compact { 11 } else { 13 }, s)
        };
        draw_text_centered(
            font,
            hint,
            sw * 0.5,
            dock_y - 16.0 * s,
            hint_sz,
            TEXT_MUTED,
        );
    }

    draw_rectangle(0.0, dock_y, sw, dock_h, Color::new(0.012, 0.017, 0.026, 0.96));

    let counts = engine.player_cell_counts_cached();
    let bar_h = if mobile {
        (5.5 * s).clamp(5.0, 22.0)
    } else {
        (5.0 * s).clamp(4.0, 9.0)
    };
    draw_dominance_bar(0.0, dock_y, sw, bar_h, &counts);
    draw_dominance_bar(0.0, sh - bar_h, sw, bar_h, &counts);

    let mid_y = dock_y + dock_h * 0.5;
    let circle_r = if mobile {
        (if portrait { 29.0 } else { 25.0 }) * s
    } else {
        (if compact { 25.0 } else { 30.0 }) * s
    };
    let edge_pad = if mobile { 12.0 * s } else { 16.0 * s };
    let left_cx = edge_pad + circle_r;
    let right_cx = sw - edge_pad - circle_r;

    let focus_enabled = !is_bot_turn && engine.status == GameStatus::InProgress;
    let focus_clicked = ui_circle_icon_button_enabled(
        left_cx,
        mid_y,
        circle_r,
        p_bright,
        CircleIcon::OverviewArrows,
        focus_enabled,
    );
    if focus_clicked && !*pause_open {
        action = HudAction::FocusCurrentPlayer;
    }

    draw_circle(right_cx, mid_y, circle_r, with_alpha(p_col, 0.08));
    draw_circle_lines(
        right_cx,
        mid_y,
        circle_r,
        (1.8 * s.sqrt()).clamp(1.5, if mobile { 4.8 } else { 3.0 }),
        p_bright,
    );
    match engine.phase {
        TurnPhase::Expand => {
            draw_circle(right_cx, mid_y, 7.0 * s, with_alpha(p_bright, 0.35));
            draw_circle(right_cx, mid_y, 3.0 * s, p_bright);
        }
        TurnPhase::Upgrade => {
            let pts_text = cur.upgrade_points.to_string();
            let pts_sz = if mobile {
                fit_font_size(
                    font,
                    &pts_text,
                    sf(20, s),
                    sf(11, s),
                    (circle_r * 1.6).max(24.0),
                )
            } else {
                sf(if compact { 18 } else { 22 }, s)
            };
            draw_text_centered(
                font,
                &pts_text,
                right_cx,
                mid_y,
                pts_sz,
                p_bright,
            );
        }
    }

    let center_max_w = (right_cx - left_cx - circle_r * 2.0 - 14.0 * s).max(80.0);
    let title_sz = sf(if compact { 15 } else { 19 }, s);
    let sub_sz = sf(if compact { 12 } else { 14 }, s);
    let line_offset = if mobile { 12.0 * s } else { 11.0 * s };
    let sub_offset = if mobile { 14.0 * s } else { 13.0 * s };
    if is_bot_turn {
        let t_left = "Ход бота: ";
        let t_sz = if mobile {
            fit_two_tone_font_size(font, t_left, &active_label, title_sz, sf(11, s), center_max_w)
        } else {
            title_sz
        };
        draw_two_tone_centered(
            font,
            t_left,
            TEXT_PRIMARY,
            &active_label,
            p_bright,
            sw * 0.5,
            mid_y - line_offset,
            t_sz,
        );
        let sub_text = match engine.phase {
            TurnPhase::Expand => "Фаза захвата...".to_string(),
            TurnPhase::Upgrade => format!("Фаза апгрейда  •  Очки: {}", cur.upgrade_points),
        };
        let s_sz = if mobile {
            fit_font_size(font, &sub_text, sub_sz, sf(9, s), center_max_w)
        } else {
            sub_sz
        };
        draw_text_centered(
            font,
            &sub_text,
            sw * 0.5,
            mid_y + sub_offset,
            s_sz,
            TEXT_MUTED,
        );
    } else {
        match engine.phase {
            TurnPhase::Expand => {
                let t_left = "Нажмите на клетку ";
                let t_right = "вашего цвета";
                let t_sz = if mobile {
                    fit_two_tone_font_size(font, t_left, t_right, title_sz, sf(11, s), center_max_w)
                } else {
                    title_sz
                };
                draw_two_tone_centered(
                    font,
                    t_left,
                    TEXT_PRIMARY,
                    t_right,
                    p_bright,
                    sw * 0.5,
                    mid_y - line_offset,
                    t_sz,
                );
                let s_left = format!("{}  •  ", active_label);
                let s_right = if mobile { "тап сюда для апгрейда" } else { "нажмите сюда для апгрейда" };
                let s_sz = if mobile {
                    fit_two_tone_font_size(font, &s_left, s_right, sub_sz, sf(9, s), center_max_w)
                } else {
                    sub_sz
                };
                draw_two_tone_centered(
                    font,
                    &s_left,
                    p_bright,
                    s_right,
                    TEXT_MUTED,
                    sw * 0.5,
                    mid_y + sub_offset,
                    s_sz,
                );
            }
            TurnPhase::Upgrade => {
                let t_left = "Апгрейд клеток  •  Очки: ";
                let t_right = cur.upgrade_points.to_string();
                let t_sz = if mobile {
                    fit_two_tone_font_size(font, t_left, &t_right, title_sz, sf(11, s), center_max_w)
                } else {
                    title_sz
                };
                draw_two_tone_centered(
                    font,
                    t_left,
                    TEXT_PRIMARY,
                    &t_right,
                    p_bright,
                    sw * 0.5,
                    mid_y - line_offset,
                    t_sz,
                );
                let end_hint = if cur.upgrade_points > 0 {
                    if compact {
                        "авто-прокачка и конец хода"
                    } else {
                        "нажмите сюда: авто-прокачка границы и конец хода"
                    }
                } else if mobile {
                    "тап сюда: завершить ход"
                } else {
                    "нажмите сюда, чтобы завершить ход"
                };
                let s_left = format!("{}  •  ", active_label);
                let s_sz = if mobile {
                    fit_two_tone_font_size(font, &s_left, end_hint, sub_sz, sf(9, s), center_max_w)
                } else {
                    sub_sz
                };
                draw_two_tone_centered(
                    font,
                    &s_left,
                    p_bright,
                    end_hint,
                    TEXT_MUTED,
                    sw * 0.5,
                    mid_y + sub_offset,
                    s_sz,
                );
            }
        }
    }

    let switch_zone = Rect::new(
        left_cx + circle_r + 8.0 * s,
        dock_y,
        (sw - (left_cx + circle_r + 8.0 * s)).max(40.0),
        dock_h,
    );
    if !focus_clicked
        && !*pause_open
        && !is_bot_turn
        && engine.status == GameStatus::InProgress
        && rect_clicked(switch_zone)
    {
        action = HudAction::AdvancePhase;
    }

    // Toast notification
    if let Some((msg, alpha)) = toast {
        let tw = (280.0 * s).min(sw - 24.0 * s);
        let th = if mobile { 42.0 * s } else { 36.0 * s };
        let tr = Rect::new((sw - tw) * 0.5, top_y + btn_h + 12.0 * s, tw, th);
        draw_rectangle(tr.x, tr.y, tr.w, tr.h, with_alpha(PANEL_BG, alpha));
        draw_rectangle_lines(tr.x, tr.y, tr.w, tr.h, 1.5, with_alpha(ACCENT_CYAN, alpha));
        draw_text_centered(
            font,
            msg,
            tr.x + tr.w * 0.5,
            tr.y + tr.h * 0.5,
            sf(15, s),
            with_alpha(TEXT_PRIMARY, alpha),
        );
    }

    // --- PAUSE MODAL ---
    if *pause_open {
        consumed = true;
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.68));
        let mw = if mobile {
            (sw - 32.0 * s).min(360.0 * s)
        } else {
            (sw - 32.0).min(380.0 * s)
        };
        let mh = if mobile {
            (330.0 * s).min(sh - 24.0 * s)
        } else {
            (300.0 * s).min(sh - 24.0)
        };
        let mr = Rect::new((sw - mw) * 0.5, (sh - mh) * 0.5, mw, mh);
        draw_glass_panel(mr, ACCENT_CYAN);
        draw_text_centered(font, "ПАУЗА", mr.x + mr.w * 0.5, mr.y + 34.0 * s, sf(26, s), ACCENT_CYAN);

        let bx = mr.x + 24.0 * s;
        let bw = mr.w - 48.0 * s;
        let header_h = (64.0 * s).min(mh * 0.24);
        let pad_b = 16.0 * s;
        let inner_h = (mh - header_h - pad_b).max(140.0);
        let gap_y = 10.0 * s;
        let bh = if mobile {
            ((inner_h - gap_y * 3.0) / 4.0).clamp(36.0 * s, 50.0 * s)
        } else {
            ((inner_h - gap_y * 3.0) / 4.0).clamp(32.0, 46.0 * s)
        };
        let start_y = mr.y + header_h;

        if ui_button(Rect::new(bx, start_y, bw, bh), "Продолжить", ACCENT_GREEN, true, font, sf(17, s)) {
            *pause_open = false;
        }
        if ui_button(
            Rect::new(bx, start_y + (bh + gap_y), bw, bh),
            "Сохранить и выйти",
            ACCENT_AMBER,
            true,
            font,
            sf(17, s),
        ) {
            action = HudAction::SaveAndExit;
            *pause_open = false;
        }
        if ui_button(
            Rect::new(bx, start_y + (bh + gap_y) * 2.0, bw, bh),
            "Сохранить",
            ACCENT_CYAN,
            true,
            font,
            sf(17, s),
        ) {
            action = HudAction::SaveGame;
            *pause_open = false;
        }
        if ui_button(
            Rect::new(bx, start_y + (bh + gap_y) * 3.0, bw, bh),
            "Выйти в меню",
            ACCENT_RED,
            true,
            font,
            sf(17, s),
        ) {
            action = HudAction::OpenMenu;
            *pause_open = false;
        }
    }

    // --- VICTORY MODAL ---
    if let GameStatus::Finished { winner } = engine.status {
        consumed = true;
        draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.72));
        let mw = if mobile {
            (sw - 32.0 * s).min(360.0 * s)
        } else {
            (sw - 32.0).min(420.0 * s)
        };
        let w_player = engine.player_by_id(winner);
        let w_col = w_player
            .map(|p| color_from_rgb(p.color, 1.0))
            .unwrap_or(ACCENT_GREEN);
        let w_name = match w_player {
            Some(p) => match &p.control {
                PlayerControl::Human => p.name.clone(),
                PlayerControl::Bot(kind) => {
                    format!("{} ({})", p.name, bot_registry.get(kind.as_str()).display_name())
                }
            },
            None => "Победитель".to_string(),
        };
        let win_sub = format!("{w_name} захватил всё поле за {} ход.", engine.turn_number);
        let win_sub_sz = sf(16, s);

        if mobile {
            let sub_lines = wrap_text(font, &win_sub, win_sub_sz, (mw - 32.0 * s).max(100.0));
            let line_h = win_sub_sz as f32 * 1.32;
            let sub_block_h = (sub_lines.len() as f32 * line_h).max(line_h);
            let bh = 50.0 * s;
            let mh = (132.0 * s + sub_block_h + bh * 2.0).min(sh - 24.0 * s);
            let mr = Rect::new((sw - mw) * 0.5, (sh - mh) * 0.5, mw, mh);

            draw_glass_panel(mr, w_col);
            draw_text_centered(font, "ПОБЕДА!", mr.x + mr.w * 0.5, mr.y + 38.0 * s, sf(30, s), w_col);
            let mut sy = mr.y + 78.0 * s;
            for line in &sub_lines {
                draw_text_centered(font, line, mr.x + mr.w * 0.5, sy, win_sub_sz, TEXT_PRIMARY);
                sy += line_h;
            }
            let bx = mr.x + 22.0 * s;
            let bw = mr.w - 44.0 * s;
            let btn_top = mr.y + mh - 20.0 * s - bh * 2.0 - 12.0 * s;
            if ui_button(Rect::new(bx, btn_top, bw, bh), "Новая игра", ACCENT_GREEN, true, font, sf(18, s)) {
                action = HudAction::PlayAgain;
            }
            if ui_button(Rect::new(bx, btn_top + bh + 12.0 * s, bw, bh), "В меню", ACCENT_CYAN, true, font, sf(17, s)) {
                action = HudAction::OpenMenu;
            }
        } else {
            let mh = 250.0 * s;
            let mr = Rect::new((sw - mw) * 0.5, (sh - mh) * 0.5, mw, mh);
            draw_glass_panel(mr, w_col);
            draw_text_centered(font, "ПОБЕДА!", mr.x + mr.w * 0.5, mr.y + 40.0 * s, sf(32, s), w_col);
            draw_text_centered(
                font,
                &win_sub,
                mr.x + mr.w * 0.5,
                mr.y + 86.0 * s,
                win_sub_sz,
                TEXT_PRIMARY,
            );

            let bx = mr.x + 24.0 * s;
            let bw = mr.w - 48.0 * s;
            let bh = 46.0 * s;
            if ui_button(Rect::new(bx, mr.y + 122.0 * s, bw, bh), "Новая игра", ACCENT_GREEN, true, font, sf(18, s)) {
                action = HudAction::PlayAgain;
            }
            if ui_button(Rect::new(bx, mr.y + 180.0 * s, bw, bh), "В меню", ACCENT_CYAN, true, font, sf(17, s)) {
                action = HudAction::OpenMenu;
            }
        }
    }

    HudOutput {
        action,
        consumed_pointer: consumed,
    }
}

fn draw_dominance_bar(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    counts: &[(influence_core::PlayerId, influence_core::ColorRgb, usize)],
) {
    draw_rectangle(x, y, w, h, Color::new(0.06, 0.08, 0.12, 1.0));
    let total: usize = counts.iter().map(|(_, _, c)| *c).sum();
    if total == 0 {
        return;
    }
    let mut cx = x;
    for (_, rgb, cnt) in counts {
        if *cnt == 0 {
            continue;
        }
        let seg_w = w * (*cnt as f32 / total as f32);
        draw_rectangle(cx, y, seg_w, h, color_from_rgb(*rgb, 0.96));
        cx += seg_w;
    }
}

fn pointer_hits(rect: Rect, mouse_pt: Vec2) -> bool {
    if rect.contains(mouse_pt) {
        return true;
    }
    touches().iter().any(|t| rect.contains(t.position))
}
