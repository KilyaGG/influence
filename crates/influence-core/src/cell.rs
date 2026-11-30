use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::player::Player;
use crate::topology::GridCoord;
use crate::types::{CellId, ColorRgb, GameSettings, PlayerId, Vec2f};

/// String identifier for a registered cell type (e.g. `"small"`, `"upgrade_tower"`).
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CellKindId(pub String);

impl CellKindId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Geometric shape override for rendering a cell type.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CellShape {
    /// Uses the cell's underlying topology polygon (hexagon on hex grid, square on square4, etc.).
    TopologyDefault,
    Circle,
    Hexagon,
    Pentagon,
    Diamond,
    Square,
    Octagon,
}

/// Optional micro-badge drawn at the top of a special cell.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CellBadge {
    None,
    UpArrow,
    Shield,
    Star,
    Crown,
    Anchor,
    Gear,
}

/// Visual styling descriptor provided by [`CellBehavior::visual_style`].
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellVisualStyle {
    pub shape: CellShape,
    pub scale: f32,
    pub accent_ring: Option<ColorRgb>,
    pub badge: CellBadge,
    pub glow_boost: f32,
}

impl Default for CellVisualStyle {
    fn default() -> Self {
        Self {
            shape: CellShape::TopologyDefault,
            scale: 1.0,
            accent_ring: None,
            badge: CellBadge::None,
            glow_boost: 0.0,
        }
    }
}

/// A single node/cell on the game board.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub id: CellId,
    pub coord: GridCoord,
    pub pos: Vec2f,
    pub polygon_sides: u8,
    pub polygon_rotation: f32,
    pub halo_sides: u8,
    pub halo_rotation: f32,
    pub kind: CellKindId,
    pub owner: Option<PlayerId>,
    pub level: u32,
    pub neighbors: Vec<CellId>,
    /// Arbitrary per-cell counters/timers used by custom [`CellBehavior`] implementations.
    pub custom_data: BTreeMap<String, i64>,
}

impl Cell {
    pub fn is_neutral(&self) -> bool {
        self.owner.is_none()
    }
}

/// Read-only context passed into [`CellBehavior`] lifecycle hooks.
pub struct CellContext<'a> {
    pub board: &'a Board,
    pub players: &'a [Player],
    pub turn_number: u32,
    pub registry: &'a CellRegistry,
}

/// Declarative side-effect emitted by [`CellBehavior`] hooks and applied by [`crate::engine::GameEngine`].
#[derive(Clone, Debug, PartialEq)]
pub enum CellEffect {
    ModifyLevel {
        target: CellId,
        delta: i32,
        source: CellId,
    },
    GrantUpgradePoints {
        player: PlayerId,
        amount: i32,
    },
    SetCustomData {
        target: CellId,
        key: String,
        value: i64,
    },
    AddBridge {
        a: CellId,
        b: CellId,
    },
    RemoveBridge {
        a: CellId,
        b: CellId,
    },
    EmitPulse {
        cell: CellId,
        color: ColorRgb,
    },
}

/// Trait defining rules, visuals, and lifecycle hooks for a cell type.
///
/// Implement this trait and register it in [`CellRegistry`] to add new cell types
/// without touching engine or renderer boilerplate.
pub trait CellBehavior: Send + Sync {
    /// Unique stable identifier (e.g. `"small"`, `"upgrade_tower"`).
    fn kind_id(&self) -> &'static str;

    /// Human-readable display name shown in the UI inspector and map editor.
    fn display_name(&self) -> &'static str;

    /// Short description of unique mechanics shown in UI tooltips/inspector.
    fn description(&self) -> &'static str;

    /// Maximum level this cell can hold.
    fn max_level(&self, _cell: &Cell) -> u32 {
        8
    }

    /// Initial level when generated as a neutral cell on the map.
    fn initial_level(&self) -> u32 {
        0
    }

    /// Visual styling hints for the renderer.
    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle::default()
    }

    /// Optional mod flag id required for procedural spawning (e.g. `Some("big_cells")`).
    fn required_mod(&self) -> Option<&'static str> {
        None
    }

    /// Relative weight during procedural map generation.
    fn spawn_weight(&self) -> f32 {
        0.0
    }

    /// Whether players may start on a cell of this kind.
    fn allow_player_spawn(&self) -> bool {
        true
    }

    /// Additional power contribution (on top of the base `0.7 * cell_count` term).
    fn power_contribution(&self, cell: &Cell) -> u32 {
        if cell.level > 3 {
            1
        } else {
            0
        }
    }

    /// Optional zero-allocation power contribution lookup by hypothetical level (used by AI).
    fn power_contribution_for_level(&self, _level: u32) -> Option<u32> {
        None
    }

    /// Upgrade point cost to increase level by +1.
    fn upgrade_cost(&self, _cell: &Cell) -> u32 {
        1
    }

    /// Whether the owner can spend upgrade points on this cell.
    fn can_be_upgraded(&self, _cell: &Cell) -> bool {
        true
    }

    /// Whether this cell can initiate attacks.
    fn can_attack(&self, cell: &Cell) -> bool {
        cell.level > 1
    }

    /// Flat combat strength modifier when attacking.
    fn attack_bonus(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> i32 {
        0
    }

    /// Flat combat strength modifier when defending.
    fn defense_bonus(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> i32 {
        0
    }

    /// Fog-of-war sight radius in graph hops from this cell.
    fn visibility_radius(&self, _cell: &Cell) -> u32 {
        1
    }

    /// Whether any legal attack captures this cell unconditionally regardless of level/defense.
    fn instant_capture(&self, _cell: &Cell) -> bool {
        false
    }

    /// Base range for jumping through adjacent void holes (`0` = cannot traverse void).
    fn port_range(&self, _cell: &Cell) -> u32 {
        0
    }

    /// Whether this cell type must border at least one empty void coordinate.
    fn requires_void_adjacency(&self) -> bool {
        false
    }

    /// Hook invoked at the start of the owning player's turn.
    fn on_turn_start(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> Vec<CellEffect> {
        Vec::new()
    }

    /// Hook invoked at the end of the owning player's turn.
    fn on_turn_end(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> Vec<CellEffect> {
        Vec::new()
    }

    /// Hook invoked right after this cell is captured.
    fn on_captured(
        &self,
        _cell: &Cell,
        _old_owner: Option<PlayerId>,
        _new_owner: PlayerId,
        _ctx: &CellContext<'_>,
    ) -> Vec<CellEffect> {
        Vec::new()
    }

    /// Hook invoked right after this cell is manually upgraded.
    fn on_upgraded(&self, _cell: &Cell, _delta: u32, _ctx: &CellContext<'_>) -> Vec<CellEffect> {
        Vec::new()
    }
}

/// Central registry of all known [`CellBehavior`] implementations.
#[derive(Clone, Default)]
pub struct CellRegistry {
    behaviors: Vec<Arc<dyn CellBehavior>>,
    by_name: HashMap<String, u16>,
    fallback_idx: u16,
}

impl CellRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a registry populated with all built-in Influence cell types.
    pub fn with_builtin_cells() -> Self {
        let mut reg = Self::new();
        crate::behaviors::register_builtins(&mut reg);
        reg
    }

    /// Registers a new cell behavior (replaces any existing entry with the same `kind_id`).
    pub fn register<B: CellBehavior + 'static>(&mut self, behavior: B) {
        let id = behavior.kind_id().to_string();
        let arc: Arc<dyn CellBehavior> = Arc::new(behavior);
        if let Some(&idx) = self.by_name.get(&id) {
            self.behaviors[idx as usize] = arc;
        } else {
            let idx = u16::try_from(self.behaviors.len())
                .expect("CellRegistry supports at most u16::MAX cell types");
            self.behaviors.push(arc);
            if id == "small" {
                self.fallback_idx = idx;
            }
            self.by_name.insert(id, idx);
        }
    }

    /// Resolves `kind_id` to a dense index for O(1) slice lookups in hot loops.
    #[inline]
    pub fn kind_index(&self, kind_id: &str) -> u16 {
        if let Some(&idx) = self.by_name.get(kind_id) {
            idx
        } else {
            assert!(
                !self.behaviors.is_empty(),
                "CellRegistry must contain at least one behavior"
            );
            self.fallback_idx
        }
    }

    /// Looks up a behavior directly by dense index obtained via [`CellRegistry::kind_index`].
    #[inline]
    pub fn get_by_index(&self, idx: u16) -> &dyn CellBehavior {
        self.behaviors
            .get(idx as usize)
            .or_else(|| self.behaviors.get(self.fallback_idx as usize))
            .expect("CellRegistry must contain at least one behavior")
            .as_ref()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.behaviors.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.behaviors.is_empty()
    }

    /// Looks up a behavior by `kind_id`, falling back to `"small"` if unknown.
    #[inline]
    pub fn get(&self, kind_id: &str) -> &dyn CellBehavior {
        self.get_by_index(self.kind_index(kind_id))
    }

    /// Returns all registered behaviors in registration order.
    pub fn all_behaviors(&self) -> Vec<&dyn CellBehavior> {
        self.behaviors.iter().map(|b| b.as_ref()).collect()
    }

    /// Picks a weighted random cell kind enabled by `settings.mods`.
    pub fn pick_random_kind<R: Rng>(&self, rng: &mut R, settings: &GameSettings) -> CellKindId {
        self.pick_random_kind_for_cell(rng, settings, false)
    }

    /// Picks a weighted random cell kind enabled by `settings.mods`, respecting void adjacency.
    pub fn pick_random_kind_for_cell<R: Rng>(
        &self,
        rng: &mut R,
        settings: &GameSettings,
        touches_void: bool,
    ) -> CellKindId {
        let mut candidates: Vec<(&str, f32)> = Vec::new();
        let mut total_weight = 0.0_f32;

        for behavior in self.all_behaviors() {
            let weight = behavior.spawn_weight();
            if weight <= 0.0 {
                continue;
            }
            if behavior.requires_void_adjacency() && !touches_void {
                continue;
            }
            if let Some(mod_id) = behavior.required_mod() {
                if !settings.mods.is_enabled(mod_id) {
                    continue;
                }
            }
            candidates.push((behavior.kind_id(), weight));
            total_weight += weight;
        }

        if candidates.is_empty() || total_weight <= 0.0 {
            return CellKindId::new("small");
        }

        let mut roll = rng.gen_range(0.0..total_weight);
        for (id, w) in &candidates {
            if roll <= *w {
                return CellKindId::new(*id);
            }
            roll -= *w;
        }

        CellKindId::new(candidates[0].0)
    }
}
