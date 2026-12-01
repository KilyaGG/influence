pub mod assets;
pub mod camera;
pub mod input;
pub mod renderer;
pub mod storage;
pub mod theme;
pub mod ui;

use std::sync::Arc;

use influence_core::{
    BotAction, BotRegistry, BotRunner, CellRegistry, GameEngine, GameEvent, GameSettings,
    GameStatus, PlayerId, Vec2f,
};
use macroquad::prelude::*;

fn next_random_seed() -> u64 {
    (macroquad::rand::gen_range(1000_i32, 999_999_i32) as u64)
        ^ ((get_time() * 1_000_000.0) as u64)
}

use crate::assets::AppAssets;
use crate::camera::GameCamera;
use crate::input::{InputAction, InputController};
use crate::renderer::{BoardRenderer, VfxState};
use crate::theme::{hud_scale, is_mobile, BG_VOID};
use crate::ui::hud::{draw_hud, HudAction};
use crate::ui::map_editor::{EditorAction, MapEditorState};
use crate::ui::menu::{MenuAction, MenuScreen};
use crate::ui::settings::{SettingsAction, SettingsScreen};

enum AppScreen {
    MainMenu,
    Settings(Box<SettingsScreen>),
    Playing {
        engine: Box<GameEngine>,
        camera: GameCamera,
        input: InputController,
        renderer: BoardRenderer,
        vfx: VfxState,
        pause_open: bool,
        bot_runner: BotRunner,
        bot_step_timer: f32,
        last_human_id: Option<PlayerId>,
    },
    MapEditor(Box<MapEditorState>),
}

pub fn window_conf() -> Conf {
    #[cfg(target_os = "android")]
    let sample_count = 2;
    #[cfg(not(target_os = "android"))]
    let sample_count = 4;

    Conf {
        window_title: "Influence".to_owned(),
        window_width: 1280,
        window_height: 780,
        window_resizable: true,
        high_dpi: true,
        sample_count,
        ..Default::default()
    }
}

pub async fn run_app() {
    let assets = AppAssets::load();
    let registry = Arc::new(CellRegistry::with_builtin_cells());
    let bot_registry = Arc::new(BotRegistry::with_builtin_bots());
    let mut settings = storage::load_settings();
    let mut has_save = storage::has_save();
    let mut menu_screen = MenuScreen::new(registry.clone(), bot_registry.clone());
    let mut screen = AppScreen::MainMenu;
    let mut toast: Option<(String, f32)> = None;

    loop {
        let dt = get_frame_time().min(0.05);
        let time = get_time() as f32;
        clear_background(BG_VOID);

        if let Some((_, ttl)) = &mut toast {
            *ttl -= dt;
            if *ttl <= 0.0 {
                toast = None;
            }
        }

        let mut next_screen: Option<AppScreen> = None;

        match &mut screen {
            AppScreen::MainMenu => {
                match menu_screen.draw(&assets.font, has_save, &settings, time) {
                    MenuAction::None => {}
                    MenuAction::PlayNew => {
                        let mut match_settings = settings.clone();
                        match_settings.seed = next_random_seed();
                        next_screen = Some(start_playing(
                            GameEngine::new(match_settings, registry.clone()),
                        ));
                    }
                    MenuAction::ContinueSave => {
                        if let Ok(save) = storage::load_game() {
                            if let Ok(engine) = GameEngine::from_save_data(save, registry.clone()) {
                                next_screen = Some(start_playing(engine));
                            }
                        }
                    }
                    MenuAction::OpenSettings => {
                        next_screen = Some(AppScreen::Settings(Box::new(SettingsScreen::new(
                            &settings,
                            registry.clone(),
                            bot_registry.clone(),
                        ))));
                    }
                    MenuAction::OpenEditor => {
                        next_screen = Some(AppScreen::MapEditor(Box::new(MapEditorState::new(
                            settings.clone(),
                            registry.clone(),
                        ))));
                    }
                    MenuAction::Quit => break,
                }
            }
            AppScreen::Settings(settings_screen) => {
                match settings_screen.draw(&mut settings, &assets.font, time) {
                    SettingsAction::None => {}
                    SettingsAction::SaveAndBack => {
                        let _ = storage::save_settings(&settings);
                        next_screen = Some(AppScreen::MainMenu);
                    }
                    SettingsAction::SaveAndPlay => {
                        let _ = storage::save_settings(&settings);
                        let mut match_settings = settings.clone();
                        match_settings.seed = next_random_seed();
                        next_screen = Some(start_playing(
                            GameEngine::new(match_settings, registry.clone()),
                        ));
                    }
                }
            }
            AppScreen::Playing {
                engine,
                camera,
                input,
                renderer,
                vfx,
                pause_open,
                bot_runner,
                bot_step_timer,
                last_human_id,
            } => {
                camera.update(dt);
                vfx.update(dt);

                let perspective_player = resolve_perspective(engine, last_human_id);
                renderer.render_engine_board_for_perspective(
                    engine,
                    camera,
                    vfx,
                    &assets.board_font,
                    time,
                    perspective_player,
                );

                let toast_view = toast
                    .as_ref()
                    .map(|(msg, ttl)| (msg.as_str(), (*ttl).min(1.0)));
                let hud = draw_hud(
                    engine,
                    camera,
                    &bot_registry,
                    perspective_player,
                    &assets.font,
                    toast_view,
                    pause_open,
                );

                match hud.action {
                    HudAction::None => {}
                    HudAction::OpenMenu => {
                        has_save = storage::has_save();
                        next_screen = Some(AppScreen::MainMenu);
                    }
                    HudAction::SaveGame => {
                        if storage::save_game(&engine.to_save_data()).is_ok() {
                            has_save = true;
                            toast = Some(("Игра сохранена".to_string(), 2.0));
                        } else {
                            toast = Some(("Ошибка сохранения".to_string(), 2.0));
                        }
                    }
                    HudAction::SaveAndExit => {
                        if storage::save_game(&engine.to_save_data()).is_ok() {
                            has_save = true;
                            next_screen = Some(AppScreen::MainMenu);
                        } else {
                            has_save = storage::has_save();
                            toast = Some(("Ошибка сохранения".to_string(), 2.0));
                        }
                    }
                    HudAction::FocusCurrentPlayer => {
                        if !engine.is_current_player_bot() {
                            center_on_active_player(engine, camera);
                        }
                    }
                    HudAction::AdvancePhase => {
                        if !engine.is_current_player_bot() {
                            engine.advance_phase();
                        }
                    }
                    HudAction::PlayAgain => {
                        let mut match_settings: GameSettings = settings.clone();
                        match_settings.seed = next_random_seed();
                        next_screen = Some(start_playing(
                            GameEngine::new(match_settings, registry.clone()),
                        ));
                    }
                }

                if next_screen.is_none() {
                    let act = input.process(camera, dt, hud.consumed_pointer || *pause_open);
                    let is_bot_turn = engine.is_current_player_bot();
                    match act {
                        InputAction::None => {}
                        InputAction::TapWorld(wp) => {
                            if !is_bot_turn {
                                if let Some(cid) =
                                    engine.board.find_cell_at(Vec2f::new(wp.x, wp.y), 0.44)
                                {
                                    engine.click_cell(cid);
                                }
                            }
                        }
                        InputAction::LongPressWorld(wp) => {
                            if !is_bot_turn {
                                if let Some(cid) =
                                    engine.board.find_cell_at(Vec2f::new(wp.x, wp.y), 0.44)
                                {
                                    engine.upgrade_cell_max(cid);
                                }
                            }
                        }
                        InputAction::AdvancePhase => {
                            if !*pause_open && !is_bot_turn {
                                engine.advance_phase();
                            }
                        }
                        InputAction::ToggleMenu => {
                            *pause_open = !*pause_open;
                        }
                        InputAction::CenterCamera => {
                            center_on_perspective(engine, camera, perspective_player);
                        }
                        InputAction::QuickSave => {
                            if storage::save_game(&engine.to_save_data()).is_ok() {
                                has_save = true;
                                toast = Some(("Игра сохранена".to_string(), 2.0));
                            }
                        }
                    }

                    let mut view_visible =
                        perspective_player.and_then(|pid| engine.visible_cells_for_cached(pid));
                    let events = engine.drain_events();
                    if !events.is_empty() {
                        let turn_switched = events
                            .iter()
                            .any(|e| matches!(e, GameEvent::TurnChanged { .. }));
                        vfx.ingest_events_filtered(&events, &engine.board, view_visible.as_deref());
                        if turn_switched {
                            if engine.is_current_player_bot() {
                                *bot_step_timer = 0.25;
                            } else {
                                center_on_active_player(engine, camera);
                            }
                        }
                    }

                    if !*pause_open
                        && engine.status == GameStatus::InProgress
                        && engine.is_current_player_bot()
                    {
                        *bot_step_timer -= dt;
                        let mut hidden_budget = 24usize;
                        let bot_frame_start = get_time();
                        while *bot_step_timer <= 0.0
                            && hidden_budget > 0
                            && (get_time() - bot_frame_start) < 0.004
                        {
                            if engine.status != GameStatus::InProgress
                                || !engine.is_current_player_bot()
                            {
                                break;
                            }
                            let Some(action) = bot_runner.step_active_bot(engine, &bot_registry)
                            else {
                                break;
                            };
                            let bot_events = engine.drain_events();
                            let active_perspective = resolve_perspective(engine, last_human_id);
                            view_visible = active_perspective
                                .and_then(|pid| engine.visible_cells_for_cached(pid));
                            if !bot_events.is_empty() {
                                vfx.ingest_events_filtered(
                                    &bot_events,
                                    &engine.board,
                                    view_visible.as_deref(),
                                );
                            }

                            let turn_switched = bot_events
                                .iter()
                                .any(|e| matches!(e, GameEvent::TurnChanged { .. }));
                            if turn_switched {
                                let all_bots_alive = engine
                                    .players
                                    .iter()
                                    .filter(|p| p.alive)
                                    .all(|p| p.is_bot());
                                if !engine.is_current_player_bot() {
                                    *last_human_id = Some(engine.current_player_id());
                                    center_on_active_player(engine, camera);
                                    *bot_step_timer = 0.25;
                                    break;
                                } else if all_bots_alive {
                                    center_on_active_player(engine, camera);
                                    *bot_step_timer = 0.25;
                                    break;
                                } else {
                                    *bot_step_timer = if engine.board.len() > 600 {
                                        0.10
                                    } else {
                                        0.22
                                    };
                                    break;
                                }
                            }

                            let action_visible = match &view_visible {
                                None => true,
                                Some(vis) => match action {
                                    BotAction::Attack { from, to } => {
                                        vis.contains(&from) || vis.contains(&to)
                                    }
                                    BotAction::Upgrade { cell, .. } => vis.contains(&cell),
                                    BotAction::AdvancePhase => false,
                                },
                            };

                            if action_visible {
                                let n_cells = engine.board.len();
                                let upg_pts = engine.current_player().upgrade_points;
                                let pace = if n_cells > 900 || upg_pts > 40 {
                                    0.35
                                } else if n_cells > 300 || upg_pts > 16 {
                                    0.60
                                } else {
                                    1.0
                                };
                                *bot_step_timer = match action {
                                    BotAction::Attack { .. } => 0.18 * pace,
                                    BotAction::Upgrade { .. } => 0.09 * pace,
                                    BotAction::AdvancePhase => 0.20 * pace,
                                };
                                break;
                            } else {
                                hidden_budget -= 1;
                            }
                        }
                    }
                }
            }
            AppScreen::MapEditor(editor) => {
                match editor.update_and_draw(&assets.font, &assets.board_font, dt, time) {
                    EditorAction::None => {}
                    EditorAction::BackToMenu => {
                        next_screen = Some(AppScreen::MainMenu);
                    }
                    EditorAction::PlayBoard(engine) => {
                        next_screen = Some(start_playing(*engine));
                    }
                }
            }
        }

        if let Some(ns) = next_screen {
            screen = ns;
        }

        next_frame().await;
    }
}

fn start_playing(engine: GameEngine) -> AppScreen {
    let mut camera = GameCamera::default();
    let (bmin, bmax) = engine.board.bounds();
    camera.fit_bounds(bmin, bmax);
    let last_human_id = engine
        .players
        .iter()
        .find(|p| p.alive && !p.is_bot())
        .map(|p| p.id);
    if !engine.settings.fog_of_war || !engine.is_current_player_bot() || last_human_id.is_none() {
        let focus_pid = last_human_id.unwrap_or_else(|| engine.current_player_id());
        focus_player_territory(&engine, &mut camera, focus_pid, false);
    }
    camera.snap();

    let bot_runner = BotRunner::new(engine.settings.seed);
    AppScreen::Playing {
        engine: Box::new(engine),
        camera,
        input: InputController::default(),
        renderer: BoardRenderer::new(),
        vfx: VfxState::default(),
        pause_open: false,
        bot_runner,
        bot_step_timer: 0.25,
        last_human_id,
    }
}

fn resolve_perspective(engine: &GameEngine, last_human_id: &mut Option<PlayerId>) -> Option<PlayerId> {
    if !engine.settings.fog_of_war {
        return None;
    }
    if !engine.is_current_player_bot() && engine.current_player().alive {
        *last_human_id = Some(engine.current_player_id());
        return Some(engine.current_player_id());
    }
    if let Some(hid) = *last_human_id {
        if engine.player_by_id(hid).is_some_and(|p| p.alive) {
            return Some(hid);
        }
    }
    let next_human = engine
        .players
        .iter()
        .find(|p| p.alive && !p.is_bot())
        .map(|p| p.id);
    *last_human_id = next_human;
    Some(next_human.unwrap_or_else(|| engine.current_player_id()))
}

fn focus_player_territory(
    engine: &GameEngine,
    camera: &mut GameCamera,
    pid: PlayerId,
    smooth: bool,
) {
    if let Some((min, max)) = engine.board.player_bounds(pid) {
        let max_auto_zoom = if is_mobile() {
            82.0 * (hud_scale() * 0.72).max(1.0)
        } else {
            82.0
        };
        camera.focus_bounds(min, max, max_auto_zoom, smooth);
    }
}

fn center_on_perspective(
    engine: &GameEngine,
    camera: &mut GameCamera,
    perspective_player: Option<PlayerId>,
) {
    let pid = perspective_player.unwrap_or_else(|| engine.current_player_id());
    focus_player_territory(engine, camera, pid, true);
}

fn center_on_active_player(engine: &GameEngine, camera: &mut GameCamera) {
    let pid = engine.current_player_id();
    focus_player_territory(engine, camera, pid, true);
}
