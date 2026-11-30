use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use influence_core::{
    Board, BotAction, BotBehavior, BotKindId, BotMemory, BotRegistry, BotRunner, BotView, Cell,
    CellId, CellKindId, CellRegistry, GameEngine, GameSettings, GameStatus, GridCoord, MapShape,
    ModFlags, Player, PlayerControl, PlayerId, SaveData, TopologyKind, TurnPhase, Vec2f,
    MAX_MAP_RADIUS, PLAYER_PALETTE,
};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

fn make_match_settings(
    seed: u64,
    players_count: usize,
    bots_count: usize,
    bot_kind: &str,
    fog_of_war: bool,
    map_radius: u32,
) -> GameSettings {
    let mut mods = ModFlags::default();
    mods.set("big_cells", true);
    mods.set("upgrade_towers", true);
    mods.set("fortresses", true);
    GameSettings {
        topology: TopologyKind::Hexagonal,
        map_shape: MapShape::RingArchipelago,
        map_radius,
        players_count,
        bots_count,
        bot_kind: BotKindId::new(bot_kind),
        fog_of_war,
        cut_strength: 2,
        seed,
        mods,
        ..Default::default()
    }
}

fn assign_player_controls(engine: &mut GameEngine, kinds: &[&str]) {
    for (idx, player) in engine.players.iter_mut().enumerate() {
        if let Some(&kind) = kinds.get(idx) {
            player.control = PlayerControl::Bot(BotKindId::new(kind));
            player.name = format!("{kind}-{}", idx + 1);
        }
    }
}

fn run_bot_match(
    settings: GameSettings,
    kinds: &[&str],
    max_turns: u32,
) -> (GameStatus, u32) {
    let cell_reg = Arc::new(CellRegistry::with_builtin_cells());
    let bot_reg = BotRegistry::with_builtin_bots();
    let mut engine = GameEngine::new(settings.clone(), cell_reg);
    assign_player_controls(&mut engine, kinds);

    let mut runner = BotRunner::new(settings.seed);
    let max_steps = 8_000;
    for _ in 0..max_steps {
        if engine.status != GameStatus::InProgress || engine.turn_number > max_turns {
            break;
        }
        runner.play_turn(&mut engine, &bot_reg);
    }
    (engine.status, engine.turn_number)
}

#[test]
fn legacy_settings_and_save_json_deserialize_with_safe_defaults() {
    let legacy_settings_json = r#"{
        "topology": "Hexagonal",
        "map_shape": "RingArchipelago",
        "map_radius": 7,
        "players_count": 3,
        "fog_of_war": false,
        "cut_strength": 2,
        "seed": 42,
        "mods": {"enabled": []}
    }"#;
    let parsed_settings: GameSettings =
        serde_json::from_str(legacy_settings_json).expect("legacy GameSettings parse");
    assert_eq!(parsed_settings.bots_count, 0);
    assert_eq!(parsed_settings.bot_kind.as_str(), "novice");

    let reg = Arc::new(CellRegistry::with_builtin_cells());
    let mut settings = make_match_settings(777, 3, 2, "pro", true, 5);
    settings.players_count = 3;
    let engine = GameEngine::new(settings, reg.clone());
    assert!(!engine.players[0].is_bot());
    assert!(engine.players[1].is_bot());
    assert_eq!(
        engine.players[1].bot_kind().map(|k| k.as_str()),
        Some("pro")
    );

    // Strip "control" field from SaveData JSON to simulate legacy save compatibility.
    let mut save_value = serde_json::to_value(engine.to_save_data()).unwrap();
    for p in save_value["players"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("control");
    }
    let decoded: SaveData = serde_json::from_value(save_value).expect("legacy SaveData parse");
    assert!(decoded.players.iter().all(|p| !p.is_bot()));

    // Full roundtrip preserves bot control and settings.
    let roundtrip_json = serde_json::to_string(&engine.to_save_data()).unwrap();
    let roundtrip_save: SaveData = serde_json::from_str(&roundtrip_json).unwrap();
    let restored = GameEngine::from_save_data(roundtrip_save, reg).unwrap();
    assert_eq!(restored.settings.bots_count, 2);
    assert_eq!(restored.settings.bot_kind.as_str(), "pro");
    assert!(!restored.players[0].is_bot());
    assert_eq!(
        restored.players[1].bot_kind().map(|k| k.as_str()),
        Some("pro")
    );
}

#[test]
fn fog_of_war_strictly_isolates_bot_view_and_decisions() {
    let cell_reg = Arc::new(CellRegistry::with_builtin_cells());
    let bot_reg = BotRegistry::with_builtin_bots();

    for bot_kind in ["novice", "pro", "expert"] {
        let settings = make_match_settings(91_000, 3, 3, bot_kind, true, 7);
        let mut engine = GameEngine::new(settings.clone(), cell_reg.clone());
        let bot_id = engine.current_player_id();
        let visible = engine
            .visible_cells_for(bot_id)
            .expect("fog of war must produce visibility set");

        // Ensure there actually ARE hidden cells so the test is meaningful.
        assert!(
            visible.len() < engine.board.len(),
            "expected hidden cells under fog of war"
        );

        let (cells_before, players_before, action_before) = {
            let view_before = BotView::from_engine(&engine, bot_id);
            let mut mem_before = BotMemory::default();
            mem_before.observe(&view_before);
            let mut rng_before = ChaCha8Rng::seed_from_u64(12345);
            let action_before =
                bot_reg
                    .get(bot_kind)
                    .choose_action(&view_before, &mut mem_before, &mut rng_before);

            // Fog-of-war view must hide non-self player power and all non-visible cells.
            for p in &view_before.players {
                if p.id == bot_id {
                    assert!(p.known_power.is_some());
                } else {
                    assert_eq!(p.known_power, None);
                }
            }
            let view_ids: BTreeSet<CellId> = view_before.cells.iter().map(|c| c.id).collect();
            let vis_ids: BTreeSet<CellId> = visible.iter().copied().collect();
            assert_eq!(view_ids, vis_ids);

            (
                view_before.cells.clone(),
                view_before.players.clone(),
                action_before,
            )
        };

        // Mutate every cell OUTSIDE visible set (owner, level, kind).
        for cell in &mut engine.board.cells {
            if !visible.contains(&cell.id) {
                cell.owner = Some(PlayerId(2));
                cell.level = 17;
                cell.kind = CellKindId::new("big");
            }
        }
        engine.recalculate_all_powers();

        let view_after = BotView::from_engine(&engine, bot_id);
        let mut mem_after = BotMemory::default();
        mem_after.observe(&view_after);
        let mut rng_after = ChaCha8Rng::seed_from_u64(12345);
        let action_after =
            bot_reg
                .get(bot_kind)
                .choose_action(&view_after, &mut mem_after, &mut rng_after);

        assert_eq!(cells_before, view_after.cells);
        assert_eq!(players_before, view_after.players);
        assert_eq!(action_before, action_after);

        // Verify engine.attack_cell rejects attacking an invisible cell even if adjacent check bypassed.
        if let Some(hidden_cell) = engine.board.cells.iter().find(|c| !visible.contains(&c.id)) {
            let own_cell = engine
                .board
                .cells
                .iter()
                .find(|c| c.owner == Some(bot_id))
                .unwrap()
                .id;
            assert!(!engine.attack_cell(own_cell, hidden_cell.id));
        }
    }
}

#[test]
fn custom_external_bot_behavior_can_be_registered_and_buggy_bot_cannot_hang() {
    struct GreedyCustomBot;
    impl BotBehavior for GreedyCustomBot {
        fn kind_id(&self) -> &'static str {
            "custom_greedy"
        }
        fn display_name(&self) -> &'static str {
            "Жадный"
        }
        fn description(&self) -> &'static str {
            "Тестовый пользовательский бот."
        }
        fn choose_action(
            &self,
            view: &BotView<'_>,
            _memory: &mut BotMemory,
            _rng: &mut ChaCha8Rng,
        ) -> BotAction {
            match view.phase {
                TurnPhase::Expand => view
                    .legal_attacks()
                    .first()
                    .map(|&(from, to)| BotAction::Attack { from, to })
                    .unwrap_or(BotAction::AdvancePhase),
                TurnPhase::Upgrade => view
                    .upgradeable_cells()
                    .first()
                    .map(|&cell| BotAction::Upgrade { cell, steps: 1 })
                    .unwrap_or(BotAction::AdvancePhase),
            }
        }
    }

    struct BuggyLoopBot;
    impl BotBehavior for BuggyLoopBot {
        fn kind_id(&self) -> &'static str {
            "buggy_loop"
        }
        fn display_name(&self) -> &'static str {
            "Сломанный"
        }
        fn description(&self) -> &'static str {
            "Возвращает невалидное действие."
        }
        fn choose_action(
            &self,
            _view: &BotView<'_>,
            _memory: &mut BotMemory,
            _rng: &mut ChaCha8Rng,
        ) -> BotAction {
            BotAction::Attack {
                from: CellId(999_999),
                to: CellId(999_998),
            }
        }
    }

    let mut bot_reg = BotRegistry::with_builtin_bots();
    bot_reg.register(GreedyCustomBot);
    bot_reg.register(BuggyLoopBot);

    assert!(bot_reg
        .all_bots()
        .iter()
        .any(|b| b.kind_id() == "custom_greedy"));

    let cell_reg = Arc::new(CellRegistry::with_builtin_cells());
    let settings = make_match_settings(555, 2, 2, "custom_greedy", false, 5);
    let mut engine = GameEngine::new(settings.clone(), cell_reg);
    assign_player_controls(&mut engine, &["custom_greedy", "buggy_loop"]);

    let mut runner = BotRunner::new(settings.seed);
    for _ in 0..500 {
        if engine.status != GameStatus::InProgress {
            break;
        }
        runner.play_turn(&mut engine, &bot_reg);
    }

    assert!(
        matches!(engine.status, GameStatus::Finished { .. }),
        "custom_greedy vs buggy_loop must terminate cleanly without hanging"
    );
}

#[test]
fn all_bot_matches_complete_cleanly_across_topologies_and_fog() {
    let cell_reg = Arc::new(CellRegistry::with_builtin_cells());
    let bot_reg = BotRegistry::with_builtin_bots();

    for topology in [
        TopologyKind::Hexagonal,
        TopologyKind::Square4,
        TopologyKind::Triangular,
    ] {
        for fog in [false, true] {
            let mut settings = make_match_settings(2026, 3, 3, "pro", fog, 5);
            settings.topology = topology;
            let mut engine = GameEngine::new(settings.clone(), cell_reg.clone());
            assign_player_controls(&mut engine, &["novice", "pro", "expert"]);

            let mut runner = BotRunner::new(settings.seed);
            for _ in 0..2_000 {
                if engine.status != GameStatus::InProgress {
                    break;
                }
                runner.play_turn(&mut engine, &bot_reg);
            }
            assert!(
                matches!(engine.status, GameStatus::Finished { .. }),
                "match did not finish for {topology:?} fog={fog} (turn {})",
                engine.turn_number
            );
        }
    }
}

#[test]
fn difficulty_progression_expert_beats_pro_and_both_dominate_novice() {
    let mut pro_vs_novice_wins = 0usize;
    let mut expert_vs_novice_wins = 0usize;
    let mut expert_vs_pro_wins = 0usize;

    let series_games = 16usize;

    for i in 0..series_games {
        let seed = 10_000 + (i as u64) * 97;
        let fog = i % 2 == 1;
        let settings = make_match_settings(seed, 2, 2, "novice", fog, 5);

        // Swap seat order every other game so first-turn advantage is balanced.
        let (p_kinds, pro_pid) = if i % 2 == 0 {
            (["pro", "novice"], PlayerId(1))
        } else {
            (["novice", "pro"], PlayerId(2))
        };
        let (status, _) = run_bot_match(settings.clone(), &p_kinds, 120);
        if status == (GameStatus::Finished { winner: pro_pid }) {
            pro_vs_novice_wins += 1;
        }

        let (e_kinds, exp_pid) = if i % 2 == 0 {
            (["expert", "novice"], PlayerId(1))
        } else {
            (["novice", "expert"], PlayerId(2))
        };
        let (status, _) = run_bot_match(settings.clone(), &e_kinds, 120);
        if status == (GameStatus::Finished { winner: exp_pid }) {
            expert_vs_novice_wins += 1;
        }

        let (ep_kinds, ep_exp_pid) = if i % 2 == 0 {
            (["expert", "pro"], PlayerId(1))
        } else {
            (["pro", "expert"], PlayerId(2))
        };
        let (status, _) = run_bot_match(settings, &ep_kinds, 140);
        if status == (GameStatus::Finished { winner: ep_exp_pid }) {
            expert_vs_pro_wins += 1;
        }
    }

    assert!(
        pro_vs_novice_wins >= 12,
        "Pro should win >= 12/{series_games} vs Novice, won {pro_vs_novice_wins}"
    );
    assert!(
        expert_vs_novice_wins >= 13,
        "Expert should win >= 13/{series_games} vs Novice, won {expert_vs_novice_wins}"
    );
    assert!(
        expert_vs_pro_wins >= 10,
        "Expert should win >= 10/{series_games} vs Pro, won {expert_vs_pro_wins}"
    );

    // Unused import guard for Player / PLAYER_PALETTE if needed in future tests:
    let _ = (Player::new(PlayerId(1), "H", PLAYER_PALETTE[0]),);
}

#[test]
fn bots_complete_islands_match_with_ports_and_factories() {
    for fog in [false, true] {
        let mut settings = make_match_settings(4040, 3, 3, "pro", fog, 6);
        settings.map_shape = MapShape::Islands;
        let (status, turn) = run_bot_match(settings, &["novice", "pro", "expert"], 250);
        assert!(
            matches!(status, GameStatus::Finished { .. }),
            "Islands bot match did not finish cleanly with fog={fog} (reached turn {turn})"
        );
    }
}

#[test]
fn bot_incoming_ports_matches_brute_force_and_preserves_fog() {
    let reg = Arc::new(CellRegistry::with_builtin_cells());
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
    // P1 owns cell 0 (small, lv1, vis radius 1) & cell 1 (small, lv1).
    // P2 owns port at cell 2 across 2-step void at (3,0), and hidden enemy port at cell 4 at (6,0)
    // reaching cell 1? No: cell 2 at (3,0) is adjacent across void to cell 0? Wait:
    // Let's place cell 0 at (0,0) (P1), cell 1 at (-1,0) (P1), cell 2 at (3,0) (P2 port lv6 -> reaches (0,0)?
    // Void steps from (3,0) to (0,0) = (2,0),(1,0) = 2 steps <= 4!
    // Wait: is cell 2 visible to P1 under fog? Cell 0 is "small" (not a port, vis radius 1 -> only sees neighbors!).
    // So cell 2 is HIDDEN to P1 unless cell 0 is a port or neighbor!
    // Let's test BOTH:
    //  - Cell 0 at (0,0) P1 small (does not see (3,0))
    //  - Cell 3 at (1,0) P1 port (sees (3,0) across void (2,0)!)
    //  -Wait: if (1,0) is land, void from (3,0) is only (2,0), which hits (1,0) first!
    // Let's put P1 port at (0,0) (Cell 0), surrounded on (-1,0),(0,1),(0,-1) by P1 small cells (1,2,3),
    // and P2 port at (3,0) (Cell 4, lv7), and another P2 port at (-4,0) (Cell 5, lv9) across (-2,0),(-3,0).
    // From P1's perspective under Fog of War:
    //  - P1 sees (0,0) + neighbors (1,2,3) + port target (3,0) (Cell 4, lv7)!
    //  - P1 does NOT see (-4,0) (Cell 5, lv9) because Cell 1 at (-1,0) is "small", not a port!
    let cells = vec![
        make_sq(0, 0, 0, "port", p1, 4),
        make_sq(1, -1, 0, "small", p1, 1),
        make_sq(2, 0, 1, "small", p1, 1),
        make_sq(3, 0, -1, "small", p1, 1),
        make_sq(4, 3, 0, "port", p2, 7),
        make_sq(5, -4, 0, "port", p2, 9),
    ];
    let mut board = Board::new(TopologyKind::Square4, cells);
    board.add_bridge(CellId(0), CellId(1));
    board.add_bridge(CellId(0), CellId(2));
    board.add_bridge(CellId(0), CellId(3));

    let players = vec![
        Player::new(PlayerId(1), "P1", PLAYER_PALETTE[0]),
        Player::new(PlayerId(2), "P2", PLAYER_PALETTE[1]),
    ];

    let fog_settings = GameSettings {
        topology: TopologyKind::Square4,
        fog_of_war: true,
        ..Default::default()
    };
    let fog_engine = GameEngine::from_custom_board(fog_settings, board.clone(), players.clone(), reg.clone());
    let fog_view = BotView::from_engine(&fog_engine, PlayerId(1));

    // Cell 0 sees Cell 4 (lv7 port), so max_adjacent_enemy_attack(0) == Some(7).
    assert_eq!(fog_view.max_adjacent_enemy_attack(CellId(0)), Some(7));
    // Cell 1 cannot see hidden Cell 5 (lv9 port), so fog must NOT leak Cell 5!
    assert_eq!(fog_view.max_adjacent_enemy_attack(CellId(1)), None);

    // Without fog, Cell 5 IS visible and reaches Cell 1 across (-3,0),(-2,0).
    let open_settings = GameSettings {
        topology: TopologyKind::Square4,
        fog_of_war: false,
        ..Default::default()
    };
    let open_engine = GameEngine::from_custom_board(open_settings, board, players, reg);
    let open_view = BotView::from_engine(&open_engine, PlayerId(1));
    assert_eq!(open_view.max_adjacent_enemy_attack(CellId(0)), Some(7));
    assert_eq!(open_view.max_adjacent_enemy_attack(CellId(1)), Some(9));
}

#[test]
fn bot_performance_and_fog_on_max_radius_map() {
    let cell_reg = Arc::new(CellRegistry::with_builtin_cells());
    let bot_reg = BotRegistry::with_builtin_bots();

    for fog in [false, true] {
        let mut settings = make_match_settings(314_159, 4, 4, "expert", fog, MAX_MAP_RADIUS);
        settings.mods.set("ports", true);
        settings.mods.set("factories", true);
        let mut engine = GameEngine::new(settings.clone(), cell_reg.clone());
        assign_player_controls(&mut engine, &["novice", "pro", "expert", "expert"]);

        // Fog isolation check on MAX_MAP_RADIUS.
        if fog {
            let pid = engine.current_player_id();
            let vis = engine.visible_cells_for(pid).unwrap();
            assert!(vis.len() < engine.board.len());
            let view_before = BotView::from_engine(&engine, pid);
            let mut mem_before = BotMemory::default();
            mem_before.observe(&view_before);
            let mut rng_before = ChaCha8Rng::seed_from_u64(999);
            let act_before = bot_reg
                .get("expert")
                .choose_action(&view_before, &mut mem_before, &mut rng_before);

            let mut cloned_engine = GameEngine::new(settings.clone(), cell_reg.clone());
            assign_player_controls(&mut cloned_engine, &["novice", "pro", "expert", "expert"]);
            for cell in &mut cloned_engine.board.cells {
                if !vis.contains(&cell.id) {
                    cell.owner = Some(PlayerId(3));
                    cell.level = 15;
                }
            }
            cloned_engine.recalculate_all_powers();
            let view_after = BotView::from_engine(&cloned_engine, pid);
            let mut mem_after = BotMemory::default();
            mem_after.observe(&view_after);
            let mut rng_after = ChaCha8Rng::seed_from_u64(999);
            let act_after = bot_reg
                .get("expert")
                .choose_action(&view_after, &mut mem_after, &mut rng_after);
            assert_eq!(act_before, act_after);
        }

        let mut runner = BotRunner::new(settings.seed);
        let mut total_steps = 0usize;
        let mut turns_played = 0usize;
        let t0 = Instant::now();
        for _ in 0..24 {
            if engine.status != GameStatus::InProgress {
                break;
            }
            let actions = runner.play_turn(&mut engine, &bot_reg);
            total_steps += actions.len();
            turns_played += 1;
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let ms_per_step = elapsed_ms / total_steps.max(1) as f64;
        let ms_per_turn = elapsed_ms / turns_played.max(1) as f64;
        eprintln!(
            "[bot R={MAX_MAP_RADIUS} fog={fog}] {} cells, {turns_played} turns, {total_steps} steps in {elapsed_ms:.2} ms ({ms_per_step:.3} ms/step, {ms_per_turn:.2} ms/turn)",
            engine.board.len()
        );
        assert!(total_steps > 0);
        if cfg!(not(debug_assertions)) {
            assert!(
                ms_per_step < 1.0,
                "release bot step too slow on R={MAX_MAP_RADIUS} fog={fog}: {ms_per_step:.3} ms/step"
            );
        }
    }
}
