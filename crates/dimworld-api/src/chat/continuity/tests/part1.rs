//! 连续性账本测试：part1

use super::*;

use super::*;
use dimworld_domain::{CharacterCard, ChatMessage, Group, SceneState};

fn card(name: &str, description: &str) -> (String, CharacterCard) {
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

fn group() -> Group {
    Group {
        name: "夜巡".into(),
        scene_name: Some("云海山门夜巡".into()),
        scenario: Some("陆无咎发现你私藏魔修，剑鞘抵住你的后背；远处戒律堂的灯正在靠近。".into()),
        ..Default::default()
    }
}

fn user(text: &str) -> ChatMessage {
    ChatMessage::user("玩家", text)
}

fn actor(name: &str, text: &str) -> ChatMessage {
    ChatMessage::assistant(name, text)
}

#[test]
fn ledger_seeds_premise_roles_and_props() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席，白衣，剑眉。剑鞘从不离身。"),
        card("沈照微", "太玄剑宗大师姐，冷艳。手里捏着一枚“征用”令牌。"),
        card(
            "何守拙",
            "戒律堂巡夜执事，左手提一盏蒙纱风灯，右手搭在腰间铁尺上。",
        ),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![user("你们谁先动？")],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into(), "何守拙".into()],
        "你们谁先动？",
        1,
        false,
    );
    assert!(ledger.premise.contains("魔修"));
    assert!(ledger.roles.iter().any(|role| role.name == "何守拙"));
    assert!(
        ledger
            .props
            .iter()
            .any(|prop| prop.name == "风灯" && prop.owner == "何守拙")
    );
    assert!(
        ledger
            .props
            .iter()
            .any(|prop| prop.name == "令牌" && prop.owner == "沈照微")
    );
    assert!(
        ledger
            .open_questions
            .iter()
            .any(|q| q.text.contains("谁先动"))
    );
}

#[test]
fn evasion_keeps_question_open_and_creates_issue() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let mut chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你们谁先动？"),
            actor(
                "陆无咎",
                "我剑鞘没挪，谁先动我没看清——师叔，我眼睛一直盯着鞘尖。",
            ),
            actor("沈照微", "他说先别动。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "陆无咎，你刚才先做了什么？",
        2,
        false,
    );
    assert!(
        ledger
            .open_questions
            .iter()
            .any(|q| q.text.contains("谁先动") && q.status == "open")
    );
    assert!(ledger.issues.iter().any(|issue| issue.contains("谁先动")));
    // 再把问题写进下一拍的 user 消息，确认账本会带给演员。
    chat.messages.push(user("沈照微，你说谁先动的？"));
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "沈照微，你说谁先动的？",
        3,
        false,
    );
    assert!(ledger.render_for_actor().contains("谁先动"));
}

#[test]
fn explicit_name_answer_resolves_question() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你们谁先动？"),
            actor("沈照微", "是我先动的。我朝东廊走了半步。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "陆无咎，你怎么看？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("谁先动"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
    assert!(question.answer.contains("我先动"));
}

#[test]
fn summarize_fullwidth_parenthesis_does_not_panic() {
    assert_eq!(
        summarize_line("（侧过半张脸，声音压低）青玉扣？"),
        "侧过半张脸，声音压低"
    );
    assert_eq!(
        summarize_line("（铁尺在灯侧一磕）没听见。"),
        "铁尺在灯侧一磕"
    );
}

#[test]
fn alias_answer_and_negative_perception_resolve() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let who_chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("灯影往东廊偏了半寸。你们谁先动？"),
            actor("沈照微", "先动的是沈师姐——她从暗处迈出来，手还按在剑柄上。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &who_chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "陆无咎，你刚才看见谁先动？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("谁先动"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");

    let heard_chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("沈照微，你听见我刚才对陆无咎低声说的话了吗？"),
            actor("沈照微", "没听见，只看见你嘴动了一下。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &heard_chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "何守拙，你听见我刚才对陆无咎低声说的话了吗？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("听见"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
    assert!(question.answer.contains("没听见"));
}

#[test]
fn negative_answer_is_not_reported_as_contradiction() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你们谁先动？"),
            actor("沈照微", "是我先动的。我朝东廊走了半步。"),
            user("沈照微，你听见我刚才对陆无咎低声说的话了吗？"),
            actor("沈照微", "没听见，你们俩低语我一个字没接到。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "沈照微，你看见陆无咎刚才做了什么？",
        3,
        false,
    );
    assert!(ledger.contradictions.is_empty());
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("听见"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
}

#[test]
fn why_question_accepts_reason() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("陆无咎，你刚才为什么先开口？"),
            actor("陆无咎", "人是我扣的，我不先报我的处置，师叔还能先问谁？"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "天亮了。这件事你们打算怎么收场？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("为什么"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
}

#[test]
fn what_did_question_accepts_action_description() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("沈照微，你看见陆无咎刚才做了什么？"),
            actor("沈照微", "他做的是把剑先摆在明处，剑尖没离那人后心。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "天亮了。这件事你们打算怎么收场？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("做了什么"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
}

#[test]
fn how_question_accepts_concrete_action() {
    let cards = vec![card("何守拙", "戒律堂巡夜执事。")];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("戒律堂的人到廊口了。你们怎么应对？"),
            actor(
                "何守拙",
                "“东廊的人，我领的。”我把风灯往阶前一压，“周铁栓、赵怀灯到了廊口就停步。”",
            ),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["何守拙".into()],
        "天亮了。这件事你们打算怎么收场？",
        2,
        false,
    );
    let question = ledger
        .open_questions
        .iter()
        .find(|q| q.text.contains("怎么应对"))
        .expect("问题应被记录");
    assert_eq!(question.status, "answered");
    assert!(question.answer.contains("我领的"));
}

#[test]
fn invented_stage_is_flagged_and_not_recorded_as_fact() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("灯影往东廊偏了半寸。你们谁先动？"),
            actor("陆无咎", "丹炉要炸，我先撤。"),
            actor("沈照微", "此人在丹房当值，炉炸了，人没跑。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "陆无咎，你刚才看见谁先动？",
        2,
        false,
    );
    assert!(
        ledger
            .contradictions
            .iter()
            .any(|item| item.text.contains("丹炉") || item.text.contains("丹房"))
    );
    assert!(
        ledger
            .facts
            .iter()
            .all(|fact| !fact.contains("丹炉") && !fact.contains("丹房") && !fact.contains("炸"))
    );
}

#[test]
fn rumor_about_new_stage_is_not_fact_or_contradiction() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("灯影往东廊偏了半寸。你们谁先动？"),
            actor("陆无咎", "什么丹炉要炸？丹房今夜不得开炉。"),
            actor("沈照微", "丹房那事我是听说的，没查过。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "陆无咎，你刚才看见谁先动？",
        2,
        false,
    );
    assert!(ledger.contradictions.is_empty());
    assert!(
        ledger
            .facts
            .iter()
            .all(|fact| !fact.contains("丹炉") && !fact.contains("丹房") && !fact.contains("炸"))
    );
}

#[test]
fn missing_premise_term_becomes_issue_after_two_turns() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你们谁先动？"),
            actor("陆无咎", "丹房的事待会儿说，现在别动。"),
            user("戒律堂的人到廊口了。"),
            actor("陆无咎", "廊口来了就按规矩来，我先报名字。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "天亮了，你们怎么收场？",
        3,
        false,
    );
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("魔修") && issue.contains("连续"))
    );
}
