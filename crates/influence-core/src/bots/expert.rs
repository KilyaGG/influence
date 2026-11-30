use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::bot::{BotAction, BotBehavior, BotDistMap, BotMemory, BotView, VisibleCell};
use crate::bots::{
    cell_strategic_value, count_frontier_openings, effective_attack, effective_defense,
    predict_capture_level, upgrade_power_gain,
};
use crate::types::{CellId, PlayerId, TurnPhase, Vec2f};

const ROLLOUT_CANDIDATE_CAP: usize = 8;
const ROLLOUT_DEPTH: usize = 5;

/// Advanced strategic AI: uses multi-step chain rollouts, coordinated 2-cell assaults,
/// chokepoint/tower targeting, economy threshold optimization, and Fog-of-War memory.
pub struct ExpertBot;

impl BotBehavior for ExpertBot {
    fn kind_id(&self) -> &'static str {
        "expert"
    }

    fn display_name(&self) -> &'static str {
        "Эксперт"
    }

    fn description(&self) -> &'static str {
        "Жёсткая стратегия: цепочки захватов, штурмы, экономика и разведка"
    }

    fn difficulty_rank(&self) -> u32 {
        3
    }

    fn choose_action(
        &self,
        view: &BotView<'_>,
        memory: &mut BotMemory,
        rng: &mut ChaCha8Rng,
    ) -> BotAction {
        match view.phase {
            TurnPhase::Expand => choose_expand(view, memory, rng),
            TurnPhase::Upgrade => choose_upgrade(view, memory, rng),
        }
    }
}

#[derive(Clone, Copy)]
struct SimCellState {
    owner: Option<PlayerId>,
    level: u32,
}

fn sim_eff_attack(cell: &VisibleCell, state: SimCellState) -> i32 {
    state.level as i32 + cell.attack_bonus
}

fn sim_eff_defense(cell: &VisibleCell, state: SimCellState) -> i32 {
    state.level as i32 + cell.defense_bonus
}

fn sim_predict_capture(atk_meta: &VisibleCell, atk: SimCellState, def_meta: &VisibleCell, def: SimCellState) -> (u32, u32) {
    if (def.level == 0 && def.owner.is_none()) || def_meta.instant_capture {
        let transfer = atk.level.saturating_sub(1);
        let placed = transfer.min(def_meta.max_level).max(1);
        let leftover = atk.level.saturating_sub(placed).max(1);
        (leftover, placed)
    } else {
        let rem = (sim_eff_attack(atk_meta, atk) - sim_eff_defense(def_meta, def)).max(1) as u32;
        let placed = rem.min(def_meta.max_level).max(1);
        (1, placed)
    }
}

/// Checks if `target` is a visible chokepoint connecting 2+ disconnected visible non-own neighbors.
fn is_visible_chokepoint(view: &BotView<'_>, target_id: CellId) -> bool {
    let Some(target) = view.get(target_id) else {
        return false;
    };
    let non_own: Vec<CellId> = target
        .visible_neighbors
        .iter()
        .copied()
        .filter(|&nid| {
            view.get(nid)
                .is_some_and(|nc| nc.owner != Some(view.self_id))
        })
        .collect();
    if non_own.len() < 2 {
        return false;
    }
    let first = non_own[0];
    let Some(first_cell) = view.get(first) else {
        return false;
    };
    // Fast local check: if two non-own neighbors don't share any visible neighbor besides `target`,
    // capturing `target` severs or gates the corridor.
    non_own[1..].iter().any(|&other| {
        !first_cell.visible_neighbors.contains(&other)
            && !first_cell.visible_neighbors.iter().any(|&mid| {
                mid != target_id
                    && view
                        .get(mid)
                        .is_some_and(|mc| mc.visible_neighbors.contains(&other))
            })
    })
}

/// Computes distance to remembered enemy cells for Fog-of-War scouting guidance.
fn memory_threat_targets(view: &BotView<'_>, memory: &BotMemory) -> Vec<CellId> {
    if !view.fog_of_war {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut hidden_enemies: Vec<(u32, u32, Vec2f)> = Vec::new();

    for (&cid, rem) in &memory.remembered_cells {
        if let Some(vis) = view.get(cid) {
            if vis.owner.is_some_and(|o| o != view.self_id) {
                out.push(cid);
            }
        } else if rem.last_owner.is_some_and(|o| o != view.self_id) {
            hidden_enemies.push((rem.last_seen_turn, rem.last_level, rem.pos));
        }
    }

    if !hidden_enemies.is_empty() {
        let fog_frontiers: Vec<(CellId, Vec2f)> = view
            .cells
            .iter()
            .filter(|c| c.hidden_neighbor_count > 0)
            .map(|c| (c.id, c.pos))
            .collect();
        if !fog_frontiers.is_empty() {
            if hidden_enemies.len() > 16 {
                hidden_enemies.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
                hidden_enemies.truncate(16);
            }
            for &(_, _, rem_pos) in &hidden_enemies {
                let mut best_vis: Option<(CellId, f32)> = None;
                for &(fid, fpos) in &fog_frontiers {
                    let d_sq = (fpos - rem_pos).length_sq();
                    if best_vis.is_none_or(|(_, bd)| d_sq < bd) {
                        best_vis = Some((fid, d_sq));
                    }
                }
                if let Some((frontier_id, _)) = best_vis {
                    out.push(frontier_id);
                }
            }
        }
    }
    out
}

fn score_single_attack(
    view: &BotView<'_>,
    from: &VisibleCell,
    to: &VisibleCell,
    scout_dist: &BotDistMap,
) -> f32 {
    let is_neutral_zero = to.owner.is_none() && to.level == 0;
    let is_free_capture = is_neutral_zero || to.instant_capture;
    let eff_atk = effective_attack(from);
    let eff_def = effective_defense(to);
    let post_lvl = predict_capture_level(from, to);

    let mut score = cell_strategic_value(to, view);

    if let Some(enemy_id) = to.owner {
        score += 24.0 + (to.level as f32) * 5.2 + (post_lvl as f32) * 1.4;
        if let Some(info) = view.players.iter().find(|p| p.id == enemy_id) {
            if info.visible_cell_count == 1 {
                score += if !view.fog_of_war { 180.0 } else { 55.0 };
            } else if info.visible_cell_count == 2 {
                score += 24.0;
            }
        }
        if !is_free_capture && eff_atk == eff_def {
            score -= 18.0;
        }
    } else if is_free_capture {
        score += 10.0 + (post_lvl as f32) * 1.3;
    } else {
        score += 13.0 + (post_lvl as f32) * 1.4;
        if eff_atk == eff_def {
            score -= 14.0;
        }
    }

    if is_visible_chokepoint(view, to.id) {
        score += 9.0;
    }

    // Bonus for capturing/approaching enemy's upgrade tower network.
    if to.visible_neighbors.iter().any(|&nid| {
        view.get(nid).is_some_and(|nc| {
            nc.owner.is_some_and(|o| o != view.self_id) && nc.kind.as_str() == "upgrade_tower"
        })
    }) {
        score += 12.0;
    }

    if view.fog_of_war && to.hidden_neighbor_count > 0 {
        score += to.hidden_neighbor_count as f32 * 3.8;
        if to.visibility_radius > 1 {
            score += 8.0;
        }
    }

    if let Some(d) = scout_dist.get(view, to.id) {
        score += (6.0 - (d as f32).min(5.0)) * 2.2;
    }

    // Border safety penalty: avoid leaving `from` defenseless to an adjacent enemy.
    if let Some(max_enemy_atk) = view.max_adjacent_enemy_attack(from.id) {
        let direct_kill_of_threat = to.owner.is_some() && effective_attack(to) >= max_enemy_atk;
        if !direct_kill_of_threat {
            let leftover = if is_free_capture {
                from.level.saturating_sub(post_lvl).max(1)
            } else {
                1
            };
            if !from.instant_capture && (leftover as i32 + from.defense_bonus) <= max_enemy_atk {
                score -= 20.0 + (max_enemy_atk as f32) * 1.8;
                if from.kind.as_str() == "upgrade_tower" || from.defense_bonus > 0 {
                    score -= 12.0;
                }
            }
        }
    }

    score
}

/// Simulates a greedy follow-up wave up to `ROLLOUT_DEPTH` steps strictly over `&BotView`.
fn evaluate_chain_rollout(
    view: &BotView<'_>,
    first_from: CellId,
    first_to: CellId,
    scout_dist: &BotDistMap,
) -> f32 {
    let mut overlay: Vec<(CellId, SimCellState)> = Vec::with_capacity(ROLLOUT_DEPTH + 2);
    let get_state = |ov: &[(CellId, SimCellState)], id: CellId| -> Option<SimCellState> {
        if let Some((_, st)) = ov.iter().rev().find(|(cid, _)| *cid == id) {
            return Some(*st);
        }
        view.get(id).map(|c| SimCellState {
            owner: c.owner,
            level: c.level,
        })
    };
    let set_state = |ov: &mut Vec<(CellId, SimCellState)>, id: CellId, st: SimCellState| {
        if let Some((_, existing)) = ov.iter_mut().find(|(cid, _)| *cid == id) {
            *existing = st;
        } else {
            ov.push((id, st));
        }
    };

    let (Some(f_meta), Some(t_meta)) = (view.get(first_from), view.get(first_to)) else {
        return f32::NEG_INFINITY;
    };
    let f0 = SimCellState {
        owner: f_meta.owner,
        level: f_meta.level,
    };
    let t0 = SimCellState {
        owner: t_meta.owner,
        level: t_meta.level,
    };

    let mut total_score = score_single_attack(view, f_meta, t_meta, scout_dist);
    let (leftover, placed) = sim_predict_capture(f_meta, f0, t_meta, t0);
    set_state(
        &mut overlay,
        first_from,
        SimCellState {
            owner: Some(view.self_id),
            level: leftover,
        },
    );
    set_state(
        &mut overlay,
        first_to,
        SimCellState {
            owner: Some(view.self_id),
            level: placed,
        },
    );

    let mut frontier_cell = first_to;

    for step in 1..ROLLOUT_DEPTH {
        let Some(curr_meta) = view.get(frontier_cell) else {
            break;
        };
        let Some(curr_state) = get_state(&overlay, frontier_cell) else {
            break;
        };
        if curr_state.owner != Some(view.self_id) || curr_state.level <= 1 {
            break;
        }

        let decay = 0.82_f32.powi(step as i32);
        let mut best_next: Option<(CellId, f32)> = None;

        for &nid in curr_meta
            .visible_neighbors
            .iter()
            .chain(curr_meta.port_targets.iter())
        {
            let Some(n_meta) = view.get(nid) else {
                continue;
            };
            let Some(n_state) = get_state(&overlay, nid) else {
                continue;
            };
            if n_state.owner == Some(view.self_id) {
                continue;
            }
            let is_n0 = (n_state.owner.is_none() && n_state.level == 0) || n_meta.instant_capture;
            let atk = sim_eff_attack(curr_meta, curr_state);
            let def = sim_eff_defense(n_meta, n_state);
            // Rollout only assumes deterministic wins (strictly greater, or neutral 0 / instant capture).
            if !is_n0 && atk <= def {
                continue;
            }

            let mut step_val = cell_strategic_value(n_meta, view) * 0.75;
            if n_state.owner.is_some() {
                step_val += 18.0 + n_state.level as f32 * 4.2;
            } else if is_n0 {
                step_val += 9.0;
            } else {
                step_val += 11.0;
            }
            if view.fog_of_war && n_meta.hidden_neighbor_count > 0 {
                step_val += n_meta.hidden_neighbor_count as f32 * 2.5;
            }

            // Look one step further to keep the chain flowing toward targets rather than dead-ending.
            let (_, n_placed) = sim_predict_capture(curr_meta, curr_state, n_meta, n_state);
            if n_placed >= 2 {
                let has_more = n_meta
                    .visible_neighbors
                    .iter()
                    .chain(n_meta.port_targets.iter())
                    .any(|&nnid| {
                        get_state(&overlay, nnid)
                            .is_some_and(|ns| ns.owner != Some(view.self_id))
                    });
                if has_more {
                    step_val += 4.5;
                }
            }

            if best_next.is_none_or(|(_, bs)| step_val > bs) {
                best_next = Some((nid, step_val));
            }
        }

        let Some((next_id, step_val)) = best_next else {
            break;
        };
        let next_meta = view.get(next_id).unwrap();
        let next_state = get_state(&overlay, next_id).unwrap();
        let (c_left, n_placed) = sim_predict_capture(curr_meta, curr_state, next_meta, next_state);

        set_state(
            &mut overlay,
            frontier_cell,
            SimCellState {
                owner: Some(view.self_id),
                level: c_left,
            },
        );
        set_state(
            &mut overlay,
            next_id,
            SimCellState {
                owner: Some(view.self_id),
                level: n_placed,
            },
        );
        total_score += step_val * decay;
        frontier_cell = next_id;
    }

    // Penalize ending the chain exposed on a cell adjacent to a strong uncaptured enemy.
    if let (Some(end_meta), Some(end_state)) = (view.get(frontier_cell), get_state(&overlay, frontier_cell)) {
        let mut worst_threat = 0i32;
        for &nid in &end_meta.visible_neighbors {
            if let (Some(nm), Some(ns)) = (view.get(nid), get_state(&overlay, nid)) {
                if ns.owner.is_some_and(|o| o != view.self_id) && ns.level > 0 {
                    worst_threat = worst_threat.max(sim_eff_attack(nm, ns));
                }
            }
        }
        let end_def = sim_eff_defense(end_meta, end_state);
        if worst_threat > end_def {
            total_score -= (worst_threat - end_def) as f32 * 1.5;
        }
    }

    total_score
}

/// Finds coordinated 2-cell assaults where a sacrificial softening hit lets a second neighbor win cleanly.
fn find_coordinated_assault(
    view: &BotView<'_>,
    scout_dist: &BotDistMap,
) -> Option<(CellId, CellId, f32)> {
    let mut best: Option<(CellId, CellId, f32)> = None;

    for target in &view.cells {
        if target.owner == Some(view.self_id) || target.level == 0 {
            continue;
        }
        let eff_def = effective_defense(target);

        let attackers: Vec<&VisibleCell> = target
            .visible_neighbors
            .iter()
            .filter_map(|&nid| view.get(nid))
            .filter(|c| c.owner == Some(view.self_id) && c.can_attack)
            .collect();

        if attackers.len() < 2 {
            continue;
        }
        // Only coordinate if no single attacker already cleanly beats `target`.
        if attackers.iter().any(|a| effective_attack(a) > eff_def) {
            continue;
        }

        // Only worth sacrificing a cell for high-value targets or enemy finishers.
        let is_last_visible = target.owner.is_some_and(|eid| {
            view.players
                .iter()
                .find(|p| p.id == eid)
                .is_some_and(|info| info.visible_cell_count <= 2)
        });
        let high_value = target.kind.as_str() == "upgrade_tower"
            || target.kind.as_str() == "fortress"
            || target.kind.as_str() == "big"
            || target.level >= 3
            || is_last_visible;
        if !high_value {
            continue;
        }

        for &a1 in &attackers {
            let def_after = target.level.saturating_sub(a1.level).max(1) as i32 + target.defense_bonus;
            let finisher_exists = attackers
                .iter()
                .any(|&a2| a2.id != a1.id && effective_attack(a2) > def_after);
            if !finisher_exists {
                continue;
            }

            // Don't sacrifice a vital border tower/fortress if another enemy is ready to walk into it.
            let exposed_penalty = if view
                .max_adjacent_enemy_attack(a1.id)
                .is_some_and(|e| e > 1 + a1.defense_bonus && target.owner.is_none())
            {
                24.0
            } else {
                0.0
            };

            let target_gain = cell_strategic_value(target, view)
                + if target.owner.is_some() {
                    24.0 + target.level as f32 * 5.0
                } else {
                    12.0
                }
                + if is_last_visible { 40.0 } else { 0.0 }
                + scout_dist
                    .get(view, target.id)
                    .map_or(0.0, |d| (5.0 - (d as f32).min(5.0)) * 1.5);

            // Prefer sacrificing the weakest sufficient `a1` to preserve energy on `a2`.
            let sacrifice_cost = (a1.level as f32) * 3.8 + exposed_penalty;
            let net = target_gain - sacrifice_cost;

            if net > 10.0 && best.is_none_or(|(_, _, bs)| net > bs) {
                best = Some((a1.id, target.id, net));
            }
        }
    }

    best
}

fn choose_expand(view: &BotView<'_>, memory: &BotMemory, rng: &mut ChaCha8Rng) -> BotAction {
    let legal = view.legal_attacks();
    if legal.is_empty() {
        return BotAction::AdvancePhase;
    }

    let threat_seeds = memory_threat_targets(view, memory);
    let scout_dist = if threat_seeds.is_empty() {
        BotDistMap::empty()
    } else {
        view.multi_source_bfs_flat(&threat_seeds)
    };

    // Pass 1: fast heuristic scoring of all legal non-suicidal attacks.
    let mut shortlist: Vec<(CellId, CellId, f32, bool)> = Vec::new();
    for (from_id, to_id) in legal {
        let (Some(from), Some(to)) = (view.get(from_id), view.get(to_id)) else {
            continue;
        };
        let is_free_capture = (to.owner.is_none() && to.level == 0) || to.instant_capture;
        let eff_atk = effective_attack(from);
        let eff_def = effective_defense(to);

        if !is_free_capture && eff_atk < eff_def {
            continue;
        }

        // Only permit 50/50 if there is a backup friendly neighbor or it's an urgent high-value strike.
        if !is_free_capture && eff_atk == eff_def {
            let has_backup = to.visible_neighbors.iter().any(|&nid| {
                nid != from_id
                    && view
                        .get(nid)
                        .is_some_and(|nc| nc.owner == Some(view.self_id) && nc.can_attack)
            });
            let critical = to.kind.as_str() == "upgrade_tower"
                || (to.owner.is_some() && to.level >= 4);
            if !has_backup && !critical {
                continue;
            }
        }

        let base = score_single_attack(view, from, to, &scout_dist);
        let is_tie = !is_free_capture && eff_atk == eff_def;
        shortlist.push((from_id, to_id, base, is_tie));
    }

    shortlist.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    // Pass 2: multi-step rollout evaluation on top candidates.
    let mut best_move: Option<(CellId, CellId, f32)> = None;
    for &(from_id, to_id, _, is_tie) in shortlist.iter().take(ROLLOUT_CANDIDATE_CAP) {
        let mut rollout_score = evaluate_chain_rollout(view, from_id, to_id, &scout_dist);
        if is_tie {
            rollout_score -= 10.0;
        }
        rollout_score += rng.gen_range(0.0..0.35);
        if best_move.is_none_or(|(_, _, bs)| rollout_score > bs) {
            best_move = Some((from_id, to_id, rollout_score));
        }
    }

    // Pass 3: check if a coordinated 2-cell assault beats our best single/chain attack (or unlocks an impasse).
    if best_move.is_none_or(|(_, _, bs)| bs < 26.0) {
        if let Some((c_from, c_to, c_score)) = find_coordinated_assault(view, &scout_dist) {
            let beat_existing = best_move.is_none_or(|(_, _, bs)| c_score > bs && bs < 26.0);
            if beat_existing {
                return BotAction::Attack {
                    from: c_from,
                    to: c_to,
                };
            }
        }
    }

    match best_move {
        Some((from, to, score)) if score > 0.0 => BotAction::Attack { from, to },
        _ => BotAction::AdvancePhase,
    }
}

fn choose_upgrade(view: &BotView<'_>, memory: &BotMemory, rng: &mut ChaCha8Rng) -> BotAction {
    let upgradeable = view.upgradeable_cells();
    if upgradeable.is_empty() {
        return BotAction::AdvancePhase;
    }

    // Multi-source BFS distances from visible enemies and frontiers.
    let enemy_sources: Vec<CellId> = view.visible_enemy_cells().map(|c| c.id).collect();
    let enemy_dist = if !enemy_sources.is_empty() {
        view.multi_source_bfs_flat(&enemy_sources)
    } else {
        let threat_seeds = memory_threat_targets(view, memory);
        if !threat_seeds.is_empty() {
            view.multi_source_bfs_flat(&threat_seeds)
        } else {
            BotDistMap::empty()
        }
    };

    // Identify the highest-potential frontline launchpad so points concentrate instead of diluting.
    let mut best_launchpad: Option<(CellId, f32)> = None;
    let mut any_immediate_front = false;

    for &cid in &upgradeable {
        let Some(cell) = view.get(cid) else {
            continue;
        };
        let frontier_cnt = count_frontier_openings(cell, view);
        if frontier_cnt > 0 {
            any_immediate_front = true;
            let mut lp_score = frontier_cnt as f32 * 3.0 + cell.level as f32 * 1.4;
            if let Some(d) = enemy_dist.get(view, cid) {
                lp_score += (6.0 - (d as f32).min(6.0)) * 3.5;
            }
            if cell.kind.as_str() == "big" || cell.max_level > 8 {
                lp_score += 4.5;
            }
            if best_launchpad.is_none_or(|(_, bs)| lp_score > bs) {
                best_launchpad = Some((cid, lp_score));
            }
        }
    }
    let prime_launchpad = best_launchpad.map(|(id, _)| id);

    // Lazily compute frontier_dist only if no immediate frontier cell is upgradeable.
    let frontier_dist = if any_immediate_front {
        BotDistMap::empty()
    } else {
        let frontier_sources: Vec<CellId> = view
            .cells
            .iter()
            .filter(|c| c.owner != Some(view.self_id) || c.hidden_neighbor_count > 0)
            .map(|c| c.id)
            .collect();
        view.multi_source_bfs_flat(&frontier_sources)
    };

    // Check if any immediate border cell faces capture right now.
    let has_urgent_threat = upgradeable.iter().any(|&cid| {
        view.get(cid).is_some_and(|c| {
            view.max_adjacent_enemy_attack(cid)
                .is_some_and(|e| effective_defense(c) <= e + 1)
        })
    });

    let mut best_choice: Option<(CellId, f32, u32)> = None;

    for cid in upgradeable {
        let Some(cell) = view.get(cid) else {
            continue;
        };

        let mut score = 0.0_f32;
        let max_enemy_atk = view.max_adjacent_enemy_attack(cid);
        let eff_def = effective_defense(cell);
        let eff_atk = effective_attack(cell);
        let frontier_cnt = count_frontier_openings(cell, view);
        let p_gain = upgrade_power_gain(cell, view);

        // 1. Frontline defense & counter-strike readiness.
        if let Some(enemy_atk) = max_enemy_atk {
            if cell.instant_capture {
                score -= 18.0;
            } else {
                if eff_def <= enemy_atk {
                    score += 42.0 + (enemy_atk - eff_def) as f32 * 6.0;
                } else if eff_def <= enemy_atk + 2 {
                    score += 24.0;
                } else {
                    score += 10.0;
                }
                if cell.kind.as_str() == "upgrade_tower" || cell.defense_bonus > 0 {
                    score += 10.0;
                }
                if is_visible_chokepoint(view, cid) {
                    score += 8.0;
                }
            }
        }

        // 2. Preparing a decisive strike against an adjacent non-owned cell (including port targets).
        let mut best_breakthrough_bonus = 0.0_f32;
        let mut best_strike_gap: Option<i32> = None;
        for &nid in cell.visible_neighbors.iter().chain(cell.port_targets.iter()) {
            let Some(nc) = view.get(nid) else {
                continue;
            };
            if nc.owner == Some(view.self_id) {
                continue;
            }
            if (nc.owner.is_none() && nc.level == 0) || nc.instant_capture {
                best_breakthrough_bonus = best_breakthrough_bonus.max(10.0);
            } else {
                let nc_def = effective_defense(nc);
                // Especially reward crossing the threshold `eff_atk + 1 > nc_def`.
                let gap = nc_def - eff_atk;
                if gap >= 0 {
                    best_strike_gap = Some(best_strike_gap.map_or(gap, |g| g.min(gap)));
                }
                if gap == 0 || gap == -1 {
                    best_breakthrough_bonus =
                        best_breakthrough_bonus.max(22.0 + cell_strategic_value(nc, view) * 0.4);
                } else if gap > 0 && gap <= 3 {
                    best_breakthrough_bonus = best_breakthrough_bonus.max(14.0 - gap as f32 * 2.0);
                }
            }
        }
        score += best_breakthrough_bonus;

        // 3. Economy threshold (+1 power for 1 upgrade point).
        if p_gain > 0 {
            score += if has_urgent_threat {
                p_gain as f32 * 14.0
            } else {
                p_gain as f32 * 22.0
            };
        }

        // 4. Concentrate offensive energy onto the prime launchpad instead of diluting.
        if prime_launchpad == Some(cid) {
            score += 13.0;
        } else if frontier_cnt > 0 {
            score += 6.0 + (frontier_cnt as f32).min(3.0) * 1.5;
        }

        // 5. Distance gradient toward enemy / frontier for cells 1 hop behind the front.
        if frontier_cnt == 0 {
            if p_gain > 0 {
                score += 3.0;
            } else if any_immediate_front {
                score -= 35.0;
            } else {
                let d = frontier_dist.get(view, cid).unwrap_or(10);
                score -= (d as f32) * 3.0;
            }
        } else if let Some(ed) = enemy_dist.get(view, cid) {
            score += (5.0 - (ed as f32).min(5.0)) * 2.2;
        }

        // Preserve 1 level headroom next to our own UpgradeTower when not urgent.
        let adj_own_tower = view.is_adjacent_to_own_upgrade_tower(cid);
        if adj_own_tower && cell.level + 1 == cell.max_level && max_enemy_atk.is_none() {
            score -= 8.0;
        }

        score += rng.gen_range(0.0..0.25);

        let steps = if view.self_upgrade_points > 10 {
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
            } else if frontier_cnt == 0 {
                if cell.level < 4 {
                    (4 - cell.level).min(headroom_cap)
                } else {
                    headroom_cap
                }
            } else if prime_launchpad == Some(cid) || frontier_cnt > 0 {
                headroom_cap.min(4)
            } else {
                1
            };
            desired.max(1)
        } else {
            1
        };

        if best_choice.is_none_or(|(_, bs, _)| score > bs) {
            best_choice = Some((cid, score, steps));
        }
    }

    match best_choice {
        Some((cell, _, steps)) => BotAction::Upgrade { cell, steps },
        None => BotAction::AdvancePhase,
    }
}
