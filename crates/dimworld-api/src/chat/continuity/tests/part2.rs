//! 连续性账本测试：part2

use super::*;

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
