pub mod factory;
pub mod fortress;
pub mod port;
pub mod standard;
pub mod upgrade_tower;

use crate::cell::CellRegistry;

/// Metadata describing an optional mod toggle shown in the Settings UI.
#[derive(Copy, Clone, Debug)]
pub struct ModDescriptor {
    pub id: &'static str,
    pub name_ru: &'static str,
    pub description_ru: &'static str,
}

/// All built-in optional cell packs / rule mods.
pub const BUILTIN_MODS: [ModDescriptor; 5] = [
    ModDescriptor {
        id: "big_cells",
        name_ru: "Мега-клетки (18 ур.)",
        description_ru: "Добавляет редкие пятиугольные клетки с лимитом 18",
    },
    ModDescriptor {
        id: "upgrade_towers",
        name_ru: "Башни апгрейда",
        description_ru: "Усиливают соседние союзные клетки на +1 в начале хода",
    },
    ModDescriptor {
        id: "fortresses",
        name_ru: "Крепости (+2 защита)",
        description_ru: "Укреплённые клетки с бонусом +2 к обороне",
    },
    ModDescriptor {
        id: "ports",
        name_ru: "Порты (прыжок через пустоту)",
        description_ru: "Позволяют атаковать через смежные дыры пустоты",
    },
    ModDescriptor {
        id: "factories",
        name_ru: "Заводы (+2..+5 очков)",
        description_ru: "Дают бонус к очкам прокачки, но захватываются любым уровнем",
    },
];

/// Registers all built-in cell types in `registry`.
pub fn register_builtins(registry: &mut CellRegistry) {
    registry.register(standard::SmallCell);
    registry.register(standard::MediumCell);
    registry.register(standard::BigCell);
    registry.register(upgrade_tower::UpgradeTowerCell);
    registry.register(fortress::FortressCell);
    registry.register(port::PortCell);
    registry.register(factory::FactoryCell);
}
