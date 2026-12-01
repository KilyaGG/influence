use std::collections::HashSet;
use std::f32::consts::PI;
use std::sync::OnceLock;

use influence_core::{
    Board, Cell, CellBadge, CellId, CellRegistry, CellShape, ColorRgb, GameEngine, GameEvent,
    PlayerId, Vec2f,
};
use macroquad::models::{draw_mesh, Mesh, Vertex};
use macroquad::prelude::*;

use crate::camera::GameCamera;
use crate::theme::{
    color_from_rgb, hud_scale, is_mobile, lerp_color, scale_rgb, with_alpha, NEUTRAL_BASE,
    TEXT_PRIMARY,
};

const MAX_BATCH_VERTICES: usize = 8_000;
const MAX_BATCH_INDICES: usize = 4_500;

const LEVEL_STRINGS: [&str; 65] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
    "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46",
    "47", "48", "49", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61",
    "62", "63", "64",
];

const BOARD_FONT_TIERS_DESKTOP: [u16; 2] = [20, 40];
const BOARD_FONT_TIERS_MOBILE: [u16; 3] = [24, 48, 84];
const MAX_BOARD_FONT_TIERS: usize = 3;

#[inline]
fn effective_lod_zoom(zoom: f32, hud_scale: f32, mobile: bool) -> f32 {
    if mobile {
        zoom / hud_scale.max(1.0)
    } else {
        zoom
    }
}

#[inline]
fn select_board_font_tier(target_px: f32, mobile: bool) -> (usize, u16, f32) {
    let (idx, base) = if mobile {
        if target_px <= 28.0 {
            (0, BOARD_FONT_TIERS_MOBILE[0])
        } else if target_px <= 56.0 {
            (1, BOARD_FONT_TIERS_MOBILE[1])
        } else {
            (2, BOARD_FONT_TIERS_MOBILE[2])
        }
    } else if target_px <= 24.0 {
        (0, BOARD_FONT_TIERS_DESKTOP[0])
    } else {
        (1, BOARD_FONT_TIERS_DESKTOP[1])
    };
    (idx, base, target_px / base as f32)
}

/// Pre-populates the board font atlas with all digit and combat-popup glyphs at the
/// fixed raster tiers so pinch-to-zoom never triggers glyph rasterization or atlas uploads.
pub fn prewarm_board_font(font: &Font) {
    if is_mobile() {
        for &sz in &BOARD_FONT_TIERS_MOBILE {
            let _ = measure_text("0123456789+-", Some(font), sz, 1.0);
        }
        for &sz in &[BOARD_FONT_TIERS_MOBILE[0], BOARD_FONT_TIERS_MOBILE[1]] {
            let _ = measure_text("ОТБИТО", Some(font), sz, 1.0);
        }
    } else {
        for &sz in &BOARD_FONT_TIERS_DESKTOP {
            let _ = measure_text("0123456789+-", Some(font), sz, 1.0);
        }
        for &sz in &BOARD_FONT_TIERS_DESKTOP {
            let _ = measure_text("ОТБИТО", Some(font), sz, 1.0);
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum RenderLod {
    Close,
    Medium,
    Far,
}

impl RenderLod {
    #[inline]
    fn from_zoom(zoom: f32) -> Self {
        if zoom >= 18.0 {
            Self::Close
        } else if zoom >= 10.0 {
            Self::Medium
        } else {
            Self::Far
        }
    }
}

struct PolygonTables {
    tri_up: [(f32, f32); 3],
    tri_down: [(f32, f32); 3],
    diamond: [(f32, f32); 4],
    square45: [(f32, f32); 4],
    pentagon_up: [(f32, f32); 5],
    hex_flat: [(f32, f32); 6],
    hex_pointy: [(f32, f32); 6],
    octagon: [(f32, f32); 8],
    circle8: [(f32, f32); 8],
    circle10: [(f32, f32); 10],
    circle16: [(f32, f32); 16],
}

fn build_ring<const N: usize>(rot: f32) -> [(f32, f32); N] {
    let mut out = [(0.0_f32, 0.0_f32); N];
    let mut i = 0;
    while i < N {
        let a = rot + (i as f32 / N as f32) * 2.0 * PI;
        let (sa, ca) = a.sin_cos();
        out[i] = (ca, sa);
        i += 1;
    }
    out
}

fn poly_tables() -> &'static PolygonTables {
    static TABLES: OnceLock<PolygonTables> = OnceLock::new();
    TABLES.get_or_init(|| PolygonTables {
        tri_up: build_ring::<3>(-PI / 2.0),
        tri_down: build_ring::<3>(PI / 2.0),
        diamond: build_ring::<4>(0.0),
        square45: build_ring::<4>(PI / 4.0),
        pentagon_up: build_ring::<5>(-PI / 2.0),
        hex_flat: build_ring::<6>(0.0),
        hex_pointy: build_ring::<6>(PI / 6.0),
        octagon: build_ring::<8>(PI / 8.0),
        circle8: build_ring::<8>(0.0),
        circle10: build_ring::<10>(0.0),
        circle16: build_ring::<16>(0.0),
    })
}

/// Transient animated visual effects (shockwaves and floating numbers).
#[derive(Default)]
pub struct VfxState {
    pulses: Vec<PulseWave>,
    floaters: Vec<FloatingLabel>,
}

struct PulseWave {
    pos: Vec2f,
    color: Color,
    elapsed: f32,
    duration: f32,
    max_radius: f32,
}

struct FloatingLabel {
    pos: Vec2f,
    text: String,
    color: Color,
    elapsed: f32,
    duration: f32,
}

impl VfxState {
    pub fn ingest_events(&mut self, events: &[GameEvent], board: &Board) {
        self.ingest_events_filtered(events, board, None);
    }

    pub fn ingest_events_filtered(
        &mut self,
        events: &[GameEvent],
        board: &Board,
        visible: Option<&HashSet<CellId>>,
    ) {
        let cell_vis = |id: CellId| visible.is_none_or(|v| v.contains(&id));
        for ev in events {
            match ev {
                GameEvent::PulseEffect { cell, color } => {
                    if cell_vis(*cell) {
                        if let Some(c) = board.get(*cell) {
                            self.pulses.push(PulseWave {
                                pos: c.pos,
                                color: color_from_rgb(*color, 0.95),
                                elapsed: 0.0,
                                duration: 0.55,
                                max_radius: 0.72,
                            });
                        }
                    }
                }
                GameEvent::CellCaptured {
                    to, new_level, ..
                } => {
                    if cell_vis(*to) {
                        if let Some(c) = board.get(*to) {
                            self.floaters.push(FloatingLabel {
                                pos: c.pos,
                                text: format!("+{new_level}"),
                                color: TEXT_PRIMARY,
                                elapsed: 0.0,
                                duration: 0.65,
                            });
                        }
                    }
                }
                GameEvent::CellUpgraded { cell, delta, .. } => {
                    if cell_vis(*cell) {
                        if let Some(c) = board.get(*cell) {
                            self.floaters.push(FloatingLabel {
                                pos: c.pos,
                                text: format!("+{delta}"),
                                color: Color::new(0.45, 0.95, 1.0, 1.0),
                                elapsed: 0.0,
                                duration: 0.60,
                            });
                        }
                    }
                }
                GameEvent::CombatDefeat { defender, .. } => {
                    if cell_vis(*defender) {
                        if let Some(c) = board.get(*defender) {
                            self.floaters.push(FloatingLabel {
                                pos: c.pos,
                                text: "ОТБИТО".to_string(),
                                color: Color::new(1.0, 0.55, 0.45, 1.0),
                                elapsed: 0.0,
                                duration: 0.65,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        for p in &mut self.pulses {
            p.elapsed += dt;
        }
        self.pulses.retain(|p| p.elapsed < p.duration);

        for f in &mut self.floaters {
            f.elapsed += dt;
        }
        self.floaters.retain(|f| f.elapsed < f.duration);
    }

    pub fn clear(&mut self) {
        self.pulses.clear();
        self.floaters.clear();
    }
}

/// Optional state passed to the renderer so both gameplay and the map editor share the exact neon visuals.
pub struct BoardRenderParams<'a> {
    pub board: &'a Board,
    pub registry: &'a CellRegistry,
    pub player_colors: &'a dyn Fn(Option<PlayerId>) -> ColorRgb,
    pub visible_cells: Option<&'a HashSet<CellId>>,
    pub selected_cell: Option<CellId>,
    pub attack_targets: &'a [CellId],
    pub actionable_cells: &'a HashSet<CellId>,
    pub active_player: Option<PlayerId>,
    pub time: f32,
}

#[derive(Copy, Clone)]
struct CellVisualProfile {
    base_color: Color,
    ratio: f32,
    glow_boost: f32,
    scale: f32,
    shape: CellShape,
    accent_ring: Option<ColorRgb>,
    badge: CellBadge,
}

impl Default for CellVisualProfile {
    fn default() -> Self {
        Self {
            base_color: NEUTRAL_BASE,
            ratio: 0.0,
            glow_boost: 0.0,
            scale: 1.0,
            shape: CellShape::TopologyDefault,
            accent_ring: None,
            badge: CellBadge::None,
        }
    }
}

/// High-throughput batched board renderer with frustum culling and 3-tier LOD.
pub struct BoardRenderer {
    mesh: Mesh,
    visible_ids: Vec<CellId>,
    in_frustum_stamp: Vec<u32>,
    frame_stamp: u32,
    target_stamp: Vec<u32>,
    target_gen: u32,
    profiles: Vec<CellVisualProfile>,
    scratch_ring: Vec<(f32, f32)>,
    tier_warmed: [bool; MAX_BOARD_FONT_TIERS],
    tier_level_dims: [[(f32, f32); 65]; MAX_BOARD_FONT_TIERS],
}

impl Default for BoardRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl BoardRenderer {
    pub fn new() -> Self {
        Self {
            mesh: Mesh {
                vertices: Vec::with_capacity(4096),
                indices: Vec::with_capacity(8192),
                texture: None,
            },
            visible_ids: Vec::with_capacity(1024),
            in_frustum_stamp: Vec::new(),
            frame_stamp: 0,
            target_stamp: Vec::new(),
            target_gen: 0,
            profiles: Vec::new(),
            scratch_ring: Vec::with_capacity(32),
            tier_warmed: [false; MAX_BOARD_FONT_TIERS],
            tier_level_dims: [[(-1.0, 0.0); 65]; MAX_BOARD_FONT_TIERS],
        }
    }

    #[inline]
    fn ensure_capacity_or_flush(&mut self, needed_verts: usize, needed_indices: usize) {
        if self.mesh.vertices.len() + needed_verts >= MAX_BATCH_VERTICES
            || self.mesh.indices.len() + needed_indices >= MAX_BATCH_INDICES
        {
            self.flush();
        }
    }

    #[inline]
    fn flush(&mut self) {
        if !self.mesh.indices.is_empty() {
            draw_mesh(&self.mesh);
            self.mesh.vertices.clear();
            self.mesh.indices.clear();
        }
    }

    fn resolve_unit_ring(
        &mut self,
        sides: u8,
        rot: f32,
    ) -> *const [(f32, f32)] {
        let t = poly_tables();
        let eps = 1e-3_f32;
        let rot_eq = |a: f32, b: f32| (a - b).abs() < eps;
        match sides {
            3 if rot_eq(rot, -PI / 2.0) => &t.tri_up as &[(f32, f32)],
            3 if rot_eq(rot, PI / 2.0) => &t.tri_down as &[(f32, f32)],
            4 if rot_eq(rot, 0.0) => &t.diamond as &[(f32, f32)],
            4 if rot_eq(rot, PI / 4.0) => &t.square45 as &[(f32, f32)],
            5 if rot_eq(rot, -PI / 2.0) => &t.pentagon_up as &[(f32, f32)],
            6 if rot_eq(rot, 0.0) => &t.hex_flat as &[(f32, f32)],
            6 if rot_eq(rot, PI / 6.0) => &t.hex_pointy as &[(f32, f32)],
            8 if rot_eq(rot, 0.0) => &t.circle8 as &[(f32, f32)],
            8 if rot_eq(rot, PI / 8.0) => &t.octagon as &[(f32, f32)],
            10 if rot_eq(rot, 0.0) => &t.circle10 as &[(f32, f32)],
            16 if rot_eq(rot, 0.0) => &t.circle16 as &[(f32, f32)],
            _ => {
                let n = sides.max(3) as usize;
                self.scratch_ring.clear();
                for i in 0..n {
                    let a = rot + (i as f32 / n as f32) * 2.0 * PI;
                    let (sa, ca) = a.sin_cos();
                    self.scratch_ring.push((ca, sa));
                }
                self.scratch_ring.as_slice()
            }
        }
    }

    fn push_halo(&mut self, cell: &Cell, profile: &CellVisualProfile, lod: RenderLod) {
        if lod == RenderLod::Far && cell.owner.is_none() {
            return;
        }
        let sides = cell.halo_sides.max(3);
        let rot = cell.halo_rotation;
        let outer_r = if sides == 6 { 0.585 } else { 0.56 };

        let intensity = if cell.owner.is_some() {
            0.10 + profile.ratio.powf(1.35) * 0.58 + profile.glow_boost * 0.14
        } else {
            0.06 + profile.ratio * 0.24 + profile.glow_boost * 0.08
        };

        let center_col = scale_rgb(
            profile.base_color,
            0.95 + profile.ratio * 0.25,
            intensity.clamp(0.0, 0.78),
        );
        let edge_col = with_alpha(profile.base_color, 0.0);

        let n = sides as usize;
        if lod == RenderLod::Far {
            self.ensure_capacity_or_flush(1 + n, n * 3);
            let ring_ptr = self.resolve_unit_ring(sides, rot);
            // SAFETY: ring_ptr points to either static table or self.scratch_ring, neither mutated here.
            let ring = unsafe { &*ring_ptr };
            let base = self.mesh.vertices.len() as u16;
            self.mesh.vertices.push(Vertex::new(
                cell.pos.x, cell.pos.y, 0.0, 0.0, 0.0, center_col,
            ));
            for &(ca, sa) in ring {
                self.mesh.vertices.push(Vertex::new(
                    cell.pos.x + ca * outer_r,
                    cell.pos.y + sa * outer_r,
                    0.0,
                    0.0,
                    0.0,
                    edge_col,
                ));
            }
            for i in 0..n {
                let next = (i + 1) % n;
                self.mesh
                    .indices
                    .extend_from_slice(&[base, base + 1 + i as u16, base + 1 + next as u16]);
            }
            return;
        }

        let mid_r = outer_r * 0.64;
        let mid_col = scale_rgb(
            profile.base_color,
            0.75,
            (intensity * 0.42).clamp(0.0, 0.45),
        );

        self.ensure_capacity_or_flush(1 + n * 2, n * 9);
        let ring_ptr = self.resolve_unit_ring(sides, rot);
        let ring = unsafe { &*ring_ptr };
        let base = self.mesh.vertices.len() as u16;

        self.mesh.vertices.push(Vertex::new(
            cell.pos.x, cell.pos.y, 0.0, 0.0, 0.0, center_col,
        ));
        for &(ca, sa) in ring {
            self.mesh.vertices.push(Vertex::new(
                cell.pos.x + ca * mid_r,
                cell.pos.y + sa * mid_r,
                0.0,
                0.0,
                0.0,
                mid_col,
            ));
            self.mesh.vertices.push(Vertex::new(
                cell.pos.x + ca * outer_r,
                cell.pos.y + sa * outer_r,
                0.0,
                0.0,
                0.0,
                edge_col,
            ));
        }

        for i in 0..n {
            let next = (i + 1) % n;
            let m0 = base + 1 + (i * 2) as u16;
            let o0 = base + 2 + (i * 2) as u16;
            let m1 = base + 1 + (next * 2) as u16;
            let o1 = base + 2 + (next * 2) as u16;

            self.mesh.indices.extend_from_slice(&[base, m0, m1]);
            self.mesh.indices.extend_from_slice(&[m0, o0, o1]);
            self.mesh.indices.extend_from_slice(&[m0, o1, m1]);
        }
    }

    #[inline]
    fn push_gradient_quad(
        &mut self,
        p0: Vec2f,
        p1: Vec2f,
        nx: f32,
        ny: f32,
        half_width: f32,
        c0: Color,
        c1: Color,
    ) {
        self.ensure_capacity_or_flush(4, 6);
        let base = self.mesh.vertices.len() as u16;
        self.mesh.vertices.push(Vertex::new(
            p0.x + nx * half_width,
            p0.y + ny * half_width,
            0.0,
            0.0,
            0.0,
            c0,
        ));
        self.mesh.vertices.push(Vertex::new(
            p0.x - nx * half_width,
            p0.y - ny * half_width,
            0.0,
            0.0,
            0.0,
            c0,
        ));
        self.mesh.vertices.push(Vertex::new(
            p1.x - nx * half_width,
            p1.y - ny * half_width,
            0.0,
            0.0,
            0.0,
            c1,
        ));
        self.mesh.vertices.push(Vertex::new(
            p1.x + nx * half_width,
            p1.y + ny * half_width,
            0.0,
            0.0,
            0.0,
            c1,
        ));
        self.mesh
            .indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    #[inline]
    fn push_line(&mut self, a: Vec2f, b: Vec2f, thickness: f32, color: Color) {
        let dir = b - a;
        let len = dir.length();
        if len <= 1e-5 {
            return;
        }
        let nx = -dir.y / len;
        let ny = dir.x / len;
        self.push_gradient_quad(a, b, nx, ny, thickness * 0.5, color, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_neon_bridge(
        &mut self,
        a: Vec2f,
        b: Vec2f,
        col_a: Color,
        col_b: Color,
        ratio_a: f32,
        ratio_b: f32,
        is_attack_bridge: bool,
        time: f32,
        lod: RenderLod,
    ) {
        let dir = b - a;
        let len_sq = dir.length_sq();
        let trim = 0.22_f32;
        if len_sq <= (trim * 2.0) * (trim * 2.0) + 1e-6 {
            return;
        }
        let len = len_sq.sqrt();
        let ux = dir.x / len;
        let uy = dir.y / len;
        let nx = -uy;
        let ny = ux;

        let p0 = Vec2f::new(a.x + ux * trim, a.y + uy * trim);
        let p1 = Vec2f::new(b.x - ux * trim, b.y - uy * trim);

        let alpha_a = (0.38 + ratio_a * 0.56).clamp(0.25, 0.96);
        let alpha_b = (0.38 + ratio_b * 0.56).clamp(0.25, 0.96);
        let bright_a = scale_rgb(col_a, 0.65 + ratio_a * 0.55, alpha_a);
        let bright_b = scale_rgb(col_b, 0.65 + ratio_b * 0.55, alpha_b);

        if lod == RenderLod::Close {
            // Soft outer bridge glow only when zoomed close.
            self.push_gradient_quad(
                p0,
                p1,
                nx,
                ny,
                0.078,
                with_alpha(bright_a, alpha_a * 0.26),
                with_alpha(bright_b, alpha_b * 0.26),
            );
        }
        let core_half_w = if lod == RenderLod::Far { 0.034 } else { 0.028 };
        self.push_gradient_quad(p0, p1, nx, ny, core_half_w, bright_a, bright_b);

        if is_attack_bridge {
            let pulse = 0.55 + 0.45 * (time * 6.5).sin();
            let hi = Color::new(1.0, 0.95, 0.45, pulse);
            self.push_gradient_quad(p0, p1, nx, ny, 0.036, hi, hi);
        }
    }

    fn push_port_jump_route(&mut self, a: Vec2f, b: Vec2f, time: f32) {
        let dir = b - a;
        let len = dir.length();
        if len <= 0.55 {
            return;
        }
        let ux = dir.x / len;
        let uy = dir.y / len;
        let nx = -uy;
        let ny = ux;
        let trim = 0.28;
        let start = Vec2f::new(a.x + ux * trim, a.y + uy * trim);
        let usable = len - trim * 2.0;
        let dash_len = 0.16_f32;
        let gap_len = 0.14_f32;
        let step = dash_len + gap_len;
        let scroll = (time * 0.85) % step;
        let pulse = 0.62 + 0.34 * (time * 5.2).sin();
        let col = Color::new(0.32, 0.94, 1.0, pulse);

        let mut d = -scroll;
        while d < usable {
            let d0 = d.max(0.0);
            let d1 = (d + dash_len).min(usable);
            if d1 > d0 + 0.02 {
                let p0 = Vec2f::new(start.x + ux * d0, start.y + uy * d0);
                let p1 = Vec2f::new(start.x + ux * d1, start.y + uy * d1);
                self.push_gradient_quad(p0, p1, nx, ny, 0.018, col, col);
            }
            d += step;
        }
    }

    fn push_poly_ring(
        &mut self,
        pos: Vec2f,
        sides: u8,
        rot: f32,
        radius: f32,
        thickness: f32,
        color: Color,
    ) {
        let n = sides.max(3) as usize;
        let inner_r = (radius - thickness * 0.5).max(0.0);
        let outer_r = radius + thickness * 0.5;
        self.ensure_capacity_or_flush(n * 2, n * 6);
        let ring_ptr = self.resolve_unit_ring(sides, rot);
        let ring = unsafe { &*ring_ptr };
        let base = self.mesh.vertices.len() as u16;

        for &(ca, sa) in ring {
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca * inner_r,
                pos.y + sa * inner_r,
                0.0,
                0.0,
                0.0,
                color,
            ));
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca * outer_r,
                pos.y + sa * outer_r,
                0.0,
                0.0,
                0.0,
                color,
            ));
        }

        for i in 0..n {
            let next = (i + 1) % n;
            let i0 = base + (i * 2) as u16;
            let o0 = base + (i * 2 + 1) as u16;
            let i1 = base + (next * 2) as u16;
            let o1 = base + (next * 2 + 1) as u16;
            self.mesh
                .indices
                .extend_from_slice(&[i0, o0, o1, i0, o1, i1]);
        }
    }

    fn push_disc(&mut self, pos: Vec2f, sides: u8, radius: f32, color: Color) {
        let n = sides.max(3) as usize;
        self.ensure_capacity_or_flush(n + 1, n * 3);
        let ring_ptr = self.resolve_unit_ring(sides, 0.0);
        let ring = unsafe { &*ring_ptr };
        let base = self.mesh.vertices.len() as u16;
        self.mesh
            .vertices
            .push(Vertex::new(pos.x, pos.y, 0.0, 0.0, 0.0, color));
        for &(ca, sa) in ring {
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca * radius,
                pos.y + sa * radius,
                0.0,
                0.0,
                0.0,
                color,
            ));
        }
        for i in 0..n {
            let next = (i + 1) % n;
            self.mesh
                .indices
                .extend_from_slice(&[base, base + 1 + i as u16, base + 1 + next as u16]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_beveled_cell(
        &mut self,
        pos: Vec2f,
        sides: u8,
        rot: f32,
        radius: f32,
        profile: &CellVisualProfile,
        time: f32,
        lod: RenderLod,
    ) {
        let base_color = profile.base_color;
        let ratio = profile.ratio;
        let n = sides.max(3) as usize;

        let dark_core = scale_rgb(base_color, 0.14, 0.96);
        let lit_core = lerp_color(
            scale_rgb(base_color, 0.88, 0.98),
            Color::new(1.0, 1.0, 1.0, 0.98),
            (ratio - 0.72).max(0.0) * 0.9,
        );
        let center_fill = lerp_color(dark_core, lit_core, ratio.powf(1.25));
        let rim_fill = scale_rgb(base_color, 0.26 + ratio * 0.72, 0.96);

        self.ensure_capacity_or_flush(n + 1, n * 3);
        let ring_ptr = self.resolve_unit_ring(sides, rot);
        let ring = unsafe { &*ring_ptr };
        let base = self.mesh.vertices.len() as u16;

        self.mesh
            .vertices
            .push(Vertex::new(pos.x, pos.y, 0.0, 0.0, 0.0, center_fill));
        for &(ca, sa) in ring {
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca * radius,
                pos.y + sa * radius,
                0.0,
                0.0,
                0.0,
                rim_fill,
            ));
        }
        for i in 0..n {
            let next = (i + 1) % n;
            self.mesh
                .indices
                .extend_from_slice(&[base, base + 1 + i as u16, base + 1 + next as u16]);
        }

        // Specular beveled crystal facets only at Close LOD.
        if lod == RenderLod::Close && n >= 4 {
            let facet_hi = Color::new(1.0, 1.0, 1.0, 0.07 + ratio * 0.10);
            let facet_lo = Color::new(0.0, 0.0, 0.0, 0.22 * (1.0 - ratio * 0.5));
            let top_i = n / 2;
            let next_i = (top_i + 1) % n;
            let (ca0, sa0) = ring[top_i];
            let (ca1, sa1) = ring[next_i];
            let (cb0, sb0) = ring[0];
            let (cb1, sb1) = ring[1];

            self.ensure_capacity_or_flush(6, 6);
            let fb = self.mesh.vertices.len() as u16;
            self.mesh
                .vertices
                .push(Vertex::new(pos.x, pos.y, 0.0, 0.0, 0.0, facet_hi));
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca0 * radius,
                pos.y + sa0 * radius,
                0.0,
                0.0,
                0.0,
                facet_hi,
            ));
            self.mesh.vertices.push(Vertex::new(
                pos.x + ca1 * radius,
                pos.y + sa1 * radius,
                0.0,
                0.0,
                0.0,
                facet_hi,
            ));
            self.mesh
                .vertices
                .push(Vertex::new(pos.x, pos.y, 0.0, 0.0, 0.0, facet_lo));
            self.mesh.vertices.push(Vertex::new(
                pos.x + cb0 * radius,
                pos.y + sb0 * radius,
                0.0,
                0.0,
                0.0,
                facet_lo,
            ));
            self.mesh.vertices.push(Vertex::new(
                pos.x + cb1 * radius,
                pos.y + sb1 * radius,
                0.0,
                0.0,
                0.0,
                facet_lo,
            ));
            self.mesh
                .indices
                .extend_from_slice(&[fb, fb + 1, fb + 2, fb + 3, fb + 4, fb + 5]);
        }

        if lod == RenderLod::Far {
            return;
        }

        // Crisp outer neon edge.
        let border_col = lerp_color(
            scale_rgb(base_color, 0.55 + ratio * 0.6, 0.90),
            Color::new(1.0, 1.0, 1.0, 0.92),
            ratio * 0.30,
        );
        self.push_poly_ring(pos, sides, rot, radius, 0.022, border_col);

        // Optional special accent ring.
        if let Some(accent) = profile.accent_ring {
            let pulse = 0.70 + 0.25 * (time * 3.0).sin();
            self.push_poly_ring(
                pos,
                sides,
                rot,
                radius * 0.84,
                0.015,
                color_from_rgb(accent, pulse),
            );
        }

        if lod != RenderLod::Close {
            return;
        }

        // Optional micro-badge at top of cell (batched into the same mesh).
        match profile.badge {
            CellBadge::None => {}
            CellBadge::UpArrow => {
                let y = pos.y - radius * 0.64;
                let c = Color::new(0.17, 0.90, 1.0, 0.95);
                self.push_line(
                    Vec2f::new(pos.x - 0.055, y + 0.03),
                    Vec2f::new(pos.x, y - 0.03),
                    0.02,
                    c,
                );
                self.push_line(
                    Vec2f::new(pos.x, y - 0.03),
                    Vec2f::new(pos.x + 0.055, y + 0.03),
                    0.02,
                    c,
                );
            }
            CellBadge::Shield => {
                let y = pos.y - radius * 0.64;
                let c = Color::new(1.0, 0.84, 0.31, 0.95);
                self.push_poly_ring(Vec2f::new(pos.x, y), 4, 0.0, 0.055, 0.018, c);
            }
            CellBadge::Star | CellBadge::Crown => {
                let y = pos.y - radius * 0.66;
                let c = Color::new(0.82, 0.55, 1.0, 0.95);
                self.push_disc(Vec2f::new(pos.x, y), 8, 0.036, c);
            }
            CellBadge::Anchor => {
                let y = pos.y - radius * 0.63;
                let c = Color::new(0.10, 0.92, 1.0, 0.96);
                self.push_line(
                    Vec2f::new(pos.x, y - 0.045),
                    Vec2f::new(pos.x, y + 0.045),
                    0.018,
                    c,
                );
                self.push_line(
                    Vec2f::new(pos.x - 0.042, y - 0.01),
                    Vec2f::new(pos.x + 0.042, y - 0.01),
                    0.018,
                    c,
                );
                self.push_line(
                    Vec2f::new(pos.x - 0.05, y + 0.022),
                    Vec2f::new(pos.x, y + 0.05),
                    0.018,
                    c,
                );
                self.push_line(
                    Vec2f::new(pos.x, y + 0.05),
                    Vec2f::new(pos.x + 0.05, y + 0.022),
                    0.018,
                    c,
                );
            }
            CellBadge::Gear => {
                let y = pos.y - radius * 0.62;
                let c = Color::new(1.0, 0.62, 0.22, 0.96);
                self.push_poly_ring(Vec2f::new(pos.x, y), 8, 0.0, 0.036, 0.018, c);
                self.push_line(
                    Vec2f::new(pos.x - 0.055, y),
                    Vec2f::new(pos.x + 0.055, y),
                    0.016,
                    c,
                );
                self.push_line(
                    Vec2f::new(pos.x, y - 0.055),
                    Vec2f::new(pos.x, y + 0.055),
                    0.016,
                    c,
                );
            }
        }
    }

    pub fn render_engine_board_for_perspective(
        &mut self,
        engine: &GameEngine,
        camera: &GameCamera,
        vfx: &VfxState,
        font: &Font,
        time: f32,
        perspective_player: Option<PlayerId>,
    ) {
        let visible = if !engine.settings.fog_of_war {
            None
        } else {
            let pid = perspective_player.unwrap_or_else(|| engine.current_player_id());
            engine.visible_cells_for_cached(pid)
        };
        let is_bot_turn = engine.is_current_player_bot();
        let targets_arc = if is_bot_turn {
            None
        } else {
            Some(engine.valid_attack_targets_cached())
        };
        let actionable_arc = if is_bot_turn {
            None
        } else {
            Some(engine.movable_cells_cached())
        };
        let empty_actionable = HashSet::new();
        let vis_ref = visible.as_deref();
        let selected_cell = engine
            .selected_cell
            .filter(|cid| vis_ref.is_none_or(|v| v.contains(cid)));
        let highlight_owner = if !is_bot_turn {
            Some(engine.current_player_id())
        } else {
            perspective_player.or_else(|| {
                engine
                    .players
                    .iter()
                    .find(|p| p.alive && !p.is_bot())
                    .map(|p| p.id)
            })
        };

        let params = BoardRenderParams {
            board: &engine.board,
            registry: &engine.registry,
            player_colors: &|owner| engine.player_color(owner),
            visible_cells: vis_ref,
            selected_cell,
            attack_targets: targets_arc.as_deref().unwrap_or(&[]),
            actionable_cells: actionable_arc.as_deref().unwrap_or(&empty_actionable),
            active_player: highlight_owner,
            time,
        };
        self.render_board_with_vfx(&params, camera, Some(vfx), font, true);
    }

    pub fn render_board_with_vfx(
        &mut self,
        params: &BoardRenderParams<'_>,
        camera: &GameCamera,
        vfx: Option<&VfxState>,
        font: &Font,
        draw_numbers: bool,
    ) {
        let n_cells = params.board.len();
        if n_cells == 0 {
            return;
        }
        if self.in_frustum_stamp.len() < n_cells {
            self.in_frustum_stamp.resize(n_cells, 0);
            self.target_stamp.resize(n_cells, 0);
            self.profiles.resize(n_cells, CellVisualProfile::default());
        }
        self.frame_stamp = self.frame_stamp.wrapping_add(1);
        if self.frame_stamp == 0 {
            self.in_frustum_stamp.fill(0);
            self.frame_stamp = 1;
        }
        self.target_gen = self.target_gen.wrapping_add(1);
        if self.target_gen == 0 {
            self.target_stamp.fill(0);
            self.target_gen = 1;
        }

        let target_gen = self.target_gen;
        for &tid in params.attack_targets {
            if let Some(slot) = self.target_stamp.get_mut(tid.0 as usize) {
                *slot = target_gen;
            }
        }

        let sw = screen_width();
        let sh = screen_height();
        let mobile = is_mobile();
        let eff_zoom = effective_lod_zoom(camera.zoom, hud_scale(), mobile);
        let lod = RenderLod::from_zoom(eff_zoom);
        let (aabb_min, aabb_max) = camera.visible_world_bounds_with_size(sw, sh, 1.6);

        params
            .board
            .query_aabb(aabb_min, aabb_max, &mut self.visible_ids);
        if let Some(vis) = params.visible_cells {
            self.visible_ids.retain(|cid| vis.contains(cid));
        }

        let frame_stamp = self.frame_stamp;
        for i in 0..self.visible_ids.len() {
            let cid = self.visible_ids[i];
            let idx = cid.0 as usize;
            self.in_frustum_stamp[idx] = frame_stamp;
            if let Some(cell) = params.board.get(cid) {
                self.profiles[idx] = compute_cell_profile(cell, params);
            }
        }

        set_camera(&camera.to_macroquad_camera_with_size(sw, sh));
        self.mesh.vertices.clear();
        self.mesh.indices.clear();

        // Pass 1: Outer neon halos (batched).
        for i in 0..self.visible_ids.len() {
            let cid = self.visible_ids[i];
            if let Some(cell) = params.board.get(cid) {
                let prof = self.profiles[cid.0 as usize];
                self.push_halo(cell, &prof, lod);
            }
        }
        self.flush();

        // Pass 2: Glowing gradient bridges ("мостики") connecting neighboring cells (batched).
        for i in 0..self.visible_ids.len() {
            let a_id = self.visible_ids[i];
            let Some(ca) = params.board.get(a_id) else {
                continue;
            };
            let pa = self.profiles[a_id.0 as usize];
            for &b_id in &ca.neighbors {
                let b_idx = b_id.0 as usize;
                let b_in_frustum = b_idx < self.in_frustum_stamp.len()
                    && self.in_frustum_stamp[b_idx] == frame_stamp;
                if b_in_frustum && a_id.0 >= b_id.0 {
                    continue;
                }
                let Some(cb) = params.board.get(b_id) else {
                    continue;
                };
                let pb = if b_in_frustum {
                    self.profiles[b_idx]
                } else {
                    compute_cell_profile(cb, params)
                };

                let is_attack_bridge = (params.selected_cell == Some(a_id)
                    && self.target_stamp.get(b_idx).copied() == Some(target_gen))
                    || (params.selected_cell == Some(b_id)
                        && self.target_stamp.get(a_id.0 as usize).copied() == Some(target_gen));

                self.push_neon_bridge(
                    ca.pos,
                    cb.pos,
                    pa.base_color,
                    pb.base_color,
                    pa.ratio,
                    pb.ratio,
                    is_attack_bridge,
                    params.time,
                    lod,
                );
            }
        }

        // Pass 2.5: Dashed cyan-gold port jump routes across void holes for selected Port.
        if let Some(sel_id) = params.selected_cell {
            if is_visible(sel_id, params.visible_cells) {
                if let Some(sel) = params.board.get(sel_id) {
                    for &tid in params.attack_targets {
                        if !params.board.are_neighbors(sel_id, tid)
                            && is_visible(tid, params.visible_cells)
                        {
                            if let Some(target) = params.board.get(tid) {
                                self.push_port_jump_route(sel.pos, target.pos, params.time);
                            }
                        }
                    }
                }
            }
        }
        self.flush();

        // Pass 3: Beveled faceted cell bodies, borders, special rings, badges, and selection halos (batched).
        let ring_thickness_sel = if lod == RenderLod::Far { 0.055 } else { 0.032 };
        let ring_thickness_tgt = if lod == RenderLod::Far { 0.048 } else { 0.028 };
        let ring_thickness_act = if lod == RenderLod::Far { 0.040 } else { 0.024 };

        for i in 0..self.visible_ids.len() {
            let cid = self.visible_ids[i];
            let Some(cell) = params.board.get(cid) else {
                continue;
            };
            let prof = self.profiles[cid.0 as usize];
            let (sides, rot) = resolve_shape_lod(cell, prof.shape, lod);
            let radius = 0.305 * prof.scale;

            self.push_beveled_cell(cell.pos, sides, rot, radius, &prof, params.time, lod);

            if params.selected_cell == Some(cid) {
                let pulse = 1.0 + 0.08 * (params.time * 5.0).sin();
                self.push_poly_ring(
                    cell.pos,
                    sides,
                    rot,
                    radius * 1.24 * pulse,
                    ring_thickness_sel,
                    Color::new(1.0, 1.0, 1.0, 0.92),
                );
            } else if self.target_stamp.get(cid.0 as usize).copied() == Some(target_gen) {
                let pulse = 0.65 + 0.35 * (params.time * 6.0).sin();
                self.push_poly_ring(
                    cell.pos,
                    sides,
                    rot,
                    radius * 1.20,
                    ring_thickness_tgt,
                    Color::new(1.0, 0.92, 0.35, pulse),
                );
            } else if params.actionable_cells.contains(&cid) {
                let pulse = 0.45 + 0.35 * (params.time * 4.2).sin();
                let ring_col = lerp_color(prof.base_color, WHITE, 0.32);
                self.push_poly_ring(
                    cell.pos,
                    sides,
                    rot,
                    radius * 1.18,
                    ring_thickness_act,
                    with_alpha(ring_col, pulse),
                );
            }
        }
        self.flush();

        // Pass 3.5: World-space shockwave pulses (frustum culled).
        if let Some(vfx) = vfx {
            for p in &vfx.pulses {
                if p.pos.x + p.max_radius < aabb_min.x
                    || p.pos.x - p.max_radius > aabb_max.x
                    || p.pos.y + p.max_radius < aabb_min.y
                    || p.pos.y - p.max_radius > aabb_max.y
                {
                    continue;
                }
                let progress = (p.elapsed / p.duration).clamp(0.0, 1.0);
                let r = 0.28 + (p.max_radius - 0.28) * progress;
                let alpha = (1.0 - progress).powf(1.5) * 0.85;
                draw_circle_lines(p.pos.x, p.pos.y, r, 0.03, with_alpha(p.color, alpha));
            }
        }

        // Pass 4: Crisp screen-space level numbers & floating labels.
        set_default_camera();
        let half_w = sw * 0.5;
        let half_h = sh * 0.5;

        let number_min_zoom = if mobile { 13.5 } else { 11.5 };
        let shadow_min_zoom = if mobile { 16.5 } else { 14.0 };

        if draw_numbers && eff_zoom >= number_min_zoom {
            let max_font = if mobile { 84.0 } else { 40.0 };
            let target_px = (camera.zoom * 0.34).clamp(9.0, max_font);
            let (tier_idx, base_font_size, font_scale) = select_board_font_tier(target_px, mobile);
            if !self.tier_warmed[tier_idx] {
                let _ = measure_text("0123456789", Some(font), base_font_size, 1.0);
                self.tier_warmed[tier_idx] = true;
            }
            let draw_shadow =
                eff_zoom >= shadow_min_zoom && (!mobile || self.visible_ids.len() <= 220);

            for i in 0..self.visible_ids.len() {
                let cid = self.visible_ids[i];
                let Some(cell) = params.board.get(cid) else {
                    continue;
                };
                let sp = camera.project_world_to_screen(cell.pos, half_w, half_h);
                if sp.x < -30.0 || sp.x > sw + 30.0 || sp.y < -30.0 || sp.y > sh + 30.0 {
                    continue;
                }

                let ratio = self.profiles[cid.0 as usize].ratio;
                let txt_color = if cell.owner.is_none() && cell.level == 0 {
                    Color::new(0.62, 0.66, 0.72, 0.88)
                } else if ratio > 0.7 {
                    Color::new(1.0, 1.0, 1.0, 0.98)
                } else {
                    Color::new(0.92, 0.95, 0.99, 0.94)
                };

                let lvl = cell.level as usize;
                let (label_str, base_w, base_oy) = if lvl < LEVEL_STRINGS.len() {
                    let s = LEVEL_STRINGS[lvl];
                    if self.tier_level_dims[tier_idx][lvl].0 < 0.0 {
                        let d = measure_text(s, Some(font), base_font_size, 1.0);
                        self.tier_level_dims[tier_idx][lvl] = (d.width, d.offset_y);
                    }
                    let (w, oy) = self.tier_level_dims[tier_idx][lvl];
                    (None, w, oy)
                } else {
                    let owned = cell.level.to_string();
                    let d = measure_text(&owned, Some(font), base_font_size, 1.0);
                    (Some(owned), d.width, d.offset_y)
                };
                let label: &str = match &label_str {
                    Some(owned) => owned.as_str(),
                    None => LEVEL_STRINGS[lvl],
                };

                let dims_w = base_w * font_scale;
                let dims_oy = base_oy * font_scale;
                let tx = sp.x - dims_w * 0.5;
                let ty = sp.y + dims_oy * 0.5;

                if draw_shadow {
                    draw_text_ex(
                        label,
                        tx + 1.0,
                        ty + 1.5,
                        TextParams {
                            font: Some(font),
                            font_size: base_font_size,
                            font_scale,
                            color: Color::new(0.0, 0.0, 0.0, 0.78),
                            ..Default::default()
                        },
                    );
                }
                draw_text_ex(
                    label,
                    tx,
                    ty,
                    TextParams {
                        font: Some(font),
                        font_size: base_font_size,
                        font_scale,
                        color: txt_color,
                        ..Default::default()
                    },
                );
            }
        }

        if let Some(vfx) = vfx {
            let max_float = if mobile { 56.0 } else { 28.0 };
            let target_float_px = (camera.zoom * 0.28).clamp(12.0, max_float);
            let (_, float_base, float_scale) = select_board_font_tier(target_float_px, mobile);
            for f in &vfx.floaters {
                let progress = (f.elapsed / f.duration).clamp(0.0, 1.0);
                let mut sp = camera.project_world_to_screen(f.pos, half_w, half_h);
                sp.y -= 18.0 + progress * 28.0;
                if sp.x < -80.0 || sp.x > sw + 80.0 || sp.y < -80.0 || sp.y > sh + 80.0 {
                    continue;
                }
                let alpha = 1.0 - progress.powf(1.8);
                let dims = measure_text(&f.text, Some(font), float_base, float_scale);
                draw_text_ex(
                    &f.text,
                    sp.x - dims.width * 0.5,
                    sp.y + dims.offset_y * 0.5,
                    TextParams {
                        font: Some(font),
                        font_size: float_base,
                        font_scale: float_scale,
                        color: with_alpha(f.color, alpha),
                        ..Default::default()
                    },
                );
            }
        }
    }
}

pub fn render_engine_board(
    engine: &GameEngine,
    camera: &GameCamera,
    vfx: &VfxState,
    font: &Font,
    time: f32,
) {
    render_engine_board_for_perspective(engine, camera, vfx, font, time, None);
}

pub fn render_engine_board_for_perspective(
    engine: &GameEngine,
    camera: &GameCamera,
    vfx: &VfxState,
    font: &Font,
    time: f32,
    perspective_player: Option<PlayerId>,
) {
    let mut renderer = BoardRenderer::new();
    renderer.render_engine_board_for_perspective(
        engine,
        camera,
        vfx,
        font,
        time,
        perspective_player,
    );
}

pub fn render_board_with_vfx(
    params: &BoardRenderParams<'_>,
    camera: &GameCamera,
    vfx: Option<&VfxState>,
    font: &Font,
    draw_numbers: bool,
) {
    let mut renderer = BoardRenderer::new();
    renderer.render_board_with_vfx(params, camera, vfx, font, draw_numbers);
}

#[inline]
fn is_visible(id: CellId, visible: Option<&HashSet<CellId>>) -> bool {
    visible.is_none_or(|set| set.contains(&id))
}

#[inline]
fn compute_cell_profile(cell: &Cell, params: &BoardRenderParams<'_>) -> CellVisualProfile {
    let behavior = params.registry.get(cell.kind.as_str());
    let max_lvl = behavior.max_level(cell).max(1) as f32;
    let level_ratio = (cell.level as f32 / max_lvl).clamp(0.0, 1.0);
    let style = behavior.visual_style(cell);

    let (ratio, glow_boost) = if params.active_player.is_some() && cell.owner == params.active_player
    {
        if params.actionable_cells.contains(&cell.id) {
            (0.84 + 0.16 * level_ratio, style.glow_boost.max(0.22))
        } else {
            (0.0, 0.0)
        }
    } else {
        (level_ratio, style.glow_boost)
    };

    let base_color = match cell.owner {
        Some(pid) => color_from_rgb((params.player_colors)(Some(pid)), 1.0),
        None => {
            if let Some(accent) = style.accent_ring {
                if cell.level > 0 {
                    lerp_color(NEUTRAL_BASE, color_from_rgb(accent, 1.0), 0.45)
                } else {
                    NEUTRAL_BASE
                }
            } else {
                NEUTRAL_BASE
            }
        }
    };

    CellVisualProfile {
        base_color,
        ratio,
        glow_boost,
        scale: style.scale,
        shape: style.shape,
        accent_ring: style.accent_ring,
        badge: style.badge,
    }
}

#[inline]
fn resolve_shape_lod(cell: &Cell, shape: CellShape, lod: RenderLod) -> (u8, f32) {
    match shape {
        CellShape::TopologyDefault => (cell.polygon_sides.max(3), cell.polygon_rotation),
        CellShape::Circle => {
            let sides = match lod {
                RenderLod::Close => 16,
                RenderLod::Medium => 10,
                RenderLod::Far => 8,
            };
            (sides, 0.0)
        }
        CellShape::Hexagon => (6, 0.0),
        CellShape::Pentagon => (5, -PI / 2.0),
        CellShape::Diamond => (4, 0.0),
        CellShape::Square => (4, PI / 4.0),
        CellShape::Octagon => (8, PI / 8.0),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use influence_core::{CellKindId, GridCoord, TopologyKind};

    use super::*;

    #[test]
    fn batch_limits_stay_below_macroquad_drawcall_defaults() {
        // Macroquad 0.4.16 QuadGl defaults: 10_000 vertices and 5_000 indices.
        assert!(MAX_BATCH_VERTICES < 10_000);
        assert!(MAX_BATCH_INDICES < 5_000);
    }

    #[test]
    fn active_player_cells_glow_only_when_actionable() {
        let reg = CellRegistry::with_builtin_cells();
        let p1 = Some(PlayerId(1));
        let p2 = Some(PlayerId(2));

        let mk_cell = |id: u32, q: i32, owner: Option<PlayerId>, level: u32| Cell {
            id: CellId(id),
            coord: GridCoord::new(q, 0, 0),
            pos: Vec2f::new(q as f32, 0.0),
            polygon_sides: 6,
            polygon_rotation: 0.0,
            halo_sides: 6,
            halo_rotation: 0.5,
            kind: CellKindId::new("small"),
            owner,
            level,
            neighbors: Vec::new(),
            custom_data: BTreeMap::new(),
        };

        let mut board = Board::new(
            TopologyKind::Hexagonal,
            vec![
                mk_cell(0, 0, p1, 8), // non-actionable level-8 cell (e.g. touching void / interior)
                mk_cell(1, 1, p1, 3), // actionable level-3 cell (e.g. after attacking an enemy)
                mk_cell(2, 2, p2, 2),
            ],
        );
        board.add_bridge(CellId(0), CellId(1));
        board.add_bridge(CellId(1), CellId(2));

        let mut actionable = HashSet::new();
        actionable.insert(CellId(1));

        let active_params = BoardRenderParams {
            board: &board,
            registry: &reg,
            player_colors: &|owner| match owner {
                Some(PlayerId(1)) => ColorRgb::new(30, 144, 255),
                Some(PlayerId(2)) => ColorRgb::new(255, 59, 48),
                _ => ColorRgb::NEUTRAL,
            },
            visible_cells: None,
            selected_cell: None,
            attack_targets: &[],
            actionable_cells: &actionable,
            active_player: Some(PlayerId(1)),
            time: 0.0,
        };

        let non_actionable_prof = compute_cell_profile(board.get(CellId(0)).unwrap(), &active_params);
        assert_eq!(non_actionable_prof.ratio, 0.0);
        assert_eq!(non_actionable_prof.glow_boost, 0.0);

        let actionable_prof = compute_cell_profile(board.get(CellId(1)).unwrap(), &active_params);
        assert!(actionable_prof.ratio >= 0.84);
        assert!(actionable_prof.glow_boost >= 0.22);

        let enemy_prof = compute_cell_profile(board.get(CellId(2)).unwrap(), &active_params);
        assert!((enemy_prof.ratio - 0.25).abs() < 1e-5);

        // Map Editor / observer mode (active_player == None) uses normal level / max_level.
        let editor_params = BoardRenderParams {
            active_player: None,
            ..active_params
        };
        let editor_prof = compute_cell_profile(board.get(CellId(0)).unwrap(), &editor_params);
        assert!((editor_prof.ratio - 1.0).abs() < 1e-5);
    }

    #[test]
    fn board_font_tiers_stay_bounded_and_scale_smoothly() {
        let mut desktop_bases = HashSet::new();
        for px in 9..=40 {
            let target = px as f32;
            let (idx, base, scale) = select_board_font_tier(target, false);
            assert!(idx < BOARD_FONT_TIERS_DESKTOP.len());
            assert_eq!(base, BOARD_FONT_TIERS_DESKTOP[idx]);
            desktop_bases.insert(base);
            assert!((base as f32 * scale - target).abs() < 1e-4);
            assert!((0.35..=1.25).contains(&scale), "desktop scale out of range: {scale}");
        }
        assert_eq!(desktop_bases.len(), BOARD_FONT_TIERS_DESKTOP.len());

        let mut mobile_bases = HashSet::new();
        for px in 9..=84 {
            let target = px as f32;
            let (idx, base, scale) = select_board_font_tier(target, true);
            assert!(idx < BOARD_FONT_TIERS_MOBILE.len());
            assert_eq!(base, BOARD_FONT_TIERS_MOBILE[idx]);
            mobile_bases.insert(base);
            assert!((base as f32 * scale - target).abs() < 1e-4);
            assert!((0.35..=1.25).contains(&scale), "mobile scale out of range: {scale}");
        }
        assert_eq!(mobile_bases.len(), BOARD_FONT_TIERS_MOBILE.len());
    }

    #[test]
    fn mobile_lod_scales_with_hud_scale_while_desktop_unchanged() {
        assert_eq!(effective_lod_zoom(18.0, 2.5, false), 18.0);
        assert!(RenderLod::from_zoom(effective_lod_zoom(18.0, 2.5, false)) == RenderLod::Close);

        // Mobile overview zooms on 1080p (~2.6 scale) and 1440p (~3.47 scale) must drop to Far LOD.
        let eff_1080 = effective_lod_zoom(16.9, 2.6, true);
        assert!(eff_1080 < 10.0);
        assert!(RenderLod::from_zoom(eff_1080) == RenderLod::Far);

        let eff_1440 = effective_lod_zoom(22.5, 3.47, true);
        assert!(eff_1440 < 10.0);
        assert!(RenderLod::from_zoom(eff_1440) == RenderLod::Far);

        // Close-up mobile zoom remains in Close LOD.
        let eff_close = effective_lod_zoom(60.0, 2.6, true);
        assert!(eff_close >= 18.0);
        assert!(RenderLod::from_zoom(eff_close) == RenderLod::Close);
    }
}
