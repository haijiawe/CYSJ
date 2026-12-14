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

#[test]
fn non_owner_handoff_is_flagged() {
    let cards = vec![
        card("沈照微", "太玄剑宗大师姐。"),
        card("何守拙", "戒律堂巡夜执事，左手提一盏蒙纱风灯。"),
        card("陆无咎", "太玄剑宗内门首席。剑鞘从不离身。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("天亮了，怎么收场？"),
            actor("沈照微", "人我带走，账我认一半。风灯提起来递给陆无咎。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["沈照微".into(), "何守拙".into(), "陆无咎".into()],
        "你刚才做了什么？",
        2,
        false,
    );
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("风灯") && issue.contains("何守拙"))
    );
    assert!(
        ledger
            .actor_constraints("沈照微")
            .contains("风灯（何守拙）")
    );
    assert!(
        ledger
            .actor_constraints("陆无咎")
            .contains("不要写成正抵着你自己")
    );
}

#[test]
fn time_words_no_longer_enter_the_ledger_or_prompt() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![user("天亮了。你们怎么收场？")],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "天亮了。你们怎么收场？",
        1,
        false,
    );
    assert!(ledger.time.is_empty(), "时间已从叙事面移除");
    let rendered = ledger.render_for_actor();
    assert!(!rendered.contains("时间"), "{rendered}");
    assert!(!rendered.contains("天亮"), "{rendered}");
}

#[test]
fn ledger_round_trips_through_chat_header() {
    let mut chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: Vec::new(),
        timing_len_hint: None,
    };
    let ledger = SceneLedger {
        premise: "私藏魔修".into(),
        time: "天亮".into(),
        present: vec!["陆无咎".into()],
        ..Default::default()
    };
    ledger.save(&mut chat);
    let loaded = SceneLedger::load(&chat).expect("账本应能读回");
    assert_eq!(loaded.premise, "私藏魔修");
    assert!(loaded.time.is_empty(), "旧时间字段读回时应被清掉");
    assert_eq!(loaded.present, vec!["陆无咎"]);
}

#[test]
fn causal_chain_records_player_cause_and_actor_effect() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你刚才为什么去丹房？"),
            actor("陆无咎", "我去丹房是为了查炉灰里那半枚残丹。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "继续说。",
        2,
        false,
    );
    assert_eq!(ledger.causal.len(), 1);
    let beat = &ledger.causal[0];
    assert_eq!(beat.turn, 1);
    assert_eq!(beat.source, "player");
    assert!(beat.cause.contains("丹房"));
    assert!(beat.effect.contains("陆无咎"));
    assert_eq!(beat.status, "resolved");
    assert!(ledger.render_for_actor().contains("因果链"));
    assert!(ledger.render_for_director().contains("第1拍"));
}

#[test]
fn actor_reactions_form_actor_to_actor_causal_edges() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
    ];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("你们两个怎么看？"),
            actor("陆无咎", "剑先摆在明处，别让人看出我们心虚。"),
            actor("沈照微", "我同意，但灯要压住，别照到廊下。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into()],
        "继续说。",
        2,
        false,
    );
    let link = ledger
        .causal
        .iter()
        .find(|beat| beat.kind == "reaction")
        .expect("应记录角色间因果");
    assert_eq!(link.from, "陆无咎");
    assert_eq!(link.to, "沈照微");
    assert!(link.cause.contains("剑先摆"));
    assert!(link.effect.contains("灯要压住"));
    let lu = ledger.render_for_actor_named("xiuxian_lu", "陆无咎", false);
    assert!(lu.contains("陆无咎 → 沈照微"));
}

#[test]
fn private_aside_is_only_visible_to_its_owners() {
    let cards = vec![
        card("陆无咎", "太玄剑宗内门首席。"),
        card("沈照微", "太玄剑宗大师姐。"),
        card("何守拙", "戒律堂巡夜执事。"),
    ];
    let mut aside = actor("陆无咎", "别声张，炉灰里有半枚残丹。");
    aside.extra = serde_json::json!({
        "dimworld_earshot": ["xiuxian_lu", "xiuxian_shen"],
        "dimworld_aside_to": "沈照微",
    });
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![user("你们在说什么？"), aside],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into(), "沈照微".into(), "何守拙".into()],
        "继续说。",
        2,
        false,
    );
    assert!(!ledger.private_facts.is_empty());
    let lu = ledger.render_for_actor_named("xiuxian_lu", "陆无咎", false);
    assert!(lu.contains("炉灰里有半枚残丹"));
    let he = ledger.render_for_actor_named("he_id", "何守拙", false);
    assert!(!he.contains("炉灰里有半枚残丹"));
}

#[test]
fn offscreen_plans_persist_and_render_for_the_actor() {
    let cards = vec![card("赵怀灯", "灯楼录事。")];
    let mut chat = ChatFile {
        header: serde_json::json!({
            "chat_metadata": {
                "dimworld_director": {
                    "offscreen": [{
                        "name": "赵怀灯",
                        "action": "把桐木匣放到门槛内侧，封条朝上。",
                        "intent": "若拖痕成立就当场登册。",
                        "turn": 3
                    }]
                }
            }
        }),
        messages: vec![user("灯别灭了。")],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["赵怀灯".into()],
        "继续说。",
        3,
        false,
    );
    let plan = ledger
        .plans
        .iter()
        .find(|plan| plan.name == "赵怀灯")
        .expect("应沉淀计划");
    assert!(plan.current_step.contains("桐木匣"));
    assert!(plan.goal.contains("登册"));
    let text = ledger.render_for_actor_named("zhao_id", "赵怀灯", false);
    assert!(text.contains("你的当前计划"));
    // 写回 header 后仍然能读出来。
    ledger.save(&mut chat);
    assert!(SceneLedger::load(&chat).is_some_and(|saved| !saved.plans.is_empty()));
}

#[test]
fn single_soft_ledger_allows_evasion_but_keeps_consequences() {
    let ledger = SceneLedger {
        premise: "巡夜人已经到门外，炉火和脚印还没处理。".into(),
        facts: vec!["门闩被铁片撬开一道缝。".into()],
        open_questions: vec![OpenQuestion {
            text: "你到底是来抢丹，还是来灭口？".into(),
            asked_turn: 2,
            status: "open".into(),
            answer: String::new(),
        }],
        causal: vec![CausalBeat {
            turn: 3,
            source: "player".into(),
            cause: "玩家让沈照微决定先灭炉还是先走".into(),
            effect: String::new(),
            actors: vec!["沈照微".into()],
            status: "open".into(),
            ..Default::default()
        }],
        plans: vec![ActorPlan {
            name: "沈照微".into(),
            goal: "拿到压住魔脉的药，同时保住大师姐身份".into(),
            current_step: "先把炉火和脚印处理掉".into(),
            blocker: "巡夜人已经到门外".into(),
            status: "active".into(),
            updated_turn: 3,
        }],
        ..Default::default()
    };
    let text = ledger.render_for_single_actor("xiuxian_shen", "沈照微");
    assert!(text.contains("可以回避、撒谎、拖延"));
    assert!(!text.contains("必须有人正面回答"));
    assert!(text.contains("还没落地的因果"));
    assert!(text.contains("你的长期目标"));
    assert!(text.contains("门闩被铁片撬开"));
}

#[test]
fn unanswered_questions_expire_after_three_turns() {
    let mut ledger = SceneLedger {
        premise: "门外有人，屋里还有一炉火。".into(),
        open_questions: vec![OpenQuestion {
            text: "你刚才在找什么？".into(),
            asked_turn: 1,
            status: "open".into(),
            answer: String::new(),
        }],
        last_turn: 3,
        ..Default::default()
    };
    let messages = vec![
        user("你刚才在找什么？"),
        actor("沈照微", "找能用的。"),
        user("炉子里还有火。"),
        actor("沈照微", "火不能留。"),
        user("外面有人在走。"),
        actor("沈照微", "关门。"),
        user("你拿什么换？"),
        actor("沈照微", "腰牌押你手里。"),
    ];
    // 第 5 拍审计第 4 拍：问题从第 1 拍起连续三拍没人正面答，过期。
    ledger.audit_previous_round(&messages, 5);
    assert_eq!(ledger.open_questions[0].status, "dropped");
    assert!(ledger.open_questions[0].answer.contains("过期"));
    let text = ledger.render_for_single_actor("xiuxian_shen", "沈照微");
    assert!(!text.contains("你刚才在找什么？"));
}

#[test]
fn opening_threat_thread_is_kept_and_reminded() {
    let mut zero = card("零", "废土维修师。").1;
    zero.first_mes = "垃圾堆动了一下。\n\n“还有，后面有人要杀你。三个。要我拆吗？”".into();
    let cards = vec![("zero".into(), zero)];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我把零从垃圾堆里拖出来。"),
            actor("零", "她检查断口，没接那句话。"),
            user("酸雨更大了。"),
            actor("零", "她往盖板下挪了半步。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["零".into()],
        "先找地方躲雨。",
        3,
        false,
    );
    let thread = ledger
        .threads
        .iter()
        .find(|thread| thread.text.contains("杀你"))
        .expect("开场威胁应进入线账本");
    assert_eq!(thread.status, "open");
    assert!(thread.terms.iter().any(|term| term == "三个"));
    assert!(!thread.terms.iter().any(|term| term == "一声"));
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("三个") || issue.contains("杀你"))
    );
}

#[test]
fn user_taking_item_from_another_holder_is_caught_before_actor_speaks() {
    let mut aerdi = card("阿尔缇", "魔王之女，工地社长。").1;
    aerdi.first_mes = "“教会派来的替身勇者？”她把一张皱巴巴的图纸拍到你胸口。".into();
    let cards = vec![("aerdi".into(), aerdi)];
    let single = Group {
        id: "single:aerdi:test".into(),
        name: "单聊".into(),
        members: vec!["aerdi".into()],
        scene_name: Some("地下迷宫入口".into()),
        scenario: Some("阿尔缇堵在门前，等一张施工图。".into()),
        ..Default::default()
    };
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我把施工图铺在石头上。"),
            actor(
                "阿尔缇",
                "她弯腰把图纸捞起来，甩了甩灰浆，卷成筒往腰带上一别。",
            ),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &single,
        &chat,
        &cards,
        &["阿尔缇".into()],
        "我把图纸卷起来，问莉泽守则里有没有这一条。",
        2,
        false,
    );
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("图纸") && issue.contains("阿尔缇"))
    );
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("这一拍先接住"))
    );
}

#[test]
fn can_go_question_accepts_short_answer() {
    let question = OpenQuestion {
        text: "我把兽蛋塞进她怀里，问她还能不能走？".into(),
        asked_turn: 2,
        status: "open".into(),
        answer: String::new(),
    };
    let replies = [actor(
        "岚",
        "我接住蛋，低头嗅了一下。温的，不是烫。\n\n“能走。”",
    )];
    let refs: Vec<&ChatMessage> = replies.iter().collect();
    assert!(answer_in_replies(&question, &refs, &["岚".into()]).is_some());
}

#[test]
fn handoff_target_does_not_pick_a_worker_mentioned_later() {
    assert_eq!(
        handoff_target("我把图纸塞进怀里。剑刃离你后颈不远，我冲工人喊。", &[]),
        None
    );
    assert_eq!(
        handoff_target("我把图纸塞进旁边那个矮个子魔族工人怀里。", &[]),
        Some("魔族工人".into())
    );
    assert_eq!(
        handoff_target("我把图纸往你手边推了半寸，指头才松开。", &[]),
        Some("你".into())
    );
}

#[test]
fn user_taking_item_from_a_nameless_worker_is_caught() {
    let mut aerdi = card("阿尔缇", "魔王公主。").1;
    aerdi.first_mes = "“图纸给你。本公主缺个画图的。”".into();
    let cards = vec![("aerdi".into(), aerdi)];
    let single = Group {
        id: "single:aerdi:test".into(),
        name: "单聊".into(),
        members: vec!["aerdi".into()],
        scene_name: Some("地下迷宫入口".into()),
        scenario: Some("阿尔缇把施工图交给玩家。".into()),
        ..Default::default()
    };
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我把施工图铺在石头上。"),
            actor("阿尔缇", "我把图纸一拢，塞进旁边那个矮个子魔族工人怀里。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &single,
        &chat,
        &cards,
        &["阿尔缇".into()],
        "我把图纸卷起来。",
        2,
        false,
    );
    assert_eq!(
        ledger
            .props
            .iter()
            .find(|prop| prop.name == "图纸")
            .map(|prop| prop.owner.as_str()),
        Some("魔族工人")
    );
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("魔族工人") && issue.contains("角色不能替玩家"))
    );
}

#[test]
fn actor_handoff_clears_the_user_take_conflict() {
    let reply = actor(
        "阿尔缇",
        "我把矿灯往你手里一按，灯绳还绕在我指头上，拽了一下才松。",
    );
    let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "矿灯".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。这一拍先接住：写阿尔缇把矿灯交给玩家，或写玩家从阿尔缇手里接过；角色不能替玩家把东西卷走/拿走。".into(),
                turn: 2,
            }],
            ..Default::default()
        };
    ledger.detect_prop_handoff(&[&reply], 2);
    assert!(ledger.contradictions.is_empty());
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
}

#[test]
fn actor_calling_the_lamp_by_its_cord_still_hands_it_over() {
    let reply = actor(
        "阿尔缇",
        "我抬手把灯绳从角上摘下来，往你手里一塞。灯晃了两晃，光圈扫过井壁。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "矿灯".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text: "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。"
                .into(),
            turn: 2,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 2);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn last_prop_mention_wins_when_actor_takes_and_returns() {
    let reply = actor(
        "阿尔缇",
        "我从你手里抽过图纸，翻过来看了看背面。看完把图纸折好，直接塞回你手里。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text:
                "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。"
                    .into(),
            turn: 23,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 23);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn prop_aliases_are_normalized_to_one_owner() {
    let mut ledger = SceneLedger {
        props: vec![
            PropFact {
                name: "图纸".into(),
                owner: "你".into(),
                note: "开场交到玩家手里".into(),
            },
            PropFact {
                name: "施工图".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            },
        ],
        ..Default::default()
    };
    ledger.normalize_prop_aliases();
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
}

#[test]
fn actor_reinserting_prop_after_user_put_it_away_is_caught() {
    let user_message = user("我把图纸塞进外套里侧。");
    let reply = actor(
        "阿尔缇",
        "我把图纸从碎石底下抽出来，抖掉灰，卷了两圈塞进你外套里侧。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "你".into(),
            note: String::new(),
        }],
        ..Default::default()
    };
    ledger.detect_user_action_duplication(&user_message, &[&reply], 13);
    assert!(
        ledger
            .contradictions
            .iter()
            .any(|item| item.text.contains("重复了玩家已完成的动作"))
    );
}

#[test]
fn unregistered_flashlight_is_caught() {
    let reply = actor("阿尔缇", "手电筒的光贴着模板底缝扫过去。");
    let mut ledger = SceneLedger::default();
    ledger.detect_unregistered_props(&[&reply], 25);
    assert!(
        ledger
            .contradictions
            .iter()
            .any(|item| item.text.contains("手电筒") && item.text.contains("没有来源"))
    );
}

#[test]
fn mood_persists_between_turns_and_decays() {
    let happy = actor("阿尔缇", "我笑出声：“行，本公主给你记一功！”");
    let quiet = actor("阿尔缇", "我把手按在料槽边，没说话。");
    let mut ledger = SceneLedger::default();
    ledger.update_mood(&[&happy], 3);
    assert_eq!(ledger.mood.label, "laugh");
    assert!(ledger.mood.intensity > 0);
    ledger.update_mood(&[&quiet], 4);
    assert_eq!(ledger.mood.label, "laugh");
    for turn in [6, 8, 10, 12, 14] {
        ledger.update_mood(&[&quiet], turn);
    }
    assert_eq!(ledger.mood.intensity, 0);
    assert!(ledger.mood.label.is_empty());
}

#[test]
fn three_actor_first_person_openings_are_flagged() {
    let mut ledger = SceneLedger::default();
    for turn in 1..=3 {
        let reply = actor("阿尔缇", "我蹲下去，拿矿灯照了照石壁。");
        ledger.record_openings(&[&reply], turn);
    }
    assert!(ledger.monotone_openings());
}

#[test]
fn mechanical_axis_jam_is_not_a_stage_invention() {
    let ledger = SceneLedger {
            premise: "【地下迷宫入口】阿尔缇堵在门前，带着一群魔族工人，等主角画第一张施工图；莉泽的骑士团正在赶来。".into(),
            ..Default::default()
        };
    let terms = ledger.invented_stage_terms(
            "我一把攥住你的手腕，翻过来看那道口子。从外套内袋扯出条布带。笨手。轴卡死了就卸轮，别硬掰。",
        );
    assert!(terms.is_empty(), "不应把机械故障当成新地点/大事: {terms:?}");
}

#[test]
fn actor_placing_prop_in_front_of_user_clears_the_conflict() {
    let reply = actor(
        "阿尔缇",
        "我把图纸从内袋抽出来，抖开，铺在你手边的石面上，压住一角。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text:
                "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。"
                    .into(),
            turn: 23,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 23);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn rusted_axle_is_not_a_stage_invention() {
    let ledger = SceneLedger::default();
    for text in [
        "堵得住。轴锈死了，得垫碎石推。",
        "那车轴都锈死了，推过去得喊四个人。",
        "推之前说一声会死。",
        "轴卡死了就卸轮，别硬掰。",
        "跑了一天，累死了。",
    ] {
        let terms = ledger.invented_stage_terms(text);
        assert!(terms.is_empty(), "{text} 不应被当成新地点/大事: {terms:?}");
    }
}

#[test]
fn real_death_still_counts_as_an_irreversible_event() {
    let ledger = SceneLedger::default();
    let terms = ledger.invented_stage_terms("矿洞塌了，底下埋着的人全死了。");
    assert!(
        terms
            .iter()
            .any(|term| term == "死了" || term.contains('人')),
        "{terms:?}"
    );
}

#[test]
fn mine_tunnel_is_not_a_stage_invention() {
    let ledger = SceneLedger::default();
    let terms = ledger.invented_stage_terms("魔王城不排污水，矿洞里全是味儿。");
    assert!(terms.is_empty(), "{terms:?}");
}

#[test]
fn blocking_the_cave_mouth_is_not_a_stage_invention() {
    let ledger = SceneLedger {
        premise: "【地下迷宫入口】阿尔缇堵在门前，等主角画第一张施工图。".into(),
        ..Default::default()
    };
    let terms = ledger.invented_stage_terms("我往斜井口前挪了半步，正好挡住洞口那截。");
    assert!(terms.is_empty(), "动作+洞口不应被当成新地点: {terms:?}");
}

#[test]
fn two_of_three_actor_first_person_openings_are_flagged() {
    let mut ledger = SceneLedger::default();
    for (turn, text) in [
        (1, "我蹲下去，拿矿灯照了照石壁。"),
        (2, "我把手按在木撑上，试了试裂纹。"),
        (3, "靴底碾过碎石，声音发闷。"),
    ] {
        let reply = actor("阿尔缇", text);
        ledger.record_openings(&[&reply], turn);
    }
    assert!(ledger.monotone_openings());
}

#[test]
fn repeated_actor_openings_are_flagged() {
    let mut ledger = SceneLedger::default();
    for turn in [1, 2] {
        let reply = actor("阿尔缇", "我贴着门板没动，耳朵往门缝那边偏了偏。");
        ledger.record_openings(&[&reply], turn);
    }
    assert!(ledger.repeated_openings());
}

#[test]
fn actor_saying_player_drawn_the_spacing_is_a_pov_drift() {
    let reply = actor("阿尔缇", "老灰，按他画的间距摆，一根不许省。");
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        roles: vec![RoleFact {
            name: "阿尔缇".into(),
            role: "魔王之女".into(),
        }],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 3);
    assert!(!ledger.contradictions.is_empty());
}

#[test]
fn plural_them_is_not_player_as_third_person() {
    let reply = actor(
        "阿尔缇",
        "先让他们喊，喊累了自然探头慢。你扶稳梯脚，别乱动。",
    );
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        roles: vec![RoleFact {
            name: "阿尔缇".into(),
            role: "魔王之女".into(),
        }],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 7);
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn plural_them_in_give_and_wait_phrases_is_not_pov_drift() {
    for text in [
        "矿灯被你从我角上摘走了，灯绳还晃着。清砂是装给他们看的。",
        "堵得住。但不是现在——等他们下到中段，声音盖过去再动。",
    ] {
        let reply = actor("阿尔缇", text);
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 5);
        assert!(ledger.contradictions.is_empty(), "{text}");
    }
}

#[test]
fn actor_pressing_the_blueprint_against_the_player_coat_clears_it() {
    let reply = actor(
        "阿尔缇",
        "手隔着布按到你外套外侧，摸到纸角，往里一推，推到肋下。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我把图纸塞进外套里侧。”。"
                .into(),
            turn: 13,
        }],
        ..Default::default()
    };
    ledger.resolve_implicit_take(&[&reply], 13);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn actor_laying_the_blueprint_on_the_rubble_clears_the_conflict() {
    let reply = actor(
        "阿尔缇",
        "图纸从我外套里侧抽出来，甩开，背面朝上拍在碎石上。炭笔跟着递过去。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text:
                "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。"
                    .into(),
            turn: 23,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 23);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn waiting_for_a_named_reviewer_is_not_player_pov() {
    let reply = actor(
        "阿尔缇",
        "“审查官午后到，料槽这半截还没浇完。”我把纸往你面前一推，“你现在是让本公主停机等他，还是抢在凝之前浇完？”",
    );
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        roles: vec![RoleFact {
            name: "阿尔缇".into(),
            role: "魔王之女".into(),
        }],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 30);
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn actor_accepting_the_user_took_the_lamp_clears_it() {
    let reply = actor(
        "阿尔缇",
        "矿灯被你从我角上摘走了，灯绳还晃着。我愣了一下，把手缩回来。",
    );
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "矿灯".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text: "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。"
                .into(),
            turn: 2,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 2);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn actor_handing_the_blueprint_back_clears_the_conflict() {
    let reply = actor("阿尔缇", "我把图纸折好，直接塞回你手里，没多留一秒。");
    let mut ledger = SceneLedger {
        props: vec![PropFact {
            name: "图纸".into(),
            owner: "阿尔缇".into(),
            note: String::new(),
        }],
        contradictions: vec![Contradiction {
            text:
                "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。"
                    .into(),
            turn: 23,
        }],
        ..Default::default()
    };
    ledger.detect_prop_handoff(&[&reply], 23);
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn actor_acknowledging_an_implicit_take_clears_the_conflict() {
    let reply = actor("阿尔缇", "我外套内衬空了一块，手在边上按了按，没按到纸。");
    let mut ledger = SceneLedger {
            props: vec![
                PropFact {
                    name: "图纸".into(),
                    owner: "阿尔缇".into(),
                    note: String::new(),
                },
                PropFact {
                    name: "施工图".into(),
                    owner: "阿尔缇".into(),
                    note: String::new(),
                },
            ],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我把图纸卷起来，”。这一拍先接住：写阿尔缇把图纸交给玩家，或写玩家从阿尔缇手里接过；角色不能替玩家把东西卷走/拿走。".into(),
                turn: 5,
            }],
            ..Default::default()
        };
    ledger.resolve_implicit_take(&[&reply], 5);
    assert!(ledger.contradictions.is_empty());
    assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
}

#[test]
fn third_party_pronoun_with_named_worker_is_not_pov() {
    let reply = actor(
        "阿尔缇",
        "工头应声往上跑。我伸手把他拦在台阶半腰：“你上去，别站井口，从侧坡绕。”",
    );
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 3);
    assert!(
        ledger
            .contradictions
            .iter()
            .all(|item| !item.text.contains("视角摇摆"))
    );
}

#[test]
fn named_female_third_with_a_pronoun_is_not_player_pov() {
    let reply = actor(
        "阿尔缇",
        "莉泽蹲下去，她手套按在车板边上。我往前半步，挡住她起身的视线。",
    );
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        roles: vec![RoleFact {
            name: "阿尔缇".into(),
            role: "魔王之女".into(),
        }],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 12);
    assert!(ledger.contradictions.is_empty());
}

#[test]
fn actor_calling_the_players_coat_him_is_still_pov_drift() {
    let reply = actor("阿尔缇", "我伸手把他外套前襟拢好，遮住图纸鼓出来的那块。");
    let mut ledger = SceneLedger {
        pov: "first".into(),
        present: vec!["阿尔缇".into()],
        roles: vec![RoleFact {
            name: "阿尔缇".into(),
            role: "魔王之女".into(),
        }],
        ..Default::default()
    };
    ledger.detect_pov_drift(&[&reply], 14);
    assert!(!ledger.contradictions.is_empty());
}

#[test]
fn knight_term_matches_named_third_party_and_soft_answer() {
    assert!(term_seen("骑士团", "莉泽带人走了，门口留下两个骑士。"));
    assert!(soft_term_match("堵住", "堵。堵直道。"));
}

#[test]
fn single_third_person_without_i_is_flagged() {
    let mut zero = card("零", "废土维修师。").1;
    zero.first_mes = "“别看了。”".into();
    let cards = vec![("zero".into(), zero)];
    let single = Group {
        id: "single:zero:test".into(),
        name: "单聊".into(),
        members: vec!["zero".into()],
        scenario: Some("废土夜雨。".into()),
        ..Default::default()
    };
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我把零拖出来。"),
            actor("零", "零把电源翻过来，拇指刮掉一层绿锈。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(&single, &chat, &cards, &["零".into()], "先躲雨。", 2, false);
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("单聊视角") && issue.contains("没有“我”"))
    );
}

#[test]
fn single_pov_drift_is_flagged_when_actor_calls_player_he() {
    let mut lan = card("岚", "黑潮教巫女。").1;
    lan.first_mes = "“别碰那只蛋。”她挡在石槽前。".into();
    let cards = vec![("lan".into(), lan)];
    let single = Group {
        id: "single:lan:test".into(),
        name: "单聊".into(),
        members: vec!["lan".into()],
        scene_name: Some("星坠湖祭坛".into()),
        scenario: Some("黑潮教在献祭，岚护着兽蛋。".into()),
        ..Default::default()
    };
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我伸手去抹石槽边的灰。"),
            actor("岚", "我从石柱后探出半张脸，看他拿手去抹。"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(&single, &chat, &cards, &["岚".into()], "别动。", 2, false);
    assert!(
        ledger
            .issues
            .iter()
            .any(|issue| issue.contains("单聊视角") && issue.contains("第三人称"))
    );
    assert!(
        ledger
            .render_for_single_actor("lan", "岚")
            .contains("全部用“我”")
    );
}

#[test]
fn opening_thread_is_marked_seen_when_actor_mentions_it() {
    let mut zero = card("零", "废土维修师。").1;
    zero.first_mes = "“还有，后面有人要杀你。三个。要我拆吗？”".into();
    let cards = vec![("zero".into(), zero)];
    let chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![
            user("我把零从垃圾堆里拖出来。"),
            actor("零", "她检查断口，没接那句话。"),
            user("酸雨更大了。"),
            actor("零", "“那三个，是拆，还是跑？”"),
        ],
        timing_len_hint: None,
    };
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["零".into()],
        "先躲雨。",
        3,
        false,
    );
    let thread = ledger
        .threads
        .iter()
        .find(|thread| thread.text.contains("杀你"))
        .expect("开场威胁应进入线账本");
    assert_eq!(thread.last_seen, 2);
    assert_eq!(thread.status, "open");
}

#[test]
fn scene_state_syncs_location_but_never_time() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let mut chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![user("天亮了。")],
        timing_len_hint: None,
    };
    chat.set_scene_state(&SceneState {
        time_of_day: "夜里".into(),
        location: "山门".into(),
        ..Default::default()
    });
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "天亮了。",
        1,
        false,
    );
    assert_eq!(ledger.location, "山门");
    assert!(ledger.time.is_empty(), "时间不再进入账本");
    ledger.apply_to_chat(&mut chat);
    assert!(
        chat.scene_state().unwrap().time_of_day.is_empty(),
        "保存账本不应该把时间留在场景里"
    );
}

#[test]
fn user_scene_edit_is_not_overwritten_by_stale_ledger() {
    let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
    let mut chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: vec![user("我们进了旧巷道。")],
        timing_len_hint: None,
    };
    // 账本停在旧地点，用户在场景面板里把地点改成旧巷道。
    let stale = SceneLedger {
        location: "未标注".into(),
        ..Default::default()
    };
    stale.save(&mut chat);
    chat.set_scene_state(&SceneState {
        time_of_day: "夜里".into(),
        location: "旧巷道·塌方段".into(),
        ..Default::default()
    });
    let ledger = SceneLedger::prepare(
        &group(),
        &chat,
        &cards,
        &["陆无咎".into()],
        "继续往前。",
        1,
        false,
    );
    assert_eq!(ledger.location, "旧巷道·塌方段");
    ledger.apply_to_chat(&mut chat);
    assert_eq!(
        chat.scene_state().unwrap().location,
        "旧巷道·塌方段",
        "账本不能把手动场景改回去"
    );
}
