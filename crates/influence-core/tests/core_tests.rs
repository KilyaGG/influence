use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use influence_core::{
    calculate_turn_upgrade_points, topology_for, Board, Cell, CellBehavior, CellContext,
    CellEffect, CellId, CellKindId, CellRegistry, GameEngine, GameEvent, GameSettings, GameStatus,
    GridCoord, MapGenerator, MapShape, ModFlags, Player, PlayerId, TopologyKind, TurnPhase, Vec2f,
    MAX_MAP_RADIUS, PLAYER_PALETTE,
};

fn build_line_board(levels: &[(Option<PlayerId>, u32, &str)]) -> (Board, Vec<Player>) {
    let mut cells = Vec::new();
    for (i, &(owner, level, kind)) in levels.iter().enumerate() {
        let mut neighbors = Vec::new();
        if i > 0 {
            neighbors.push(CellId((i - 1) as u32));
        }
        if i + 1 < levels.len() {
            neighbors.push(CellId((i + 1) as u32));
        }
        cells.push(Cell {
            id: CellId(i as u32),
            coord: GridCoord::new(i as i32, 0, 0),
            pos: Vec2f::new(i as f32, 0.0),
            polygon_sides: 6,
            polygon_rotation: 0.0,
            halo_sides: 6,
            halo_rotation: 0.5,
            kind: CellKindId::new(kind),
            owner,
            level,
            neighbors,
            custom_data: BTreeMap::new(),
        });
    }

    let mut players = Vec::new();
    for pid in [1u32, 2u32] {
        let mut p = Player::new(
            PlayerId(pid),
            format!("P{pid}"),
            PLAYER_PALETTE[(pid - 1) as usize],
        );
        p.upgrade_points = 5;
        players.push(p);
    }

    (Board::new(TopologyKind::Hexagonal, cells), players)
}

#[test]
fn topologies_have_symmetric_neighbors_and_expected_degrees() {
    for kind in TopologyKind::all() {
        let topo = topology_for(kind);
        let nodes = topo.generate_lattice(4);
        assert!(!nodes.is_empty(), "lattice for {kind:?} must not be empty");

        let map: HashMap<GridCoord, _> = nodes.iter().map(|n| (n.coord, &n.neighbors)).collect();
        let mut max_deg = 0usize;
        for node in &nodes {
            let mut in_bounds_deg = 0usize;
            for &nbr in &node.neighbors {
                if let Some(nbr_list) = map.get(&nbr) {
                    assert!(
                        nbr_list.contains(&node.coord),
                        "{kind:?}: neighbor relation {:?} -> {:?} is not symmetric",
                        node.coord,
                        nbr
                    );
                    in_bounds_deg += 1;
                }
            }
            max_deg = max_deg.max(in_bounds_deg);
        }
        assert_eq!(
            max_deg,
            kind.neighbor_count_hint(),
            "unexpected interior neighbor count for {kind:?}"
        );
    }
}

#[test]
fn mapgen_guarantees_single_connected_component_and_fair_spawns() {
    let reg = CellRegistry::with_builtin_cells();
    for topology in TopologyKind::all() {
        for shape in MapShape::all() {
            let mut mods = ModFlags::default();
            mods.set("big_cells", true);
            mods.set("upgrade_towers", true);
            mods.set("fortresses", true);
            mods.set("ports", true);
            mods.set("factories", true);
            let settings = GameSettings {
                topology,
                map_shape: shape,
                map_radius: 6,
                players_count: 4,
                fog_of_war: false,
                cut_strength: 2,
                seed: 12345,
                mods,
                ..Default::default()
            };

            let (board, players) = MapGenerator::generate(&settings, &reg);
            assert_eq!(players.len(), 4, "{topology:?}/{shape:?}");
            let comps = board.connected_components();
            if shape == MapShape::Islands {
                assert!(
                    comps.len() >= 2,
                    "Islands map must have separate islands for {topology:?}, got {}",
                    comps.len()
                );
                assert!(
                    board.islands_strongly_connected(&reg),
                    "Islands map must be strongly connected via ports for {topology:?}"
                );
            } else {
                assert_eq!(
                    comps.len(),
                    1,
                    "board must be 1 connected component for {topology:?}/{shape:?}, got {}",
                    comps.len()
                );
            }
            for cell in &board.cells {
                if reg.get(cell.kind.as_str()).requires_void_adjacency() {
                    assert!(
                        board.cell_touches_void(cell.id),
                        "void-only cell {:?} ({}) must touch void on {topology:?}/{shape:?}",
                        cell.id,
                        cell.kind.as_str()
                    );
                }
            }

            // Deterministic generation check.
            let (board2, players2) = MapGenerator::generate(&settings, &reg);
            assert_eq!(board.len(), board2.len());
            assert_eq!(players[0].power, players2[0].power);
        }
    }
}

#[test]
fn neutral_capture_combat_upgrade_and_victory_work() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board, players) = build_line_board(&[(p1, 6, "small"), (None, 0, "small"), (p2, 2, "small")]);

    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    // Select cell 0 and capture neutral cell 1 -> transfers 5, leaves 1.
    assert!(engine.click_cell(CellId(0)));
    assert!(engine.click_cell(CellId(1)));
    assert_eq!(engine.board.get(CellId(0)).unwrap().level, 1);
    assert_eq!(engine.board.get(CellId(1)).unwrap().owner, p1);
    assert_eq!(engine.board.get(CellId(1)).unwrap().level, 5);
    assert_eq!(engine.selected_cell, Some(CellId(1)));

    // Attack p2's cell 2 (lvl 2) with cell 1 (lvl 5) -> p1 wins with 5-2=3 and eliminates p2!
    assert!(engine.click_cell(CellId(2)));
    assert_eq!(engine.board.get(CellId(2)).unwrap().owner, p1);
    assert_eq!(engine.board.get(CellId(2)).unwrap().level, 3);
    assert!(!engine.players[1].alive);
    assert_eq!(
        engine.status,
        GameStatus::Finished {
            winner: PlayerId(1)
        }
    );
}

#[test]
fn upgrade_phase_and_upgrade_tower_hook_work() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board, players) = build_line_board(&[
        (p1, 3, "upgrade_tower"),
        (p1, 2, "small"),
        (p2, 4, "fortress"),
    ]);

    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    // Switch P1 Expand -> Upgrade.
    engine.advance_phase();
    assert_eq!(engine.phase, TurnPhase::Upgrade);
    assert!(engine.upgrade_cell_max(CellId(1)));
    assert_eq!(engine.board.get(CellId(1)).unwrap().level, 7);

    // End P1 turn -> P2 Expand -> P2 Upgrade -> P1 Expand (turn 2).
    engine.advance_phase(); // P2 Expand
    assert_eq!(engine.current_player_id(), PlayerId(2));
    engine.advance_phase(); // P2 Upgrade
    engine.advance_phase(); // P1 Expand (triggers UpgradeTower on CellId(0) -> buffs CellId(1) from 7 to 8!)

    assert_eq!(engine.current_player_id(), PlayerId(1));
    assert_eq!(engine.turn_number, 2);
    assert_eq!(engine.board.get(CellId(1)).unwrap().level, 8);
}

#[test]
fn fortress_defense_bonus_protects_defender() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    // P1 level 4 attacks P2 fortress level 3 (+2 defense => effective 5 > 4) => P1 must lose!
    let (board, players) = build_line_board(&[(p1, 4, "small"), (p2, 3, "fortress")]);
    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    assert!(engine.click_cell(CellId(0)));
    assert!(engine.click_cell(CellId(1)));
    assert_eq!(engine.board.get(CellId(1)).unwrap().owner, p2);
    assert_eq!(engine.board.get(CellId(0)).unwrap().level, 1);
}

#[test]
fn custom_cell_behavior_can_be_registered_externally() {
    struct ManaWellCell;
    impl CellBehavior for ManaWellCell {
        fn kind_id(&self) -> &'static str {
            "mana_well"
        }
        fn display_name(&self) -> &'static str {
            "Источник"
        }
        fn description(&self) -> &'static str {
            "Даёт +2 очка апгрейда в начале хода."
        }
        fn on_turn_start(&self, cell: &Cell, _ctx: &CellContext<'_>) -> Vec<CellEffect> {
            let Some(owner) = cell.owner else {
                return Vec::new();
            };
            vec![CellEffect::GrantUpgradePoints {
                player: owner,
                amount: 2,
            }]
        }
    }

    let mut reg = CellRegistry::with_builtin_cells();
    reg.register(ManaWellCell);
    let reg = Arc::new(reg);

    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board, players) = build_line_board(&[(p1, 2, "mana_well"), (p2, 2, "small")]);
    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    // Cycle full round back to P1.
    engine.advance_phase(); // P1 upgrade
    engine.advance_phase(); // P2 expand
    engine.advance_phase(); // P2 upgrade
    engine.advance_phase(); // P1 expand -> ManaWell grants +2 on top of (power + 1)

    let expected_base = engine.current_player().power + 1;
    assert_eq!(engine.current_player().upgrade_points, expected_base + 2);
}

#[test]
fn save_and_load_roundtrip_preserves_state() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let engine = GameEngine::new(GameSettings::default(), reg.clone());
    let save = engine.to_save_data();
    let json = serde_json::to_string(&save).expect("serialize save");
    let decoded: influence_core::SaveData = serde_json::from_str(&json).expect("deserialize save");
    let restored = GameEngine::from_save_data(decoded, reg).expect("restore engine");

    assert_eq!(restored.board.len(), engine.board.len());
    assert_eq!(restored.players.len(), engine.players.len());
    assert_eq!(restored.turn_number, engine.turn_number);
    assert_eq!(restored.current_player_id(), engine.current_player_id());
}

#[test]
fn neutral_board_has_no_owners_and_spawns_players_on_launch() {
    let reg = CellRegistry::with_builtin_cells();
    let settings = GameSettings {
        players_count: 4,
        ..Default::default()
    };

    let mut board = MapGenerator::generate_neutral_board(&settings, &reg);
    assert!(!board.is_empty());
    assert!(board.cells.iter().all(|c| c.owner.is_none()));

    let players = MapGenerator::spawn_players_on_board(&mut board, &settings, &reg, 999_111);
    assert_eq!(players.len(), 4);
    for p in &players {
        assert!(p.power >= 1);
        assert!(p.upgrade_points >= 2);
        let owned_count = board.cells.iter().filter(|c| c.owner == Some(p.id)).count();
        assert_eq!(owned_count, 1);
    }

    // Spawning with a different seed places players on different cells.
    let mut board_b = MapGenerator::generate_neutral_board(&settings, &reg);
    let _players_b = MapGenerator::spawn_players_on_board(&mut board_b, &settings, &reg, 123_777);
    let spawns_a: Vec<CellId> = board
        .cells
        .iter()
        .filter(|c| c.owner.is_some())
        .map(|c| c.id)
        .collect();
    let spawns_b: Vec<CellId> = board_b
        .cells
        .iter()
        .filter(|c| c.owner.is_some())
        .map(|c| c.id)
        .collect();
    assert_ne!(spawns_a, spawns_b);
}

#[test]
fn noise_settings_affect_density_and_preserve_connectivity() {
    let reg = CellRegistry::with_builtin_cells();
    let sparse = GameSettings {
        map_shape: MapShape::OrganicIsland,
        map_radius: 8,
        seed: 777,
        noise: influence_core::NoiseSettings {
            scale_x10: 22,
            octaves: 3,
            density_pct: 30,
            holes_pct: 45,
        },
        ..Default::default()
    };
    let dense = GameSettings {
        noise: influence_core::NoiseSettings {
            scale_x10: 22,
            octaves: 3,
            density_pct: 80,
            holes_pct: 0,
        },
        ..sparse.clone()
    };

    let board_sparse = MapGenerator::generate_neutral_board(&sparse, &reg);
    let board_dense = MapGenerator::generate_neutral_board(&dense, &reg);
    assert!(
        board_dense.len() > board_sparse.len(),
        "dense ({}) should have more cells than sparse ({})",
        board_dense.len(),
        board_sparse.len()
    );
    assert_eq!(board_sparse.connected_components().len(), 1);
    assert_eq!(board_dense.connected_components().len(), 1);

    // Legacy JSON without "noise" field deserializes cleanly with defaults.
    let legacy_json = r#"{
        "topology": "Hexagonal",
        "map_shape": "RingArchipelago",
        "map_radius": 7,
        "players_count": 3,
        "fog_of_war": false,
        "cut_strength": 2,
        "seed": 42,
        "mods": {"enabled": []}
    }"#;
    let parsed: GameSettings = serde_json::from_str(legacy_json).expect("legacy settings parse");
    assert_eq!(parsed.noise, influence_core::NoiseSettings::default());
}

#[test]
fn player_bounds_covers_entire_territory() {
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board, _) = build_line_board(&[
        (p1, 2, "small"),
        (p1, 2, "small"),
        (None, 0, "small"),
        (p1, 3, "small"),
        (p2, 2, "small"),
    ]);

    let (bmin, bmax) = board.player_bounds(PlayerId(1)).expect("P1 has territory");
    assert!((bmin.x - 0.0).abs() < 1e-5);
    assert!((bmax.x - 3.0).abs() < 1e-5);
    assert!(board.player_bounds(PlayerId(3)).is_none());
}

#[test]
fn actionable_cells_only_marks_cells_that_can_move_or_upgrade() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    // Line: [0: P1 lv4 (surrounded by P1)], [1: P1 lv1 (frontier, lv1)], [2: P1 lv3 (frontier, lv>=2)], [3: P2 lv2], [4: P1 lv8 (maxed)]
    let mut cells = Vec::new();
    for (i, &(owner, level, kind)) in [
        (p1, 4, "small"),
        (p1, 1, "small"),
        (p1, 3, "small"),
        (p2, 2, "small"),
        (p1, 8, "small"),
    ]
    .iter()
    .enumerate()
    {
        let mut neighbors = Vec::new();
        if i > 0 && i != 4 {
            neighbors.push(CellId((i - 1) as u32));
        }
        if i + 1 < 4 {
            neighbors.push(CellId((i + 1) as u32));
        }
        cells.push(Cell {
            id: CellId(i as u32),
            coord: GridCoord::new(i as i32, 0, 0),
            pos: Vec2f::new(i as f32, 0.0),
            polygon_sides: 6,
            polygon_rotation: 0.0,
            halo_sides: 6,
            halo_rotation: 0.5,
            kind: CellKindId::new(kind),
            owner,
            level,
            neighbors,
            custom_data: BTreeMap::new(),
        });
    }
    // Bridge cell 4 (P1 lv8) to cell 0 (P1 lv4) so cell 4 is interior P1-only too.
    cells[0].neighbors.push(CellId(4));
    cells[4].neighbors.push(CellId(0));

    let players = vec![
        {
            let mut p = Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]);
            p.upgrade_points = 2;
            p
        },
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];

    let board = Board::new(TopologyKind::Hexagonal, cells);
    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    // Expand phase: ONLY cell 2 (lv3 adjacent to P2) can attack!
    let expand_act = engine.actionable_cells();
    assert_eq!(expand_act.len(), 1);
    assert!(expand_act.contains(&CellId(2)));

    // Upgrade phase with 2 points: cells 0, 1, 2 can upgrade; cell 4 is at max level 8.
    engine.advance_phase();
    let upg_act = engine.actionable_cells();
    assert!(upg_act.contains(&CellId(0)));
    assert!(upg_act.contains(&CellId(1)));
    assert!(upg_act.contains(&CellId(2)));
    assert!(!upg_act.contains(&CellId(4)));

    // Spend all 2 points on cell 1 -> 0 points left -> no cell is actionable.
    assert!(engine.upgrade_cell(CellId(1), 2));
    assert!(engine.actionable_cells().is_empty());
}

#[test]
fn port_moves_only_through_adjacent_void_holes_within_range_and_fog() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());

    // Build a custom Square4 lattice with two separate islands and two disconnected void holes:
    // Island A (west): (0,0) Port (P1 lv4), (1,0) Small (P1 lv1), (2,0) Small (P1 lv1)
    //   Wait: put an inland cell or wall so (0,0) touches ONLY the west void hole (x < 0 and (0,1)/(0,-1)...),
    //   better yet, test:
    //   1) A port surrounded on 3 sides and touching void hole H1 on the right (x=1,2),
    //      separated by solid land from another void hole H2 on the left (x=-2):
    //      Port at (0,0) touches (1,0) void -> reaches Island B at (3,0) (2 void steps: (1,0),(2,0))
    //      and cannot reach Island C at (7,0) (out of range 4) or Island D behind land at (-3,0).
    let make_sq = |id: u32, q: i32, r: i32, kind: &str, owner: Option<PlayerId>, level: u32| Cell {
        id: CellId(id),
        coord: GridCoord::new(q, r, 0),
        pos: Vec2f::new(q as f32, r as f32),
        polygon_sides: 4,
        polygon_rotation: 0.785,
        halo_sides: 4,
        halo_rotation: 0.785,
        kind: CellKindId::new(kind),
        owner,
        level,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    };

    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let cells = vec![
        make_sq(0, 0, 0, "port", p1, 4),   // touches void at (1,0) only if (-1,0),(0,1),(0,-1) are land!
        make_sq(1, -1, 0, "small", p1, 1), // blocks west void from port 0
        make_sq(2, 0, 1, "small", p1, 1),  // blocks south void from port 0
        make_sq(3, 0, -1, "small", p1, 1), // blocks north void from port 0
        make_sq(4, 3, 0, "small", p2, 2),  // reachable via (1,0)->(2,0)->(3,0) (2 void cells <= 4)
        make_sq(5, 4, 0, "small", p2, 2),  // behind (3,0): land blocks void traversal!
        make_sq(6, 7, 0, "small", p2, 2),  // too far across void (6 void steps > 4)
        make_sq(7, -3, 0, "small", p2, 2), // across west void hole, which port 0 does NOT touch!
    ];
    let mut board = Board::new(TopologyKind::Square4, cells);
    board.add_bridge(CellId(0), CellId(1));
    board.add_bridge(CellId(0), CellId(2));
    board.add_bridge(CellId(0), CellId(3));
    board.add_bridge(CellId(4), CellId(5));

    assert!(board.cell_touches_void(CellId(0)));
    assert!(!board.cell_touches_void(CellId(0)) == false);
    let reachable = board.port_reachable_cells(CellId(0), 4);
    assert_eq!(reachable, vec![CellId(4)], "port must reach only CellId(4) across touched void hole within range");

    // Fog of War: player with captured Port sees CellId(4) (valid move target)
    // and does NOT see CellId(5) behind it or CellId(6), CellId(7).
    let settings = GameSettings {
        topology: TopologyKind::Square4,
        fog_of_war: true,
        ..Default::default()
    };
    let players = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    let mut engine = GameEngine::from_custom_board(settings, board, players, reg);
    let vis = engine.visible_cells_for(PlayerId(1)).unwrap();
    assert!(vis.contains(&CellId(4)), "port must reveal reachable move target under fog");
    assert!(!vis.contains(&CellId(5)), "fog must not leak cells behind port landing target");
    assert!(!vis.contains(&CellId(6)), "fog must not reveal out-of-range cell");
    assert!(!vis.contains(&CellId(7)), "fog must not reveal cell across untouched void hole");

    assert!(engine.click_cell(CellId(0)));
    assert_eq!(engine.valid_attack_targets(), vec![CellId(4)]);
    assert!(engine.click_cell(CellId(4)));
    assert_eq!(engine.board.get(CellId(4)).unwrap().owner, p1);
}

#[test]
fn islands_map_has_separate_islands_with_ports_and_full_reachability() {
    let reg = CellRegistry::with_builtin_cells();
    for topology in TopologyKind::all() {
        for seed in [101_u64, 2026, 77_777] {
            let settings = GameSettings {
                topology,
                map_shape: MapShape::Islands,
                map_radius: 7,
                players_count: 4,
                seed,
                ..Default::default()
            };
            let (board, players) = MapGenerator::generate(&settings, &reg);
            assert_eq!(players.len(), 4);

            let (islands, adj) = board.island_reachability(&reg);
            assert!(
                islands.len() >= 4,
                "expected at least 4 islands on {topology:?} seed={seed}, got {}",
                islands.len()
            );

            // Both small and big islands should appear, and every island must have >= 1 Port touching void.
            for (idx, island) in islands.iter().enumerate() {
                let port_count = island
                    .iter()
                    .filter(|&&cid| board.get(cid).unwrap().kind.as_str() == "port")
                    .count();
                assert!(
                    port_count >= 1,
                    "island {idx} missing a port on {topology:?} seed={seed}"
                );
                assert!(
                    !adj[idx].is_empty(),
                    "island {idx} cannot reach any neighbor on {topology:?} seed={seed}"
                );
            }
            assert!(
                board.islands_strongly_connected(&reg),
                "archipelago not strongly connected on {topology:?} seed={seed}"
            );
        }
    }
}

#[test]
fn factory_income_tiers_and_instant_capture_work() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let factory = reg.get("factory");
    let dummy_cell = |level: u32| Cell {
        id: CellId(0),
        coord: GridCoord::new(0, 0, 0),
        pos: Vec2f::ZERO,
        polygon_sides: 4,
        polygon_rotation: 0.0,
        halo_sides: 4,
        halo_rotation: 0.0,
        kind: CellKindId::new("factory"),
        owner: Some(PlayerId(1)),
        level,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    };

    assert_eq!(factory.power_contribution(&dummy_cell(0)), 0);
    assert_eq!(factory.power_contribution(&dummy_cell(1)), 2);
    assert_eq!(factory.power_contribution(&dummy_cell(4)), 2);
    assert_eq!(factory.power_contribution(&dummy_cell(5)), 3);
    assert_eq!(factory.power_contribution(&dummy_cell(9)), 3);
    assert_eq!(factory.power_contribution(&dummy_cell(10)), 4);
    assert_eq!(factory.power_contribution(&dummy_cell(14)), 4);
    assert_eq!(factory.power_contribution(&dummy_cell(15)), 5);
    assert_eq!(factory.power_contribution(&dummy_cell(20)), 5);
    assert!(factory.instant_capture(&dummy_cell(20)));

    // Level 2 attacker must capture a level 20 enemy Factory unconditionally.
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board, players) = build_line_board(&[(p1, 2, "small"), (p2, 20, "factory")]);
    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    assert!(engine.click_cell(CellId(0)));
    assert!(engine.click_cell(CellId(1)));
    assert_eq!(engine.board.get(CellId(1)).unwrap().owner, p1);
    assert_eq!(engine.board.get(CellId(1)).unwrap().level, 1);
    assert_eq!(
        engine.status,
        GameStatus::Finished {
            winner: PlayerId(1)
        }
    );
}

#[test]
fn max_radius_generation_all_topologies_and_shapes() {
    let reg = CellRegistry::with_builtin_cells();
    let mut mods = ModFlags::default();
    mods.set("big_cells", true);
    mods.set("upgrade_towers", true);
    mods.set("fortresses", true);
    mods.set("ports", true);
    mods.set("factories", true);

    for topology in TopologyKind::all() {
        for shape in MapShape::all() {
            let settings = GameSettings {
                topology,
                map_shape: shape,
                map_radius: MAX_MAP_RADIUS,
                players_count: 4,
                fog_of_war: false,
                cut_strength: 2,
                seed: 2026_05,
                mods: mods.clone(),
                ..Default::default()
            };

            let t0 = Instant::now();
            let (board, players) = MapGenerator::generate(&settings, &reg);
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            eprintln!(
                "[mapgen R={MAX_MAP_RADIUS}] {topology:?} / {shape:?}: {} cells in {elapsed_ms:.2} ms",
                board.len()
            );

            assert_eq!(players.len(), 4);
            assert!(board.len() >= 100, "unexpectedly tiny board on {topology:?}/{shape:?}");

            let comps = board.connected_components();
            if shape == MapShape::Islands {
                assert!(
                    comps.len() >= 2,
                    "Islands map must have separate islands on {topology:?}"
                );
                assert!(
                    board.islands_strongly_connected(&reg),
                    "Islands map must be strongly connected via ports on {topology:?}"
                );
            } else {
                assert_eq!(
                    comps.len(),
                    1,
                    "board must be 1 connected component on {topology:?}/{shape:?}, got {}",
                    comps.len()
                );
            }

            for cell in &board.cells {
                if reg.get(cell.kind.as_str()).requires_void_adjacency() {
                    assert!(
                        board.cell_touches_void(cell.id),
                        "void-only cell {:?} ({}) must touch void on {topology:?}/{shape:?}",
                        cell.id,
                        cell.kind.as_str()
                    );
                }
            }

            let (board2, players2) = MapGenerator::generate(&settings, &reg);
            assert_eq!(board.len(), board2.len());
            assert_eq!(players[0].power, players2[0].power);

            if cfg!(not(debug_assertions)) {
                assert!(
                    elapsed_ms < 80.0,
                    "release mapgen too slow on {topology:?}/{shape:?}: {elapsed_ms:.2} ms"
                );
            }
        }
    }
}

#[test]
fn spatial_grid_and_engine_caches_match_brute_force() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let mut mods = ModFlags::default();
    mods.set("big_cells", true);
    mods.set("upgrade_towers", true);
    mods.set("fortresses", true);
    mods.set("ports", true);
    mods.set("factories", true);

    let settings = GameSettings {
        topology: TopologyKind::Hexagonal,
        map_shape: MapShape::Clusters,
        map_radius: 16,
        players_count: 3,
        fog_of_war: true,
        seed: 77_123,
        mods,
        ..Default::default()
    };

    let mut engine = GameEngine::new(settings, reg.clone());

    // 1. Verify edges_cached matches brute-force edge scan.
    let mut brute_edges: Vec<(CellId, CellId)> = Vec::new();
    for c in &engine.board.cells {
        for &n in &c.neighbors {
            if c.id.0 < n.0 {
                brute_edges.push((c.id, n));
            }
        }
    }
    assert_eq!(engine.board.edges_cached(), brute_edges.as_slice());

    // 2. Verify find_cell_at and query_aabb match brute-force scan across grid probes.
    let (bmin, bmax) = engine.board.bounds();
    let mut aabb_out = Vec::new();
    for iy in 0..5 {
        for ix in 0..5 {
            let px = bmin.x + (bmax.x - bmin.x) * (ix as f32 / 4.0);
            let py = bmin.y + (bmax.y - bmin.y) * (iy as f32 / 4.0);
            let probe = Vec2f::new(px, py);
            let hit_r = 0.85_f32;

            let mut brute_best: Option<(CellId, f32)> = None;
            for c in &engine.board.cells {
                let d_sq = (c.pos - probe).length_sq();
                if d_sq <= hit_r * hit_r {
                    if brute_best.is_none_or(|(_, b)| d_sq < b) {
                        brute_best = Some((c.id, d_sq));
                    }
                }
            }
            assert_eq!(
                engine.board.find_cell_at(probe, hit_r),
                brute_best.map(|(id, _)| id)
            );

            let q_min = Vec2f::new(px - 3.5, py - 3.5);
            let q_max = Vec2f::new(px + 3.5, py + 3.5);
            engine.board.query_aabb(q_min, q_max, &mut aabb_out);
            let cached_set: BTreeSet<CellId> = aabb_out.iter().copied().collect();
            let brute_set: BTreeSet<CellId> = engine
                .board
                .cells
                .iter()
                .filter(|c| {
                    c.pos.x >= q_min.x
                        && c.pos.x <= q_max.x
                        && c.pos.y >= q_min.y
                        && c.pos.y <= q_max.y
                })
                .map(|c| c.id)
                .collect();
            assert_eq!(cached_set, brute_set);
        }
    }

    // 3. Verify Board cache invalidation on add_bridge, remove_bridge, push_cell, retain_cells.
    let mut test_board = engine.board.clone();
    let orig_len = test_board.len();
    let last_id = CellId((orig_len - 1) as u32);
    let _ = test_board.edges_cached();
    let new_cell_id = test_board.push_cell(Cell {
        id: CellId(0),
        coord: GridCoord::new(999, 999, 0),
        pos: Vec2f::new(999.0, 999.0),
        polygon_sides: 6,
        polygon_rotation: 0.0,
        halo_sides: 6,
        halo_rotation: 0.0,
        kind: CellKindId::new("small"),
        owner: None,
        level: 0,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    });
    assert!(test_board.add_bridge(last_id, new_cell_id));
    assert!(test_board
        .edges_cached()
        .contains(&(last_id, new_cell_id)));
    assert_eq!(
        test_board.find_cell_at(Vec2f::new(999.0, 999.0), 0.5),
        Some(new_cell_id)
    );
    assert!(test_board.remove_bridge(last_id, new_cell_id));
    assert!(!test_board
        .edges_cached()
        .contains(&(last_id, new_cell_id)));
    test_board.retain_cells(|c| c.id != new_cell_id);
    assert_eq!(test_board.len(), orig_len);
    assert_eq!(test_board.find_cell_at(Vec2f::new(999.0, 999.0), 0.5), None);

    // 4. Verify GameEngine caches match independent brute-force calculations across actions.
    let assert_engine_caches_match = |eng: &GameEngine| {
        let cur_pid = eng.current_player_id();
        let vis_cached = eng.visible_cells_for_cached(cur_pid).unwrap();
        let vis_brute = eng.board.compute_visibility(cur_pid, &eng.registry);
        assert_eq!(*vis_cached, vis_brute);

        let mut brute_act = HashSet::new();
        match eng.phase {
            TurnPhase::Expand => {
                for c in &eng.board.cells {
                    if c.owner == Some(cur_pid) && !eng.valid_attack_targets_from(c.id).is_empty() {
                        brute_act.insert(c.id);
                    }
                }
            }
            TurnPhase::Upgrade => {
                let pts = eng.current_player().upgrade_points;
                for c in &eng.board.cells {
                    if c.owner == Some(cur_pid) {
                        let b = eng.registry.get(c.kind.as_str());
                        if b.can_be_upgraded(c)
                            && c.level < b.max_level(c)
                            && pts >= b.upgrade_cost(c).max(1)
                        {
                            brute_act.insert(c.id);
                        }
                    }
                }
            }
        }
        assert_eq!(*eng.actionable_cells_cached(), brute_act);

        let brute_targets = eng
            .selected_cell
            .map(|id| eng.valid_attack_targets_from(id))
            .unwrap_or_default();
        assert_eq!(eng.valid_attack_targets_cached().as_ref(), brute_targets.as_slice());

        let brute_counts: Vec<(PlayerId, _, usize)> = eng
            .players
            .iter()
            .filter(|p| p.alive)
            .map(|p| {
                let cnt = eng
                    .board
                    .cells
                    .iter()
                    .filter(|c| c.owner == Some(p.id))
                    .count();
                (p.id, p.color, cnt)
            })
            .collect();
        assert_eq!(eng.player_cell_counts_cached().as_ref(), brute_counts.as_slice());
    };

    assert_engine_caches_match(&engine);
    let first_act = *engine.actionable_cells_cached().iter().next().unwrap();
    assert!(engine.click_cell(first_act));
    assert_engine_caches_match(&engine);

    if let Some(&target) = engine.valid_attack_targets_cached().first() {
        assert!(engine.click_cell(target));
        assert_engine_caches_match(&engine);
    }

    engine.advance_phase(); // Upgrade
    assert_engine_caches_match(&engine);
    let own_id = engine
        .board
        .cells
        .iter()
        .find(|c| c.owner == Some(engine.current_player_id()))
        .unwrap()
        .id;
    assert!(engine.upgrade_cell(own_id, 1));
    assert_engine_caches_match(&engine);
    engine.advance_phase(); // Next player Expand
    assert_engine_caches_match(&engine);
}

#[test]
fn starting_and_turn_upgrade_points_scale_with_captured_cells() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let settings = GameSettings {
        map_shape: MapShape::OrganicIsland,
        map_radius: MAX_MAP_RADIUS,
        players_count: 10,
        bots_count: 0,
        seed: 90210,
        ..Default::default()
    };

    let mut engine = GameEngine::new(settings, reg.clone());
    assert_eq!(engine.players.len(), 10);

    // On turn 1, every player has 1 starting cell and receives points strictly from owned cells,
    // NOT from map_radius (previously a large map gave 10 points on turn 1).
    let expected_p1_turn1 =
        calculate_turn_upgrade_points(PlayerId(1), &engine.board, &engine.registry);
    assert!(
        expected_p1_turn1 <= 3,
        "1 starting cell should yield at most 3 points, got {expected_p1_turn1}"
    );
    for p in &engine.players {
        let expected = calculate_turn_upgrade_points(p.id, &engine.board, &engine.registry);
        assert_eq!(p.upgrade_points, expected);
        assert_eq!(p.upgrade_points, expected_p1_turn1);
    }

    // Player 1 captures neutral neighbors on Turn 1 and spends upgrade points in Upgrade phase.
    let p1_spawn = engine.primary_cell_for(PlayerId(1)).unwrap().id;
    let first_target = engine
        .valid_attack_targets_from(p1_spawn)
        .into_iter()
        .find(|&id| engine.board.get(id).is_some_and(|c| c.level == 0))
        .expect("spawn has at least one cleared neutral neighbor");
    assert!(engine.attack_cell(p1_spawn, first_target));
    if let Some(second_target) = engine
        .valid_attack_targets_from(first_target)
        .into_iter()
        .find(|&id| engine.board.get(id).is_some_and(|c| c.level == 0))
    {
        assert!(engine.attack_cell(first_target, second_target));
    }
    let p1_cells_after_expand = engine
        .board
        .cells
        .iter()
        .filter(|c| c.owner == Some(PlayerId(1)))
        .count();
    assert!(p1_cells_after_expand >= 2);

    // Spend Turn 1 upgrade points on p1_spawn (reaching level 4 -> +1 power_contribution)
    // and end Player 1's turn -> Player 2 starts Turn 1 with the same base starting points.
    engine.advance_phase(); // P1 Upgrade
    assert!(engine.upgrade_cell_max(p1_spawn));
    engine.advance_phase(); // P2 Expand
    assert_eq!(engine.current_player_id(), PlayerId(2));
    assert_eq!(engine.current_player().upgrade_points, expected_p1_turn1);

    // Advance remaining 9 players back to Player 1 on Turn 2.
    for _ in 1..10 {
        engine.advance_phase(); // Expand -> Upgrade
        engine.advance_phase(); // Upgrade -> Next player
    }
    assert_eq!(engine.current_player_id(), PlayerId(1));
    assert_eq!(engine.turn_number, 2);

    let expected_p1_turn2 =
        calculate_turn_upgrade_points(PlayerId(1), &engine.board, &engine.registry);
    assert_eq!(engine.current_player().upgrade_points, expected_p1_turn2);
    assert!(
        expected_p1_turn2 > expected_p1_turn1,
        "turn 2 points ({expected_p1_turn2}) should exceed turn 1 ({expected_p1_turn1}) after expansion"
    );

    // Custom board with upgrade_points == 0 must also derive points from owned cells, not map_radius.
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));
    let (board_custom, mut players_custom) = build_line_board(&[
        (p1, 2, "small"),
        (p1, 2, "small"),
        (p1, 2, "small"),
        (p1, 2, "small"),
        (p1, 2, "small"),
        (p2, 2, "small"),
    ]);
    for p in &mut players_custom {
        p.upgrade_points = 0;
    }
    let custom_settings = GameSettings {
        map_radius: MAX_MAP_RADIUS,
        ..Default::default()
    };
    let custom_engine = GameEngine::from_custom_board(custom_settings, board_custom, players_custom, reg);
    assert_eq!(
        custom_engine.players[0].upgrade_points,
        calculate_turn_upgrade_points(PlayerId(1), &custom_engine.board, &custom_engine.registry)
    );
    assert_eq!(
        custom_engine.players[1].upgrade_points,
        calculate_turn_upgrade_points(PlayerId(2), &custom_engine.board, &custom_engine.registry)
    );
    assert!(custom_engine.players[0].upgrade_points > custom_engine.players[1].upgrade_points);
}

fn make_hex_cell(
    id: u32,
    q: i32,
    r: i32,
    kind: &str,
    owner: Option<PlayerId>,
    level: u32,
) -> Cell {
    Cell {
        id: CellId(id),
        coord: GridCoord::new(q, r, 0),
        pos: Vec2f::new(q as f32, r as f32),
        polygon_sides: 6,
        polygon_rotation: 0.0,
        halo_sides: 6,
        halo_rotation: 0.5,
        kind: CellKindId::new(kind),
        owner,
        level,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    }
}

fn make_sq_cell(
    id: u32,
    q: i32,
    r: i32,
    kind: &str,
    owner: Option<PlayerId>,
    level: u32,
) -> Cell {
    Cell {
        id: CellId(id),
        coord: GridCoord::new(q, r, 0),
        pos: Vec2f::new(q as f32, r as f32),
        polygon_sides: 4,
        polygon_rotation: 0.785,
        halo_sides: 4,
        halo_rotation: 0.785,
        kind: CellKindId::new(kind),
        owner,
        level,
        neighbors: Vec::new(),
        custom_data: BTreeMap::new(),
    }
}

#[test]
fn auto_upgrade_on_turn_end_reinforces_active_frontier_evenly() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    // 0 (P1 interior) -- 1 (P1 frontier) -- 3 (P2)
    //                 \_ 2 (P1 frontier) -- 4 (P2)
    let cells = vec![
        make_hex_cell(0, 0, 0, "small", p1, 1),
        make_hex_cell(1, 1, 0, "small", p1, 1),
        make_hex_cell(2, 0, 1, "small", p1, 1),
        make_hex_cell(3, 2, 0, "small", p2, 2),
        make_hex_cell(4, 0, 2, "small", p2, 2),
    ];
    let mut board = Board::new(TopologyKind::Hexagonal, cells);
    board.add_bridge(CellId(0), CellId(1));
    board.add_bridge(CellId(0), CellId(2));
    board.add_bridge(CellId(1), CellId(3));
    board.add_bridge(CellId(2), CellId(4));

    let mut players = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players[0].upgrade_points = 6;

    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);
    engine.advance_phase(); // Expand -> Upgrade
    let _ = engine.drain_events();
    engine.advance_phase(); // Upgrade -> P2 Expand (auto-upgrades P1's frontier)

    assert_eq!(engine.selected_cell, None);
    assert_eq!(engine.players[0].upgrade_points, 0);
    assert_eq!(engine.board.get(CellId(0)).unwrap().level, 1);
    assert_eq!(engine.board.get(CellId(1)).unwrap().level, 4);
    assert_eq!(engine.board.get(CellId(2)).unwrap().level, 4);

    let events = engine.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::CellUpgraded {
            cell: CellId(1),
            delta: 3,
            new_level: 4,
            source: None
        }
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::CellUpgraded {
            cell: CellId(2),
            delta: 3,
            new_level: 4,
            source: None
        }
    )));
}

#[test]
fn auto_upgrade_spills_into_subsequent_defensive_rows_when_frontier_is_maxed() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    let build_board = || {
        // Row 0 (maxed 8/8): Cell 0 -- Enemy Cell 5
        // Row 1 (maxed): Cell 1 (small 8/8), Cell 2 (medium 12/12)
        // Row 2 (level 1): Cell 3 (small 1/8), Cell 4 (small 1/8)
        // Row 3 (level 1): Cell 6 (small 1/8) behind Row 2
        let cells = vec![
            make_hex_cell(0, 0, 0, "small", p1, 8),
            make_hex_cell(1, -1, 0, "small", p1, 8),
            make_hex_cell(2, 0, -1, "medium", p1, 12),
            make_hex_cell(3, -2, 0, "small", p1, 1),
            make_hex_cell(4, 0, -2, "small", p1, 1),
            make_hex_cell(5, 1, 0, "small", p2, 1),
            make_hex_cell(6, -2, -2, "small", p1, 1),
        ];
        let mut board = Board::new(TopologyKind::Hexagonal, cells);
        board.add_bridge(CellId(0), CellId(5));
        board.add_bridge(CellId(0), CellId(1));
        board.add_bridge(CellId(0), CellId(2));
        board.add_bridge(CellId(1), CellId(3));
        board.add_bridge(CellId(2), CellId(4));
        board.add_bridge(CellId(3), CellId(6));
        board.add_bridge(CellId(4), CellId(6));
        board
    };

    // Part A: 6 points -> reinforces both Row 2 cells evenly (1 -> 4), leaving Row 3 at 1.
    let mut players_a = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_a[0].upgrade_points = 6;
    let mut engine_a =
        GameEngine::from_custom_board(GameSettings::default(), build_board(), players_a, reg.clone());
    engine_a.advance_phase();
    engine_a.advance_phase();

    assert_eq!(engine_a.board.get(CellId(3)).unwrap().level, 4);
    assert_eq!(engine_a.board.get(CellId(4)).unwrap().level, 4);
    assert_eq!(engine_a.board.get(CellId(6)).unwrap().level, 1);

    // Part B: 16 points -> maxes Row 2 (7 + 7 = 14) and spills 2 points into Row 3 (1 -> 3).
    let mut players_b = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_b[0].upgrade_points = 16;
    let mut engine_b =
        GameEngine::from_custom_board(GameSettings::default(), build_board(), players_b, reg);
    engine_b.advance_phase();
    engine_b.advance_phase();

    assert_eq!(engine_b.board.get(CellId(3)).unwrap().level, 8);
    assert_eq!(engine_b.board.get(CellId(4)).unwrap().level, 8);
    assert_eq!(engine_b.board.get(CellId(6)).unwrap().level, 3);
}

#[test]
fn auto_upgrade_prioritizes_enemy_border_over_neutral_border() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    // Subtest 1: Row 0 enemy border (Cell 0) vs Row 0 neutral border (Cell 1).
    let cells1 = vec![
        make_hex_cell(0, 0, 0, "small", p1, 1),
        make_hex_cell(1, 1, 0, "small", p1, 1),
        make_hex_cell(2, -1, 0, "small", p2, 2),
        make_hex_cell(3, 2, 0, "small", None, 0),
    ];
    let mut board1 = Board::new(TopologyKind::Hexagonal, cells1);
    board1.add_bridge(CellId(0), CellId(1));
    board1.add_bridge(CellId(0), CellId(2));
    board1.add_bridge(CellId(1), CellId(3));
    let mut players1 = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players1[0].upgrade_points = 3;
    let mut eng1 =
        GameEngine::from_custom_board(GameSettings::default(), board1, players1, reg.clone());
    eng1.advance_phase();
    eng1.advance_phase();
    assert_eq!(eng1.board.get(CellId(0)).unwrap().level, 4);
    assert_eq!(eng1.board.get(CellId(1)).unwrap().level, 1);

    // Subtest 2: Disconnected/separate fronts where Row 0 is maxed:
    // Row 1 behind enemy (Cell 1) vs Row 1 behind neutral (Cell 3).
    let cells2 = vec![
        make_hex_cell(0, 0, 0, "small", p1, 8),
        make_hex_cell(1, -1, 0, "small", p1, 1),
        make_hex_cell(2, 10, 0, "small", p1, 8),
        make_hex_cell(3, 11, 0, "small", p1, 1),
        make_hex_cell(4, 1, 0, "small", p2, 2),
        make_hex_cell(5, 12, 0, "small", None, 0),
    ];
    let mut board2 = Board::new(TopologyKind::Hexagonal, cells2);
    board2.add_bridge(CellId(0), CellId(1));
    board2.add_bridge(CellId(0), CellId(4));
    board2.add_bridge(CellId(2), CellId(3));
    board2.add_bridge(CellId(2), CellId(5));
    let mut players2 = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players2[0].upgrade_points = 4;
    let mut eng2 = GameEngine::from_custom_board(GameSettings::default(), board2, players2, reg);
    eng2.advance_phase();
    eng2.advance_phase();
    assert_eq!(eng2.board.get(CellId(1)).unwrap().level, 5);
    assert_eq!(eng2.board.get(CellId(3)).unwrap().level, 1);
}

#[test]
fn auto_upgrade_deprioritizes_instant_capture_cells_until_defensive_cells_maxed() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    let make_board = || {
        let cells = vec![
            make_hex_cell(0, 0, 0, "factory", p1, 1),
            make_hex_cell(1, -1, 0, "small", p1, 1),
            make_hex_cell(2, 1, 0, "small", p2, 2),
        ];
        let mut board = Board::new(TopologyKind::Hexagonal, cells);
        board.add_bridge(CellId(0), CellId(1));
        board.add_bridge(CellId(0), CellId(2));
        board
    };

    // With 3 points: defensive small cell (Row 1) upgrades to 4, frontline factory stays 1.
    let mut players_a = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_a[0].upgrade_points = 3;
    let mut eng_a =
        GameEngine::from_custom_board(GameSettings::default(), make_board(), players_a, reg.clone());
    eng_a.advance_phase();
    eng_a.advance_phase();
    assert_eq!(eng_a.board.get(CellId(1)).unwrap().level, 4);
    assert_eq!(eng_a.board.get(CellId(0)).unwrap().level, 1);

    // With 10 points: small maxes to 8 (7 pts), leftover 3 pts invest into factory (1 -> 4).
    let mut players_b = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_b[0].upgrade_points = 10;
    let mut eng_b =
        GameEngine::from_custom_board(GameSettings::default(), make_board(), players_b, reg);
    eng_b.advance_phase();
    eng_b.advance_phase();
    assert_eq!(eng_b.board.get(CellId(1)).unwrap().level, 8);
    assert_eq!(eng_b.board.get(CellId(0)).unwrap().level, 4);
}

#[test]
fn auto_upgrade_respects_ports_and_fog_of_war() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    let make_board = || {
        // Cell 0 (0,0) P1 port sees Cell 4 (5,0) P2 port across 4-step void (cannot reach 2 or 3).
        // Cell 1 (-1,0) P1 small does NOT see Cell 5 (-5,0) P2 port (3-step void) under fog of war.
        let cells = vec![
            make_sq_cell(0, 0, 0, "port", p1, 1),
            make_sq_cell(1, -1, 0, "small", p1, 1),
            make_sq_cell(2, 0, 1, "small", p1, 1),
            make_sq_cell(3, 0, -1, "small", p1, 1),
            make_sq_cell(4, 5, 0, "port", p2, 2),
            make_sq_cell(5, -5, 0, "port", p2, 2),
        ];
        let mut board = Board::new(TopologyKind::Square4, cells);
        board.add_bridge(CellId(0), CellId(1));
        board.add_bridge(CellId(0), CellId(2));
        board.add_bridge(CellId(0), CellId(3));
        board
    };

    // With Fog of War: only Cell 0 sees an enemy port threat (Cell 4), so all 3 points go to Cell 0.
    let fog_settings = GameSettings {
        topology: TopologyKind::Square4,
        fog_of_war: true,
        ..Default::default()
    };
    let mut players_fog = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_fog[0].upgrade_points = 3;
    let mut eng_fog = GameEngine::from_custom_board(
        fog_settings,
        make_board(),
        players_fog,
        reg.clone(),
    );
    eng_fog.advance_phase();
    eng_fog.advance_phase();
    assert_eq!(eng_fog.board.get(CellId(0)).unwrap().level, 4);
    assert_eq!(eng_fog.board.get(CellId(1)).unwrap().level, 1);

    // Without Fog of War: both Cell 0 and Cell 1 are threatened by enemy ports and upgrade evenly.
    let open_settings = GameSettings {
        topology: TopologyKind::Square4,
        fog_of_war: false,
        ..Default::default()
    };
    let mut players_open = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];
    players_open[0].upgrade_points = 4;
    let mut eng_open =
        GameEngine::from_custom_board(open_settings, make_board(), players_open, reg);
    eng_open.advance_phase();
    eng_open.advance_phase();
    assert_eq!(eng_open.board.get(CellId(0)).unwrap().level, 3);
    assert_eq!(eng_open.board.get(CellId(1)).unwrap().level, 3);
}

#[test]
fn non_port_next_to_void_not_actionable_and_post_attack_cell_stays_actionable() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    // Cell 0: P1 level 8 non-port touching void on 3 sides and P1 cell 1 on the right -> cannot move.
    // Cell 1: P1 level 8 -> borders P2 level 4 (Cell 2).
    // Cell 2: P2 level 4 -> borders P2 level 2 (Cell 3).
    // Cell 3: P2 level 2.
    let (board, players) = build_line_board(&[
        (p1, 8, "small"),
        (p1, 8, "small"),
        (p2, 4, "small"),
        (p2, 2, "small"),
    ]);
    assert!(board.cell_touches_void(CellId(0)));

    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    // Before attacking: Cell 0 touches void but is not a port -> NOT actionable. Cell 1 IS actionable.
    let act0 = engine.actionable_cells();
    assert!(!act0.contains(&CellId(0)));
    assert!(act0.contains(&CellId(1)));

    // Attack P2 cell 2 (lvl 4) with P1 cell 1 (lvl 8) -> Cell 2 becomes P1 lvl 4 and selected_cell.
    assert!(engine.click_cell(CellId(1)));
    assert!(engine.click_cell(CellId(2)));
    assert_eq!(engine.board.get(CellId(2)).unwrap().owner, p1);
    assert_eq!(engine.board.get(CellId(2)).unwrap().level, 4);
    assert_eq!(engine.selected_cell, Some(CellId(2)));

    // Captured cell (lvl 4) can still attack Cell 3 (P2 lvl 2), so it MUST remain actionable!
    let act1 = engine.actionable_cells();
    assert!(act1.contains(&CellId(2)));
    assert!(!act1.contains(&CellId(0)));
    assert!(!act1.contains(&CellId(1)));
    assert_eq!(engine.valid_attack_targets(), vec![CellId(3)]);

    // Attack remaining enemy Cell 3 -> victory, and Cell 0 was never actionable.
    assert!(engine.click_cell(CellId(3)));
    assert!(!engine.actionable_cells().contains(&CellId(0)));
}

#[test]
fn movable_cells_highlight_unchanged_on_upgrade_phase_transition() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let p1 = Some(PlayerId(1));
    let p2 = Some(PlayerId(2));

    // P1 owns: Cell 0 (interior lvl 1), Cell 1 (interior lvl 4), Cell 2 (frontier lvl 3 bordering P2 Cell 3).
    let (board, players) = build_line_board(&[
        (p1, 1, "small"),
        (p1, 4, "small"),
        (p1, 3, "small"),
        (p2, 2, "small"),
    ]);
    let mut engine = GameEngine::from_custom_board(GameSettings::default(), board, players, reg);

    assert_eq!(engine.phase, TurnPhase::Expand);
    let movable_expand = engine.movable_cells();
    assert_eq!(movable_expand.len(), 1);
    assert!(movable_expand.contains(&CellId(2)));

    // Transition Expand -> Upgrade: movable_cells() must remain identical, NOT light up interior cells!
    engine.advance_phase();
    assert_eq!(engine.phase, TurnPhase::Upgrade);
    let movable_upgrade = engine.movable_cells();
    assert_eq!(movable_upgrade, movable_expand);
    assert_eq!(*engine.movable_cells_cached(), movable_expand);
}
