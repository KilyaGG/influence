use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::bot::BotKindId;

/// Unique identifier of a cell on a [`crate::board::Board`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CellId(pub u32);

/// Unique identifier of a player in a match.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct PlayerId(pub u32);

/// 2D world-space coordinate used for topology layout and rendering.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2f {
    pub x: f32,
    pub y: f32,
}

impl std::ops::Add for Vec2f {
    type Output = Self;
    #[inline]
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl std::ops::Sub for Vec2f {
    type Output = Self;
    #[inline]
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Vec2f {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    #[inline]
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    #[inline]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }
}

/// Platform-independent RGB color for players and special cell accents.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ColorRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ColorRgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const NEUTRAL: Self = Self::new(112, 120, 134);
    pub const CYAN_ACCENT: Self = Self::new(43, 223, 255);
    pub const AMBER_ACCENT: Self = Self::new(255, 213, 79);
    pub const VIOLET_ACCENT: Self = Self::new(196, 113, 255);
    pub const TEAL_ACCENT: Self = Self::new(0, 210, 255);
    pub const ORANGE_ACCENT: Self = Self::new(255, 145, 40);
}

/// Minimum supported map generation radius.
pub const MIN_MAP_RADIUS: u32 = 4;

/// Maximum supported map generation radius.
pub const MAX_MAP_RADIUS: u32 = 30;

/// High-contrast neon player colors inspired by the glowing hex aesthetic.
pub const PLAYER_PALETTE: [ColorRgb; 10] = [
    ColorRgb::new(30, 144, 255),  // Electric Blue
    ColorRgb::new(0, 230, 118),   // Emerald Green
    ColorRgb::new(255, 59, 48),   // Crimson Red
    ColorRgb::new(255, 179, 0),   // Amber Gold
    ColorRgb::new(179, 136, 255), // Neon Violet
    ColorRgb::new(0, 229, 255),   // Cyan
    ColorRgb::new(255, 46, 147),  // Magenta
    ColorRgb::new(198, 255, 0),   // Lime
    ColorRgb::new(255, 109, 0),   // Deep Orange
    ColorRgb::new(255, 110, 127), // Coral
];

/// Current phase within a player's turn.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TurnPhase {
    /// Player selects a friendly cell (`level > 1`) and captures/attacks adjacent cells.
    Expand,
    /// Player spends accumulated `upgrade_points` to reinforce owned cells.
    Upgrade,
}

/// Match lifecycle status.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum GameStatus {
    InProgress,
    Finished { winner: PlayerId },
}

/// Supported graph topologies for board generation.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum TopologyKind {
    Hexagonal,
    Square4,
    Square8,
    Triangular,
}

impl TopologyKind {
    pub const fn all() -> [Self; 4] {
        [
            Self::Hexagonal,
            Self::Square4,
            Self::Square8,
            Self::Triangular,
        ]
    }

    pub const fn display_name_ru(self) -> &'static str {
        match self {
            Self::Hexagonal => "Гексы (6)",
            Self::Square4 => "Квадрат (4)",
            Self::Square8 => "Квадрат (8)",
            Self::Triangular => "Треуг. (3)",
        }
    }

    pub const fn neighbor_count_hint(self) -> usize {
        match self {
            Self::Hexagonal => 6,
            Self::Square4 => 4,
            Self::Square8 => 8,
            Self::Triangular => 3,
        }
    }

    /// Scales a base port void-jump range to account for smaller triangular lattice steps.
    pub const fn scale_port_range(self, base_range: u32) -> u32 {
        match self {
            Self::Triangular => base_range + base_range / 2,
            _ => base_range,
        }
    }
}

/// Procedural world shape presets.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum MapShape {
    OrganicIsland,
    RingArchipelago,
    SymmetricalArena,
    Clusters,
    ClassicCut,
    Islands,
}

impl MapShape {
    pub const fn all() -> [Self; 6] {
        [
            Self::OrganicIsland,
            Self::RingArchipelago,
            Self::SymmetricalArena,
            Self::Clusters,
            Self::ClassicCut,
            Self::Islands,
        ]
    }

    pub const fn display_name_ru(self) -> &'static str {
        match self {
            Self::OrganicIsland => "Остров",
            Self::RingArchipelago => "Кольцо",
            Self::SymmetricalArena => "Симметрия",
            Self::Clusters => "Кластеры",
            Self::ClassicCut => "Обрезка",
            Self::Islands => "Острова",
        }
    }
}

/// Extensible string-keyed mod flags so new cell packs require no schema changes.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModFlags {
    pub enabled: BTreeSet<String>,
}

impl ModFlags {
    pub fn is_enabled(&self, mod_id: &str) -> bool {
        self.enabled.contains(mod_id)
    }

    pub fn set(&mut self, mod_id: impl Into<String>, active: bool) {
        let id = mod_id.into();
        if active {
            self.enabled.insert(id);
        } else {
            self.enabled.remove(&id);
        }
    }
}

/// Procedural noise parameters for world generation.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct NoiseSettings {
    /// Spatial noise scale multiplied by 10 (`8..=45`, default `22` => `2.2`).
    pub scale_x10: u32,
    /// Number of fBm detail octaves (`1..=5`, default `3`).
    pub octaves: u32,
    /// Land fill density percentage (`25..=85`, default `54`).
    pub density_pct: u32,
    /// Internal void / hole carving percentage (`0..=60`, default `28`).
    pub holes_pct: u32,
}

impl Default for NoiseSettings {
    fn default() -> Self {
        Self {
            scale_x10: 22,
            octaves: 3,
            density_pct: 54,
            holes_pct: 28,
        }
    }
}

impl NoiseSettings {
    pub fn clamped(mut self) -> Self {
        self.scale_x10 = self.scale_x10.clamp(8, 45);
        self.octaves = self.octaves.clamp(1, 5);
        self.density_pct = self.density_pct.clamp(25, 85);
        self.holes_pct = self.holes_pct.clamp(0, 60);
        self
    }
}

fn default_bot_kind() -> BotKindId {
    BotKindId::new("novice")
}

/// Match generation and rules configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GameSettings {
    pub topology: TopologyKind,
    pub map_shape: MapShape,
    pub map_radius: u32,
    pub players_count: usize,
    #[serde(default)]
    pub bots_count: usize,
    #[serde(default = "default_bot_kind")]
    pub bot_kind: BotKindId,
    pub fog_of_war: bool,
    pub cut_strength: u32,
    pub seed: u64,
    #[serde(default)]
    pub noise: NoiseSettings,
    pub mods: ModFlags,
}

impl Default for GameSettings {
    fn default() -> Self {
        let mut mods = ModFlags::default();
        mods.set("big_cells", true);
        mods.set("upgrade_towers", true);
        mods.set("ports", true);
        mods.set("factories", true);
        Self {
            topology: TopologyKind::Hexagonal,
            map_shape: MapShape::RingArchipelago,
            map_radius: 7,
            players_count: 3,
            bots_count: 2,
            bot_kind: default_bot_kind(),
            fog_of_war: false,
            cut_strength: 2,
            seed: 424242,
            noise: NoiseSettings::default(),
            mods,
        }
    }
}

impl GameSettings {
    /// Clamps user-editable numeric settings to safe playable bounds.
    pub fn clamped(mut self) -> Self {
        self.map_radius = self.map_radius.clamp(MIN_MAP_RADIUS, MAX_MAP_RADIUS);
        self.players_count = self.players_count.clamp(2, PLAYER_PALETTE.len());
        self.bots_count = self.bots_count.min(self.players_count);
        if self.bot_kind.0.trim().is_empty() {
            self.bot_kind = default_bot_kind();
        }
        self.cut_strength = self.cut_strength.clamp(1, 5);
        self.noise = self.noise.clamped();
        if self.seed == 0 {
            self.seed = 1;
        }
        self
    }
}

/// Events emitted by [`crate::engine::GameEngine`] for UI/VFX consumption.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    CellSelected {
        cell: CellId,
    },
    CellCaptured {
        from: CellId,
        to: CellId,
        new_owner: PlayerId,
        old_owner: Option<PlayerId>,
        new_level: u32,
    },
    CombatDefeat {
        attacker: CellId,
        defender: CellId,
        defender_remaining: u32,
    },
    CellUpgraded {
        cell: CellId,
        delta: u32,
        new_level: u32,
        source: Option<CellId>,
    },
    PhaseChanged {
        player: PlayerId,
        phase: TurnPhase,
    },
    TurnChanged {
        player: PlayerId,
        turn_number: u32,
        upgrade_points: u32,
    },
    PlayerEliminated {
        player: PlayerId,
    },
    Victory {
        winner: PlayerId,
    },
    PulseEffect {
        cell: CellId,
        color: ColorRgb,
    },
}
