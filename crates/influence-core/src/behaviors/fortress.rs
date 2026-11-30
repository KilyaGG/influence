use crate::cell::{
    Cell, CellBadge, CellBehavior, CellContext, CellShape, CellVisualStyle,
};
use crate::types::ColorRgb;

/// Defensive stronghold granting +2 effective defense strength when attacked.
pub struct FortressCell;

impl CellBehavior for FortressCell {
    fn kind_id(&self) -> &'static str {
        "fortress"
    }

    fn display_name(&self) -> &'static str {
        "Крепость"
    }

    fn description(&self) -> &'static str {
        "Укреплённая точка с бонусом +2 к защите при обороне."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        10
    }

    fn initial_level(&self) -> u32 {
        2
    }

    fn required_mod(&self) -> Option<&'static str> {
        Some("fortresses")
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

    fn defense_bonus(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> i32 {
        2
    }

    fn visibility_radius(&self, _cell: &Cell) -> u32 {
        2
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Octagon,
            scale: 1.08,
            accent_ring: Some(ColorRgb::AMBER_ACCENT),
            badge: CellBadge::Shield,
            glow_boost: 0.25,
        }
    }
}
