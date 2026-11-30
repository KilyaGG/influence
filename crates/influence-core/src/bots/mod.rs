pub mod expert;
pub mod novice;
pub mod pro;

use std::collections::BTreeMap;

use crate::bot::{BotRegistry, BotView, VisibleCell};
use crate::cell::Cell;
use crate::topology::GridCoord;

/// Registers all built-in Influence bot difficulty levels in `registry`.
pub fn register_builtins(registry: &mut BotRegistry) {
    registry.register(novice::NoviceBot);
    registry.register(pro::ProBot);
    registry.register(expert::ExpertBot);
}

#[inline]
pub(crate) fn effective_attack(cell: &VisibleCell) -> i32 {
    cell.level as i32 + cell.attack_bonus
}

#[inline]
pub(crate) fn effective_defense(cell: &VisibleCell) -> i32 {
    cell.level as i32 + cell.defense_bonus
}

#[inline]
pub(crate) fn predict_capture_level(atk: &VisibleCell, def: &VisibleCell) -> u32 {
    if (def.level == 0 && def.owner.is_none()) || def.instant_capture {
        let transfer = atk.level.saturating_sub(1);
        transfer.min(def.max_level).max(1)
    } else {
        let rem = (effective_attack(atk) - effective_defense(def)).max(1) as u32;
        rem.min(def.max_level).max(1)
    }
}

/// Evaluates intrinsic strategic value of capturing/holding `cell` within `view`.
pub(crate) fn cell_strategic_value(cell: &VisibleCell, view: &BotView<'_>) -> f32 {
    let mut val = 10.0;
    if cell.kind.as_str() == "upgrade_tower" {
        val += 24.0;
    }
    if cell.kind.as_str() == "factory" {
        val += 18.0;
    }
    if cell.kind.as_str() == "port" && !cell.port_targets.is_empty() {
        val += 16.0;
    }
    if cell.defense_bonus > 0 {
        val += cell.defense_bonus as f32 * 5.5;
    }
    if cell.attack_bonus > 0 {
        val += cell.attack_bonus as f32 * 5.0;
    }
    if cell.max_level > 8 {
        val += ((cell.max_level - 8) as f32) * 1.4;
    }
    if view.fog_of_war && cell.visibility_radius > 1 {
        val += (cell.visibility_radius - 1) as f32 * 6.0;
    }
    val
}

/// Returns how much `power_contribution` increases if `cell` is upgraded by `+1` level.
pub(crate) fn upgrade_power_gain(cell: &VisibleCell, view: &BotView<'_>) -> u32 {
    if cell.level >= cell.max_level {
        return 0;
    }
    let beh = view.registry.get(cell.kind.as_str());
    let next_contrib = if let Some(fast) = beh.power_contribution_for_level(cell.level + 1) {
        fast
    } else {
        let simulated = Cell {
            id: cell.id,
            coord: GridCoord::new(0, 0, 0),
            pos: cell.pos,
            polygon_sides: 6,
            polygon_rotation: 0.0,
            halo_sides: 6,
            halo_rotation: 0.0,
            kind: cell.kind.clone(),
            owner: cell.owner,
            level: cell.level + 1,
            neighbors: Vec::new(),
            custom_data: BTreeMap::new(),
        };
        beh.power_contribution(&simulated)
    };
    next_contrib.saturating_sub(cell.power_contribution)
}

/// Counts visible non-friendly neighbors (including port jump targets and hidden fog border indicator).
pub(crate) fn count_frontier_openings(cell: &VisibleCell, view: &BotView<'_>) -> usize {
    let vis_non_own = cell
        .visible_neighbors
        .iter()
        .chain(cell.port_targets.iter())
        .filter(|&&nid| {
            view.get(nid)
                .is_some_and(|nc| nc.owner != Some(view.self_id))
        })
        .count();
    vis_non_own + cell.hidden_neighbor_count
}
