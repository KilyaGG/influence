use influence_core::Vec2f;
use macroquad::prelude::*;

use crate::theme::{hud_scale, is_mobile};

/// Smooth 2D world camera supporting mouse/touch pan and cursor-centered zoom.
#[derive(Clone, Debug)]
pub struct GameCamera {
    pub target: Vec2,
    pub desired_target: Vec2,
    /// Pixels per world unit.
    pub zoom: f32,
    pub desired_zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
}

impl Default for GameCamera {
    fn default() -> Self {
        Self {
            target: Vec2::ZERO,
            desired_target: Vec2::ZERO,
            zoom: 56.0,
            desired_zoom: 56.0,
            min_zoom: 4.0,
            max_zoom: if is_mobile() { 260.0 } else { 155.0 },
        }
    }
}

impl GameCamera {
    pub fn update(&mut self, dt: f32) {
        let t = (1.0 - (-14.0 * dt).exp()).clamp(0.0, 1.0);
        self.target = self.target.lerp(self.desired_target, t);
        self.zoom = self.zoom + (self.desired_zoom - self.zoom) * t;
    }

    pub fn snap(&mut self) {
        self.target = self.desired_target;
        self.zoom = self.desired_zoom;
    }

    pub fn focus_on(&mut self, world: Vec2f, zoom: Option<f32>) {
        self.desired_target = vec2(world.x, world.y);
        if let Some(z) = zoom {
            self.desired_zoom = z.clamp(self.min_zoom, self.max_zoom);
        }
    }

    pub fn fit_bounds(&mut self, min: Vec2f, max: Vec2f) {
        self.focus_bounds(min, max, self.max_zoom, false);
    }

    pub fn focus_bounds(&mut self, min: Vec2f, max: Vec2f, max_auto_zoom: f32, smooth: bool) {
        let cx = (min.x + max.x) * 0.5;
        let cy = (min.y + max.y) * 0.5;
        let span_x = (max.x - min.x + 3.4).max(4.0);
        let span_y = (max.y - min.y + 3.4).max(4.0);

        let (avail_w, avail_h) = if is_mobile() {
            let s = hud_scale();
            (
                (screen_width() - 24.0 * s).max(200.0),
                (screen_height() - 190.0 * s).max(200.0),
            )
        } else {
            (
                (screen_width() - 48.0).max(200.0),
                (screen_height() - 190.0).max(200.0),
            )
        };
        let z = (avail_w / span_x).min(avail_h / span_y);

        self.desired_target = vec2(cx, cy);
        self.desired_zoom = z.clamp(self.min_zoom, max_auto_zoom.min(self.max_zoom));
        if !smooth {
            self.snap();
        }
    }

    pub fn pan_by_screen_delta(&mut self, delta_px: Vec2) {
        let world_delta = delta_px / self.zoom.max(1.0);
        self.desired_target -= world_delta;
        self.target = self.desired_target;
    }

    pub fn zoom_at_screen_point(&mut self, factor: f32, screen_pt: Vec2) {
        let world_before = self.screen_to_world(screen_pt);
        let new_zoom = (self.desired_zoom * factor).clamp(self.min_zoom, self.max_zoom);
        self.desired_zoom = new_zoom;
        self.zoom = new_zoom;
        let world_after = self.screen_to_world(screen_pt);
        self.desired_target += world_before - world_after;
        self.target = self.desired_target;
    }

    #[inline]
    pub fn screen_to_world(&self, screen_pt: Vec2) -> Vec2 {
        self.to_macroquad_camera().screen_to_world(screen_pt)
    }

    #[inline]
    pub fn world_to_screen(&self, world_pt: Vec2f) -> Vec2 {
        self.project_world_to_screen(world_pt, screen_width() * 0.5, screen_height() * 0.5)
    }

    /// Direct linear world-to-screen projection avoiding `Camera2D` matrix allocation in hot loops.
    #[inline]
    pub fn project_world_to_screen(&self, world_pt: Vec2f, half_w: f32, half_h: f32) -> Vec2 {
        vec2(
            half_w + (world_pt.x - self.target.x) * self.zoom,
            half_h + (world_pt.y - self.target.y) * self.zoom,
        )
    }

    /// Returns the visible world-space AABB `(min, max)` padded by `pad_world` units.
    #[inline]
    pub fn visible_world_bounds_with_size(
        &self,
        width: f32,
        height: f32,
        pad_world: f32,
    ) -> (Vec2f, Vec2f) {
        let z = self.zoom.max(0.1);
        let half_w = width.max(1.0) / (2.0 * z) + pad_world;
        let half_h = height.max(1.0) / (2.0 * z) + pad_world;
        (
            Vec2f::new(self.target.x - half_w, self.target.y - half_h),
            Vec2f::new(self.target.x + half_w, self.target.y + half_h),
        )
    }

    /// Returns the visible world-space AABB `(min, max)` for the current screen padded by `pad_world`.
    #[inline]
    pub fn visible_world_bounds(&self, pad_world: f32) -> (Vec2f, Vec2f) {
        self.visible_world_bounds_with_size(screen_width(), screen_height(), pad_world)
    }

    /// Builds the Macroquad `Camera2D` with positive `zoom.y`.
    ///
    /// Macroquad's `Camera2D::matrix()` already multiplies `zoom.y` by `-1.0` when
    /// rendering directly to the screen (`render_target == None`), so positive `zoom.y`
    /// makes world `+Y` point downward on screen.
    pub fn to_macroquad_camera_with_size(&self, width: f32, height: f32) -> Camera2D {
        Camera2D {
            target: self.target,
            zoom: vec2(
                2.0 * self.zoom / width.max(1.0),
                2.0 * self.zoom / height.max(1.0),
            ),
            offset: Vec2::ZERO,
            rotation: 0.0,
            render_target: None,
            viewport: None,
        }
    }

    pub fn to_macroquad_camera(&self) -> Camera2D {
        self.to_macroquad_camera_with_size(screen_width(), screen_height())
    }

    pub fn zoom_percent(&self) -> u32 {
        ((self.zoom / 56.0) * 100.0).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macroquad::camera::Camera;

    #[test]
    fn camera_projection_matches_screen_coordinates_and_orientation() {
        let w = 1280.0_f32;
        let h = 720.0_f32;
        let cam = GameCamera {
            target: vec2(3.5, -2.0),
            desired_target: vec2(3.5, -2.0),
            zoom: 60.0,
            desired_zoom: 60.0,
            ..Default::default()
        };

        let mq = cam.to_macroquad_camera_with_size(w, h);
        let mat = mq.matrix();

        let project_to_screen = |world: Vec2| -> Vec2 {
            let clip = mat.transform_point3(vec3(world.x, world.y, 0.0));
            vec2((clip.x / 2.0 + 0.5) * w, (0.5 - clip.y / 2.0) * h)
        };
        let unproject_from_screen = |screen: Vec2| -> Vec2 {
            let ndc = vec2(screen.x / w * 2.0 - 1.0, 1.0 - screen.y / h * 2.0);
            let p = mat.inverse().transform_point3(vec3(ndc.x, ndc.y, 0.0));
            vec2(p.x, p.y)
        };

        // 1. Camera target maps to exact screen center.
        let center_clip = mat.transform_point3(vec3(cam.target.x, cam.target.y, 0.0));
        assert!(center_clip.x.abs() < 1e-5);
        assert!(center_clip.y.abs() < 1e-5);
        let center_screen = project_to_screen(cam.target);
        assert!((center_screen.x - w * 0.5).abs() < 1e-3);
        assert!((center_screen.y - h * 0.5).abs() < 1e-3);

        // 2. +1 world X moves right by +zoom px; +1 world Y moves DOWN by +zoom px.
        let right_screen = project_to_screen(cam.target + vec2(1.0, 0.0));
        assert!((right_screen.x - (w * 0.5 + cam.zoom)).abs() < 1e-3);
        assert!((right_screen.y - h * 0.5).abs() < 1e-3);

        let down_screen = project_to_screen(cam.target + vec2(0.0, 1.0));
        assert!((down_screen.x - w * 0.5).abs() < 1e-3);
        assert!((down_screen.y - (h * 0.5 + cam.zoom)).abs() < 1e-3);

        // 3. Round-trip world -> screen -> world is exact.
        let sample = vec2(-4.25, 6.75);
        let screen = project_to_screen(sample);
        let back = unproject_from_screen(screen);
        assert!((back.x - sample.x).abs() < 1e-4);
        assert!((back.y - sample.y).abs() < 1e-4);

        // 4. Direct project_world_to_screen matches Camera2D matrix projection and visible_world_bounds_with_size.
        let fast = cam.project_world_to_screen(Vec2f::new(sample.x, sample.y), w * 0.5, h * 0.5);
        assert!((fast.x - screen.x).abs() < 1e-3);
        assert!((fast.y - screen.y).abs() < 1e-3);

        let (bmin, bmax) = cam.visible_world_bounds_with_size(w, h, 0.0);
        let tl = cam.project_world_to_screen(bmin, w * 0.5, h * 0.5);
        let br = cam.project_world_to_screen(bmax, w * 0.5, h * 0.5);
        assert!(tl.x.abs() < 1e-3 && tl.y.abs() < 1e-3);
        assert!((br.x - w).abs() < 1e-3 && (br.y - h).abs() < 1e-3);
    }
}
