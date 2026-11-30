use crate::cell::{Cell, CellBadge, CellBehavior, CellShape, CellVisualStyle};
use crate::types::ColorRgb;

/// Coastal port cell enabling limited-range attacks/movement through adjacent void holes.
pub struct PortCell;

impl CellBehavior for PortCell {
    fn kind_id(&self) -> &'static str {
        "port"
    }

    fn display_name(&self) -> &'static str {
        "Порт"
    }

    fn description(&self) -> &'static str {
        "Прыжок через смежную пустоту (до 4 кл.). Ставится у пустоты."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        8
    }

    fn initial_level(&self) -> u32 {
        0
    }

    fn required_mod(&self) -> Option<&'static str> {
        Some("ports")
    }

    fn spawn_weight(&self) -> f32 {
        3.5
    }

    fn allow_player_spawn(&self) -> bool {
        false
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level > 3 { 1 } else { 0 })
    }

    fn port_range(&self, _cell: &Cell) -> u32 {
        4
    }

    fn requires_void_adjacency(&self) -> bool {
        true
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Diamond,
            scale: 1.04,
            accent_ring: Some(ColorRgb::TEAL_ACCENT),
            badge: CellBadge::Anchor,
            glow_boost: 0.25,
        }
    }
}
