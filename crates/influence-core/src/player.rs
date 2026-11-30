use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::bot::{BotKindId, PlayerControl};
use crate::cell::CellRegistry;
use crate::types::{ColorRgb, PlayerId};

/// Participant in an Influence match.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub color: ColorRgb,
    pub alive: bool,
    pub power: u32,
    pub upgrade_points: u32,
    #[serde(default)]
    pub control: PlayerControl,
}

impl Player {
    pub fn new(id: PlayerId, name: impl Into<String>, color: ColorRgb) -> Self {
        Self {
            id,
            name: name.into(),
            color,
            alive: true,
            power: 0,
            upgrade_points: 0,
            control: PlayerControl::Human,
        }
    }

    pub fn new_bot(
        id: PlayerId,
        name: impl Into<String>,
        color: ColorRgb,
        bot_kind: BotKindId,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            color,
            alive: true,
            power: 0,
            upgrade_points: 0,
            control: PlayerControl::Bot(bot_kind),
        }
    }

    pub fn is_bot(&self) -> bool {
        matches!(self.control, PlayerControl::Bot(_))
    }

    pub fn bot_kind(&self) -> Option<&BotKindId> {
        match &self.control {
            PlayerControl::Human => None,
            PlayerControl::Bot(kind) => Some(kind),
        }
    }
}

/// Computes base power contribution solely from the number of owned cells (`round(owned_cells * 0.7)`).
#[inline]
pub fn base_power_for_cells(owned_cells: usize) -> u32 {
    (owned_cells as f32 * 0.7).round() as u32
}

/// Computes a player's power rating and owned cell count in a single pass:
/// `(round(owned_cells * 0.7) + sum(behavior.power_contribution(cell)), owned_cells)`.
pub fn calculate_power_and_cells(
    player_id: PlayerId,
    board: &Board,
    registry: &CellRegistry,
) -> (u32, usize) {
    let mut owned_count = 0usize;
    let mut bonus = 0u32;

    for cell in &board.cells {
        if cell.owner == Some(player_id) {
            owned_count += 1;
            bonus += registry
                .get(cell.kind.as_str())
                .power_contribution(cell);
        }
    }

    (base_power_for_cells(owned_count) + bonus, owned_count)
}

/// Computes a player's power rating:
/// `round(owned_cells * 0.7) + sum(behavior.power_contribution(cell))`.
pub fn calculate_power(player_id: PlayerId, board: &Board, registry: &CellRegistry) -> u32 {
    calculate_power_and_cells(player_id, board, registry).0
}

/// Computes upgrade points granted for a given `power` and `owned_cells` count
/// (`0` if the player owns no cells, otherwise `power + 1`).
#[inline]
pub fn calculate_upgrade_points_from_power(power: u32, owned_cells: usize) -> u32 {
    if owned_cells == 0 {
        0
    } else {
        power + 1
    }
}

/// Computes turn/starting upgrade points strictly from the player's captured cells and their bonuses.
pub fn calculate_turn_upgrade_points(
    player_id: PlayerId,
    board: &Board,
    registry: &CellRegistry,
) -> u32 {
    let (power, owned_cells) = calculate_power_and_cells(player_id, board, registry);
    calculate_upgrade_points_from_power(power, owned_cells)
}
