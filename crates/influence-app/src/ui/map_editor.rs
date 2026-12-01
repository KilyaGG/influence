use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use influence_core::{
    topology_for, Board, Cell, CellId, CellKindId, CellRegistry, ColorRgb, GameEngine,
    GameSettings, GridCoord, LatticeNode, MapGenerator, PlayerId, TopologyKind, Vec2f,
};
use macroquad::prelude::*;

use crate::camera::GameCamera;
use crate::input::{InputAction, InputController};
use crate::renderer::{BoardRenderParams, BoardRenderer};
use crate::theme::{
    draw_text_centered, draw_text_left, fit_font_size, hud_scale, is_mobile, sf, with_alpha,
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_GREEN, ACCENT_RED, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::{draw_glass_panel, ui_button, ui_chip};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum EditorTool {
    AddCell,
    EraseCell,
    PaintKind,
    AddLevel,
    SubLevel,
}

impl EditorTool {
    const fn all() -> [Self; 5] {
        [
            Self::AddCell,
            Self::EraseCell,
            Self::PaintKind,
            Self::AddLevel,
            Self::SubLevel,
        ]
    }

    const fn label(self) -> &'static str {
        match self {
            Self::AddCell => "Добавить",
            Self::EraseCell => "Удалить",
            Self::PaintKind => "Тип клетки",
            Self::AddLevel => "+Уровень",
            Self::SubLevel => "-Уровень",
        }
    }

    const fn mobile_label(self) -> &'static str {
        match self {
            Self::AddCell => "+Клетка",
            Self::EraseCell => "Удалить",
            Self::PaintKind => "Тип",
            Self::AddLevel => "+Ур.",
            Self::SubLevel => "-Ур.",
        }
    }
}

pub enum EditorAction {
    None,
    BackToMenu,
    PlayBoard(Box<GameEngine>),
}

/// Interactive visual Map Editor for sculpting the neutral map layout.
///
/// Players are never painted manually here — starting positions are assigned
/// randomly via `MapGenerator::spawn_players_on_board` when launching the match.
pub struct MapEditorState {
    settings: GameSettings,
    board: Board,
    registry: Arc<CellRegistry>,
    camera: GameCamera,
    input: InputController,
    renderer: BoardRenderer,
    tool: EditorTool,
    selected_kind: String,
    cached_lattice_key: Option<(TopologyKind, u32)>,
    cached_lattice: Vec<LatticeNode>,
}

impl MapEditorState {
    pub fn new(settings: GameSettings, registry: Arc<CellRegistry>) -> Self {
        let mut s = settings.clamped();
        s.seed = s.seed.max(1);
        let board = MapGenerator::generate_neutral_board(&s, &registry);
        let mut camera = GameCamera::default();
        let (bmin, bmax) = board.bounds();
        camera.fit_bounds(bmin, bmax);

        Self {
            settings: s,
            board,
            registry,
            camera,
            input: InputController::default(),
            renderer: BoardRenderer::new(),
            tool: EditorTool::EraseCell,
            selected_kind: "small".to_string(),
            cached_lattice_key: None,
            cached_lattice: Vec::new(),
        }
    }

    fn ensure_lattice(&mut self) {
        let key = (self.settings.topology, self.settings.map_radius + 1);
        if self.cached_lattice_key != Some(key) {
            let topo = topology_for(key.0);
            self.cached_lattice = topo.generate_lattice(key.1);
            self.cached_lattice_key = Some(key);
        }
    }

    fn regenerate_random(&mut self, topology: TopologyKind) {
        self.settings.topology = topology;
        self.settings.seed = macroquad::rand::gen_range(1000_i32, 999_999_i32) as u64;
        self.board = MapGenerator::generate_neutral_board(&self.settings, &self.registry);
        let (bmin, bmax) = self.board.bounds();
        self.camera.fit_bounds(bmin, bmax);
    }

    fn fill_full_lattice(&mut self) {
        self.board =
            MapGenerator::generate_full_lattice_board(self.settings.topology, self.settings.map_radius);
        let (bmin, bmax) = self.board.bounds();
        self.camera.fit_bounds(bmin, bmax);
    }

    fn neutral_color(_owner: Option<PlayerId>) -> ColorRgb {
        ColorRgb::NEUTRAL
    }

    pub fn update_and_draw(
        &mut self,
        font: &Font,
        board_font: &Font,
        dt: f32,
        time: f32,
    ) -> EditorAction {
        let sw = screen_width();
        let sh = screen_height();
        let mobile = is_mobile();
        let portrait = sw < sh;
        let s = hud_scale();
        let (mx, my) = mouse_position();
        let ptr = vec2(mx, my);

        let behaviors_count = self.registry.all_behaviors().len();
        let (top_bar, bot_bar, mob_pad, mob_gap, mob_top_r1, mob_top_r2, mob_bot_r1, mob_bot_kind_h, mob_kind_cols) =
            if mobile {
                let pad = 8.0 * s;
                let gap = 6.0 * s;
                let bar_w = (sw - 16.0 * s).max(200.0);
                if portrait {
                    let top_r1 = 42.0 * s;
                    let top_r2 = 38.0 * s;
                    let top_h = pad * 2.0 + top_r1 + gap + top_r2;
                    let bot_r1 = 40.0 * s;
                    let kind_h = 38.0 * s;
                    let kind_cols = 4usize;
                    let kind_rows = behaviors_count.max(1).div_ceil(kind_cols);
                    let bot_h = pad * 2.0
                        + bot_r1
                        + gap
                        + kind_rows as f32 * kind_h
                        + (kind_rows.saturating_sub(1) as f32) * gap;
                    (
                        Rect::new(8.0 * s, 8.0 * s, bar_w, top_h),
                        Rect::new(8.0 * s, sh - bot_h - 8.0 * s, bar_w, bot_h),
                        pad,
                        gap,
                        top_r1,
                        top_r2,
                        bot_r1,
                        kind_h,
                        kind_cols,
                    )
                } else {
                    let top_h = 54.0 * s;
                    let bot_h = 96.0 * s;
                    (
                        Rect::new(8.0 * s, 8.0 * s, bar_w, top_h),
                        Rect::new(8.0 * s, sh - bot_h - 8.0 * s, bar_w, bot_h),
                        pad,
                        gap,
                        38.0 * s,
                        0.0,
                        37.0 * s,
                        37.0 * s,
                        behaviors_count.max(1),
                    )
                }
            } else {
                let top_h = 56.0 * s;
                let bot_h = 98.0 * s;
                (
                    Rect::new(12.0 * s, 10.0 * s, (sw - 24.0 * s).max(220.0), top_h),
                    Rect::new(
                        12.0 * s,
                        sh - bot_h - 10.0 * s,
                        (sw - 24.0 * s).max(220.0),
                        bot_h,
                    ),
                    8.0 * s,
                    6.0 * s,
                    38.0 * s,
                    0.0,
                    36.0 * s,
                    36.0 * s,
                    behaviors_count.max(1),
                )
            };

        let ui_consumed = top_bar.contains(ptr)
            || bot_bar.contains(ptr)
            || touches()
                .iter()
                .any(|t| top_bar.contains(t.position) || bot_bar.contains(t.position));

        // Update camera and input BEFORE rendering so hit-testing and render use the same camera frame.
        self.camera.update(dt);
        let input_action = self.input.process(&mut self.camera, dt, ui_consumed);
        if let InputAction::TapWorld(wp) | InputAction::LongPressWorld(wp) = input_action {
            self.apply_tool_at(Vec2f::new(wp.x, wp.y));
        }

        let hovered_world = if !ui_consumed && touches().is_empty() {
            let wp = self.camera.screen_to_world(ptr);
            Some(Vec2f::new(wp.x, wp.y))
        } else {
            None
        };

        let hovered_cell = hovered_world.and_then(|wp| self.board.find_cell_at(wp, 0.44));

        // Render neutral board
        let empty_actionable = HashSet::new();
        let params = BoardRenderParams {
            board: &self.board,
            registry: &self.registry,
            player_colors: &Self::neutral_color,
            visible_cells: None,
            selected_cell: hovered_cell,
            attack_targets: &[],
            actionable_cells: &empty_actionable,
            active_player: None,
            time,
        };
        self.renderer
            .render_board_with_vfx(&params, &self.camera, None, board_font, true);

        // When AddCell tool is active, draw subtle ghost slots for empty lattice coordinates.
        if self.tool == EditorTool::AddCell {
            self.draw_empty_lattice_ghosts(hovered_world);
        }

        // Top toolbar
        draw_glass_panel(top_bar, with_alpha(ACCENT_CYAN, 0.58));
        let mut out_action = EditorAction::None;
        let min_cells = self.settings.players_count.max(2);

        if mobile {
            let inner_w = top_bar.w - mob_pad * 2.0;
            let row1_y = top_bar.y + if portrait {
                mob_pad
            } else {
                (top_bar.h - mob_top_r1) * 0.5
            };

            if portrait {
                let avail_w = (inner_w - mob_gap * 3.0).max(120.0);
                let menu_w = avail_w * 0.22;
                let regen_w = avail_w * 0.23;
                let full_w = avail_w * 0.21;
                let play_w = avail_w * 0.34;
                let mut x = top_bar.x + mob_pad;

                if ui_button(
                    Rect::new(x, row1_y, menu_w, mob_top_r1),
                    "В меню",
                    ACCENT_RED,
                    true,
                    font,
                    sf(14, s),
                ) {
                    out_action = EditorAction::BackToMenu;
                }
                x += menu_w + mob_gap;

                if ui_button(
                    Rect::new(x, row1_y, regen_w, mob_top_r1),
                    "Случ.",
                    ACCENT_AMBER,
                    true,
                    font,
                    sf(14, s),
                ) {
                    self.regenerate_random(self.settings.topology);
                }
                x += regen_w + mob_gap;

                if ui_button(
                    Rect::new(x, row1_y, full_w, mob_top_r1),
                    "Полная",
                    ACCENT_CYAN,
                    true,
                    font,
                    sf(14, s),
                ) {
                    self.fill_full_lattice();
                }
                x += full_w + mob_gap;

                if ui_button(
                    Rect::new(x, row1_y, play_w, mob_top_r1),
                    "Играть",
                    ACCENT_GREEN,
                    self.board.len() >= min_cells,
                    font,
                    sf(15, s),
                ) {
                    out_action = EditorAction::PlayBoard(Box::new(self.build_playable_engine()));
                }

                // Row 2: Topology chips
                let topos = TopologyKind::all();
                let row2_y = row1_y + mob_top_r1 + mob_gap;
                let tw = (inner_w - mob_gap * (topos.len() as f32 - 1.0)) / topos.len() as f32;
                for (i, &topo) in topos.iter().enumerate() {
                    let r = Rect::new(
                        top_bar.x + mob_pad + i as f32 * (tw + mob_gap),
                        row2_y,
                        tw,
                        mob_top_r2,
                    );
                    if ui_chip(
                        r,
                        topo.display_name_ru(),
                        self.settings.topology == topo,
                        ACCENT_CYAN,
                        font,
                        sf(12, s),
                    ) && self.settings.topology != topo
                    {
                        self.regenerate_random(topo);
                    }
                }
            } else {
                // Mobile landscape: single row proportional layout
                let topos = TopologyKind::all();
                let total_slots = 4 + topos.len();
                let avail_w = (inner_w - mob_gap * (total_slots as f32 - 1.0)).max(240.0);
                let menu_w = avail_w * 0.11;
                let regen_w = avail_w * 0.13;
                let full_w = avail_w * 0.11;
                let play_w = avail_w * 0.17;
                let topo_w = (avail_w - menu_w - regen_w - full_w - play_w) / topos.len() as f32;
                let mut x = top_bar.x + mob_pad;

                if ui_button(
                    Rect::new(x, row1_y, menu_w, mob_top_r1),
                    "В меню",
                    ACCENT_RED,
                    true,
                    font,
                    sf(13, s),
                ) {
                    out_action = EditorAction::BackToMenu;
                }
                x += menu_w + mob_gap;

                if ui_button(
                    Rect::new(x, row1_y, regen_w, mob_top_r1),
                    "Случайная",
                    ACCENT_AMBER,
                    true,
                    font,
                    sf(13, s),
                ) {
                    self.regenerate_random(self.settings.topology);
                }
                x += regen_w + mob_gap;

                if ui_button(
                    Rect::new(x, row1_y, full_w, mob_top_r1),
                    "Полная",
                    ACCENT_CYAN,
                    true,
                    font,
                    sf(13, s),
                ) {
                    self.fill_full_lattice();
                }
                x += full_w + mob_gap;

                for topo in topos {
                    let r = Rect::new(x, row1_y, topo_w, mob_top_r1);
                    if ui_chip(
                        r,
                        topo.display_name_ru(),
                        self.settings.topology == topo,
                        ACCENT_CYAN,
                        font,
                        sf(12, s),
                    ) && self.settings.topology != topo
                    {
                        self.regenerate_random(topo);
                    }
                    x += topo_w + mob_gap;
                }

                if ui_button(
                    Rect::new(x, row1_y, play_w, mob_top_r1),
                    "Играть",
                    ACCENT_GREEN,
                    self.board.len() >= min_cells,
                    font,
                    sf(14, s),
                ) {
                    out_action = EditorAction::PlayBoard(Box::new(self.build_playable_engine()));
                }
            }

            // Bottom tool palette on mobile
            draw_glass_panel(bot_bar, with_alpha(ACCENT_CYAN, 0.58));
            let inner_w = bot_bar.w - mob_pad * 2.0;
            let tools = EditorTool::all();
            let chip_w = (inner_w - mob_gap * (tools.len() as f32 - 1.0)) / tools.len() as f32;
            let mut x = bot_bar.x + mob_pad;
            let row1_y = bot_bar.y + mob_pad;
            for t in tools {
                if ui_chip(
                    Rect::new(x, row1_y, chip_w, mob_bot_r1),
                    t.mobile_label(),
                    self.tool == t,
                    ACCENT_CYAN,
                    font,
                    sf(13, s),
                ) {
                    self.tool = t;
                }
                x += chip_w + mob_gap;
            }

            let behaviors = self.registry.all_behaviors();
            let kinds_y = row1_y + mob_bot_r1 + mob_gap;
            if portrait {
                let cols = mob_kind_cols.max(1);
                let kw = (inner_w - mob_gap * (cols as f32 - 1.0)) / cols as f32;
                for (i, beh) in behaviors.iter().enumerate() {
                    let col = i % cols;
                    let row = i / cols;
                    let kr = Rect::new(
                        bot_bar.x + mob_pad + col as f32 * (kw + mob_gap),
                        kinds_y + row as f32 * (mob_bot_kind_h + mob_gap),
                        kw,
                        mob_bot_kind_h,
                    );
                    let kid = beh.kind_id();
                    let accent = beh
                        .visual_style(&dummy_cell(kid))
                        .accent_ring
                        .map(|c| {
                            Color::new(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, 1.0)
                        })
                        .unwrap_or(ACCENT_CYAN);
                    if ui_chip(
                        kr,
                        beh.display_name(),
                        self.selected_kind == kid,
                        accent,
                        font,
                        sf(12, s),
                    ) {
                        self.selected_kind = kid.to_string();
                        if self.tool != EditorTool::AddCell {
                            self.tool = EditorTool::PaintKind;
                        }
                    }
                }
                // Cell counter in trailing grid slot if space exists, else neatly above bot_bar right edge
                let count_label = format!("Клеток: {}", self.board.len());
                let kind_rows = behaviors.len().max(1).div_ceil(cols);
                let total_slots = kind_rows * cols;
                if behaviors.len() < total_slots {
                    let slot_idx = behaviors.len();
                    let col = slot_idx % cols;
                    let row = slot_idx / cols;
                    let rem_cols = cols - col;
                    let slot_x = bot_bar.x + mob_pad + col as f32 * (kw + mob_gap);
                    let slot_w = rem_cols as f32 * kw + (rem_cols.saturating_sub(1) as f32) * mob_gap;
                    let slot_y = kinds_y + row as f32 * (mob_bot_kind_h + mob_gap);
                    let cnt_sz = fit_font_size(font, &count_label, sf(12, s), sf(9, s), (slot_w - 6.0 * s).max(30.0));
                    draw_text_centered(
                        font,
                        &count_label,
                        slot_x + slot_w * 0.5,
                        slot_y + mob_bot_kind_h * 0.5,
                        cnt_sz,
                        TEXT_MUTED,
                    );
                } else {
                    draw_text_left(
                        font,
                        &count_label,
                        bot_bar.x + 4.0 * s,
                        bot_bar.y - 11.0 * s,
                        sf(12, s),
                        TEXT_MUTED,
                    );
                }
            } else {
                let count_reserve = 96.0 * s;
                let kind_avail = (inner_w - count_reserve - mob_gap).max(120.0);
                let kw = (kind_avail - mob_gap * (behaviors.len().max(1) as f32 - 1.0))
                    / behaviors.len().max(1) as f32;
                let mut kx = bot_bar.x + mob_pad;
                for beh in behaviors {
                    let kid = beh.kind_id();
                    let accent = beh
                        .visual_style(&dummy_cell(kid))
                        .accent_ring
                        .map(|c| {
                            Color::new(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, 1.0)
                        })
                        .unwrap_or(ACCENT_CYAN);
                    if ui_chip(
                        Rect::new(kx, kinds_y, kw, mob_bot_kind_h),
                        beh.display_name(),
                        self.selected_kind == kid,
                        accent,
                        font,
                        sf(12, s),
                    ) {
                        self.selected_kind = kid.to_string();
                        if self.tool != EditorTool::AddCell {
                            self.tool = EditorTool::PaintKind;
                        }
                    }
                    kx += kw + mob_gap;
                }
                let count_label = format!("Кл.: {}", self.board.len());
                let cnt_sz = fit_font_size(font, &count_label, sf(13, s), sf(10, s), count_reserve);
                draw_text_centered(
                    font,
                    &count_label,
                    bot_bar.x + bot_bar.w - mob_pad - count_reserve * 0.5,
                    kinds_y + mob_bot_kind_h * 0.5,
                    cnt_sz,
                    TEXT_PRIMARY,
                );
            }
        } else {
            let compact = sw < 740.0;
            let btn_y = top_bar.y + 9.0 * s;
            let btn_h = 38.0 * s;
            let menu_w = (if compact { 76.0 } else { 94.0 }) * s;
            if ui_button(
                Rect::new(top_bar.x + 8.0 * s, btn_y, menu_w, btn_h),
                "В меню",
                ACCENT_RED,
                true,
                font,
                sf(15, s),
            ) {
                out_action = EditorAction::BackToMenu;
            }

            let regen_x = top_bar.x + 14.0 * s + menu_w;
            let regen_w = (if compact { 96.0 } else { 122.0 }) * s;
            if ui_button(
                Rect::new(regen_x, btn_y, regen_w, btn_h),
                "Случайная",
                ACCENT_AMBER,
                true,
                font,
                sf(15, s),
            ) {
                self.regenerate_random(self.settings.topology);
            }

            let full_x = regen_x + regen_w + 6.0 * s;
            let full_w = (if compact { 78.0 } else { 96.0 }) * s;
            if ui_button(
                Rect::new(full_x, btn_y, full_w, btn_h),
                "Полная",
                ACCENT_CYAN,
                true,
                font,
                sf(15, s),
            ) {
                self.fill_full_lattice();
            }

            // Topology quick chips on wide screens
            if sw >= 900.0 {
                let mut tx = full_x + full_w + 12.0 * s;
                let tw = 104.0 * s;
                for topo in TopologyKind::all() {
                    let r = Rect::new(tx, btn_y, tw, btn_h);
                    if ui_chip(
                        r,
                        topo.display_name_ru(),
                        self.settings.topology == topo,
                        ACCENT_CYAN,
                        font,
                        sf(14, s),
                    ) && self.settings.topology != topo
                    {
                        self.regenerate_random(topo);
                    }
                    tx += tw + 6.0 * s;
                }
            }

            let play_w = (if compact { 130.0 } else { 172.0 }) * s;
            if ui_button(
                Rect::new(top_bar.x + top_bar.w - play_w - 8.0 * s, btn_y, play_w, btn_h),
                "Играть на карте",
                ACCENT_GREEN,
                self.board.len() >= min_cells,
                font,
                sf(if compact { 13 } else { 15 }, s),
            ) {
                out_action = EditorAction::PlayBoard(Box::new(self.build_playable_engine()));
            }

            // Bottom tool palette
            draw_glass_panel(bot_bar, with_alpha(ACCENT_CYAN, 0.58));
            let tools = EditorTool::all();
            let row_h = 36.0 * s;
            let gap = 6.0 * s;
            let chip_w = ((bot_bar.w - 20.0 * s - gap * (tools.len() as f32 - 1.0)) / tools.len() as f32)
                .clamp(58.0, 175.0 * s);
            let mut x = bot_bar.x + 10.0 * s;
            for t in tools {
                if ui_chip(
                    Rect::new(x, bot_bar.y + 8.0 * s, chip_w, row_h),
                    t.label(),
                    self.tool == t,
                    ACCENT_CYAN,
                    font,
                    sf(14, s),
                ) {
                    self.tool = t;
                }
                x += chip_w + gap;
            }

            // Row 2: Cell kind selector (for AddCell & PaintKind) + cell count
            let mut kx = bot_bar.x + 10.0 * s;
            let ky = bot_bar.y + 52.0 * s;
            if !compact {
                draw_text_left(font, "Тип:", kx, ky + row_h * 0.5, sf(14, s), TEXT_MUTED);
                kx += 48.0 * s;
            }

            let behaviors = self.registry.all_behaviors();
            let count_reserve = if sw >= 760.0 { 136.0 * s } else { 0.0 };
            let kind_avail = (bot_bar.x + bot_bar.w - 10.0 * s - count_reserve - kx).max(120.0);
            let kw = ((kind_avail - gap * (behaviors.len() as f32 - 1.0)) / behaviors.len().max(1) as f32)
                .clamp(48.0, 175.0 * s);

            for beh in behaviors {
                let kid = beh.kind_id();
                let accent = beh
                    .visual_style(&dummy_cell(kid))
                    .accent_ring
                    .map(|c| Color::new(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, 1.0))
                    .unwrap_or(ACCENT_CYAN);
                if ui_chip(
                    Rect::new(kx, ky, kw, row_h),
                    beh.display_name(),
                    self.selected_kind == kid,
                    accent,
                    font,
                    sf(if compact { 11 } else { 13 }, s),
                ) {
                    self.selected_kind = kid.to_string();
                    if self.tool != EditorTool::AddCell {
                        self.tool = EditorTool::PaintKind;
                    }
                }
                kx += kw + gap;
            }

            if sw >= 760.0 {
                draw_text_left(
                    font,
                    &format!("Клеток: {}", self.board.len()),
                    bot_bar.x + bot_bar.w - 128.0 * s,
                    ky + row_h * 0.5,
                    sf(14, s),
                    TEXT_PRIMARY,
                );
            }
        }

        out_action
    }

    fn draw_empty_lattice_ghosts(&mut self, hovered_world: Option<Vec2f>) {
        if self.camera.zoom < 8.0 && hovered_world.is_none() {
            return;
        }
        self.ensure_lattice();
        let existing = self.board.occupied_coords_cached();
        let (aabb_min, aabb_max) = self.camera.visible_world_bounds(1.0);
        let draw_all = self.camera.zoom >= 8.0;

        set_camera(&self.camera.to_macroquad_camera());
        for node in &self.cached_lattice {
            if node.pos.x < aabb_min.x
                || node.pos.x > aabb_max.x
                || node.pos.y < aabb_min.y
                || node.pos.y > aabb_max.y
                || existing.contains_key(&node.coord)
            {
                continue;
            }
            let is_hover = hovered_world.is_some_and(|w| node.pos.distance(w) <= 0.45);
            if !draw_all && !is_hover {
                continue;
            }
            let col = if is_hover {
                with_alpha(ACCENT_GREEN, 0.75)
            } else {
                with_alpha(ACCENT_CYAN, 0.16)
            };
            let rot_deg = node.polygon_rotation.to_degrees();
            draw_poly_lines(
                node.pos.x,
                node.pos.y,
                node.polygon_sides.max(3),
                0.28,
                rot_deg,
                if is_hover { 0.03 } else { 0.014 },
                col,
            );
        }
        set_default_camera();
    }

    fn apply_tool_at(&mut self, world_pos: Vec2f) {
        if self.tool == EditorTool::AddCell {
            self.add_nearest_lattice_cell(world_pos);
            return;
        }

        let Some(cid) = self.board.find_cell_at(world_pos, 0.45) else {
            return;
        };

        match self.tool {
            EditorTool::PaintKind => {
                let beh = self.registry.get(&self.selected_kind);
                if beh.requires_void_adjacency() && !self.board.cell_touches_void(cid) {
                    return;
                }
                let init_lvl = beh.initial_level();
                if let Some(cm) = self.board.get_mut(cid) {
                    cm.owner = None;
                    cm.kind = CellKindId::new(self.selected_kind.clone());
                    cm.level = init_lvl;
                }
            }
            EditorTool::AddLevel => {
                if let Some(c) = self.board.get(cid).cloned() {
                    let max_lvl = self.registry.get(c.kind.as_str()).max_level(&c);
                    if let Some(cm) = self.board.get_mut(cid) {
                        cm.level = (cm.level + 1).min(max_lvl);
                    }
                }
            }
            EditorTool::SubLevel => {
                if let Some(cm) = self.board.get_mut(cid) {
                    cm.level = cm.level.saturating_sub(1);
                }
            }
            EditorTool::EraseCell => {
                if self.board.len() > 2 {
                    self.board.retain_cells(|c| c.id != cid);
                }
            }
            EditorTool::AddCell => {}
        }
    }

    fn add_nearest_lattice_cell(&mut self, world_pos: Vec2f) {
        self.ensure_lattice();
        let topo = topology_for(self.settings.topology);

        let node_opt = {
            let existing = self.board.occupied_coords_cached();
            let mut best: Option<&LatticeNode> = None;
            let mut best_d_sq = 0.55_f32 * 0.55_f32;
            for node in &self.cached_lattice {
                if existing.contains_key(&node.coord) {
                    continue;
                }
                let d_sq = (node.pos - world_pos).length_sq();
                if d_sq < best_d_sq {
                    best_d_sq = d_sq;
                    best = Some(node);
                }
            }
            best.cloned()
        };

        let Some(node) = node_opt else {
            return;
        };

        let sel_beh = self.registry.get(&self.selected_kind);
        if sel_beh.requires_void_adjacency() {
            let existing = self.board.occupied_coords_cached();
            let touches_void = topo
                .void_neighbor_coords(node.coord)
                .into_iter()
                .any(|nc| !existing.contains_key(&nc));
            if !touches_void {
                return;
            }
        }

        let neighbor_ids: Vec<CellId> = {
            let existing = self.board.occupied_coords_cached();
            node.neighbors
                .iter()
                .filter_map(|ncoord| existing.get(ncoord).copied())
                .collect()
        };

        let init_lvl = sel_beh.initial_level();
        let new_id = self.board.push_cell(Cell {
            id: CellId(0),
            coord: node.coord,
            pos: node.pos,
            polygon_sides: node.polygon_sides,
            polygon_rotation: node.polygon_rotation,
            halo_sides: node.halo_sides,
            halo_rotation: node.halo_rotation,
            kind: CellKindId::new(self.selected_kind.clone()),
            owner: None,
            level: init_lvl,
            neighbors: Vec::new(),
            custom_data: BTreeMap::new(),
        });

        for nid in neighbor_ids {
            self.board.add_bridge(new_id, nid);
        }

        // If enclosing a void-only neighbor (e.g. a Port) completely surrounds it, revert it to Small.
        let new_neighbors = self.board.neighbors(new_id).to_vec();
        for nid in new_neighbors {
            let should_revert = self
                .board
                .get(nid)
                .is_some_and(|c| self.registry.get(c.kind.as_str()).requires_void_adjacency())
                && !self.board.cell_touches_void(nid);
            if should_revert {
                if let Some(c) = self.board.get_mut(nid) {
                    c.kind = CellKindId::new("small");
                    let max_lvl = self.registry.get("small").max_level(c);
                    c.level = c.level.min(max_lvl);
                }
            }
        }
    }

    fn build_playable_engine(&mut self) -> GameEngine {
        let mut board = self.board.clone();
        let random_seed = (macroquad::rand::gen_range(1000_i32, 999_999_i32) as u64)
            ^ ((get_time() * 1_000_000.0) as u64);
        let players = MapGenerator::spawn_players_on_board(
            &mut board,
            &self.settings,
            &self.registry,
            random_seed,
        );
        GameEngine::from_custom_board(self.settings.clone(), board, players, self.registry.clone())
    }
}

fn dummy_cell(kind: &str) -> Cell {
    Cell {
        id: CellId(0),
        coord: GridCoord::new(0, 0, 0),
        pos: Vec2f::ZERO,
        polygon_sides: 6,
        polygon_rotation: 0.0,
        halo_sides: 6,
        halo_rotation: 0.0,
        kind: CellKindId::new(kind),
        owner: None,
        level: 0,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    }
}
