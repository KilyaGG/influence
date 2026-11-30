use crate::cell::{
    Cell, CellBadge, CellBehavior, CellContext, CellEffect, CellShape, CellVisualStyle,
};
use crate::types::ColorRgb;

/// Economic factory cell yielding +2..+5 power/upgrade points by level tier,
/// at the cost of instant capture by any legal attacker.
pub struct FactoryCell;

impl CellBehavior for FactoryCell {
    fn kind_id(&self) -> &'static str {
        "factory"
    }

    fn display_name(&self) -> &'static str {
        "Завод"
    }

    fn description(&self) -> &'static str {
        "Доход +2/+3/+4/+5 очков (ур. <5/<10/<15/≤20). Мгновенный захват."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        20
    }

    fn initial_level(&self) -> u32 {
        0
    }

    fn required_mod(&self) -> Option<&'static str> {
        Some("factories")
    }

    fn spawn_weight(&self) -> f32 {
        3.0
    }

    fn allow_player_spawn(&self) -> bool {
        false
    }

    fn instant_capture(&self, _cell: &Cell) -> bool {
        true
    }

    fn power_contribution(&self, cell: &Cell) -> u32 {
        self.power_contribution_for_level(cell.level).unwrap_or(0)
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level == 0 {
            0
        } else if level < 5 {
            2
        } else if level < 10 {
            3
        } else if level < 15 {
            4
        } else {
            5
        })
    }

    fn on_turn_start(&self, cell: &Cell, _ctx: &CellContext<'_>) -> Vec<CellEffect> {
        if cell.owner.is_some() {
            vec![CellEffect::EmitPulse {
                cell: cell.id,
                color: ColorRgb::ORANGE_ACCENT,
            }]
        } else {
            Vec::new()
        }
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Square,
            scale: 1.04,
            accent_ring: Some(ColorRgb::ORANGE_ACCENT),
            badge: CellBadge::Gear,
            glow_boost: 0.25,
        }
    }
}
