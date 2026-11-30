# AGENTS.md — Guide for AI Coding Agents

This repository implements **Influence**, a tactical node-capture strategy game written in Rust (Desktop + Android).

## Workspace Map

| Crate / Path | Role | Dependencies Rule |
|---|---|---|
| `crates/influence-core` | Pure deterministic game rules, graph topologies, procedural mapgen, extensible cell behaviors, save/load schema | **Zero UI/OS/graphics dependencies** (`serde`, `serde_json`, `rand`, `rand_chacha` only) |
| `crates/influence-app` | Shared Macroquad renderer, camera, unified mouse+touch input, dark-glass UI (Menu, Settings, HUD, Map Editor), JSON storage | Depends on `influence-core`, `macroquad`, `serde*`, `rand` |
| `crates/influence-desktop` | Thin desktop binary entry (`#[macroquad::main]`) | Depends on `influence-app`, `macroquad` |
| `crates/influence-android` | `cdylib` exporting `#[no_mangle] pub extern "C" fn quad_main()` for Android JNI | Depends on `influence-app`, `macroquad` |
| `android/` | Kotlin + Gradle Android project (`MainActivity.kt` + `quad_native/QuadNative.java`) | Loads `libinfluence_android.so` from `src/main/jniLibs/` |
| `assets/fonts/CascadiaMono.ttf` | Embedded Cyrillic-capable TTF font (`include_bytes!`) | Loaded at startup in `influence-app/src/assets.rs` |
| `docs/` | Detailed architecture, rules, cell-authoring, worldgen, and Android build guides | Keep updated when core contracts change |

## Critical Architectural Invariants

1. **Never hardcode grid offsets in gameplay or rendering.**
   - All adjacency is stored on `Board` (`board.neighbors(cell_id)`, `board.edges()`).
   - Cell geometry comes from `LatticeNode` (`polygon_sides`, `polygon_rotation`, `halo_sides`, `halo_rotation`) and `CellVisualStyle`.
2. **Keep `influence-core` headless and pure.**
   - Never import `macroquad` or filesystem APIs inside `influence-core`.
   - All rules must remain unit-testable via `cargo test -p influence-core`.
3. **Add new cell types via `CellBehavior` + `CellRegistry`.**
   - Implement `influence_core::CellBehavior` in `crates/influence-core/src/behaviors/<name>.rs`.
   - Register it in `behaviors::register_builtins`.
   - Emit `CellEffect` values from hooks (`on_turn_start`, `on_turn_end`, `on_captured`, `on_upgraded`) instead of mutating `Board` directly; `GameEngine::apply_effects` handles mutation and emits `GameEvent`s for VFX.
4. **Always pass `&assets.font` to Macroquad text calls.**
   - Macroquad's built-in bitmap font lacks Cyrillic glyphs; every UI label in Russian must use `TextParams { font: Some(&font), .. }` or helpers in `influence-app/src/theme.rs`.
5. **Maintain camera coordinate consistency.**
   - `GameCamera::to_macroquad_camera()` uses positive `zoom.y` (`2.0 * zoom / screen_height()`) because Macroquad's `Camera2D::matrix()` applies `-1.0` Y-inversion for screen rendering, so world `+Y` maps downward. `GameCamera::screen_to_world` and `world_to_screen` delegate directly to `Camera2D`'s projection methods, and level numbers are rendered in screen space after `set_default_camera()`.
6. **Keep Android JNI entry intact.**
   - `influence-android` must expose `#[no_mangle] pub extern "C" fn quad_main()`, and `QuadNative.java` must stay in `package quad_native`.

## Quick Lookup: Where to Edit

- **Add a new cell type**: `crates/influence-core/src/behaviors/` -> register in `behaviors/mod.rs` (+ optionally add mod toggle to `BUILTIN_MODS`). See `docs/ADDING_CELL_TYPES.md`.
- **Add a new grid topology**: `crates/influence-core/src/types.rs` (`TopologyKind`) + `crates/influence-core/src/topology.rs` (`GridTopology` impl + `topology_for`).
- **Adjust map generation / shapes**: `crates/influence-core/src/mapgen.rs`.
- **Change combat / power / turn phase rules**: `crates/influence-core/src/engine.rs` & `player.rs`.
- **Modify neon cells, bridges, halos, or VFX**: `crates/influence-app/src/renderer.rs`.
- **Edit menus, HUD, settings, or map editor UI**: `crates/influence-app/src/ui/`.
- **Touch / mouse / keyboard controls**: `crates/influence-app/src/input.rs`.

## Verification Commands

```bash
cargo test --workspace
cargo build --workspace
```
