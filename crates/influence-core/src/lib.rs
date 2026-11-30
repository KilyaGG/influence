//! Pure Rust core simulation engine for **Influence**.
//!
//! This crate intentionally contains zero rendering, windowing, or OS dependencies so
//! the exact same deterministic game rules run on Desktop, Android, and headless tests.

pub mod behaviors;
pub mod board;
pub mod bot;
pub mod bots;
pub mod cell;
pub mod engine;
pub mod mapgen;
pub mod player;
pub mod save;
pub mod topology;
pub mod types;

pub use board::Board;
pub use bot::{
    BotAction, BotBehavior, BotDistMap, BotKindId, BotMemory, BotPlayerInfo, BotRegistry,
    BotRunner, BotView, PlayerControl, RememberedCell, VisibleCell,
};
pub use cell::{
    Cell, CellBadge, CellBehavior, CellContext, CellEffect, CellKindId, CellRegistry, CellShape,
    CellVisualStyle,
};
pub use engine::GameEngine;
pub use mapgen::MapGenerator;
pub use player::{calculate_power, calculate_turn_upgrade_points, Player};
pub use save::SaveData;
pub use topology::{topology_for, GridCoord, GridTopology, LatticeNode};
pub use types::{
    CellId, ColorRgb, GameEvent, GameSettings, GameStatus, MapShape, ModFlags, NoiseSettings,
    PlayerId, TopologyKind, TurnPhase, Vec2f, MAX_MAP_RADIUS, MIN_MAP_RADIUS, PLAYER_PALETTE,
};
