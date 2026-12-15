use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use dimworld_core::{Engine, EngineConfig, GroupContextInput};
use dimworld_domain::{
    ActorProfile, CharacterCard, ChatFile, ChatMessage, Group, GroupGenerationMode, WorldInfoBook,
    WorldInfoEntry,
};
use dimworld_llm::{ChatRequest, ChatStream, LlmError, ModelPort};
use dimworld_store::Store;

struct NullModel;

#[async_trait]
impl ModelPort for NullModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Ok(ChatStream::new(futures_util::stream::empty()))
    }
}

fn world_book(prefix: &str, count: usize) -> WorldInfoBook {
    let mut book = WorldInfoBook::default();
    for index in 0..count {
        let uid = index as u64 + 1;
        book.entries.insert(
            uid.to_string(),
            WorldInfoEntry {
                uid,
                key: vec![format!("{prefix}-{index}")],
                content: format!(
                    "{} 世界书条目 {index}。{}",
                    prefix,
                    "这是一段用于测量提示词编译和 token 计数的固定文本。".repeat(8)
                ),
                constant: true,
                ..Default::default()
            },
        );
    }
    book
}

fn chat_with_messages(count: usize) -> ChatFile {
    let mut chat = ChatFile::default();
    for index in 0..count {
        chat.messages.push(ChatMessage::user(
            "User",
            format!(
                "第 {index} 轮用户输入：{}",
                "请沿着北境旅店的线索继续调查。".repeat(5)
            ),
        ));
        chat.messages.push(ChatMessage::assistant(
            "Lyra",
            format!(
                "第 {index} 轮回复：{}",
                "她把杯子推过来，压低声音说，雪线以北还有另一条路。".repeat(5)
            ),
        ));
    }
    chat
}

fn best_of(mut run: impl FnMut() -> usize) -> (Duration, usize) {
    let mut best = Duration::MAX;
    let mut tokens = 0;
    for _ in 0..5 {
        let start = Instant::now();
        for _ in 0..50 {
            tokens = std::hint::black_box(run());
        }
        best = best.min(start.elapsed() / 50);
    }
    (best, tokens)
}

#[test]
#[ignore = "performance probe; run explicitly with --ignored --nocapture"]
fn perf_probe() {
    let root = std::env::temp_dir().join(format!("dimworld-perf-{}", uuid::Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_world("default", &world_book("default", 120))
        .unwrap();
    let card = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        description: "北境旅店老板。".repeat(400),
        personality: "克制、警觉。".repeat(100),
        scenario: "雪夜旅店。".repeat(100),
        ..Default::default()
    };
    store.save_character_json(&card).unwrap();
    let chat = chat_with_messages(120);
    store.save_chat("lyra", "bench", &chat).unwrap();

    let engine = Engine::new(
        store.clone(),
        Arc::new(NullModel),
        EngineConfig {
            max_context: 32768,
            ..Default::default()
        },
    );

    for _ in 0..20 {
        std::hint::black_box(engine.build_context("lyra", "bench", "继续", None).unwrap());
    }
    let (single, tokens) = best_of(|| {
        engine
            .build_context("lyra", "bench", "继续", None)
            .unwrap()
            .plan
            .stats
            .total_tokens
    });
    println!("single: best_avg={single:?} tokens={tokens}");

    let mut members = Vec::new();
    for index in 0..12 {
        let id = format!("m{index}");
        members.push(id.clone());
        store
            .save_character_json(&CharacterCard {
                id: id.clone(),
                name: format!("成员{index}"),
                description: "群聊成员描述。".repeat(120),
                ..Default::default()
            })
            .unwrap();
        store
            .save_actor(&ActorProfile {
                id: id.clone(),
                display_name: format!("成员{index}"),
                faction: Some("北境商会".into()),
                ..Default::default()
            })
            .unwrap();
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        members,
        generation_mode: GroupGenerationMode::Append,
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let group_chat = chat_with_messages(40);
    store.save_group_chat("inn", "bench", &group_chat).unwrap();

    for _ in 0..10 {
        std::hint::black_box(
            engine
                .build_group_context(GroupContextInput {
                    group: &group,
                    speaker_id: "m0",
                    chat: &group_chat,
                    user_input: "继续",
                    author_note: None,
                    continue_mode: false,
                    generation_type: "normal",
                    extra_memory: &[],
                    vectorized_world_info: &[],
                    memory: None,
                    present_ids: None,
                })
                .unwrap(),
        );
    }
    let (group_time, group_tokens) = best_of(|| {
        engine
            .build_group_context(GroupContextInput {
                group: &group,
                speaker_id: "m0",
                chat: &group_chat,
                user_input: "继续",
                author_note: None,
                continue_mode: false,
                generation_type: "normal",
                extra_memory: &[],
                vectorized_world_info: &[],
                memory: None,
                present_ids: None,
            })
            .unwrap()
            .plan
            .stats
            .total_tokens
    });
    println!("group: best_avg={group_time:?} tokens={group_tokens}");

    let _ = std::fs::remove_dir_all(&root);
}
