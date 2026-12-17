#![allow(unused_imports)]
use super::*;
use dimworld_domain::{CharacterCard, ChatMessage, Group, SceneState};

pub(super) fn card(name: &str, description: &str) -> (String, CharacterCard) {
    (
        name.into(),
        CharacterCard {
            id: name.into(),
            name: name.into(),
            description: description.into(),
            ..Default::default()
        },
    )
}

pub(super) fn group() -> Group {
    Group {
        name: "夜巡".into(),
        scene_name: Some("云海山门夜巡".into()),
        scenario: Some("陆无咎发现你私藏魔修，剑鞘抵住你的后背；远处戒律堂的灯正在靠近。".into()),
        ..Default::default()
    }
}

pub(super) fn user(text: &str) -> ChatMessage {
    ChatMessage::user("玩家", text)
}

pub(super) fn actor(name: &str, text: &str) -> ChatMessage {
    ChatMessage::assistant(name, text)
}

#[path = "tests/part1.rs"]
mod part1;
#[path = "tests/part2.rs"]
mod part2;
#[path = "tests/part3.rs"]
mod part3;
#[path = "tests/part4.rs"]
mod part4;
