# Как добавить новый вид клетки (`CellBehavior`)

Архитектура `influence-core` позволяет добавлять новые типы клеток с уникальными правилами без изменения основного игрового цикла и рендерера.

## Шаг 1. Создайте файл поведения

Создайте файл, например `crates/influence-core/src/behaviors/vampire.rs`:

```rust
use crate::cell::{
    Cell, CellBadge, CellBehavior, CellContext, CellEffect, CellShape, CellVisualStyle,
};
use crate::types::{ColorRgb, PlayerId};

/// Пример новой клетки: "Вампир" — при захвате даёт новому владельцу +2 очка апгрейда.
pub struct VampireCell;

impl CellBehavior for VampireCell {
    fn kind_id(&self) -> &'static str {
        "vampire"
    }

    fn display_name(&self) -> &'static str {
        "Вампир"
    }

    fn description(&self) -> &'static str {
        "Даёт +1 к атаке и +2 очка апгрейда при захвате."
    }

    fn max_level(&self, _cell: &Cell) -> u32 {
        10
    }

    fn initial_level(&self) -> u32 {
        3
    }

    // Если хотите включать/выключать этот тип в меню модов:
    fn required_mod(&self) -> Option<&'static str> {
        Some("vampire_cells")
    }

    fn spawn_weight(&self) -> f32 {
        3.0
    }

    fn allow_player_spawn(&self) -> bool {
        false
    }

    fn attack_bonus(&self, _cell: &Cell, _ctx: &CellContext<'_>) -> i32 {
        1
    }

    fn visual_style(&self, _cell: &Cell) -> CellVisualStyle {
        CellVisualStyle {
            shape: CellShape::Diamond,
            scale: 1.05,
            accent_ring: Some(ColorRgb::new(255, 60, 120)),
            badge: CellBadge::Star,
            glow_boost: 0.3,
        }
    }

    fn on_captured(
        &self,
        cell: &Cell,
        _old_owner: Option<PlayerId>,
        new_owner: PlayerId,
        _ctx: &CellContext<'_>,
    ) -> Vec<CellEffect> {
        vec![
            CellEffect::GrantUpgradePoints {
                player: new_owner,
                amount: 2,
            },
            CellEffect::EmitPulse {
                cell: cell.id,
                color: ColorRgb::new(255, 60, 120),
            },
        ]
    }
}
```

## Шаг 2. Зарегистрируйте клетку

В `crates/influence-core/src/behaviors/mod.rs`:
1. Подключите модуль: `pub mod vampire;`
2. Зарегистрируйте в `register_builtins`:
   ```rust
   registry.register(vampire::VampireCell);
   ```
3. (Опционально) Если задали `required_mod() -> Some("vampire_cells")`, добавьте запись в `BUILTIN_MODS`, и переключатель автоматически появится в окне **Настройки и моды**!

## Шаг 3. Хранение собственного состояния на клетке

Если новой клетке нужны таймеры, заряды или счётчики (например, «перезарядка раз в 2 хода»), используйте `cell.custom_data: BTreeMap<String, i64>` и возвращайте `CellEffect::SetCustomData { target, key, value }` из `on_turn_start` / `on_turn_end`. Поле автоматически сериализуется в сохранениях.

## Доступные хуки и свойства `CellBehavior`

- Параметры баланса: `max_level`, `initial_level`, `upgrade_cost`, `can_be_upgraded`, `can_attack`, `attack_bonus`, `defense_bonus`, `power_contribution`, `visibility_radius`.
- Генерация мира: `required_mod`, `spawn_weight`, `allow_player_spawn`.
- Событийные хуки: `on_turn_start`, `on_turn_end`, `on_captured`, `on_upgraded`.
- Доступные эффекты (`CellEffect`): `ModifyLevel`, `GrantUpgradePoints`, `SetCustomData`, `AddBridge`, `RemoveBridge`, `EmitPulse`.

## Шаг 4. Напишите юнит-тест

Добавьте тест в `crates/influence-core/tests/core_tests.rs`, чтобы убедиться, что новая механика работает корректно в отрыве от графики.
