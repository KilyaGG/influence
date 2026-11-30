# Архитектура проекта Influence

## 1. Структура крейтов

```
influence-desktop (bin) ──┐
                          ├──► influence-app (рендер, камера, ввод, UI, сохранения)
influence-android (cdylib)┘           │
                                      ▼
                               influence-core (чистая симуляция, граф, мапген, правила)
```

### `influence-core`
Не зависит от графического API или операционной системы:
- `types.rs` — идентификаторы `CellId`, `PlayerId`, ограничения радиуса (`MIN_MAP_RADIUS = 4`, `MAX_MAP_RADIUS = 30`), настройки `GameSettings`, события `GameEvent`, палитра `PLAYER_PALETTE`.
- `topology.rs` — трейт `GridTopology` и реализации `HexTopology`, `SquareTopology` (`Square4`/`Square8`), `TriangularTopology`.
- `cell.rs` — структура `Cell`, трейт `CellBehavior`, декларативные эффекты `CellEffect`, плотно индексируемый реестр `CellRegistry`.
- `behaviors/` — встроенные реализации клеток (`SmallCell`, `MediumCell`, `BigCell`, `UpgradeTowerCell`, `FortressCell`, `PortCell`, `FactoryCell`).
- `bot.rs` — расширяемая система ИИ: `BotKindId`, `PlayerControl`, изолированное под туман войны представление `BotView` (с плотным индексом, таблицей входящих портов и плоским BFS `BotDistMap`), память `BotMemory`, трейт `BotBehavior`, реестр `BotRegistry` и детерминированный `BotRunner` (с инкрементальным кэшем фазы апгрейда).
- `bots/` — встроенные сложности ботов (`NoviceBot` / `novice`, `ProBot` / `pro`, `ExpertBot` / `expert`).
- `board.rs` — графовое поле `Board` с ленивым `#[serde(skip)]` кэшем геометрии (список рёбер `edges_cached`, `occupied_coords_cached`, `port_reachable_cells_cached`, пространственная сетка `SpatialGrid` для быстрого `find_cell_at` и `query_aabb`), BFS, поиск компонент связности, расчёт тумана войны.
- `mapgen.rs` — детерминированный `Perlin2D` / fBm шум с масштабированием под большие радиусы, формы карт (включая `Islands`), соединение островов через Multi-Source BFS, честная расстановка игроков.
- `engine.rs` — `GameEngine`: обработка кликов/атак/апгрейдов, смена фаз и ходов, применение `CellEffect`, однопроходный расчёт сил/поражений/победы и ревизионный кэш (`visible_cells_for_cached`, `actionable_cells_cached`, `valid_attack_targets_cached`, `player_cell_counts_cached`).
- `save.rs` — сериализуемый снимок `SaveData`.

### `influence-app`
Единый клиентский слой на Macroquad 0.4.16 (работает идентично на Windows/Linux/macOS и Android):
- `assets.rs` — встроенный через `include_bytes!` шрифт `CascadiaMono.ttf` с поддержкой кириллицы.
- `camera.rs` — плавная камера `GameCamera` (`min_zoom = 4.0`) с быстрой прямой проекцией `project_world_to_screen` и расчётом видимого AABB `visible_world_bounds`.
- `renderer.rs` — батчевый 4-проходный неоновый рендерер `BoardRenderer` с frustum culling через пространственную сетку `Board` и трёхуровневым LOD (`Close`/`Medium`/`Far`):
  1. Внешние полигональные ореолы (интенсивность зависит от `level / max_level`).
  2. Градиентные светящиеся мостики между соседними клетками (плюс подсветка легальных атак и маршрутов портов).
  3. Гранёные (beveled) внутренние многоугольники клеток, спецификаторы типов (`accent_ring`, `badge`), кольца выделения.
  4. Чёткие цифры уровня (с кэшем метрик текста) и всплывающий текст VFX в экранных координатах.
- `input.rs` — унифицированный ввод (мультитач pinch-to-zoom, 1-пальцевое перетаскивание, долгое нажатие `0.45s`, колесо мыши, правая/средняя кнопка, горячие клавиши).
- `ui/` — меню, настройки/моды, игровой HUD (индикатор фазы, шкала доминирования, инспектор клетки, пауза, победа) и визуальный редактор карт.

## 2. Поток данных во время хода

```
InputController ──(TapWorld / LongPressWorld)──► Board::find_cell_at
                                                        │
                                                        ▼
                                            GameEngine::click_cell / upgrade_cell_max
                                                        │
                         ┌──────────────────────────────┴───────────────────────────┐
                         ▼                                                          ▼
            Обновление Board/Players                                    Генерация Vec<GameEvent>
            (в т.ч. через Vec<CellEffect>)                                          │
                                                                                    ▼
                                                                           VfxState::ingest_events
                                                                          (пульсации, всплывающие +N)
```

## 3. Связка Rust + Kotlin на Android

На Android `miniquad` (бэкенд Macroquad) работает через два Java/Kotlin класса:
- `android/app/src/main/java/quad_native/QuadNative.java` — объявляет `native` методы в пакете `quad_native`, к которым привязываются JNI-функции внутри `miniquad`.
- `android/app/src/main/java/com/influence/game/MainActivity.kt` — загружает `System.loadLibrary("influence_android")`, создаёт `QuadSurface` (`SurfaceView`), пробрасывает lifecycle (`onCreate`, `onResume`, `onPause`, `onDestroy`) и события касаний/клавиш в `QuadNative`.
- `crates/influence-android/src/lib.rs` — экспортирует `#[no_mangle] pub extern "C" fn quad_main()`, который запускает `influence_app::run_app()`.
