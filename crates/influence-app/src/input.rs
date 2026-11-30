use macroquad::prelude::*;

use crate::camera::GameCamera;
use crate::theme::{hud_scale, is_mobile};

/// High-level action emitted by unified Desktop mouse/keyboard + Mobile touch controller.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum InputAction {
    None,
    TapWorld(Vec2),
    LongPressWorld(Vec2),
    AdvancePhase,
    ToggleMenu,
    CenterCamera,
    QuickSave,
}

#[derive(Default)]
pub struct InputController {
    // Mouse state
    lmb_down_pos: Option<Vec2>,
    lmb_down_time: f64,
    lmb_long_fired: bool,
    lmb_dragged: bool,
    pan_last_mouse: Option<Vec2>,

    // Touch state
    active_touch_id: Option<u64>,
    touch_start_pos: Vec2,
    touch_last_pos: Vec2,
    touch_start_time: f64,
    touch_dragged: bool,
    touch_long_fired: bool,
    was_pinching: bool,
    prev_pinch_dist: Option<f32>,
    prev_pinch_mid: Option<Vec2>,
}

impl InputController {
    const DRAG_THRESHOLD_PX: f32 = 12.0;
    const LONG_PRESS_SECS: f64 = 0.45;

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn process(
        &mut self,
        camera: &mut GameCamera,
        dt: f32,
        ui_consumed_pointer: bool,
    ) -> InputAction {
        let mut action = InputAction::None;

        // Keyboard shortcuts
        if is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Enter) {
            action = InputAction::AdvancePhase;
        } else if is_key_pressed(KeyCode::Escape) {
            action = InputAction::ToggleMenu;
        } else if is_key_pressed(KeyCode::C) {
            action = InputAction::CenterCamera;
        } else if is_key_pressed(KeyCode::S) {
            action = InputAction::QuickSave;
        }

        let pan_speed = 460.0 * dt;
        let mut key_pan = Vec2::ZERO;
        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
            key_pan.y += pan_speed;
        }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
            // Note: S alone triggers QuickSave only on single press; ArrowDown pans cleanly.
            if is_key_down(KeyCode::Down) {
                key_pan.y -= pan_speed;
            }
        }
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
            key_pan.x += pan_speed;
        }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
            key_pan.x -= pan_speed;
        }
        if key_pan.length_squared() > 0.0 {
            camera.pan_by_screen_delta(key_pan);
        }

        let current_touches = touches();
        if !current_touches.is_empty() {
            if let Some(touch_action) =
                self.handle_touches(&current_touches, camera, ui_consumed_pointer)
            {
                return touch_action;
            }
            return action;
        }

        // Clear touch residue once all fingers lift.
        self.active_touch_id = None;
        self.was_pinching = false;
        self.prev_pinch_dist = None;
        self.prev_pinch_mid = None;

        if let Some(mouse_action) = self.handle_mouse(camera, ui_consumed_pointer) {
            return mouse_action;
        }

        action
    }

    fn handle_touches(
        &mut self,
        active: &[Touch],
        camera: &mut GameCamera,
        ui_consumed_pointer: bool,
    ) -> Option<InputAction> {
        if active.len() >= 2 {
            self.was_pinching = true;
            self.active_touch_id = None;
            let p0 = active[0].position;
            let p1 = active[1].position;
            let dist = p0.distance(p1).max(1.0);
            let mid = (p0 + p1) * 0.5;

            if let (Some(prev_d), Some(prev_m)) = (self.prev_pinch_dist, self.prev_pinch_mid) {
                camera.pan_by_screen_delta(mid - prev_m);
                let factor = (dist / prev_d).clamp(0.75, 1.35);
                camera.zoom_at_screen_point(factor, mid);
            }
            self.prev_pinch_dist = Some(dist);
            self.prev_pinch_mid = Some(mid);
            return None;
        }

        self.prev_pinch_dist = None;
        self.prev_pinch_mid = None;

        let t = &active[0];
        if self.was_pinching {
            if matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.was_pinching = false;
            }
            return None;
        }

        match t.phase {
            TouchPhase::Started => {
                if ui_consumed_pointer {
                    return None;
                }
                self.active_touch_id = Some(t.id);
                self.touch_start_pos = t.position;
                self.touch_last_pos = t.position;
                self.touch_start_time = get_time();
                self.touch_dragged = false;
                self.touch_long_fired = false;
            }
            TouchPhase::Moved | TouchPhase::Stationary => {
                if self.active_touch_id == Some(t.id) {
                    let drag_threshold = if is_mobile() {
                        (11.0 * hud_scale()).clamp(14.0, 42.0)
                    } else {
                        Self::DRAG_THRESHOLD_PX
                    };
                    if t.position.distance(self.touch_start_pos) > drag_threshold {
                        self.touch_dragged = true;
                    }
                    if self.touch_dragged {
                        camera.pan_by_screen_delta(t.position - self.touch_last_pos);
                    } else if !self.touch_long_fired
                        && get_time() - self.touch_start_time >= Self::LONG_PRESS_SECS
                    {
                        self.touch_long_fired = true;
                        return Some(InputAction::LongPressWorld(
                            camera.screen_to_world(t.position),
                        ));
                    }
                    self.touch_last_pos = t.position;
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.active_touch_id == Some(t.id) {
                    self.active_touch_id = None;
                    if !self.touch_dragged && !self.touch_long_fired && !ui_consumed_pointer {
                        return Some(InputAction::TapWorld(camera.screen_to_world(t.position)));
                    }
                }
            }
        }
        None
    }

    fn handle_mouse(
        &mut self,
        camera: &mut GameCamera,
        ui_consumed_pointer: bool,
    ) -> Option<InputAction> {
        let mpos: Vec2 = mouse_position().into();

        // Scroll-wheel zoom toward cursor.
        let (_, wheel_y) = mouse_wheel();
        if wheel_y.abs() > 0.01 && !ui_consumed_pointer {
            let factor = if wheel_y > 0.0 { 1.12 } else { 1.0 / 1.12 };
            camera.zoom_at_screen_point(factor, mpos);
        }

        // Right or Middle mouse drag to pan.
        let pan_down = is_mouse_button_down(MouseButton::Right)
            || is_mouse_button_down(MouseButton::Middle);
        if pan_down {
            if let Some(prev) = self.pan_last_mouse {
                camera.pan_by_screen_delta(mpos - prev);
            }
            self.pan_last_mouse = Some(mpos);
        } else {
            self.pan_last_mouse = None;
        }

        // Left click / drag / hold.
        if is_mouse_button_pressed(MouseButton::Left) && !ui_consumed_pointer {
            self.lmb_down_pos = Some(mpos);
            self.lmb_down_time = get_time();
            self.lmb_long_fired = false;
            self.lmb_dragged = false;
        }

        if is_mouse_button_down(MouseButton::Left) {
            if let Some(start) = self.lmb_down_pos {
                if mpos.distance(start) > Self::DRAG_THRESHOLD_PX {
                    self.lmb_dragged = true;
                }
                if self.lmb_dragged {
                    // Also allow left-drag panning if the user moves mouse far enough!
                    if let Some(prev) = self.pan_last_mouse {
                        camera.pan_by_screen_delta(mpos - prev);
                    }
                    self.pan_last_mouse = Some(mpos);
                } else if !self.lmb_long_fired
                    && get_time() - self.lmb_down_time >= Self::LONG_PRESS_SECS
                {
                    self.lmb_long_fired = true;
                    return Some(InputAction::LongPressWorld(camera.screen_to_world(mpos)));
                }
            }
        }

        if is_mouse_button_released(MouseButton::Left) {
            let was_down = self.lmb_down_pos.take();
            if was_down.is_some() && !self.lmb_dragged && !self.lmb_long_fired && !ui_consumed_pointer
            {
                let world_pt = camera.screen_to_world(mpos);
                let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                if shift {
                    return Some(InputAction::LongPressWorld(world_pt));
                }
                return Some(InputAction::TapWorld(world_pt));
            }
        }

        None
    }
}
