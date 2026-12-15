//! 宿主路径基准：只测 Rust 侧的加载、提示词编译、落盘，不访问网络。
//!
//! 用法：`cargo run --release -p bench-host -- <轮数> <历史消息数...>`
//! 对每个历史长度同时跑两条路径，输出 JSON：
//! - `old`：每轮 load + build + commit_user_as + commit_assistant（整文件重写两次）
//! - `new`：每轮 load + build + 追加用户行 + 追加回复行（O(1) 落盘）

use std::sync::Arc;
use std::time::Instant;

use dimworld_core::{ChatContextInput, Engine, EngineConfig};
use dimworld_domain::{ChatFile, ChatMessage, MemoryBundle};
use dimworld_llm::{ChatRequest, ChatStream, LlmError, ModelPort};
use dimworld_store::Store;

struct NullModel;

#[async_trait::async_trait]
impl ModelPort for NullModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Ok(ChatStream::new(futures_util::stream::empty()))
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx]
}

fn stats(values: &[f64]) -> serde_json::Value {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let sum: f64 = sorted.iter().sum();
    serde_json::json!({
        "p50_us": percentile(&sorted, 0.5),
        "p95_us": percentile(&sorted, 0.95),
        "avg_us": if sorted.is_empty() { 0.0 } else { sum / sorted.len() as f64 },
        "max_us": sorted.last().copied().unwrap_or(0.0),
    })
}

fn seed_message(i: usize) -> ChatMessage {
    // 贴近真实对话：用户一句动作，角色一句短回复，约 30 字。
    if i.is_multiple_of(2) {
        ChatMessage::user("User", "（往火里添柴）他是怎么死的？")
    } else {
        ChatMessage::assistant("Seraphina", "（摇了摇头）没死。（声音很低）比那更糟。")
    }
}

fn seed(store: &Store, chat_id: &str, history: usize) {
    let mut chat = ChatFile::default();
    for i in 0..history {
        chat.messages.push(seed_message(i));
    }
    store.save_chat("Seraphina", chat_id, &chat).expect("seed");
}

fn write_card(store: &Store) {
    let card = serde_json::json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": "Seraphina",
            "description": "旅店老板娘，说话简短。",
            "personality": "温和但警惕",
            "scenario": "雨夜旅店",
            "first_mes": "欢迎，旅人。",
            "mes_example": "<START>",
            "creator_notes": "",
            "system_prompt": "",
            "post_history_instructions": "",
            "alternate_greetings": [],
            "character_book": null,
            "tags": [],
            "creator": "bench",
            "character_version": "1.0",
            "extensions": {}
        }
    });
    std::fs::write(
        store.characters_dir().join("Seraphina.json"),
        serde_json::to_vec_pretty(&card).unwrap(),
    )
    .expect("card");
}

const USER_LINE: &str = "（把钥匙放在桌上）是这把吗？";
const REPLY_LINE: &str = "（抬眼）你从哪拿的。";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let turns: usize = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(100);
    let histories: Vec<usize> = args.iter().skip(2).filter_map(|v| v.parse().ok()).collect();
    let histories = if histories.is_empty() {
        vec![200]
    } else {
        histories
    };

    let root = std::env::temp_dir().join(format!("dimworld-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = Store::new(&root).expect("store");
    write_card(&store);
    let engine = Engine::new(store.clone(), Arc::new(NullModel), EngineConfig::default());
    let memory = MemoryBundle::default();

    let mut report = Vec::new();
    for &history in &histories {
        seed(&store, "old", history);
        seed(&store, "new", history);

        // 预热：tiktoken 单例、首次文件读缓存。
        for chat_id in ["old", "new"] {
            for _ in 0..3 {
                let warm = store.load_chat("Seraphina", chat_id).unwrap();
                let _ = engine
                    .build_context_from_chat_memory(ChatContextInput {
                        character_id: "Seraphina",
                        chat: &warm,
                        user_input: "预热",
                        author_note: None,
                        continue_mode: false,
                        generation_type: "normal",
                        memory: &memory,
                        extra_memory: &[],
                        vectorized_world_info: &[],
                    })
                    .expect("warmup");
            }
        }

        let mut old_total = Vec::with_capacity(turns);
        let mut new_total = Vec::with_capacity(turns);
        let mut new_load = Vec::with_capacity(turns);
        let mut new_build = Vec::with_capacity(turns);
        let mut new_append = Vec::with_capacity(turns);
        let mut prompt_tokens = 0usize;

        for _ in 0..turns {
            let t0 = Instant::now();
            let current = store.load_chat("Seraphina", "old").expect("load");
            let _ = engine
                .build_context_from_chat_memory(ChatContextInput {
                    character_id: "Seraphina",
                    chat: &current,
                    user_input: USER_LINE,
                    author_note: None,
                    continue_mode: false,
                    generation_type: "normal",
                    memory: &memory,
                    extra_memory: &[],
                    vectorized_world_info: &[],
                })
                .expect("build");
            engine
                .commit_user_as("Seraphina", "old", USER_LINE, "User")
                .expect("commit user");
            engine
                .commit_assistant("Seraphina", "old", REPLY_LINE)
                .expect("commit assistant");
            old_total.push(t0.elapsed().as_secs_f64() * 1e6);

            let t0 = Instant::now();
            let mut current = store.load_chat("Seraphina", "new").expect("load");
            let t1 = Instant::now();
            let build = engine
                .build_context_from_chat_memory(ChatContextInput {
                    character_id: "Seraphina",
                    chat: &current,
                    user_input: USER_LINE,
                    author_note: None,
                    continue_mode: false,
                    generation_type: "normal",
                    memory: &memory,
                    extra_memory: &[],
                    vectorized_world_info: &[],
                })
                .expect("build");
            let t2 = Instant::now();
            prompt_tokens = build.plan.stats.total_tokens;
            let next_variables = build.chat.variables();
            let variables_changed = current.variables() != next_variables;
            if variables_changed {
                current.set_variables(&next_variables);
            }
            let user_message = ChatMessage::user("User", USER_LINE);
            current.messages.push(user_message.clone());
            if variables_changed {
                store.save_chat("Seraphina", "new", &current).expect("save");
            } else {
                store
                    .append_chat_line("Seraphina", "new", &user_message)
                    .expect("append user");
            }
            let reply = ChatMessage::assistant("Seraphina", REPLY_LINE);
            current.messages.push(reply.clone());
            store
                .append_chat_line("Seraphina", "new", &reply)
                .expect("append reply");
            let t3 = Instant::now();
            new_total.push(t0.elapsed().as_secs_f64() * 1e6);
            new_load.push(t1.duration_since(t0).as_secs_f64() * 1e6);
            new_build.push(t2.duration_since(t1).as_secs_f64() * 1e6);
            new_append.push(t3.duration_since(t2).as_secs_f64() * 1e6);
        }

        let old_bytes = std::fs::metadata(store.chat_path("Seraphina", "old"))
            .map(|m| m.len())
            .unwrap_or(0);
        let new_bytes = std::fs::metadata(store.chat_path("Seraphina", "new"))
            .map(|m| m.len())
            .unwrap_or(0);
        // 两条路径都必须写出同样多的消息，否则数字不可比。
        let old_count = store.load_chat("Seraphina", "old").unwrap().messages.len();
        let new_count = store.load_chat("Seraphina", "new").unwrap().messages.len();

        report.push(serde_json::json!({
            "history_messages": history,
            "turns": turns,
            "prompt_tokens_last": prompt_tokens,
            "messages_written": { "old": old_count, "new": new_count },
            "file_bytes": { "old": old_bytes, "new": new_bytes },
            "old": {
                "total": stats(&old_total),
                "per_turn_us": stats(&old_total).get("avg_us").cloned(),
            },
            "new": {
                "total": stats(&new_total),
                "load": stats(&new_load),
                "build": stats(&new_build),
                "append_both": stats(&new_append),
                "per_turn_us": stats(&new_total).get("avg_us").cloned(),
            },
            "speedup_p50": stats(&old_total)["p50_us"].as_f64().unwrap_or(0.0)
                / stats(&new_total)["p50_us"].as_f64().unwrap_or(1.0),
        }));
        let _ = turns;
    }

    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    let _ = std::fs::remove_dir_all(&root);
}
