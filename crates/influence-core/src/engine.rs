use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock};

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::board::Board;
use crate::bot::{BotAction, BotView};
use crate::cell::{CellContext, CellEffect, CellRegistry};
use crate::mapgen::MapGenerator;
use crate::player::{
    base_power_for_cells, calculate_power_and_cells, calculate_turn_upgrade_points,
    calculate_upgrade_points_from_power, Player,
};
use crate::save::SaveData;
use crate::types::{
    CellId, ColorRgb, GameEvent, GameSettings, GameStatus, PlayerId, TurnPhase,
};

#[derive(Default)]
struct EngineCache {
    state_revision: u64,
    visibility_revision: u64,
    visible_by_player: HashMap<PlayerId, Arc<HashSet<CellId>>>,
    actionable: Option<Arc<HashSet<CellId>>>,
    movable: Option<Arc<HashSet<CellId>>>,
    attack_targets: Option<Arc<[CellId]>>,
    player_cell_counts: Option<Arc<[(PlayerId, ColorRgb, usize)]>>,
}

impl EngineCache {
    fn sync_revision(&mut self, state_revision: u64) {
        if self.state_revision != state_revision {
            self.actionable = None;
            self.movable = None;
            self.attack_targets = None;
            self.player_cell_counts = None;
            self.state_revision = state_revision;
        }
    }
}

/// Main deterministic game engine driving the Influence turn loop.
pub struct GameEngine {
    pub settings: GameSettings,
    pub board: Board,
    pub players: Vec<Player>,
    pub current_player_idx: usize,
    pub phase: TurnPhase,
    pub turn_number: u32,
    pub selected_cell: Option<CellId>,
    pub status: GameStatus,
    pub(crate) rng: ChaCha8Rng,
    pub(crate) rng_counter: u64,
    pub registry: Arc<CellRegistry>,
    events: Vec<GameEvent>,
    state_revision: u64,
    visibility_revision: u64,
    last_upgrade_had_side_effects: bool,
    cache: RwLock<EngineCache>,
}

impl GameEngine {
    /// Generates a fresh match from `settings`.
    pub fn new(settings: GameSettings, registry: Arc<CellRegistry>) -> Self {
        let settings = settings.clamped();
        let (board, players) = MapGenerator::generate(&settings, &registry);
        let rng = ChaCha8Rng::seed_from_u64(settings.seed ^ 0xA5A5_5A5A_1234_5678);

        let mut engine = Self {
            settings,
            board,
            players,
            current_player_idx: 0,
            phase: TurnPhase::Expand,
            turn_number: 1,
            selected_cell: None,
            status: GameStatus::InProgress,
            rng,
            rng_counter: 0,
            registry,
            events: Vec::new(),
            state_revision: 1,
            visibility_revision: 1,
            last_upgrade_had_side_effects: false,
            cache: RwLock::new(EngineCache::default()),
        };
        engine.recalculate_powers_internal(true);
        engine
    }

    /// Starts a match from a custom-built board and player roster (used by the Map Editor).
    pub fn from_custom_board(
        settings: GameSettings,
        board: Board,
        mut players: Vec<Player>,
        registry: Arc<CellRegistry>,
    ) -> Self {
        let settings = settings.clamped();
        let rng = ChaCha8Rng::seed_from_u64(settings.seed ^ 0x55AA_33CC_9911_7733);
        for p in &mut players {
            if p.upgrade_points == 0 {
                p.upgrade_points = calculate_turn_upgrade_points(p.id, &board, &registry);
            }
        }

        let mut engine = Self {
            settings,
            board,
            players,
            current_player_idx: 0,
            phase: TurnPhase::Expand,
            turn_number: 1,
            selected_cell: None,
            status: GameStatus::InProgress,
            rng,
            rng_counter: 0,
            registry,
            events: Vec::new(),
            state_revision: 1,
            visibility_revision: 1,
            last_upgrade_had_side_effects: false,
            cache: RwLock::new(EngineCache::default()),
        };
        engine.recalculate_powers_internal(true);
        engine
    }

    #[inline]
    pub fn state_revision(&self) -> u64 {
        self.state_revision
    }

    #[inline]
    pub fn last_upgrade_had_side_effects(&self) -> bool {
        self.last_upgrade_had_side_effects
    }

    #[inline]
    fn bump_state_revision(&mut self) {
        self.state_revision = self.state_revision.wrapping_add(1);
    }

    #[inline]
    fn bump_all_revisions(&mut self) {
        self.state_revision = self.state_revision.wrapping_add(1);
        self.visibility_revision = self.visibility_revision.wrapping_add(1);
    }

    #[inline]
    fn player_slot(&self, id: PlayerId) -> Option<usize> {
        let guess = id.0.saturating_sub(1) as usize;
        if self.players.get(guess).is_some_and(|p| p.id == id) {
            Some(guess)
        } else {
            self.players.iter().position(|p| p.id == id)
        }
    }

    pub fn current_player(&self) -> &Player {
        &self.players[self.current_player_idx]
    }

    pub fn current_player_id(&self) -> PlayerId {
        self.players[self.current_player_idx].id
    }

    pub fn player_by_id(&self, id: PlayerId) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    pub fn player_color(&self, owner: Option<PlayerId>) -> ColorRgb {
        owner
            .and_then(|pid| self.player_by_id(pid))
            .map(|p| p.color)
            .unwrap_or(ColorRgb::NEUTRAL)
    }

    pub fn drain_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    /// Returns cached visible cells for `player_id`, or `None` when fog of war is disabled.
    pub fn visible_cells_for_cached(&self, player_id: PlayerId) -> Option<Arc<HashSet<CellId>>> {
        if !self.settings.fog_of_war {
            return None;
        }
        if let Ok(guard) = self.cache.read() {
            if guard.visibility_revision == self.visibility_revision {
                if let Some(hit) = guard.visible_by_player.get(&player_id) {
                    return Some(Arc::clone(hit));
                }
            }
        }
        let computed = Arc::new(self.board.compute_visibility(player_id, &self.registry));
        if let Ok(mut guard) = self.cache.write() {
            if guard.visibility_revision != self.visibility_revision {
                guard.visible_by_player.clear();
                guard.visibility_revision = self.visibility_revision;
            }
            guard.visible_by_player.insert(player_id, Arc::clone(&computed));
        }
        Some(computed)
    }

    /// Returns visible cells for `player_id`, or `None` when fog of war is disabled.
    pub fn visible_cells_for(&self, player_id: PlayerId) -> Option<HashSet<CellId>> {
        self.visible_cells_for_cached(player_id)
            .map(|arc| (*arc).clone())
    }

    /// Returns visible cells for the current player, or `None` when fog of war is disabled.
    pub fn visible_cells(&self) -> Option<HashSet<CellId>> {
        self.visible_cells_for(self.current_player_id())
    }

    /// Returns `true` if the currently active player is controlled by a bot.
    pub fn is_current_player_bot(&self) -> bool {
        self.current_player().is_bot()
    }

    /// Builds a Fog-of-War-sanitized [`BotView`] for `player_id`.
    pub fn bot_view_for(&self, player_id: PlayerId) -> BotView<'_> {
        BotView::from_engine(self, player_id)
    }

    /// Builds a Fog-of-War-sanitized [`BotView`] for the active player.
    pub fn bot_view_current(&self) -> BotView<'_> {
        self.bot_view_for(self.current_player_id())
    }

    /// Returns `true` if `from` can legally reach `to` via land adjacency or a port void-jump.
    pub fn can_reach_attack(&self, from: CellId, to: CellId) -> bool {
        if self.board.are_neighbors(from, to) {
            return true;
        }
        let Some(from_cell) = self.board.get(from) else {
            return false;
        };
        let port_range = self
            .registry
            .get(from_cell.kind.as_str())
            .port_range(from_cell);
        if port_range == 0 {
            return false;
        }
        self.board
            .port_reachable_cells_cached(from, port_range)
            .binary_search(&to)
            .is_ok()
    }

    /// Executes a direct attack from `from` to `to` during `TurnPhase::Expand`.
    /// Enforces Fog-of-War visibility when `fog_of_war` is enabled.
    pub fn attack_cell(&mut self, from: CellId, to: CellId) -> bool {
        if self.status != GameStatus::InProgress || self.phase != TurnPhase::Expand {
            return false;
        }
        let cur_pid = self.current_player_id();
        let Some(from_cell) = self.board.get(from) else {
            return false;
        };
        let Some(to_cell) = self.board.get(to) else {
            return false;
        };
        if from_cell.owner != Some(cur_pid)
            || to_cell.owner == Some(cur_pid)
            || !self.registry.get(from_cell.kind.as_str()).can_attack(from_cell)
            || !self.can_reach_attack(from, to)
        {
            return false;
        }
        if let Some(vis) = self.visible_cells_for_cached(cur_pid) {
            if !vis.contains(&from) || !vis.contains(&to) {
                return false;
            }
        }
        self.selected_cell = Some(from);
        self.resolve_attack(from, to);
        true
    }

    /// Upgrades `cell_id` by `steps` during `TurnPhase::Upgrade`.
    pub fn upgrade_cell(&mut self, cell_id: CellId, steps: u32) -> bool {
        if self.status != GameStatus::InProgress || self.phase != TurnPhase::Upgrade || steps == 0 {
            return false;
        }
        let Some(cell) = self.board.get(cell_id) else {
            return false;
        };
        if cell.owner != Some(self.current_player_id()) {
            return false;
        }
        self.selected_cell = Some(cell_id);
        self.upgrade_cell_by(cell_id, steps)
    }

    /// Applies an atomic [`BotAction`] from a bot AI.
    pub fn apply_bot_action(&mut self, action: BotAction) -> bool {
        match action {
            BotAction::Attack { from, to } => self.attack_cell(from, to),
            BotAction::Upgrade { cell, steps } => self.upgrade_cell(cell, steps),
            BotAction::AdvancePhase => {
                if self.status == GameStatus::InProgress {
                    self.advance_phase();
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Returns all non-owned cells attackable from `from_id` in `Expand` phase
    /// (including port void-jump targets, filtered by Fog of War).
    pub fn valid_attack_targets_from(&self, from_id: CellId) -> Vec<CellId> {
        let vis = self.visible_cells_for_cached(self.current_player_id());
        self.valid_attack_targets_from_with_vis(from_id, vis.as_deref())
    }

    fn valid_attack_targets_from_with_vis(
        &self,
        from_id: CellId,
        vis: Option<&HashSet<CellId>>,
    ) -> Vec<CellId> {
        if self.status != GameStatus::InProgress || self.phase != TurnPhase::Expand {
            return Vec::new();
        }
        let Some(from) = self.board.get(from_id) else {
            return Vec::new();
        };
        let cur_pid = self.current_player_id();
        if from.owner != Some(cur_pid) {
            return Vec::new();
        }
        let beh = self.registry.get(from.kind.as_str());
        if !beh.can_attack(from) {
            return Vec::new();
        }

        let mut targets: Vec<CellId> = from
            .neighbors
            .iter()
            .copied()
            .filter(|&nid| {
                self.board
                    .get(nid)
                    .is_some_and(|nc| nc.owner != Some(cur_pid))
                    && vis.is_none_or(|v| v.contains(&nid))
            })
            .collect();

        let port_range = beh.port_range(from);
        if port_range > 0 {
            for &pid in self.board.port_reachable_cells_cached(from_id, port_range).iter() {
                if self
                    .board
                    .get(pid)
                    .is_some_and(|nc| nc.owner != Some(cur_pid))
                    && vis.is_none_or(|v| v.contains(&pid))
                    && !targets.contains(&pid)
                {
                    targets.push(pid);
                }
            }
        }

        targets
    }

    /// Cached version of [`GameEngine::valid_attack_targets`].
    pub fn valid_attack_targets_cached(&self) -> Arc<[CellId]> {
        if let Ok(guard) = self.cache.read() {
            if guard.state_revision == self.state_revision {
                if let Some(hit) = &guard.attack_targets {
                    return Arc::clone(hit);
                }
            }
        }
        let targets: Arc<[CellId]> = match self.selected_cell {
            Some(id) => Arc::from(self.valid_attack_targets_from(id)),
            None => Arc::from([]),
        };
        if let Ok(mut guard) = self.cache.write() {
            guard.sync_revision(self.state_revision);
            guard.attack_targets = Some(Arc::clone(&targets));
        }
        targets
    }

    /// Returns all adjacent or port-reachable non-owned cells attackable from `self.selected_cell` in `Expand` phase.
    pub fn valid_attack_targets(&self) -> Vec<CellId> {
        self.valid_attack_targets_cached().to_vec()
    }

    /// Returns all cells owned by the current player that can currently make a move/attack,
    /// regardless of whether the turn is in `Expand` or `Upgrade`.
    fn compute_movable_cells(&self) -> HashSet<CellId> {
        let mut out = HashSet::new();
        if self.status != GameStatus::InProgress {
            return out;
        }
        let cur_pid = self.current_player_id();
        let vis = self.visible_cells_for_cached(cur_pid);
        let vis_ref = vis.as_deref();
        for cell in &self.board.cells {
            if cell.owner != Some(cur_pid) {
                continue;
            }
            let beh = self.registry.get(cell.kind.as_str());
            if !beh.can_attack(cell) {
                continue;
            }
            let has_neighbor_target = cell.neighbors.iter().any(|&nid| {
                self.board
                    .get(nid)
                    .is_some_and(|nc| nc.owner != Some(cur_pid))
                    && vis_ref.is_none_or(|v| v.contains(&nid))
            });
            if has_neighbor_target {
                out.insert(cell.id);
                continue;
            }
            let port_range = beh.port_range(cell);
            if port_range > 0 {
                let has_port_target = self
                    .board
                    .port_reachable_cells_cached(cell.id, port_range)
                    .iter()
                    .any(|&pid| {
                        self.board
                            .get(pid)
                            .is_some_and(|nc| nc.owner != Some(cur_pid))
                            && vis_ref.is_none_or(|v| v.contains(&pid))
                    });
                if has_port_target {
                    out.insert(cell.id);
                }
            }
        }
        out
    }

    /// Cached version of [`GameEngine::movable_cells`].
    pub fn movable_cells_cached(&self) -> Arc<HashSet<CellId>> {
        if let Ok(guard) = self.cache.read() {
            if guard.state_revision == self.state_revision {
                if let Some(hit) = &guard.movable {
                    return Arc::clone(hit);
                }
            }
        }
        let computed = Arc::new(self.compute_movable_cells());
        if let Ok(mut guard) = self.cache.write() {
            guard.sync_revision(self.state_revision);
            guard.movable = Some(Arc::clone(&computed));
        }
        computed
    }

    /// Returns all cells owned by the current player that can attack a visible enemy/neutral cell.
    pub fn movable_cells(&self) -> HashSet<CellId> {
        (*self.movable_cells_cached()).clone()
    }

    fn compute_actionable_cells(&self) -> HashSet<CellId> {
        if self.status != GameStatus::InProgress {
            return HashSet::new();
        }
        match self.phase {
            TurnPhase::Expand => self.compute_movable_cells(),
            TurnPhase::Upgrade => {
                let mut out = HashSet::new();
                let cur_pid = self.current_player_id();
                let pts = self.current_player().upgrade_points;
                for cell in &self.board.cells {
                    if cell.owner == Some(cur_pid) {
                        let beh = self.registry.get(cell.kind.as_str());
                        if beh.can_be_upgraded(cell)
                            && cell.level < beh.max_level(cell)
                            && pts >= beh.upgrade_cost(cell).max(1)
                        {
                            out.insert(cell.id);
                        }
                    }
                }
                out
            }
        }
    }

    /// Cached version of [`GameEngine::actionable_cells`].
    pub fn actionable_cells_cached(&self) -> Arc<HashSet<CellId>> {
        if let Ok(guard) = self.cache.read() {
            if guard.state_revision == self.state_revision {
                if let Some(hit) = &guard.actionable {
                    return Arc::clone(hit);
                }
            }
        }
        let computed = Arc::new(self.compute_actionable_cells());
        if let Ok(mut guard) = self.cache.write() {
            guard.sync_revision(self.state_revision);
            guard.actionable = Some(Arc::clone(&computed));
        }
        computed
    }

    /// Returns all cells owned by the current player that can take an action in the current phase.
    pub fn actionable_cells(&self) -> HashSet<CellId> {
        (*self.actionable_cells_cached()).clone()
    }

    /// Handles a tap/click on `cell_id`. Returns `true` if the board/selection state changed.
    pub fn click_cell(&mut self, cell_id: CellId) -> bool {
        if self.status != GameStatus::InProgress {
            return false;
        }
        let Some(target_owner) = self.board.get(cell_id).map(|c| c.owner) else {
            return false;
        };
        let cur_pid = self.current_player_id();

        match self.phase {
            TurnPhase::Expand => {
                // Clicking own cell selects it.
                if target_owner == Some(cur_pid) {
                    if self.selected_cell != Some(cell_id) {
                        self.selected_cell = Some(cell_id);
                        self.bump_state_revision();
                        self.events.push(GameEvent::CellSelected { cell: cell_id });
                        return true;
                    }
                    return false;
                }

                // Clicking reachable non-owned cell when an attack-capable cell is selected.
                let Some(atk_id) = self.selected_cell else {
                    return false;
                };
                let can_atk = self.board.get(atk_id).is_some_and(|atk_cell| {
                    atk_cell.owner == Some(cur_pid)
                        && self.registry.get(atk_cell.kind.as_str()).can_attack(atk_cell)
                });
                if !can_atk || !self.can_reach_attack(atk_id, cell_id) {
                    return false;
                }
                if let Some(vis) = self.visible_cells_for_cached(cur_pid) {
                    if !vis.contains(&atk_id) || !vis.contains(&cell_id) {
                        return false;
                    }
                }

                self.resolve_attack(atk_id, cell_id);
                true
            }
            TurnPhase::Upgrade => {
                if target_owner != Some(cur_pid) {
                    return false;
                }
                self.selected_cell = Some(cell_id);
                if !self.upgrade_cell_by(cell_id, 1) {
                    self.bump_state_revision();
                }
                true
            }
        }
    }

    /// Handles a long-press / Shift+click on `cell_id` to upgrade to maximum possible level.
    pub fn upgrade_cell_max(&mut self, cell_id: CellId) -> bool {
        if self.status != GameStatus::InProgress || self.phase != TurnPhase::Upgrade {
            return false;
        }
        let Some(cell) = self.board.get(cell_id) else {
            return false;
        };
        if cell.owner != Some(self.current_player_id()) {
            return false;
        }
        let max_lvl = self.registry.get(cell.kind.as_str()).max_level(cell);
        let needed = max_lvl.saturating_sub(cell.level);
        if needed == 0 {
            return false;
        }
        self.selected_cell = Some(cell_id);
        self.upgrade_cell_by(cell_id, needed)
    }

    fn upgrade_cell_by(&mut self, cell_id: CellId, max_steps: u32) -> bool {
        self.upgrade_cell_by_internal(cell_id, max_steps, true)
    }

    fn upgrade_cell_by_internal(
        &mut self,
        cell_id: CellId,
        max_steps: u32,
        recalculate_powers: bool,
    ) -> bool {
        let cur_idx = self.current_player_idx;
        let cur_pid = self.players[cur_idx].id;

        let (old_level, max_lvl, unit_cost, old_vis_r, old_port_r) = {
            let Some(cell) = self.board.get(cell_id) else {
                return false;
            };
            if cell.owner != Some(cur_pid) {
                return false;
            }
            let behavior = self.registry.get(cell.kind.as_str());
            if !behavior.can_be_upgraded(cell) {
                return false;
            }
            (
                cell.level,
                behavior.max_level(cell),
                behavior.upgrade_cost(cell).max(1),
                behavior.visibility_radius(cell),
                behavior.port_range(cell),
            )
        };

        let room = max_lvl.saturating_sub(old_level);
        let affordable = self.players[cur_idx].upgrade_points / unit_cost;
        let steps = max_steps.min(room).min(affordable);

        if steps == 0 {
            return false;
        }

        let total_cost = steps * unit_cost;
        self.players[cur_idx].upgrade_points -= total_cost;

        let new_level = old_level + steps;
        if let Some(cell_mut) = self.board.get_mut(cell_id) {
            cell_mut.level = new_level;
        }

        let p_color = self.players[cur_idx].color;
        self.events.push(GameEvent::CellUpgraded {
            cell: cell_id,
            delta: steps,
            new_level,
            source: None,
        });
        self.events.push(GameEvent::PulseEffect {
            cell: cell_id,
            color: p_color,
        });

        let (new_vis_r, new_port_r, effects) = {
            let updated_cell = self.board.get(cell_id).unwrap();
            let beh = self.registry.get(updated_cell.kind.as_str());
            let ctx = CellContext {
                board: &self.board,
                players: &self.players,
                turn_number: self.turn_number,
                registry: &self.registry,
            };
            (
                beh.visibility_radius(updated_cell),
                beh.port_range(updated_cell),
                beh.on_upgraded(updated_cell, steps, &ctx),
            )
        };
        let has_side_effects =
            !effects.is_empty() || new_vis_r != old_vis_r || new_port_r != old_port_r;
        self.last_upgrade_had_side_effects = has_side_effects;
        if !effects.is_empty() {
            self.apply_effects(effects);
        }
        if recalculate_powers {
            self.recalculate_powers_internal(false);
            if has_side_effects {
                self.bump_all_revisions();
            } else {
                self.bump_state_revision();
            }
        } else if has_side_effects {
            self.bump_all_revisions();
        }
        true
    }

    fn resolve_attack(&mut self, atk_id: CellId, def_id: CellId) {
        let (
            atk_owner,
            atk_level,
            atk_bonus,
            old_def_owner,
            def_level,
            def_bonus,
            def_max_lvl,
            def_instant_capture,
        ) = {
            let atk_cell = self.board.get(atk_id).unwrap();
            let def_cell = self.board.get(def_id).unwrap();
            let ctx = CellContext {
                board: &self.board,
                players: &self.players,
                turn_number: self.turn_number,
                registry: &self.registry,
            };
            let atk_b = self
                .registry
                .get(atk_cell.kind.as_str())
                .attack_bonus(atk_cell, &ctx);
            let def_beh = self.registry.get(def_cell.kind.as_str());
            let def_b = def_beh.defense_bonus(def_cell, &ctx);
            let def_m = def_beh.max_level(def_cell);
            let def_ic = def_beh.instant_capture(def_cell);
            (
                atk_cell.owner.unwrap(),
                atk_cell.level,
                atk_b,
                def_cell.owner,
                def_cell.level,
                def_b,
                def_m,
                def_ic,
            )
        };

        // Neutral undefended cell (level 0) or instant-capture cell (e.g. Factory): uncontested capture.
        if (def_level == 0 && old_def_owner.is_none()) || def_instant_capture {
            let transfer = atk_level.saturating_sub(1);
            let placed = transfer.min(def_max_lvl).max(1);
            let leftover = atk_level.saturating_sub(placed).max(1);

            if let Some(a) = self.board.get_mut(atk_id) {
                a.level = leftover;
            }
            if let Some(d) = self.board.get_mut(def_id) {
                d.owner = Some(atk_owner);
                d.level = placed;
            }
            self.selected_cell = Some(def_id);

            let p_color = self.player_color(Some(atk_owner));
            self.events.push(GameEvent::CellCaptured {
                from: atk_id,
                to: def_id,
                new_owner: atk_owner,
                old_owner: old_def_owner,
                new_level: placed,
            });
            self.events.push(GameEvent::PulseEffect {
                cell: def_id,
                color: p_color,
            });

            self.trigger_on_captured(def_id, old_def_owner, atk_owner);
            self.recalculate_powers_internal(old_def_owner.is_some());
            return;
        }

        // Contested combat (def_level > 0 or defended special cell).
        let eff_atk = atk_level as i32 + atk_bonus;
        let eff_def = def_level as i32 + def_bonus;

        let attacker_wins = if eff_atk > eff_def {
            true
        } else if eff_atk < eff_def {
            false
        } else {
            self.rng_counter = self.rng_counter.wrapping_add(1);
            self.rng.gen_bool(0.5)
        };

        if attacker_wins {
            let remaining = (eff_atk - eff_def).max(1) as u32;
            let new_level = remaining.min(def_max_lvl).max(1);

            if let Some(a) = self.board.get_mut(atk_id) {
                a.level = 1;
            }
            if let Some(d) = self.board.get_mut(def_id) {
                d.owner = Some(atk_owner);
                d.level = new_level;
            }
            self.selected_cell = Some(def_id);

            let p_color = self.player_color(Some(atk_owner));
            self.events.push(GameEvent::CellCaptured {
                from: atk_id,
                to: def_id,
                new_owner: atk_owner,
                old_owner: old_def_owner,
                new_level,
            });
            self.events.push(GameEvent::PulseEffect {
                cell: def_id,
                color: p_color,
            });

            self.trigger_on_captured(def_id, old_def_owner, atk_owner);
            self.recalculate_powers_internal(true);
        } else {
            let def_remaining = def_level.saturating_sub(atk_level).max(1);
            if let Some(a) = self.board.get_mut(atk_id) {
                a.level = 1;
            }
            if let Some(d) = self.board.get_mut(def_id) {
                d.level = def_remaining;
            }

            self.events.push(GameEvent::CombatDefeat {
                attacker: atk_id,
                defender: def_id,
                defender_remaining: def_remaining,
            });
            self.events.push(GameEvent::PulseEffect {
                cell: def_id,
                color: self.player_color(old_def_owner),
            });
            self.recalculate_powers_internal(false);
        }
    }

    fn trigger_on_captured(
        &mut self,
        cell_id: CellId,
        old_owner: Option<PlayerId>,
        new_owner: PlayerId,
    ) {
        let effects = {
            let cell = self.board.get(cell_id).unwrap();
            let ctx = CellContext {
                board: &self.board,
                players: &self.players,
                turn_number: self.turn_number,
                registry: &self.registry,
            };
            self.registry
                .get(cell.kind.as_str())
                .on_captured(cell, old_owner, new_owner, &ctx)
        };
        if !effects.is_empty() {
            self.apply_effects(effects);
        }
    }

    /// Advances `Expand -> Upgrade` or `Upgrade -> Next Player's Expand`.
    pub fn advance_phase(&mut self) {
        if self.status != GameStatus::InProgress {
            return;
        }
        self.selected_cell = None;

        match self.phase {
            TurnPhase::Expand => {
                self.phase = TurnPhase::Upgrade;
                self.bump_state_revision();
                let pid = self.current_player_id();
                self.events.push(GameEvent::PhaseChanged {
                    player: pid,
                    phase: TurnPhase::Upgrade,
                });
            }
            TurnPhase::Upgrade => {
                self.finish_current_turn();
            }
        }
    }

    fn finish_current_turn(&mut self) {
        self.auto_distribute_unspent_upgrade_points();
        let outgoing_pid = self.current_player_id();

        // Trigger on_turn_end hooks for outgoing player's cells without cloning full Cell structs.
        let outgoing_ids: Vec<CellId> = self
            .board
            .cells
            .iter()
            .filter(|c| c.owner == Some(outgoing_pid))
            .map(|c| c.id)
            .collect();
        let mut end_effects = Vec::new();
        {
            let ctx = CellContext {
                board: &self.board,
                players: &self.players,
                turn_number: self.turn_number,
                registry: &self.registry,
            };
            for &cid in &outgoing_ids {
                if let Some(c) = self.board.get(cid) {
                    end_effects.extend(self.registry.get(c.kind.as_str()).on_turn_end(c, &ctx));
                }
            }
        }
        if !end_effects.is_empty() {
            self.apply_effects(end_effects);
        }

        // Reset unspent upgrade points (matching original game rule).
        self.players[self.current_player_idx].upgrade_points = 0;

        self.check_eliminations_and_victory();
        if self.status != GameStatus::InProgress {
            self.bump_all_revisions();
            return;
        }

        // Advance to next alive player.
        let count = self.players.len();
        let mut next_idx = self.current_player_idx;
        let mut wrapped = false;
        for step in 1..=count {
            let cand = (self.current_player_idx + step) % count;
            if cand <= self.current_player_idx {
                wrapped = true;
            }
            if self.players[cand].alive {
                next_idx = cand;
                break;
            }
        }

        if wrapped {
            self.turn_number += 1;
        }
        self.current_player_idx = next_idx;
        self.phase = TurnPhase::Expand;

        // Calculate incoming player's power and grant upgrade points.
        let incoming_pid = self.players[next_idx].id;
        let (power, owned_cells) =
            calculate_power_and_cells(incoming_pid, &self.board, &self.registry);
        self.players[next_idx].power = power;
        self.players[next_idx].upgrade_points =
            calculate_upgrade_points_from_power(power, owned_cells);

        // Run on_turn_start hooks for all cells owned by incoming player.
        let incoming_ids: Vec<CellId> = self
            .board
            .cells
            .iter()
            .filter(|c| c.owner == Some(incoming_pid))
            .map(|c| c.id)
            .collect();
        let mut start_effects = Vec::new();
        {
            let ctx = CellContext {
                board: &self.board,
                players: &self.players,
                turn_number: self.turn_number,
                registry: &self.registry,
            };
            for &cid in &incoming_ids {
                if let Some(c) = self.board.get(cid) {
                    start_effects.extend(self.registry.get(c.kind.as_str()).on_turn_start(c, &ctx));
                }
            }
        }
        if !start_effects.is_empty() {
            self.apply_effects(start_effects);
        }
        self.recalculate_powers_internal(false);

        self.events.push(GameEvent::TurnChanged {
            player: incoming_pid,
            turn_number: self.turn_number,
            upgrade_points: self.players[next_idx].upgrade_points,
        });
    }

    fn auto_distribute_unspent_upgrade_points(&mut self) {
        if self.players[self.current_player_idx].upgrade_points == 0 {
            return;
        }

        let mut any_upgraded = false;

        for _pass in 0..8 {
            let mut points = self.players[self.current_player_idx].upgrade_points;
            if points == 0 {
                break;
            }

            let pid = self.current_player_id();
            let vis = self.visible_cells_for_cached(pid);
            let vis_ref = vis.as_deref();
            let cell_count = self.board.len();

            let mut incoming_enemy_port = vec![false; cell_count];
            let mut friendly_port_links: HashMap<CellId, Vec<CellId>> = HashMap::new();

            for c in &self.board.cells {
                if c.owner.is_some_and(|o| o != pid) {
                    if vis_ref.is_none_or(|v| v.contains(&c.id)) {
                        let port_range = self.registry.get(c.kind.as_str()).port_range(c);
                        if port_range > 0 {
                            for &target in self
                                .board
                                .port_reachable_cells_cached(c.id, port_range)
                                .iter()
                            {
                                if self.board.get(target).is_some_and(|tc| tc.owner == Some(pid))
                                {
                                    if let Some(slot) = incoming_enemy_port.get_mut(target.0 as usize)
                                    {
                                        *slot = true;
                                    }
                                }
                            }
                        }
                    }
                } else if c.owner == Some(pid) {
                    let port_range = self.registry.get(c.kind.as_str()).port_range(c);
                    if port_range > 0 {
                        for &target in self
                            .board
                            .port_reachable_cells_cached(c.id, port_range)
                            .iter()
                        {
                            if self.board.get(target).is_some_and(|tc| tc.owner == Some(pid)) {
                                friendly_port_links.entry(c.id).or_default().push(target);
                                friendly_port_links.entry(target).or_default().push(c.id);
                            }
                        }
                    }
                }
            }

            let mut adj_counts = vec![(0u32, 0u32); cell_count];
            let mut frontier_seeds = Vec::new();
            let mut enemy_seeds = Vec::new();

            for c in &self.board.cells {
                if c.owner != Some(pid) {
                    continue;
                }
                let mut enemy_adj = 0u32;
                let mut frontier_adj = 0u32;

                let port_range = self.registry.get(c.kind.as_str()).port_range(c);
                let port_targets = if port_range > 0 {
                    Some(self.board.port_reachable_cells_cached(c.id, port_range))
                } else {
                    None
                };
                let port_slice: &[CellId] = port_targets.as_deref().unwrap_or(&[]);

                for &nid in c.neighbors.iter().chain(port_slice.iter()) {
                    if vis_ref.is_some_and(|v| !v.contains(&nid)) {
                        frontier_adj += 1;
                    } else if let Some(nc) = self.board.get(nid) {
                        if nc.owner != Some(pid) {
                            frontier_adj += 1;
                            if nc.owner.is_some() {
                                enemy_adj += 1;
                            }
                        }
                    }
                }

                if incoming_enemy_port
                    .get(c.id.0 as usize)
                    .copied()
                    .unwrap_or(false)
                {
                    frontier_adj += 1;
                    enemy_adj += 1;
                }

                adj_counts[c.id.0 as usize] = (enemy_adj, frontier_adj);
                if frontier_adj > 0 {
                    frontier_seeds.push(c.id);
                }
                if enemy_adj > 0 {
                    enemy_seeds.push(c.id);
                }
            }

            let frontier_dist =
                bfs_owned_layers(&self.board, pid, &friendly_port_links, &frontier_seeds);
            let enemy_dist =
                bfs_owned_layers(&self.board, pid, &friendly_port_links, &enemy_seeds);

            let mut buckets: BTreeMap<(u8, u32, u32), Vec<AutoUpgradeCandidate>> = BTreeMap::new();
            for c in &self.board.cells {
                if c.owner != Some(pid) {
                    continue;
                }
                let beh = self.registry.get(c.kind.as_str());
                let max_level = beh.max_level(c);
                let cost = beh.upgrade_cost(c).max(1);
                if !beh.can_be_upgraded(c) || c.level >= max_level || cost > points {
                    continue;
                }

                let idx = c.id.0 as usize;
                let f_d = frontier_dist[idx];
                let e_d = enemy_dist[idx];
                let key = if !beh.instant_capture(c) {
                    (0u8, f_d, e_d)
                } else {
                    (
                        1u8,
                        u32::MAX - e_d.min(u32::MAX - 1),
                        u32::MAX - f_d.min(u32::MAX - 1),
                    )
                };
                let (enemy_adj, frontier_adj) = adj_counts[idx];
                buckets.entry(key).or_default().push(AutoUpgradeCandidate {
                    id: c.id,
                    level: c.level,
                    max_level,
                    cost,
                    enemy_adj,
                    frontier_adj,
                    added: 0,
                });
            }

            if buckets.is_empty() {
                break;
            }

            for bucket in buckets.values_mut() {
                if points == 0 {
                    break;
                }
                bucket.sort_by(|a, b| {
                    b.enemy_adj
                        .cmp(&a.enemy_adj)
                        .then_with(|| b.frontier_adj.cmp(&a.frontier_adj))
                        .then_with(|| a.id.cmp(&b.id))
                });

                loop {
                    let min_level = bucket
                        .iter()
                        .filter(|c| c.level < c.max_level && c.cost <= points)
                        .map(|c| c.level)
                        .min();
                    let Some(min_lvl) = min_level else {
                        break;
                    };
                    let mut progressed = false;
                    for cand in bucket.iter_mut() {
                        if cand.level == min_lvl && cand.level < cand.max_level && cand.cost <= points
                        {
                            cand.level += 1;
                            cand.added += 1;
                            points -= cand.cost;
                            progressed = true;
                            if points == 0 {
                                break;
                            }
                        }
                    }
                    if !progressed || points == 0 {
                        break;
                    }
                }
            }

            let plan: Vec<(CellId, u32)> = buckets
                .into_values()
                .flatten()
                .filter(|c| c.added > 0)
                .map(|c| (c.id, c.added))
                .collect();

            if plan.is_empty() {
                break;
            }

            let mut pass_upgraded = false;
            for (cid, steps) in plan {
                if self.upgrade_cell_by_internal(cid, steps, false) {
                    pass_upgraded = true;
                }
            }
            if !pass_upgraded {
                break;
            }
            any_upgraded = true;
        }

        if any_upgraded {
            self.recalculate_powers_internal(false);
        }
    }

    /// Applies declarative [`CellEffect`] mutations emitted by cell behaviors.
    pub fn apply_effects(&mut self, effects: Vec<CellEffect>) {
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            match effect {
                CellEffect::ModifyLevel {
                    target,
                    delta,
                    source,
                } => {
                    let Some((old_lvl, max_lvl)) = self.board.get(target).map(|c| {
                        (
                            c.level,
                            self.registry.get(c.kind.as_str()).max_level(c),
                        )
                    }) else {
                        continue;
                    };
                    let new_lvl = (old_lvl as i32 + delta).clamp(1, max_lvl as i32) as u32;
                    let actual_delta = new_lvl.saturating_sub(old_lvl);
                    if let Some(cell_mut) = self.board.get_mut(target) {
                        cell_mut.level = new_lvl;
                    }
                    if actual_delta > 0 {
                        self.events.push(GameEvent::CellUpgraded {
                            cell: target,
                            delta: actual_delta,
                            new_level: new_lvl,
                            source: Some(source),
                        });
                    }
                }
                CellEffect::GrantUpgradePoints { player, amount } => {
                    if let Some(p) = self.players.iter_mut().find(|p| p.id == player) {
                        let next = (p.upgrade_points as i32 + amount).max(0) as u32;
                        p.upgrade_points = next;
                    }
                }
                CellEffect::SetCustomData { target, key, value } => {
                    if let Some(c) = self.board.get_mut(target) {
                        c.custom_data.insert(key, value);
                    }
                }
                CellEffect::AddBridge { a, b } => {
                    self.board.add_bridge(a, b);
                }
                CellEffect::RemoveBridge { a, b } => {
                    self.board.remove_bridge(a, b);
                }
                CellEffect::EmitPulse { cell, color } => {
                    self.events.push(GameEvent::PulseEffect { cell, color });
                }
            }
        }
        self.bump_all_revisions();
    }

    fn recalculate_powers_internal(&mut self, check_eliminations: bool) {
        let n_players = self.players.len();
        let mut owned_counts = vec![0usize; n_players];
        let mut power_bonuses = vec![0u32; n_players];

        for cell in &self.board.cells {
            if let Some(owner) = cell.owner {
                if let Some(p_idx) = self.player_slot(owner) {
                    owned_counts[p_idx] += 1;
                    power_bonuses[p_idx] += self
                        .registry
                        .get(cell.kind.as_str())
                        .power_contribution(cell);
                }
            }
        }

        let mut alive_count = 0usize;
        let mut last_alive = None;

        for (p_idx, player) in self.players.iter_mut().enumerate() {
            if !player.alive {
                player.power = 0;
                continue;
            }
            if check_eliminations && self.status == GameStatus::InProgress && owned_counts[p_idx] == 0
            {
                player.alive = false;
                player.power = 0;
                player.upgrade_points = 0;
                self.events
                    .push(GameEvent::PlayerEliminated { player: player.id });
                continue;
            }
            let base = base_power_for_cells(owned_counts[p_idx]);
            player.power = base + power_bonuses[p_idx];
            alive_count += 1;
            last_alive = Some(player.id);
        }

        if check_eliminations && self.status == GameStatus::InProgress && alive_count == 1 {
            if let Some(winner) = last_alive {
                self.status = GameStatus::Finished { winner };
                self.events.push(GameEvent::Victory { winner });
            }
        }
        self.bump_all_revisions();
    }

    pub fn recalculate_all_powers(&mut self) {
        self.recalculate_powers_internal(false);
    }

    /// Checks ALL players (fixes the off-by-one bug in the legacy JS implementation).
    pub fn check_eliminations_and_victory(&mut self) {
        if self.status != GameStatus::InProgress {
            return;
        }
        self.recalculate_powers_internal(true);
    }

    /// Cached version of [`GameEngine::player_cell_counts`].
    pub fn player_cell_counts_cached(&self) -> Arc<[(PlayerId, ColorRgb, usize)]> {
        if let Ok(guard) = self.cache.read() {
            if guard.state_revision == self.state_revision {
                if let Some(hit) = &guard.player_cell_counts {
                    return Arc::clone(hit);
                }
            }
        }

        let mut counts = vec![0usize; self.players.len()];
        for cell in &self.board.cells {
            if let Some(owner) = cell.owner {
                if let Some(p_idx) = self.player_slot(owner) {
                    counts[p_idx] += 1;
                }
            }
        }
        let result: Vec<(PlayerId, ColorRgb, usize)> = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.alive)
            .map(|(idx, p)| (p.id, p.color, counts[idx]))
            .collect();
        let arc: Arc<[(PlayerId, ColorRgb, usize)]> = Arc::from(result);

        if let Ok(mut guard) = self.cache.write() {
            guard.sync_revision(self.state_revision);
            guard.player_cell_counts = Some(Arc::clone(&arc));
        }
        arc
    }

    /// Returns `(PlayerId, ColorRgb, owned_cell_count)` for every alive player.
    pub fn player_cell_counts(&self) -> Vec<(PlayerId, ColorRgb, usize)> {
        self.player_cell_counts_cached().to_vec()
    }

    /// Returns the first cell owned by `player_id` (used for camera centering).
    pub fn primary_cell_for(&self, player_id: PlayerId) -> Option<&crate::cell::Cell> {
        self.board.cells.iter().find(|c| c.owner == Some(player_id))
    }

    /// Exports a serializable snapshot of the current match.
    pub fn to_save_data(&self) -> SaveData {
        SaveData {
            version: SaveData::CURRENT_VERSION,
            settings: self.settings.clone(),
            board: self.board.clone(),
            players: self.players.clone(),
            current_player_idx: self.current_player_idx,
            phase: self.phase,
            turn_number: self.turn_number,
            status: self.status,
            rng_counter: self.rng_counter,
        }
    }

    /// Restores a [`GameEngine`] from [`SaveData`].
    pub fn from_save_data(
        data: SaveData,
        registry: Arc<CellRegistry>,
    ) -> Result<Self, String> {
        if data.players.is_empty() {
            return Err("Сохранение не содержит игроков".to_string());
        }
        if data.current_player_idx >= data.players.len() {
            return Err("Некорректный индекс текущего игрока".to_string());
        }
        let mut rng = ChaCha8Rng::seed_from_u64(data.settings.seed ^ 0xA5A5_5A5A_1234_5678);
        for _ in 0..data.rng_counter {
            let _: bool = rng.gen();
        }
        Ok(Self {
            settings: data.settings,
            board: data.board,
            players: data.players,
            current_player_idx: data.current_player_idx,
            phase: data.phase,
            turn_number: data.turn_number,
            selected_cell: None,
            status: data.status,
            rng,
            rng_counter: data.rng_counter,
            registry,
            events: Vec::new(),
            state_revision: 1,
            visibility_revision: 1,
            last_upgrade_had_side_effects: false,
            cache: RwLock::new(EngineCache::default()),
        })
    }
}

struct AutoUpgradeCandidate {
    id: CellId,
    level: u32,
    max_level: u32,
    cost: u32,
    enemy_adj: u32,
    frontier_adj: u32,
    added: u32,
}

fn bfs_owned_layers(
    board: &Board,
    owner: PlayerId,
    friendly_port_links: &HashMap<CellId, Vec<CellId>>,
    seeds: &[CellId],
) -> Vec<u32> {
    let mut dist = vec![u32::MAX; board.len()];
    if seeds.is_empty() || board.is_empty() {
        return dist;
    }

    let mut queue = VecDeque::with_capacity(seeds.len() * 2);
    for &seed in seeds {
        let idx = seed.0 as usize;
        if idx < dist.len()
            && dist[idx] == u32::MAX
            && board.get(seed).is_some_and(|c| c.owner == Some(owner))
        {
            dist[idx] = 0;
            queue.push_back(seed);
        }
    }

    while let Some(curr) = queue.pop_front() {
        let next_d = dist[curr.0 as usize] + 1;
        let port_slice: &[CellId] = friendly_port_links
            .get(&curr)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for &nid in board.neighbors(curr).iter().chain(port_slice.iter()) {
            let n_idx = nid.0 as usize;
            if n_idx < dist.len()
                && dist[n_idx] == u32::MAX
                && board.get(nid).is_some_and(|c| c.owner == Some(owner))
            {
                dist[n_idx] = next_d;
                queue.push_back(nid);
            }
        }
    }

    dist
}
