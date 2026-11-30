use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::cell::{CellContext, CellKindId, CellRegistry};
use crate::engine::GameEngine;
use crate::types::{CellId, GameStatus, PlayerId, TopologyKind, TurnPhase, Vec2f};

/// Unique stable identifier for a registered bot behavior (e.g. `"novice"`, `"pro"`, `"expert"`).
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct BotKindId(pub String);

impl BotKindId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Controls whether a player slot is driven by a local human or an AI bot.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, Default)]
pub enum PlayerControl {
    #[default]
    Human,
    Bot(BotKindId),
}

/// Atomic action returned by [`BotBehavior::choose_action`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BotAction {
    Attack { from: CellId, to: CellId },
    Upgrade { cell: CellId, steps: u32 },
    AdvancePhase,
}

/// Fog-of-war-safe snapshot of a single visible cell exposed to bots.
#[derive(Clone, Debug, PartialEq)]
pub struct VisibleCell {
    pub id: CellId,
    pub pos: Vec2f,
    pub kind: CellKindId,
    pub owner: Option<PlayerId>,
    pub level: u32,
    pub visible_neighbors: Vec<CellId>,
    pub port_targets: Vec<CellId>,
    pub hidden_neighbor_count: usize,
    pub max_level: u32,
    pub upgrade_cost: u32,
    pub can_be_upgraded: bool,
    pub can_attack: bool,
    pub instant_capture: bool,
    pub attack_bonus: i32,
    pub defense_bonus: i32,
    pub power_contribution: u32,
    pub visibility_radius: u32,
}

/// Fog-of-war-safe summary of a player in the match.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BotPlayerInfo {
    pub id: PlayerId,
    pub alive: bool,
    /// Present only when Fog of War is disabled or `id == self_id`.
    pub known_power: Option<u32>,
    pub visible_cell_count: usize,
}

/// Dense flat distance table returned by [`BotView::multi_source_bfs_flat`].
#[derive(Clone, Debug)]
pub struct BotDistMap {
    dist: Vec<u32>,
}

impl BotDistMap {
    #[inline]
    pub fn empty() -> Self {
        Self { dist: Vec::new() }
    }

    #[inline]
    pub fn get_by_index(&self, idx: usize) -> Option<u32> {
        let d = *self.dist.get(idx)?;
        (d != u32::MAX).then_some(d)
    }

    #[inline]
    pub fn get(&self, view: &BotView<'_>, id: CellId) -> Option<u32> {
        view.get_index(id).and_then(|idx| self.get_by_index(idx))
    }
}

/// Strictly Fog-of-War-sanitized observation passed to [`BotBehavior::choose_action`].
///
/// Bots never receive `&Board` or `&GameEngine`, guaranteeing they cannot inspect cells
/// hidden by Fog of War or hidden enemy power ratings.
pub struct BotView<'a> {
    pub self_id: PlayerId,
    pub phase: TurnPhase,
    pub turn_number: u32,
    pub fog_of_war: bool,
    pub self_power: u32,
    pub self_upgrade_points: u32,
    pub topology: TopologyKind,
    pub cells: Vec<VisibleCell>,
    cell_index: Vec<u32>,
    incoming_ports: Vec<Vec<CellId>>,
    pub players: Vec<BotPlayerInfo>,
    pub registry: &'a CellRegistry,
}

impl<'a> BotView<'a> {
    /// Builds a sanitized [`BotView`] from `engine` for `player_id`.
    pub fn from_engine(engine: &'a GameEngine, player_id: PlayerId) -> Self {
        let visible_set = engine.visible_cells_for_cached(player_id);
        let vis_ref = visible_set.as_deref();
        let ctx = CellContext {
            board: &engine.board,
            players: &engine.players,
            turn_number: engine.turn_number,
            registry: &engine.registry,
        };

        let total_cells = engine.board.len();
        let mut cells = Vec::with_capacity(vis_ref.map_or(total_cells, |v| v.len()));
        let mut cell_index = vec![u32::MAX; total_cells];
        let mut visible_counts = vec![0usize; engine.players.len()];

        for cell in &engine.board.cells {
            if let Some(vis) = vis_ref {
                if !vis.contains(&cell.id) {
                    continue;
                }
            }

            if let Some(owner) = cell.owner {
                let guess = owner.0.saturating_sub(1) as usize;
                if engine.players.get(guess).is_some_and(|p| p.id == owner) {
                    visible_counts[guess] += 1;
                } else if let Some(pos) = engine.players.iter().position(|p| p.id == owner) {
                    visible_counts[pos] += 1;
                }
            }

            let mut visible_neighbors = Vec::with_capacity(cell.neighbors.len());
            let mut hidden_neighbor_count = 0usize;
            for &nid in &cell.neighbors {
                if vis_ref.is_none_or(|vis| vis.contains(&nid)) {
                    visible_neighbors.push(nid);
                } else {
                    hidden_neighbor_count += 1;
                }
            }

            let behavior = engine.registry.get(cell.kind.as_str());
            let port_range = behavior.port_range(cell);
            let port_targets = if port_range > 0 {
                engine
                    .board
                    .port_reachable_cells_cached(cell.id, port_range)
                    .iter()
                    .copied()
                    .filter(|tid| vis_ref.is_none_or(|vis| vis.contains(tid)))
                    .collect()
            } else {
                Vec::new()
            };

            let idx = cells.len();
            if (cell.id.0 as usize) < cell_index.len() {
                cell_index[cell.id.0 as usize] = idx as u32;
            }
            cells.push(VisibleCell {
                id: cell.id,
                pos: cell.pos,
                kind: cell.kind.clone(),
                owner: cell.owner,
                level: cell.level,
                visible_neighbors,
                port_targets,
                hidden_neighbor_count,
                max_level: behavior.max_level(cell),
                upgrade_cost: behavior.upgrade_cost(cell).max(1),
                can_be_upgraded: behavior.can_be_upgraded(cell),
                can_attack: behavior.can_attack(cell),
                instant_capture: behavior.instant_capture(cell),
                attack_bonus: behavior.attack_bonus(cell, &ctx),
                defense_bonus: behavior.defense_bonus(cell, &ctx),
                power_contribution: behavior.power_contribution(cell),
                visibility_radius: behavior.visibility_radius(cell),
            });
        }

        // Build reverse index of port attacks strictly over visible cells (Fog-of-War safe).
        let mut incoming_ports = vec![Vec::new(); cells.len()];
        for c in &cells {
            for &tid in &c.port_targets {
                let t_idx = cell_index.get(tid.0 as usize).copied().unwrap_or(u32::MAX);
                if t_idx != u32::MAX {
                    incoming_ports[t_idx as usize].push(c.id);
                }
            }
        }

        let self_player = engine.player_by_id(player_id);
        let self_power = self_player.map(|p| p.power).unwrap_or(0);
        let self_upgrade_points = self_player.map(|p| p.upgrade_points).unwrap_or(0);

        let players = engine
            .players
            .iter()
            .enumerate()
            .map(|(p_idx, p)| BotPlayerInfo {
                id: p.id,
                alive: p.alive,
                known_power: if !engine.settings.fog_of_war || p.id == player_id {
                    Some(p.power)
                } else {
                    None
                },
                visible_cell_count: visible_counts[p_idx],
            })
            .collect();

        Self {
            self_id: player_id,
            phase: engine.phase,
            turn_number: engine.turn_number,
            fog_of_war: engine.settings.fog_of_war,
            self_power,
            self_upgrade_points,
            topology: engine.settings.topology,
            cells,
            cell_index,
            incoming_ports,
            players,
            registry: &engine.registry,
        }
    }

    #[inline]
    pub fn get_index(&self, id: CellId) -> Option<usize> {
        let idx = *self.cell_index.get(id.0 as usize)?;
        (idx != u32::MAX).then_some(idx as usize)
    }

    #[inline]
    pub fn get(&self, id: CellId) -> Option<&VisibleCell> {
        self.get_index(id).map(|idx| &self.cells[idx])
    }

    pub fn owned_cells(&self) -> impl Iterator<Item = &VisibleCell> {
        self.cells
            .iter()
            .filter(move |c| c.owner == Some(self.self_id))
    }

    pub fn visible_enemy_cells(&self) -> impl Iterator<Item = &VisibleCell> {
        self.cells
            .iter()
            .filter(move |c| c.owner.is_some_and(|o| o != self.self_id))
    }

    pub fn visible_neutral_cells(&self) -> impl Iterator<Item = &VisibleCell> {
        self.cells.iter().filter(|c| c.owner.is_none())
    }

    /// Returns all legal `(from, to)` attacks during `TurnPhase::Expand` within visible cells.
    pub fn legal_attacks(&self) -> Vec<(CellId, CellId)> {
        if self.phase != TurnPhase::Expand {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cell in self.owned_cells() {
            if !cell.can_attack {
                continue;
            }
            for &nid in cell.visible_neighbors.iter().chain(cell.port_targets.iter()) {
                if let Some(nc) = self.get(nid) {
                    if nc.owner != Some(self.self_id) {
                        out.push((cell.id, nid));
                    }
                }
            }
        }
        out
    }

    /// Returns all owned cells eligible for `+1` upgrade during `TurnPhase::Upgrade`.
    pub fn upgradeable_cells(&self) -> Vec<CellId> {
        if self.phase != TurnPhase::Upgrade {
            return Vec::new();
        }
        self.owned_cells()
            .filter(|c| {
                c.can_be_upgraded
                    && c.level < c.max_level
                    && c.upgrade_cost <= self.self_upgrade_points
            })
            .map(|c| c.id)
            .collect()
    }

    /// Shortest hop distances from `start` over the visible subgraph only.
    pub fn bfs_distances(&self, start: CellId) -> HashMap<CellId, u32> {
        self.multi_source_bfs(&[start])
    }

    /// Shortest hop distances from any cell in `sources` over the visible subgraph only (flat dense array).
    pub fn multi_source_bfs_flat(&self, sources: &[CellId]) -> BotDistMap {
        let mut dist = vec![u32::MAX; self.cells.len()];
        if sources.is_empty() || self.cells.is_empty() {
            return BotDistMap { dist };
        }
        let mut queue = VecDeque::with_capacity(sources.len() * 2);

        for &s in sources {
            if let Some(s_idx) = self.get_index(s) {
                if dist[s_idx] == u32::MAX {
                    dist[s_idx] = 0;
                    queue.push_back(s_idx);
                }
            }
        }

        while let Some(curr_idx) = queue.pop_front() {
            let next_d = dist[curr_idx] + 1;
            let cell = &self.cells[curr_idx];
            for &nid in cell.visible_neighbors.iter().chain(cell.port_targets.iter()) {
                if let Some(n_idx) = self.get_index(nid) {
                    if dist[n_idx] == u32::MAX {
                        dist[n_idx] = next_d;
                        queue.push_back(n_idx);
                    }
                }
            }
        }

        BotDistMap { dist }
    }

    /// Shortest hop distances from any cell in `sources` over the visible subgraph only.
    pub fn multi_source_bfs(&self, sources: &[CellId]) -> HashMap<CellId, u32> {
        let flat = self.multi_source_bfs_flat(sources);
        let mut out = HashMap::new();
        for (idx, cell) in self.cells.iter().enumerate() {
            if let Some(d) = flat.get_by_index(idx) {
                out.insert(cell.id, d);
            }
        }
        out
    }

    /// Maximum effective attack strength among visible enemy neighbors (or enemy ports reaching `id`) with `level > 0`.
    pub fn max_adjacent_enemy_attack(&self, id: CellId) -> Option<i32> {
        let idx = self.get_index(id)?;
        let cell = &self.cells[idx];
        let mut best: Option<i32> = None;
        for &nid in cell
            .visible_neighbors
            .iter()
            .chain(self.incoming_ports[idx].iter())
        {
            if let Some(nc) = self.get(nid) {
                if nc.owner.is_some_and(|o| o != self.self_id) && nc.level > 0 {
                    let atk = nc.level as i32 + nc.attack_bonus;
                    best = Some(best.map_or(atk, |b| b.max(atk)));
                }
            }
        }
        best
    }

    /// Returns `true` if `id` borders any hidden cell or any visible non-owned cell (including port targets).
    pub fn has_non_friendly_frontier(&self, id: CellId) -> bool {
        let Some(cell) = self.get(id) else {
            return false;
        };
        if cell.hidden_neighbor_count > 0 {
            return true;
        }
        cell.visible_neighbors
            .iter()
            .chain(cell.port_targets.iter())
            .any(|&nid| {
                self.get(nid)
                    .is_some_and(|nc| nc.owner != Some(self.self_id))
            })
    }

    /// Returns `true` if `id` is adjacent to a friendly `upgrade_tower`.
    pub fn is_adjacent_to_own_upgrade_tower(&self, id: CellId) -> bool {
        let Some(cell) = self.get(id) else {
            return false;
        };
        cell.visible_neighbors.iter().any(|&nid| {
            self.get(nid).is_some_and(|nc| {
                nc.owner == Some(self.self_id) && nc.kind.as_str() == "upgrade_tower"
            })
        })
    }
}

/// Last known state of a cell observed by a bot in an earlier turn.
#[derive(Clone, Debug, PartialEq)]
pub struct RememberedCell {
    pub pos: Vec2f,
    pub kind: CellKindId,
    pub last_owner: Option<PlayerId>,
    pub last_level: u32,
    pub last_seen_turn: u32,
}

/// Persistent per-bot tactical memory populated strictly from [`BotView`].
#[derive(Clone, Debug, Default)]
pub struct BotMemory {
    pub remembered_cells: HashMap<CellId, RememberedCell>,
    pub custom_data: BTreeMap<String, i64>,
}

impl BotMemory {
    /// Updates remembered cells solely from the currently visible cells in `view`.
    pub fn observe(&mut self, view: &BotView<'_>) {
        for cell in &view.cells {
            self.remembered_cells.insert(
                cell.id,
                RememberedCell {
                    pos: cell.pos,
                    kind: cell.kind.clone(),
                    last_owner: cell.owner,
                    last_level: cell.level,
                    last_seen_turn: view.turn_number,
                },
            );
        }
    }
}

/// Extensible trait defining an AI bot personality / difficulty level.
///
/// Implement this trait and register it in [`BotRegistry`] to add new bot types
/// without changing the game engine or UI screens.
pub trait BotBehavior: Send + Sync {
    /// Unique stable identifier (e.g. `"novice"`, `"pro"`, `"expert"`).
    fn kind_id(&self) -> &'static str;

    /// Human-readable display name shown in game settings and HUD.
    fn display_name(&self) -> &'static str;

    /// Short description of this bot's playstyle / difficulty.
    fn description(&self) -> &'static str;

    /// Relative ordering hint for UI listing (`1` = easiest, higher = stronger).
    fn difficulty_rank(&self) -> u32 {
        0
    }

    /// Selects the next atomic [`BotAction`] based solely on `view` and `memory`.
    fn choose_action(
        &self,
        view: &BotView<'_>,
        memory: &mut BotMemory,
        rng: &mut ChaCha8Rng,
    ) -> BotAction;
}

/// Central registry of all known [`BotBehavior`] implementations.
#[derive(Clone, Default)]
pub struct BotRegistry {
    behaviors: HashMap<String, Arc<dyn BotBehavior>>,
    order: Vec<String>,
}

impl BotRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a registry populated with all built-in Influence bot difficulties.
    pub fn with_builtin_bots() -> Self {
        let mut reg = Self::new();
        crate::bots::register_builtins(&mut reg);
        reg
    }

    /// Registers a new bot behavior (replaces any existing entry with the same `kind_id`).
    pub fn register<B: BotBehavior + 'static>(&mut self, behavior: B) {
        let id = behavior.kind_id().to_string();
        if !self.behaviors.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.behaviors.insert(id, Arc::new(behavior));
    }

    /// Looks up a bot behavior by `kind_id`, falling back to `"novice"` if unknown.
    pub fn get(&self, kind_id: &str) -> &dyn BotBehavior {
        if let Some(b) = self.behaviors.get(kind_id) {
            b.as_ref()
        } else if let Some(fallback) = self.behaviors.get("novice") {
            fallback.as_ref()
        } else {
            self.behaviors
                .values()
                .next()
                .expect("BotRegistry must contain at least one behavior")
                .as_ref()
        }
    }

    /// Returns all registered bot behaviors in registration order.
    pub fn all_bots(&self) -> Vec<&dyn BotBehavior> {
        self.order
            .iter()
            .filter_map(|k| self.behaviors.get(k).map(|b| b.as_ref()))
            .collect()
    }
}

struct CachedUpgradeView {
    player_id: PlayerId,
    turn_number: u32,
    expected_revision: u64,
    fog_of_war: bool,
    self_power: u32,
    self_upgrade_points: u32,
    topology: TopologyKind,
    cells: Vec<VisibleCell>,
    cell_index: Vec<u32>,
    incoming_ports: Vec<Vec<CellId>>,
    players: Vec<BotPlayerInfo>,
}

/// Deterministic orchestrator executing bot turns via [`GameEngine`] and [`BotRegistry`].
pub struct BotRunner {
    memories: HashMap<PlayerId, BotMemory>,
    rng: ChaCha8Rng,
    phase_steps: usize,
    last_turn_phase: Option<(PlayerId, u32, TurnPhase)>,
    upgrade_cache: Option<CachedUpgradeView>,
}

impl BotRunner {
    pub fn new(seed: u64) -> Self {
        Self {
            memories: HashMap::new(),
            rng: ChaCha8Rng::seed_from_u64(seed ^ 0xB07A_1F2E_3D4C_5B6A),
            phase_steps: 0,
            last_turn_phase: None,
            upgrade_cache: None,
        }
    }

    /// Returns the persistent memory of `player_id`, if any.
    pub fn memory(&self, player_id: PlayerId) -> Option<&BotMemory> {
        self.memories.get(&player_id)
    }

    /// Executes a single atomic step for the active bot, or returns `None` if a human is active
    /// or the match has already ended.
    pub fn step_active_bot(
        &mut self,
        engine: &mut GameEngine,
        bots: &BotRegistry,
    ) -> Option<BotAction> {
        if engine.status != GameStatus::InProgress {
            self.upgrade_cache = None;
            return None;
        }
        let pid = engine.current_player_id();
        let kind_id = match &engine.current_player().control {
            PlayerControl::Human => {
                self.upgrade_cache = None;
                return None;
            }
            PlayerControl::Bot(id) => id.clone(),
        };

        let key = (pid, engine.turn_number, engine.phase);
        if self.last_turn_phase != Some(key) {
            self.last_turn_phase = Some(key);
            self.phase_steps = 0;
        }

        let max_steps = engine.board.len().saturating_mul(4) + 64;
        if self.phase_steps >= max_steps {
            self.upgrade_cache = None;
            engine.advance_phase();
            self.phase_steps = 0;
            return Some(BotAction::AdvancePhase);
        }

        let rev = engine.state_revision();
        let cached = self.upgrade_cache.take().filter(|c| {
            engine.phase == TurnPhase::Upgrade
                && c.player_id == pid
                && c.turn_number == engine.turn_number
                && c.expected_revision == rev
        });

        let (mut view, from_cache) = match cached {
            Some(c) => (
                BotView {
                    self_id: c.player_id,
                    phase: engine.phase,
                    turn_number: c.turn_number,
                    fog_of_war: c.fog_of_war,
                    self_power: c.self_power,
                    self_upgrade_points: c.self_upgrade_points,
                    topology: c.topology,
                    cells: c.cells,
                    cell_index: c.cell_index,
                    incoming_ports: c.incoming_ports,
                    players: c.players,
                    registry: &engine.registry,
                },
                true,
            ),
            None => (BotView::from_engine(engine, pid), false),
        };

        let memory = self.memories.entry(pid).or_default();
        if !from_cache {
            memory.observe(&view);
        }
        let bot = bots.get(kind_id.as_str());
        let action = bot.choose_action(&view, memory, &mut self.rng);

        // Release immutable borrow on `engine.registry` before mutating `engine`.
        let cells = std::mem::take(&mut view.cells);
        let cell_index = std::mem::take(&mut view.cell_index);
        let incoming_ports = std::mem::take(&mut view.incoming_ports);
        let players = std::mem::take(&mut view.players);
        let fog_of_war = view.fog_of_war;
        let topology = view.topology;
        let turn_number = view.turn_number;

        let applied = engine.apply_bot_action(action);
        if applied {
            self.phase_steps += 1;
            if let BotAction::Upgrade { cell, .. } = action {
                if !engine.last_upgrade_had_side_effects()
                    && engine.phase == TurnPhase::Upgrade
                    && engine.status == GameStatus::InProgress
                    && engine.current_player_id() == pid
                {
                    let mut cached_view = CachedUpgradeView {
                        player_id: pid,
                        turn_number,
                        expected_revision: engine.state_revision(),
                        fog_of_war,
                        self_power: engine.current_player().power,
                        self_upgrade_points: engine.current_player().upgrade_points,
                        topology,
                        cells,
                        cell_index,
                        incoming_ports,
                        players,
                    };
                    if let Some(updated) = engine.board.get(cell) {
                        let idx = cached_view
                            .cell_index
                            .get(cell.0 as usize)
                            .copied()
                            .unwrap_or(u32::MAX);
                        if idx != u32::MAX {
                            let beh = engine.registry.get(updated.kind.as_str());
                            let vc = &mut cached_view.cells[idx as usize];
                            vc.level = updated.level;
                            vc.can_attack = beh.can_attack(updated);
                            vc.power_contribution = beh.power_contribution(updated);
                            vc.upgrade_cost = beh.upgrade_cost(updated).max(1);
                            vc.can_be_upgraded = beh.can_be_upgraded(updated);
                            if let Some(rem) = memory.remembered_cells.get_mut(&cell) {
                                rem.last_level = updated.level;
                                rem.last_seen_turn = turn_number;
                            }
                        }
                    }
                    if let Some(p_info) = cached_view.players.iter_mut().find(|p| p.id == pid) {
                        if p_info.known_power.is_some() {
                            p_info.known_power = Some(cached_view.self_power);
                        }
                    }
                    self.upgrade_cache = Some(cached_view);
                }
            }
            Some(action)
        } else if engine.status == GameStatus::InProgress {
            engine.advance_phase();
            self.phase_steps = 0;
            Some(BotAction::AdvancePhase)
        } else {
            None
        }
    }

    /// Plays the active bot's full turn (`Expand` + `Upgrade`) until the turn passes or the match ends.
    pub fn play_turn(&mut self, engine: &mut GameEngine, bots: &BotRegistry) -> Vec<BotAction> {
        let mut actions = Vec::new();
        if engine.status != GameStatus::InProgress || !engine.is_current_player_bot() {
            return actions;
        }
        let start_pid = engine.current_player_id();
        let start_turn = engine.turn_number;
        let max_turn_steps = engine.board.len().saturating_mul(8) + 128;

        for _ in 0..max_turn_steps {
            if engine.status != GameStatus::InProgress
                || engine.current_player_id() != start_pid
                || engine.turn_number != start_turn
            {
                break;
            }
            match self.step_active_bot(engine, bots) {
                Some(act) => actions.push(act),
                None => break,
            }
        }

        // Guarantee turn termination if a custom bot looped across turns without ending.
        if engine.status == GameStatus::InProgress
            && engine.current_player_id() == start_pid
            && engine.turn_number == start_turn
        {
            if engine.phase == TurnPhase::Expand {
                engine.advance_phase();
                actions.push(BotAction::AdvancePhase);
            }
            if engine.status == GameStatus::InProgress
                && engine.current_player_id() == start_pid
                && engine.turn_number == start_turn
            {
                engine.advance_phase();
                actions.push(BotAction::AdvancePhase);
            }
        }

        actions
    }
}
