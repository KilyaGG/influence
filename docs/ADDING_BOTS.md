# Как добавить новый тип бота (`BotBehavior`)

Архитектура `influence-core` позволяет добавлять новые типы ботов (уровни сложности или уникальные стили ИИ) по тому же паттерну реестра, что и типы клеток (`CellBehavior` + `CellRegistry`), без изменения игрового движка, UI настроек и HUD.

## Гарантия честности при «Тумане войны»

Боты **никогда** не получают доступ к полному `Board` или `GameEngine`. В метод `choose_action` передаётся только:
- `view: &BotView<'_>` — снимок графа, содержащий **исключительно** клетки, видимые данному боту на текущий момент, а при `fog_of_war == true` скрывающий даже рейтинг силы (`known_power: None`) других игроков;
- `memory: &mut BotMemory` — память бота, автоматически обновляемая только из `view.cells`;
- `rng: &mut ChaCha8Rng` — детерминированный генератор случайных чисел.

## Шаг 1. Создайте файл поведения бота

Создайте файл, например `crates/influence-core/src/bots/aggressive.rs`:

```rust
use rand_chacha::ChaCha8Rng;

use influence_core::{BotAction, BotBehavior, BotMemory, BotView, TurnPhase};

pub struct AggressiveBot;

impl BotBehavior for AggressiveBot {
    fn kind_id(&self) -> &'static str {
        "aggressive"
    }

    fn display_name(&self) -> &'static str {
        "Агрессор"
    }

    fn description(&self) -> &'static str {
        "Всегда приоритетно атакует соседних врагов."
    }

    fn difficulty_rank(&self) -> u32 {
        4
    }

    fn choose_action(
        &self,
        view: &BotView<'_>,
        _memory: &mut BotMemory,
        _rng: &mut ChaCha8Rng,
    ) -> BotAction {
        match view.phase {
            TurnPhase::Expand => {
                // Выбираем атаку из view.legal_attacks(), где эффективная сила выше защиты цели.
                for (from_id, to_id) in view.legal_attacks() {
                    if let (Some(from), Some(to)) = (view.get(from_id), view.get(to_id)) {
                        let atk = from.level as i32 + from.attack_bonus;
                        let def = to.level as i32 + to.defense_bonus;
                        if (to.owner.is_none() && to.level == 0) || atk > def {
                            return BotAction::Attack {
                                from: from_id,
                                to: to_id,
                            };
                        }
                    }
                }
                BotAction::AdvancePhase
            }
            TurnPhase::Upgrade => {
                if let Some(&cid) = view.upgradeable_cells().first() {
                    BotAction::Upgrade { cell: cid, steps: 1 }
                } else {
                    BotAction::AdvancePhase
                }
            }
        }
    }
}
```

## Шаг 2. Зарегистрируйте бота

В `crates/influence-core/src/bots/mod.rs`:
1. Подключите модуль: `pub mod aggressive;`
2. Зарегистрируйте его в `register_builtins`:
   ```rust
   registry.register(aggressive::AggressiveBot);
   ```

После регистрации новый тип бота автоматически появится в списке выбора **«Тип и сложность ботов»** в окне настроек игры.

## Шаг 3. Напишите юнит-тест

Добавьте тест в `crates/influence-core/tests/bot_tests.rs`, проверив:
1. регистрацию в `BotRegistry` и корректное завершение матча через `BotRunner`;
2. неизменность `BotView` и выбора хода при изменении клеток за пределами тумана войны.
