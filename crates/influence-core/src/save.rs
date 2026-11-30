use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::player::Player;
use crate::types::{GameSettings, GameStatus, TurnPhase};

/// Serializable match save snapshot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SaveData {
    pub version: u32,
    pub settings: GameSettings,
    pub board: Board,
    pub players: Vec<Player>,
    pub current_player_idx: usize,
    pub phase: TurnPhase,
    pub turn_number: u32,
    pub status: GameStatus,
    pub rng_counter: u64,
}

impl SaveData {
    pub const CURRENT_VERSION: u32 = 1;
}
