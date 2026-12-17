//! 单聊生成测试。

use super::{
    append_play_craft, apply_play_sampling, finalize_impersonation_text,
    finalize_impersonation_text_with_names, finalize_reasoning, latin_leak_tokens,
    strip_think_blocks,
};
use dimworld_domain::{CharacterCard, ChatFile, RegexRule, RegexTarget};
use dimworld_llm::{ChatRequest, InMessage};

#[test]
fn clamps_play_sampling_and_appends_craft_once() {
    let mut request = ChatRequest {
        temperature: 1.0,
        messages: vec![InMessage::new("system", "卡里的设定")],
        ..Default::default()
    };
    apply_play_sampling(&mut request);
    append_play_craft(&mut request, &ChatFile::default(), "shen");
    assert!((request.temperature - 0.95).abs() < 0.001);
    assert_eq!(request.presence_penalty, 0.2);
    assert_eq!(request.frequency_penalty, 0.3);
    assert!(request.messages[0].content.contains("【这一轮怎么写】"));
    append_play_craft(&mut request, &ChatFile::default(), "shen");
    assert_eq!(
        request.messages[0]
            .content
            .matches("【这一轮怎么写】")
            .count(),
        1
    );
}

#[test]
fn craft_includes_director_story_pressure() {
    let chat = ChatFile {
        header: serde_json::json!({
        "chat_metadata": {
            "dimworld_director": {
                "task_goal": "巡夜人已到门外，半盏茶内要决定开不开门",
                "clocks": [{"name": "巡夜搜查", "value": 3}],
                "clues": ["有人比玩家先一步进过丹房"]
            }
        }
        }),
        ..Default::default()
    };
    let mut request = ChatRequest {
        messages: vec![InMessage::new("system", "卡里的设定")],
        ..Default::default()
    };
    append_play_craft(&mut request, &chat, "shen");
    assert!(request.messages[0].content.contains("【这一拍的剧情压力】"));
    assert!(request.messages[0].content.contains("巡夜搜查 3/3"));
    assert!(request.messages[0].content.contains("不能当没发生"));
}

#[test]
fn adds_craft_as_system_when_card_has_none() {
    let mut request = ChatRequest {
        messages: vec![InMessage::new("user", "你来了。")],
        ..Default::default()
    };
    append_play_craft(&mut request, &ChatFile::default(), "shen");
    assert_eq!(request.messages[0].role, "system");
    assert!(request.messages[0].content.contains("【这一轮怎么写】"));
}

#[test]
fn flags_english_tokens_inside_chinese_reply() {
    let card = CharacterCard::default();
    assert_eq!(
        latin_leak_tokens("卯时Cfg刻前不得入丹房。", &card),
        vec!["Cfg"]
    );
    assert!(
        latin_leak_tokens("目光 swiftly 从你肩头滑落。", &card).contains(&"swiftly".to_string())
    );
    assert!(latin_leak_tokens("你先说。 who。", &card).contains(&"who".to_string()));
}

#[test]
fn allows_latin_names_from_card_and_english_body() {
    let card = CharacterCard {
        name: "Lyra".into(),
        description: "北境旅店的老板娘".into(),
        ..Default::default()
    };
    assert!(latin_leak_tokens("Lyra 把你让进屋里，炉火正旺。", &card).is_empty());
    assert!(latin_leak_tokens("The innkeeper smiles and pours you ale.", &card).is_empty());
}

#[test]
fn strips_closed_think_block_before_body() {
    let text = "<think:6124c78e>我先想一想</think>（把灯压低）看这里。";
    assert_eq!(strip_think_blocks(text), "（把灯压低）看这里。");
}

#[test]
fn strips_unclosed_think_block_entirely() {
    let text = "<think:abc>我需要生成的是下一轮";
    assert_eq!(strip_think_blocks(text), "");
}

#[test]
fn strips_stray_closing_tag_and_keeps_plain_text() {
    assert_eq!(strip_think_blocks("正文</think>继续"), "正文继续");
    assert_eq!(
        strip_think_blocks("没有推理块的正常台词。"),
        "没有推理块的正常台词。"
    );
}

#[test]
fn impersonation_text_trims_names_like_tavern() {
    let card = CharacterCard {
        name: "沈砚".into(),
        ..Default::default()
    };
    // 开头的“旅人：”去掉。
    assert_eq!(
        finalize_impersonation_text(&[], &card, "旅人", "旅人：我推开门。\n你们在吗？"),
        "我推开门。\n你们在吗？"
    );
    // 开头就替角色开口：整段作废（半角、全角冒号都算）。
    assert_eq!(
        finalize_impersonation_text(&[], &card, "旅人", "沈砚: 你来了。"),
        ""
    );
    assert_eq!(
        finalize_impersonation_text(&[], &card, "旅人", "沈砚：你来了。"),
        ""
    );
    // 行首出现角色名：后面的角色台词截掉。
    assert_eq!(
        finalize_impersonation_text(&[], &card, "旅人", "我后退一步。\n沈砚：别走。"),
        "我后退一步。"
    );
}

#[test]
fn impersonation_text_uses_user_input_regex_not_assistant() {
    let card = CharacterCard {
        name: "沈砚".into(),
        ..Default::default()
    };
    let rules = vec![RegexRule {
        id: "user-only".into(),
        name: "只洗用户输入".into(),
        pattern: "（停顿）".into(),
        replacement: String::new(),
        enabled: true,
        target: RegexTarget::UserInput,
        ..Default::default()
    }];
    // USER_INPUT 规则生效；同时推理块被剥掉、末尾按 trim 处理。
    assert_eq!(
        finalize_impersonation_text(
            &rules,
            &card,
            "旅人",
            "<think>想想</think>（停顿）我试试。 "
        ),
        "我试试。"
    );
}

#[test]
fn reasoning_regex_only_touches_reasoning_target() {
    let card = CharacterCard::default();
    let rules = vec![
        RegexRule {
            id: "rs".into(),
            pattern: "秘密".into(),
            replacement: "…".into(),
            enabled: true,
            target: RegexTarget::Reasoning,
            ..Default::default()
        },
        // both 只覆盖用户输入和 AI 输出，不改推理。
        RegexRule {
            id: "both".into(),
            pattern: "内容".into(),
            replacement: "X".into(),
            enabled: true,
            target: RegexTarget::Both,
            ..Default::default()
        },
        // display_only 留给前端，后端不改。
        RegexRule {
            id: "display".into(),
            pattern: "草稿".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Reasoning,
            display_only: true,
            prompt_only: false,
            ..Default::default()
        },
    ];
    assert_eq!(
        finalize_reasoning(&rules, &card, "这里是秘密，内容草稿。"),
        "这里是…，内容草稿。"
    );
    assert_eq!(finalize_reasoning(&rules, &card, "  "), "");
}

#[test]
fn group_impersonation_text_rejects_any_member_name() {
    let card = CharacterCard {
        name: "Kai".into(),
        ..Default::default()
    };
    let names = vec!["Lyra".to_string(), "Kai".to_string()];
    // 任一成员开口都作废。
    assert_eq!(
        finalize_impersonation_text_with_names(&[], &card, "旅人", &names, "Lyra：谁呀？"),
        ""
    );
    assert_eq!(
        finalize_impersonation_text_with_names(&[], &card, "旅人", &names, "Kai: 我看看。"),
        ""
    );
    // 行首出现任意成员名，截掉后面；开头玩家名照旧去掉。
    assert_eq!(
        finalize_impersonation_text_with_names(
            &[],
            &card,
            "旅人",
            &names,
            "旅人：我推门。\nLyra：是你？"
        ),
        "我推门。"
    );
}
