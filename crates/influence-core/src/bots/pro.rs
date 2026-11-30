use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::bot::{BotAction, BotBehavior, BotMemory, BotView};
use crate::bots::{
    cell_strategic_value, count_frontier_openings, effective_attack, effective_defense,
    predict_capture_level, upgrade_power_gain,
};
use crate::types::{CellId, TurnPhase};

/// Intermediate tactical AI: focuses on frontline efficiency, special cells, and 1-step follow-ups.
pub struct ProBot;

impl BotBehavior for ProBot {
    fn kind_id(&self) -> &'static str {
        "pro"
    }

    fn display_name(&self) -> &'static str {
        "Про"
    }

    fn description(&self) -> &'static str {
        "Уверенная тактика: фокус на фронте, башнях и выгодных боях"
    }

    fn difficulty_rank(&self) -> u32 {
        2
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

    let mut best: Option<(CellId, CellId, f32)> = None;

    for (from_id, to_id) in legal {
        let (Some(from), Some(to)) = (view.get(from_id), view.get(to_id)) else {
            continue;
        };

        let is_neutral_zero = to.owner.is_none() && to.level == 0;
        let is_free_capture = is_neutral_zero || to.instant_capture;
        let eff_atk = effective_attack(from);
        let eff_def = effective_defense(to);

        if !is_free_capture && eff_atk < eff_def {
            continue;
        }

        // Only risk a 50/50 tie when target is genuinely high-value and `from` isn't holding a hot front.
        if !is_free_capture && eff_atk == eff_def {
            let high_value = to.owner.is_some() && (to.level >= 3 || to.kind.as_str() != "small");
            let from_threatened = view
                .max_adjacent_enemy_attack(from_id)
                .is_some_and(|e| e > 1 + from.defense_bonus);
            if !high_value || from_threatened {
                continue;
            }
        }

        let mut score = cell_strategic_value(to, view);
        let post_lvl = predict_capture_level(from, to);

        if let Some(enemy_id) = to.owner {
            // Enemy capture: swing territory + deny enemy energy.
            score += 18.0 + to.level as f32 * 4.5 + post_lvl as f32 * 1.4;
            if let Some(info) = view.players.iter().find(|p| p.id == enemy_id) {
                if info.visible_cell_count <= 2 {
                    score += 24.0;
                }
            }
            if !is_free_capture && eff_atk == eff_def {
                score -= 10.0;
            }
        } else if is_free_capture {
            score += 9.0 + (post_lvl as f32) * 1.5;
            // Slight bonus for capturing with a higher-level cell that can keep expanding.
            if from.level >= 4 {
                score += 3.5;
            }
        } else {
            // Defended neutral (e.g., neutral Fortress or UpgradeTower).
            score += 11.0 + (post_lvl as f32) * 1.6;
            if eff_atk == eff_def {
                score -= 9.0;
            }
        }

        // 1-step chain expansion lookahead from `to` if captured cell will have >= 2 energy.
        if post_lvl >= 2 {
            let mut followup_bonus = 0.0_f32;
            for &nid in to.visible_neighbors.iter().chain(to.port_targets.iter()) {
                if nid == from_id {
                    continue;
                }
                if let Some(nc) = view.get(nid) {
                    if (nc.owner.is_none() && nc.level == 0) || nc.instant_capture {
                        followup_bonus = followup_bonus.max(7.5);
                    } else if nc.owner != Some(view.self_id)
                        && (post_lvl as i32 + to.attack_bonus) > effective_defense(nc)
                    {
                        followup_bonus = followup_bonus.max(12.0 + nc.level as f32 * 1.5);
                    }
                }
            }
            score += followup_bonus;
        }

        // Fog of War exploration reward.
        if view.fog_of_war && to.hidden_neighbor_count > 0 {
            score += to.hidden_neighbor_count as f32 * 2.8;
        }

        // Border safety penalty: don't empty `from` into a weak neutral if an enemy can walk right in.
        if let Some(max_enemy_atk) = view.max_adjacent_enemy_attack(from_id) {
            let is_attacking_threat =
                to.owner.is_some() && effective_attack(to) >= max_enemy_atk;
            if !is_attacking_threat {
                let leftover = if is_free_capture {
                    from.level.saturating_sub(post_lvl).max(1)
                } else {
                    1
                };
                if !from.instant_capture && (leftover as i32 + from.defense_bonus) <= max_enemy_atk {
                    score -= 15.0 + (max_enemy_atk as f32) * 1.2;
                }
            }
        }

        // Avoid stepping directly adjacent to an overwhelming enemy with tiny energy unless attacking.
        if to.owner.is_none() && !to.instant_capture {
            if let Some(max_enemy_atk) = view.max_adjacent_enemy_attack(to_id) {
                if (post_lvl as i32 + to.defense_bonus) < max_enemy_atk {
                    score -= 6.5;
                }
            }
        }

        score += rng.gen_range(0.0..1.5);

        if best.is_none_or(|(_, _, bs)| score > bs) {
            best = Some((from_id, to_id, score));
        }
    }

    match best {
        Some((from, to, score)) if score > 0.0 => BotAction::Attack { from, to },
        _ => BotAction::AdvancePhase,
    }
}

fn choose_upgrade(view: &BotView<'_>, rng: &mut ChaCha8Rng) -> BotAction {
    let upgradeable = view.upgradeable_cells();
    if upgradeable.is_empty() {
        return BotAction::AdvancePhase;
    }

    let mut best: Option<(CellId, f32, u32)> = None;

    for cid in upgradeable {
        let Some(cell) = view.get(cid) else {
            continue;
        };

        let mut score = 0.0_f32;
        let max_enemy_atk = view.max_adjacent_enemy_attack(cid);
        let eff_def = effective_defense(cell);
        let eff_atk = effective_attack(cell);

        let mut adj_neutral_zero = 0usize;
        let mut best_strike_gap: Option<i32> = None;

        for &nid in cell.visible_neighbors.iter().chain(cell.port_targets.iter()) {
            let Some(nc) = view.get(nid) else {
                continue;
            };
            if nc.owner == Some(view.self_id) {
                continue;
            }
            if (nc.owner.is_none() && nc.level == 0) || nc.instant_capture {
                adj_neutral_zero += 1;
            } else {
                let gap = effective_defense(nc) - eff_atk;
                best_strike_gap = Some(best_strike_gap.map_or(gap, |g| g.min(gap)));
            }
        }

        // 1. Frontline defense against adjacent enemy.
        if let Some(enemy_atk) = max_enemy_atk {
            if cell.instant_capture {
                // Upgrading an instant-capture cell on an active front doesn't help defend it.
                score -= 14.0;
            } else if eff_def <= enemy_atk + 1 {
                score += 24.0 + (enemy_atk - eff_def).max(0) as f32 * 4.0;
                if cell.kind.as_str() == "upgrade_tower" || cell.defense_bonus > 0 {
                    score += 8.0;
                }
            } else {
                score += 9.0;
            }
        }

        // 2. Preparing a frontline strike / breakthrough.
        if let Some(gap) = best_strike_gap {
            if gap >= -1 && gap <= 3 {
                score += 15.0 - gap.abs() as f32 * 2.0;
            }
        }

        // 3. Expansion launchpad toward neutral / fog frontier.
        let frontier_openings = count_frontier_openings(cell, view);
        if adj_neutral_zero > 0 && cell.level < 6 {
            score += 12.0 + adj_neutral_zero as f32 * 2.5;
        } else if view.fog_of_war && cell.hidden_neighbor_count > 0 && cell.level < 5 {
            score += 11.0 + cell.hidden_neighbor_count as f32 * 2.0;
        } else if frontier_openings > 0 && cell.level < 5 {
            score += 7.0;
        }

        // 4. Power contribution threshold (+1 power per +1 upgrade point).
        let p_gain = upgrade_power_gain(cell, view);
        if p_gain > 0 {
            score += p_gain as f32 * 14.0;
        }

        // 5. Avoid wasting points on interior cells that cannot attack anything.
        if frontier_openings == 0 {
            if p_gain > 0 && cell.level < 4 {
                score += 2.0;
            } else {
                score -= 22.0;
            }
        }

        // Leave 1 level headroom for adjacent friendly upgrade tower if not urgent.
        let adj_own_tower = view.is_adjacent_to_own_upgrade_tower(cid);
        if adj_own_tower && cell.level + 1 == cell.max_level {
            score -= 6.0;
        }

        score += rng.gen_range(0.0..0.8);

        let steps = if view.self_upgrade_points >= 8 {
            let max_s = (view.self_upgrade_points / cell.upgrade_cost.max(1))
                .min(cell.max_level.saturating_sub(cell.level))
                .max(1);
            let headroom_cap = if adj_own_tower && max_enemy_atk.is_none() && max_s > 1 {
                cell.max_level.saturating_sub(cell.level + 1).max(1)
            } else {
                max_s
            };
            let desired = if let Some(enemy_atk) = max_enemy_atk.filter(|_| !cell.instant_capture) {
                if eff_def <= enemy_atk + 1 {
                    ((enemy_atk + 2 - eff_def).max(1) as u32).min(max_s)
                } else {
                    1
                }
            } else if let Some(gap) = best_strike_gap.filter(|&g| (0..=3).contains(&g)) {
                ((gap + 1) as u32).min(headroom_cap)
            } else if p_gain > 0 {
                1
            } else if frontier_openings == 0 {
                if cell.level < 4 {
                    (4 - cell.level).min(headroom_cap)
                } else {
                    headroom_cap
                }
            } else if cell.level < 6 {
                (6 - cell.level).min(headroom_cap).min(3)
            } else {
                headroom_cap.min(2)
            };
            desired.max(1)
        } else {
            1
        };

        if best.is_none_or(|(_, bs, _)| score > bs) {
            best = Some((cid, score, steps));
        }
    }

    match best {
        Some((cell, _, steps)) => BotAction::Upgrade { cell, steps },
        None => BotAction::AdvancePhase,
    }
}
