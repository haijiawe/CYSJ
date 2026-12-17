#![allow(unused_imports)]
use super::*;
use dimworld_domain::WorldInfoBook;

pub(super) fn card() -> CharacterCard {
    CharacterCard {
        id: "seraphina".into(),
        name: "Seraphina".into(),
        description: "A knight of the silver dawn.".into(),
        personality: "Calm, loyal.".into(),
        scenario: "A Dimworld at midnight.".into(),
        mes_example: "<START>\n{{user}}: Hello.\n{{char}}: Well met, traveler.".into(),
        ..Default::default()
    }
}

pub(super) fn settings() -> PromptSettings {
    PromptSettings {
        max_context: 2048,
        reserved_tokens: 256,
        ..Default::default()
    }
}

mod activation;
mod advanced;
mod basic;
mod scheduling;
mod world_info;
