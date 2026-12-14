// director 的单元测试。

use super::*;
use crate::continuity::SceneLedger;

#[test]
fn parse_json_accepts_code_fence() {
    let text = "```json\n{\"action\":\"no_op\"}\n```";
    let value = parse_json(text).expect("应该能剥掉代码围栏");
    assert_eq!(value["action"], "no_op");
}

#[test]
fn parse_json_repairs_raw_newlines_in_string() {
    let text = "{\n  \"action\": \"add_scene\",\n  \"reason\": \"玩家要去\n水泥厂\",\n  \"payload\": {\"name\": \"水泥厂\"}\n}";
    let value = parse_json(text).expect("应该修掉字符串里的裸换行");
    assert_eq!(value["action"], "add_scene");
    assert_eq!(value["payload"]["name"], "水泥厂");
    assert!(value["reason"].as_str().unwrap().contains("水泥厂"));
}

#[test]
fn group_metadata_can_limit_offscreen_and_parse_mode() {
    let group = Group {
        metadata: json!({
            "dimworld_director_mode": "full",
            "dimworld_offscreen_limit": 2
        }),
        ..Default::default()
    };
    assert_eq!(offscreen_limit_for(&group), Some(2));
    assert_eq!(parse_mode("economy"), DirectorMode::Economy);
    assert_eq!(parse_mode("off"), DirectorMode::Off);
    assert_eq!(parse_mode("full"), DirectorMode::Full);
}

#[test]
fn scene_intro_does_not_double_sentence_period() {
    let intro = scene_intro(&json!({
        "name": "水泥厂",
        "entrance": "从牌后绕过去。",
        "sensory": "石灰粉味呛鼻。",
        "danger": "支护木裂开。"
    }));
    assert!(intro.contains("入口：从牌后绕过去。可感知"));
    assert!(!intro.contains("。。"));
}

#[test]
fn add_event_note_does_not_double_period() {
    let mut state = DirectorState::default();
    let note = apply_action(
        &mut state,
        &json!({
            "action": "add_event",
            "payload": {
                "event": "桥下响了一声。",
                "observable": "井水在荡。"
            }
        }),
    )
    .expect("add_event 应该产生舞台注");
    assert!(note.contains("井水在荡。事件：桥下响了一声。"));
    assert!(!note.contains("。。"));
}

#[test]
fn director_prompt_keeps_private_memory_off_stage() {
    let prompt = director_system_prompt();
    assert!(prompt.contains("舞台事实"));
    assert!(prompt.contains("私有记忆"));
    assert!(prompt.contains("内心"));
    assert!(prompt.contains("不能直接写进场景"));
}

#[test]
fn single_ledger_uses_chat_scene_and_persists() {
    let card = CharacterCard {
        id: "xiuxian_shen".into(),
        name: "沈照微".into(),
        scenario: "【丹房炸炉】旧卡片场景".into(),
        ..Default::default()
    };
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::system(
        "场景",
        "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。",
    ));
    chat.messages.push(ChatMessage::user("玩家", "门外有人。"));
    let note = prepare_single_ledger(&mut chat, &card, "single-ledger-test", "门外有人。", 2)
        .expect("单聊应生成软账本");
    assert!(
        note.contains("旧丹房"),
        "账本应读到聊天场景，而不是卡片旧场景"
    );
    assert!(note.contains("不要求逐条回答"));
    assert!(
        SceneLedger::load(&chat).is_some(),
        "软账本必须写回聊天 header，下一轮还能读到"
    );
}

#[test]
fn story_pressure_note_carries_goal_clock_and_clue() {
    let mut state = DirectorState {
        task_goal: "巡夜人已到门外，半盏茶内要决定开不开门".into(),
        clocks: vec![ClockState {
            name: "巡夜搜查".into(),
            value: 3,
            steps: vec![],
        }],
        clues: vec!["有人比玩家先一步进过丹房".into()],
        stakes: "门闩撑不过两下，钥匙一到就能进来".into(),
        ..Default::default()
    };
    let mut chat = ChatFile::default();
    save_state(&mut chat, &state);
    let note = story_pressure_note(&chat).expect("有目标/时钟/线索时应生成压力注");
    assert!(note.contains("巡夜人已到门外"));
    assert!(note.contains("巡夜搜查 3/3"));
    assert!(note.contains("有人比玩家先一步进过丹房"));
    assert!(note.contains("这一拍不处理的代价"));
    assert!(note.contains("门闩撑不过两下"));
    assert!(note.contains("不能当没发生"));
    state.task_goal.clear();
    state.clocks.clear();
    state.clues.clear();
    state.stakes.clear();
    save_state(&mut chat, &state);
    assert!(story_pressure_note(&chat).is_none());
}

#[test]
fn private_question_does_not_replace_active_goal() {
    assert!(!should_refresh_goal("你刚才手抖了。是怕他们，还是怕我？"));
    assert!(!should_refresh_goal("你叫什么名字？"));
    assert!(should_refresh_goal("炉子怎么办？"));
    assert!(should_refresh_goal("我要走了。"));
    assert!(should_refresh_goal("外面的人在取钥匙。"));
}

#[test]
fn single_premise_prefers_scene_system_over_card_scenario() {
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::system(
        "场景",
        "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。",
    ));
    let card = CharacterCard {
        scenario: "【丹房炸炉】旧的卡片场景".into(),
        ..Default::default()
    };
    assert_eq!(
        single_premise(&chat, &card),
        "[场景] 夜，灯楼后·旧丹房。炉盖错开一寸。"
    );
    assert_eq!(single_scene_name(&chat), "灯楼后·旧丹房");
    chat.header = json!({"scene": "灯楼后·旧丹房"});
    assert_eq!(single_scene_name(&chat), "灯楼后·旧丹房");
}

#[test]
fn offscreen_world_tick_turns_intent_into_action_when_director_skips_a_turn() {
    let mut chat = ChatFile {
        header: json!({
        "chat_metadata": {
            "dimworld_director": {
                "turn": 3,
                "offscreen": [{
                    "name": "赵怀灯",
                    "action": "在门外等到换岗",
                    "intent": "去买通守门人",
                    "turn": 3,
                    "history": []
                }]
            }
        }
        }),
        ..Default::default()
    };
    advance_offscreen(&mut chat, &[], 5);
    let state = load_state(&chat);
    let beat = state
        .offscreen
        .iter()
        .find(|beat| beat.name == "赵怀灯")
        .expect("暗线应还在");
    assert_eq!(beat.action, "去买通守门人");
    assert_eq!(beat.ticks, 1);
    assert!(beat.history.iter().any(|line| line == "在门外等到换岗"));
    let note = offscreen_for(&chat, "赵怀灯").expect("回来时应能看到离场前情");
    assert!(note.contains("去买通守门人"));
    assert!(note.contains("离场这几拍"));
    assert!(
        note.contains("别人看得见的痕迹"),
        "回场这一拍要先落可见痕迹：{note}"
    );
}

#[test]
fn director_prompt_and_state_carry_offscreen_beats() {
    let prompt = director_system_prompt();
    assert!(prompt.contains("offscreen"));
    assert!(prompt.contains("没开口"));
    let mut state = DirectorState {
        turn: 7,
        ..Default::default()
    };
    apply_action(
        &mut state,
        &json!({
            "action": "no_op",
            "offscreen": [
                {"name": "米拉", "action": "把后门的门闩拨开一半", "intent": "等巡夜人走远再出去"},
                {"name": "不存在的人", "action": "无", "intent": "无"}
            ]
        }),
    );
    assert_eq!(state.offscreen.len(), 2);
    assert_eq!(state.offscreen[0].turn, 7);
    let mut chat = ChatFile::default();
    save_state(&mut chat, &state);
    let rendered = offscreen_for(&chat, "米拉").expect("暗线应能按角色读取");
    assert!(rendered.contains("门闩"));
    assert!(rendered.contains("巡夜人"));
    assert!(offscreen_for(&chat, "巴伦").is_none());
}

#[test]
fn recent_turns_skip_private_messages() {
    let mut chat = ChatFile::default();
    let mut secret = ChatMessage::user("User", "只告诉米拉");
    secret.set_visibility(true, &["米拉".into()]);
    chat.messages.push(secret);
    chat.messages.push(ChatMessage::user("User", "公开消息"));
    let turns = recent_turns(&chat, 6);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["text"], "公开消息");
}

#[test]
fn add_character_enters_when_entrance_says_so() {
    let mut state = DirectorState::default();
    let note = apply_action(
        &mut state,
        &json!({
            "action": "add_character",
            "payload": {
                "name": "托克",
                "surface_role": "旧货贩子",
                "visible_trait": "左耳缺一角",
                "goal": "找人接账册",
                "secret": "秤杆里缝着账册",
                "relationship": "认识巴伦的师父",
                "entrance": "推门进来，先看了一圈桌边的人",
                "exit_condition": "账册被接过，或有人拔剑"
            },
            "state_patch": {"present_add": ["托克"]}
        }),
    )
    .expect("add_character 应该产生舞台注");
    assert!(note.contains("托克"));
    assert_eq!(state.runtime_characters.len(), 1);
    assert!(state.present.contains(&"托克".to_string()));
    assert_eq!(state.turns_since_addition, 0);
}

#[test]
fn advance_clock_updates_existing_clock_and_patch_time() {
    let mut state = DirectorState {
        clocks: vec![ClockState {
            name: "雾涨".into(),
            value: 1,
            steps: vec![],
        }],
        ..Default::default()
    };
    let note = apply_action(
        &mut state,
        &json!({
            "action": "advance_clock",
            "payload": {
                "clock": "雾涨",
                "step": 1,
                "omen": "井口开始冒白气",
                "consequence": "石桥那头的路看不见了"
            }
        }),
    )
    .expect("advance_clock 应该产生舞台注");
    assert!(note.contains("2/3"));
    assert_eq!(state.clocks[0].value, 2);
}

#[test]
fn seed_scene_location_uses_opening_scene_name_once() {
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::system(
        "场景",
        "[场景] 夜，灯楼后·旧丹房。窗纸破了一角。",
    ));
    assert_eq!(
        seed_scene_location(&mut chat).as_deref(),
        Some("灯楼后·旧丹房")
    );
    // 已有地点不覆盖。
    assert!(seed_scene_location(&mut chat).is_none());
    assert_eq!(chat.scene_state().unwrap().location, "灯楼后·旧丹房");

    // 没有任何场景线索时不硬写“未标注”，也不凭空造场景。
    let mut bare = ChatFile::default();
    assert!(seed_scene_location(&mut bare).is_none());
    assert!(bare.scene_state().is_none());
}

#[test]
fn director_materializes_runtime_guest_into_group() {
    let root =
        std::env::temp_dir().join(format!("dimworld-director-cast-{}", uuid::Uuid::new_v4()));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        scene_name: Some("旅店·第一夜".into()),
        world_id: Some("north".into()),
        members: vec!["existing".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let mut state = DirectorState {
        scene: "旅店·第一夜".into(),
        runtime_characters: vec![RuntimeCharacter {
            name: "陶顺".into(),
            scene: "旅店·第一夜".into(),
            surface_role: "旧货贩子".into(),
            visible_trait: "左耳缺一角".into(),
            ..Default::default()
        }],
        ..Default::default()
    };

    let added = materialize_cast(&store, &group, &mut state, 0);
    assert_eq!(added.len(), 1);
    let id = &added[0].0;
    assert_eq!(&state.runtime_characters[0].character_id, id);
    assert!(state.present.contains(&"陶顺".to_string()));
    let latest = store.load_group("inn").unwrap();
    assert!(latest.members.contains(id));
    assert!(latest.member_config.contains_key(id));
    assert_eq!(store.load_character(id).unwrap().name, "陶顺");
    assert!(store.load_actor(id).is_ok());

    drop(state);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_guest_inherits_current_session_actor_model() {
    let root = std::env::temp_dir().join(format!(
        "dimworld-director-inherit-{}",
        uuid::Uuid::new_v4()
    ));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        scene_name: Some("旅店·第一夜".into()),
        world_id: Some("north".into()),
        members: vec!["existing".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    store
        .save_actor(&ActorProfile {
            id: "existing".into(),
            display_name: "掌柜".into(),
            model: Some("workbuddy/deepseek-v4.1-flash".into()),
            reasoning_effort: Some("high".into()),
            ..Default::default()
        })
        .unwrap();
    let mut state = DirectorState {
        scene: "旅店·第一夜".into(),
        runtime_characters: vec![RuntimeCharacter {
            name: "陶顺".into(),
            scene: "旅店·第一夜".into(),
            surface_role: "旧货贩子".into(),
            ..Default::default()
        }],
        ..Default::default()
    };

    let added = materialize_cast(&store, &group, &mut state, 0);
    assert_eq!(added.len(), 1);
    let guest = store.load_actor(&added[0].0).unwrap();
    assert_eq!(
        guest.model.as_deref(),
        Some("workbuddy/deepseek-v4.1-flash")
    );
    assert_eq!(guest.reasoning_effort.as_deref(), Some("high"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_reuses_existing_guest_by_name() {
    let root =
        std::env::temp_dir().join(format!("dimworld-director-reuse-{}", uuid::Uuid::new_v4()));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        scene_name: Some("旅店·第一夜".into()),
        members: vec!["existing".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let mut state = DirectorState {
        scene: "旅店·第一夜".into(),
        runtime_characters: vec![
            RuntimeCharacter {
                name: "陶顺".into(),
                scene: "旅店·第一夜".into(),
                surface_role: "旧货贩子".into(),
                ..Default::default()
            },
            RuntimeCharacter {
                name: "陶顺".into(),
                scene: "旅店·第一夜".into(),
                surface_role: "旧货贩子".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let added = materialize_cast(&store, &group, &mut state, 0);
    assert_eq!(added.len(), 1);
    let id = added[0].0.clone();
    let latest = store.load_group("inn").unwrap();
    assert_eq!(
        latest
            .members
            .iter()
            .filter(|member| **member == id)
            .count(),
        1
    );
    assert_eq!(latest.members.len(), 2);
    assert_eq!(state.runtime_characters[1].character_id, id);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_guest_cap_counts_unique_guests_not_members() {
    let root = std::env::temp_dir().join(format!("dimworld-director-cap-{}", uuid::Uuid::new_v4()));
    let store = dimworld_store::Store::new(&root).unwrap();
    let mut members = vec![
        "lead-a".to_string(),
        "lead-b".to_string(),
        "lead-c".to_string(),
    ];
    for id in ["lead-a", "lead-b", "lead-c"] {
        store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: format!("常驻{id}"),
                ..Default::default()
            })
            .unwrap();
    }
    // 三位不同的来客，但每人都在群里有两条同名成员：总成员 9 个，
    // 按旧逻辑（数 members）会判定“cast 已满”，新来客永远进不来。
    for (index, name) in ["甲", "乙", "丙"].iter().enumerate() {
        for copy in 0..2 {
            let id = format!("guest-{index}-{copy}");
            store
                .save_character_json(&CharacterCard {
                    id: id.clone(),
                    name: name.to_string(),
                    tags: vec![DIRECTOR_GUEST_TAG.to_string()],
                    ..Default::default()
                })
                .unwrap();
            members.push(id);
        }
    }
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        scene_name: Some("旅店·第一夜".into()),
        members,
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let mut state = DirectorState {
        scene: "旅店·第一夜".into(),
        present: vec!["丁".into()],
        runtime_characters: vec![RuntimeCharacter {
            name: "丁".into(),
            scene: "旅店·第一夜".into(),
            ..Default::default()
        }],
        ..Default::default()
    };

    let added = materialize_cast(&store, &group, &mut state, 0);
    assert_eq!(added.len(), 1, "总成员已超上限，但来客只有 3 位，仍应落地");
    assert!(store.load_character(&added[0].0).is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_materializes_pending_guest_from_earlier_turn() {
    let root = std::env::temp_dir().join(format!(
        "dimworld-director-pending-{}",
        uuid::Uuid::new_v4()
    ));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "inn".into(),
        name: "北境旅店".into(),
        scene_name: Some("旅店·第一夜".into()),
        members: vec!["existing".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let mut state = DirectorState {
        scene: "旅店·第一夜".into(),
        present: vec!["陶顺".into()],
        runtime_characters: vec![
            RuntimeCharacter {
                name: "旧客".into(),
                scene: "别处".into(),
                ..Default::default()
            },
            RuntimeCharacter {
                name: "陶顺".into(),
                scene: "旅店·第一夜".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    // start_index 等于长度：本轮没有新加人，但上一轮漏落的“陶顺”还在场，
    // 应该补落地；已经不在此场的“旧客”不该被塞进这个群。
    let added = materialize_cast(&store, &group, &mut state, 2);
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].1, "陶顺");
    assert!(state.runtime_characters[0].character_id.is_empty());
    assert!(!state.runtime_characters[1].character_id.is_empty());
    assert_eq!(store.load_group("inn").unwrap().members.len(), 2);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_materializes_scene_into_selectable_group() {
    let root =
        std::env::temp_dir().join(format!("dimworld-director-scene-{}", uuid::Uuid::new_v4()));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "maze".into(),
        name: "地下迷宫入口".into(),
        scene_name: Some("地下迷宫入口".into()),
        world_id: Some("test-world".into()),
        members: vec!["hero".into(), "alti".into()],
        ..Default::default()
    };
    store.save_group(&group).unwrap();
    let state = DirectorState {
        scene: "地下迷宫入口".into(),
        scenes: vec![json!({"name": "水泥厂"})],
        ..Default::default()
    };
    let added = materialize_scene(
        &store,
        &group,
        &state,
        &json!({
            "name": "水泥厂",
            "adjacent_to": "地下迷宫入口",
            "entrance": "沿矿车轨道往里走",
            "exit": "原路返回",
            "prop": "半截水泥搅拌机",
            "sensory": "空气里有石灰味",
            "danger": "支护不稳"
        }),
    )
    .expect("场景应该落地");

    let saved = store.load_group(&added.0).unwrap();
    assert_eq!(saved.scene_name.as_deref(), Some("水泥厂"));
    assert_eq!(saved.members, group.members);
    assert!(saved.name.contains("水泥厂"));
    assert!(saved.chat_id.is_none());
    assert!(saved.chats.is_empty());
    let opening = store.load_group_chat(&saved.id, "opening").unwrap();
    assert_eq!(opening.messages.len(), 1);
    assert!(opening.messages[0].is_system);
    assert!(opening.messages[0].mes.contains("水泥厂"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn director_writes_canon_worldbuilding_to_worldbook() {
    let root =
        std::env::temp_dir().join(format!("dimworld-director-world-{}", uuid::Uuid::new_v4()));
    let store = dimworld_store::Store::new(&root).unwrap();
    let group = Group {
        id: "maze".into(),
        name: "地下迷宫入口".into(),
        world_id: Some("test-world".into()),
        ..Default::default()
    };
    let claim = "东桥下是旧桥和七户人家，雨夜能听到钟声。";
    let written = materialize_worldbuilding(
        &store,
        &group,
        &json!({"claim": claim, "source": "村口铁匠", "canon": true}),
    );
    assert_eq!(written.as_deref(), Some(claim));
    let book = store.load_world("test-world").unwrap();
    let entry = book.entries.values().next().expect("应该写入一条世界书");
    assert_eq!(entry.content, claim);
    assert!(entry.constant);
    assert_eq!(entry.extensions["dimworld_director"], true);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn state_round_trips_through_chat_header() {
    let mut chat = ChatFile::default();
    let state = DirectorState {
        time: "清晨".into(),
        scene: "雾溪村·出发日清晨".into(),
        present: vec!["艾琳".into(), "巴伦".into()],
        last_actions: vec!["add_event".into()],
        turns_in_scene: 2,
        ..Default::default()
    };
    save_state(&mut chat, &state);
    let loaded = load_state(&chat);
    assert_eq!(loaded.time, "清晨");
    assert_eq!(loaded.scene, "雾溪村·出发日清晨");
    assert_eq!(loaded.present, vec!["艾琳", "巴伦"]);
    assert_eq!(loaded.turns_in_scene, 2);
    assert!(chat.header.to_string().contains(DIRECTOR_STATE_KEY));
}

#[test]
fn addition_cooldown_blocks_two_turns_then_allows() {
    let mut state = DirectorState {
        last_actions: vec!["add_character".into()],
        turns_since_addition: 0,
        ..Default::default()
    };
    let add_scene = json!({
        "action": "add_scene",
        "payload": {"name": "铁匠铺后的窄巷", "entrance": "从炉子后面绕过去"}
    });
    assert!(apply_action(&mut state, &add_scene).is_none());
    assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
    assert!(apply_action(&mut state, &add_scene).is_none());
    assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
    assert!(apply_action(&mut state, &add_scene).is_some());
    assert_eq!(
        state.last_actions.last().map(String::as_str),
        Some("add_scene")
    );
}

#[test]
fn second_character_in_same_scene_is_rejected() {
    let mut state = DirectorState {
        scene: "雾溪村·出发日清晨".into(),
        runtime_characters: vec![RuntimeCharacter {
            name: "陶顺".into(),
            scene: "雾溪村·出发日清晨".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let note = apply_action(
        &mut state,
        &json!({
            "action": "add_character",
            "payload": {"name": "赫姆", "entrance": "赶着车进来"}
        }),
    );
    assert!(note.is_none());
    assert_eq!(state.runtime_characters.len(), 1);
    assert_eq!(state.last_actions.last().map(String::as_str), Some("no_op"));
}

#[test]
fn worldbuilding_rumor_stays_non_canon_by_default() {
    let mut state = DirectorState::default();
    let note = apply_action(
        &mut state,
        &json!({
            "action": "add_worldbuilding",
            "payload": {
                "claim": "东桥底下是旧桥和七户人家",
                "source": "陶顺",
                "canon": false
            }
        }),
    )
    .expect("add_worldbuilding 应该产生舞台注");
    assert!(note.contains("只是传闻"));
    assert_eq!(state.rumors[0]["canon"], false);
}

#[test]
fn worldbuilding_canon_keeps_canon_flag() {
    let mut state = DirectorState::default();
    let note = apply_action(
        &mut state,
        &json!({
            "action": "add_worldbuilding",
            "payload": {
                "claim": "东桥底下是旧桥和七户人家",
                "source": "陶顺",
                "canon": true
            }
        }),
    )
    .expect("add_worldbuilding 应该产生舞台注");
    assert!(note.contains("世界设定"));
    assert_eq!(state.rumors[0]["canon"], true);
}

#[test]
fn close_scene_clears_runtime_characters_from_present() {
    let mut state = DirectorState {
        scene: "村口".into(),
        present: vec!["艾琳".into(), "陶顺".into()],
        runtime_characters: vec![RuntimeCharacter {
            name: "陶顺".into(),
            scene: "村口".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    apply_action(
        &mut state,
        &json!({
            "action": "close_scene",
            "payload": {"outcome": "众人上了路", "next_hook": "桥头有人等"}
        }),
    );
    assert!(!state.present.contains(&"陶顺".to_string()));
    assert!(state.present.contains(&"艾琳".to_string()));
}

#[test]
fn economy_waits_for_checkpoint_or_trigger() {
    let state = DirectorState {
        next_check_turn: 5,
        ..Default::default()
    };
    assert!(!should_run(DirectorMode::Economy, &state, 4, "嗯"));
    assert!(should_run(DirectorMode::Economy, &state, 5, "嗯"));
    assert!(should_run(DirectorMode::Economy, &state, 4, "我走了"));
}

#[test]
fn full_mode_runs_every_turn_while_active() {
    let state = DirectorState {
        next_check_turn: 5,
        ..Default::default()
    };
    assert!(should_run(DirectorMode::Full, &state, 4, "嗯"));
}

#[test]
fn done_task_waits_for_checkpoint_unless_new_trigger() {
    let state = DirectorState {
        task_status: "done".into(),
        next_check_turn: 5,
        ..Default::default()
    };
    assert!(!should_run(DirectorMode::Economy, &state, 4, "嗯"));
    assert!(should_run(DirectorMode::Economy, &state, 4, "我走了"));
    assert!(should_run(DirectorMode::Economy, &state, 5, "嗯"));
}

#[test]
fn bootstrap_memory_keeps_scene_and_recent_tail() {
    let group = Group {
        name: "勇者·开荒：新手村出发日".into(),
        scene_name: Some("雾溪村·出发日清晨".into()),
        ..Default::default()
    };
    let recent = vec![
        json!({"who": "玩家", "text": "我走了。"}),
        json!({"who": "艾琳", "text": "到点就回。"}),
    ];
    let memory = bootstrap_memory(&group, &recent);
    assert!(memory.contains("雾溪村·出发日清晨"));
    assert!(memory.contains("我走了"));
    assert!(memory.contains("到点就回"));
}
