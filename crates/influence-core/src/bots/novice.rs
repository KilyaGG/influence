use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::bot::{BotAction, BotBehavior, BotMemory, BotView};
use crate::bots::{effective_attack, effective_defense};
use crate::types::{CellId, TurnPhase};

/// Beginner-friendly AI: plays reactively with noisy target scoring and simple upgrades.
pub struct NoviceBot;

impl BotBehavior for NoviceBot {
    fn kind_id(&self) -> &'static str {
        "novice"
    }

    fn display_name(&self) -> &'static str {
        "Новичок"
    }

    fn description(&self) -> &'static str {
        "Спокойная игра: случайные атаки и простое усиление клеток"
    }

    fn difficulty_rank(&self) -> u32 {
        1
    }

    fn choose_action(
        &self,
        view: &BotView<'_>,
        _memory: &mut BotMemory,
        rng: &mut ChaCha8Rng,
    ) -> BotAction {
        match view.phase {
            TurnPhase::Expand => choose_expand(view, rng),
            TurnPhase::Upgrade => choose_upgrade(view, rng),
        }
    }
}

fn choose_expand(view: &BotView<'_>, rng: &mut ChaCha8Rng) -> BotAction {
    let legal = view.legal_attacks();
    if legal.is_empty() {
        return BotAction::AdvancePhase;
    }

    let mut candidates: Vec<(CellId, CellId, f32)> = Vec::new();
    for (from_id, to_id) in legal {
        let (Some(from), Some(to)) = (view.get(from_id), view.get(to_id)) else {
            continue;
        };

        let is_free_capture = (to.owner.is_none() && to.level == 0) || to.instant_capture;
        let eff_atk = effective_attack(from);
        let eff_def = effective_defense(to);

        // Novice avoids blatant suicides where effective attack is strictly below defense.
        if !is_free_capture && eff_atk < eff_def {
            continue;
        }

        let mut score = if is_free_capture {
            10.0 + (from.level as f32) * 0.5
        } else if eff_atk > eff_def {
            11.0 + (eff_atk - eff_def) as f32
        } else {
            // 50/50 toss-up
            5.0
        };

        // Large random jitter so novice makes suboptimal, varied choices.
        score += rng.gen_range(0.0..18.0);
        candidates.push((from_id, to_id, score));
    }

    if candidates.is_empty() {
        return BotAction::AdvancePhase;
    }

    // Novice occasionally stops expanding early instead of milking every possible move.
    if candidates.len() <= 2 && rng.gen_bool(0.15) {
        return BotAction::AdvancePhase;
    }

    candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let pool = candidates.len().min(3);
    let idx = rng.gen_range(0..pool);
    BotAction::Attack {
        from: candidates[idx].0,
        to: candidates[idx].1,
    }
}

fn choose_upgrade(view: &BotView<'_>, rng: &mut ChaCha8Rng) -> BotAction {
    let upgradeable = view.upgradeable_cells();
    if upgradeable.is_empty() {
        return BotAction::AdvancePhase;
    }

    let frontier: Vec<CellId> = upgradeable
        .iter()
        .copied()
        .filter(|&cid| view.has_non_friendly_frontier(cid))
        .collect();

    let pool = if !frontier.is_empty() {
        frontier
    } else {
        upgradeable
    };

    // Slight preference for lower-level cells, mixed with randomness.
    let mut scored: Vec<(CellId, f32)> = pool
        .into_iter()
        .filter_map(|cid| {
            let c = view.get(cid)?;
            let bias = (c.max_level.saturating_sub(c.level)) as f32 * 0.6;
            Some((cid, bias + rng.gen_range(0.0..10.0)))
        })
        .collect();

    if scored.is_empty() {
        return BotAction::AdvancePhase;
    }

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let chosen_id = scored[0].0;
    let steps = if view.self_upgrade_points >= 10 {
        if let Some(c) = view.get(chosen_id) {
            let max_s = (view.self_upgrade_points / c.upgrade_cost.max(1))
                .min(c.max_level.saturating_sub(c.level))
                .max(1);
            if view.self_upgrade_points >= 25 {
                max_s.min(rng.gen_range(2..=4))
            } else {
                max_s.min(rng.gen_range(1..=3))
            }
        } else {
            1
        }
    } else {
        1
    };
    BotAction::Upgrade {
        cell: chosen_id,
        steps,
    }
}
