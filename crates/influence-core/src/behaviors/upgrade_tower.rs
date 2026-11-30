use crate::cell::{
    Cell, CellBadge, CellBehavior, CellContext, CellEffect, CellShape, CellVisualStyle,
};
use crate::types::ColorRgb;

/// Special tower that passively reinforces adjacent friendly cells at the start of its owner's turn.
pub struct UpgradeTowerCell;

impl CellBehavior for UpgradeTowerCell {
    fn kind_id(&self) -> &'static str {
        "upgrade_tower"
    }

    fn display_name(&self) -> &'static str {
        "Башня апгрейда"
    }

    fn description(&self) -> &'static str {
        "В начале хода усиливает соседние союзные клетки на +1 (до их максимума)."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        8
    }

    fn initial_level(&self) -> u32 {
        5
    }

    fn required_mod(&self) -> Option<&'static str> {
        Some("upgrade_towers")
    }

    fn spawn_weight(&self) -> f32 {
        2.8
    }

    fn allow_player_spawn(&self) -> bool {
        false
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level > 3 { 1 } else { 0 })
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Circle,
            scale: 0.94,
            accent_ring: Some(ColorRgb::CYAN_ACCENT),
            badge: CellBadge::UpArrow,
            glow_boost: 0.35,
        }
    }

    fn on_turn_start(&self, cell: &Cell, ctx: &CellContext<'_>) -> Vec<CellEffect> {
        let Some(owner) = cell.owner else {
            return Vec::new();
        };
        let mut effects = Vec::new();

        for &neighbor_id in ctx.board.neighbors(cell.id) {
            let Some(neighbor) = ctx.board.get(neighbor_id) else {
                continue;
            };
            if neighbor.owner == Some(owner) && neighbor.kind.as_str() != self.kind_id() {
                let max_lvl = ctx.registry.get(neighbor.kind.as_str()).max_level(neighbor);
                if neighbor.level < max_lvl {
                    effects.push(CellEffect::ModifyLevel {
                        target: neighbor.id,
                        delta: 1,
                        source: cell.id,
                    });
                    effects.push(CellEffect::EmitPulse {
                        cell: neighbor.id,
                        color: ColorRgb::CYAN_ACCENT,
                    });
                }
            }
        }

        effects
    }
}
