use crate::cell::{Cell, CellBadge, CellBehavior, CellShape, CellVisualStyle};
use crate::types::ColorRgb;

/// Standard base cell (max level 8).
pub struct SmallCell;

impl CellBehavior for SmallCell {
    fn kind_id(&self) -> &'static str {
        "small"
    }

    fn display_name(&self) -> &'static str {
        "Обычная"
    }

    fn description(&self) -> &'static str {
        "Базовая клетка поля. Максимум 8 уровня."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        8
    }

    fn spawn_weight(&self) -> f32 {
        76.0
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level > 3 { 1 } else { 0 })
    }
}

/// Reinforced cell (max level 12) with subtle silver rim and slightly larger scale.
pub struct MediumCell;

impl CellBehavior for MediumCell {
    fn kind_id(&self) -> &'static str {
        "medium"
    }

    fn display_name(&self) -> &'static str {
        "Усиленная"
    }

    fn description(&self) -> &'static str {
        "Повышенная вместимость энергии: максимум 12 уровня."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        12
    }

    fn spawn_weight(&self) -> f32 {
        18.0
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level > 3 { 1 } else { 0 })
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::TopologyDefault,
            scale: 1.07,
            accent_ring: Some(ColorRgb::new(190, 210, 235)),
            badge: CellBadge::None,
            glow_boost: 0.1,
        }
    }
}

/// Rare mega-cell (max level 18, enabled by `"big_cells"` mod).
pub struct BigCell;

impl CellBehavior for BigCell {
    fn kind_id(&self) -> &'static str {
        "big"
    }

    fn display_name(&self) -> &'static str {
        "Мега-клетка"
    }

    fn description(&self) -> &'static str {
        "Редкий узел огромной ёмкости (до 18 уровня)."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        18
    }

    fn required_mod(&self) -> Option<&'static str> {
        Some("big_cells")
    }

    fn spawn_weight(&self) -> f32 {
        5.0
    }

    fn power_contribution(&self, cell: &Cell) -> u32 {
        if cell.level > 8 {
            2
        } else if cell.level > 3 {
            1
        } else {
            0
        }
    }

    fn power_contribution_for_level(&self, level: u32) -> Option<u32> {
        Some(if level > 8 {
            2
        } else if level > 3 {
            1
        } else {
            0
        })
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Pentagon,
            scale: 1.14,
            accent_ring: Some(ColorRgb::VIOLET_ACCENT),
            badge: CellBadge::Star,
            glow_boost: 0.25,
        }
    }
}
