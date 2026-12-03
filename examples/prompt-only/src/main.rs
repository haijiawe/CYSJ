//! 只拿“角色卡 + 世界书 + 聊天记录 -> 提示词”这一小段。
//!
//! 这个例子不碰 Store、不碰 HTTP、不碰模型网络；适合已经有自己
//! 存储/网关的项目，只复用提示词顺序、世界书触发和 token 裁剪。
//!
//! ```powershell
//! cargo run -p prompt-only-example
//! ```

use dimworld_domain::{CharacterCard, ChatMessage, GenerationPreset};
use dimworld_prompt::{PromptInput, PromptSettings, compile};

fn main() {
    let character = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        description: "北境旅店的主人，银发，语气克制，熟悉雪原上的旧路。".into(),
        personality: "冷静、敏锐，不轻易信任陌生人。".into(),
        scenario: "风雪封路，旅店里只剩壁炉的火声。".into(),
        ..Default::default()
    };

    let chat = vec![ChatMessage::user(
        "Traveler",
        "我推开门，肩上的雪落了一地。",
    )];

    let plan = compile(&PromptInput {
        character: &character,
        persona_name: "Traveler",
        persona_description: "一个从南边来的旅人。",
        chat: &chat,
        world_info: &[],
        preset: &GenerationPreset::default(),
        user_input: "雪原上有什么动静？",
        author_note: None,
        author_note_depth: 0,
        author_note_interval: 1,
        author_note_position: 0,
        author_note_role: 0,
        settings: PromptSettings {
            max_context: 2048,
            reserved_tokens: 256,
            ..Default::default()
        },
    });

    println!(
        "messages={} tokens={} tokenizer={} exact={}",
        plan.messages.len(),
        plan.stats.total_tokens,
        plan.stats.tokenizer,
        plan.stats.exact_tokens
    );
    for message in &plan.messages {
        let preview: String = message.content.chars().take(80).collect();
        println!("[{}] {}", message.role, preview.replace('\n', " "));
    }
}
