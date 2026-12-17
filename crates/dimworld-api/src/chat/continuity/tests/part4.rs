//! 连续性账本测试：part4

use super::*;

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
