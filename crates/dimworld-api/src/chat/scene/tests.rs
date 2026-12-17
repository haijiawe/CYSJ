//! 场景状态与移动测试。

use super::*;

#[test]
fn scene_update_dedupes_and_clamps() {
    let mut chat = ChatFile {
        header: serde_json::json!({ "chat_metadata": {} }),
        messages: Vec::new(),
        timing_len_hint: None,
    };
    apply_update(
        &mut chat,
        ChatStateUpdate {
            scene: SceneState {
                day: Some(2.5),
                time_of_day: " 傍晚 ".into(),
                weather: " 细雪 ".into(),
                location_weather: BTreeMap::new(),
                location: " 北境旅店 ".into(),
                present: vec!["lyra".into(), " lyra ".into(), "".into()],
                actor_locations: BTreeMap::new(),
                location_summaries: BTreeMap::new(),
                location_summary_counts: BTreeMap::new(),
                recent_events: vec!["雪停了".into(), "雪停了".into()],
                notes: "炉火很旺".into(),
                image_url: None,
                clock_minutes: 0,
                updated_at_ms: 0,
            },
            beliefs: vec![
                ActorBelief {
                    actor_id: " lyra ".into(),
                    target_id: "user".into(),
                    attitude: "戒备".into(),
                    trust: 300,
                    knows: vec!["用户带着剑".into()],
                    notes: String::new(),
                },
                ActorBelief {
                    actor_id: "lyra".into(),
                    target_id: "user".into(),
                    attitude: "愿意合作".into(),
                    trust: -300,
                    knows: vec![],
                    notes: String::new(),
                },
                ActorBelief::default(),
            ],
        },
    )
    .unwrap();
    let scene = chat.scene_state().unwrap();
    assert_eq!(scene.time_of_day, "", "时间应被清掉");
    assert_eq!(scene.location, "北境旅店");
    assert_eq!(scene.weather, "", "天气应被清掉");
    assert!(scene.location_weather.is_empty(), "按地点记的天气也应清掉");
    assert_eq!(scene.present, vec!["lyra"]);
    assert_eq!(scene.recent_events, vec!["雪停了"]);
    assert!(scene.updated_at_ms > 0);
    let beliefs = chat.actor_beliefs();
    assert_eq!(beliefs.len(), 1);
    assert_eq!(beliefs[0].attitude, "愿意合作");
    assert_eq!(beliefs[0].trust, -100);
    assert_eq!(chat.beliefs_for("lyra").len(), 1);
    assert!(chat.beliefs_for("other").is_empty());
}

#[test]
fn location_guard_uses_latest_turn_not_old_scene() {
    let latest = "[用户(user)] 我拎起矿灯，带阿尔缇钻进旧巷道。\n[阿尔缇(yongzhe_aerdi)] 跟紧。";
    assert!(location_mentioned("旧巷道·塌方段", latest));
    assert!(!location_mentioned("地下迷宫入口·斜井", latest));
    assert!(location_mentioned(
        "废弃泵房·风井",
        "我们从风井爬进废弃泵房。"
    ));
    assert!(!location_mentioned(
        "地面工地·审查营地",
        "我们从风井爬进废弃泵房。"
    ));
}

#[test]
fn user_movement_advances_scene_before_reply() {
    assert_eq!(
        detect_scene_destination("我拎起矿灯，带阿尔缇穿过塌方口，钻进旧巷道。").as_deref(),
        Some("旧巷道")
    );
    assert_eq!(
        detect_scene_destination("我从风井爬进废弃泵房，踩到满地锈水。").as_deref(),
        Some("废弃泵房")
    );
    assert_eq!(
        detect_scene_destination("我们从检修梯爬出泵房，回到地面工地。").as_deref(),
        Some("地面工地")
    );
    assert_eq!(
        detect_scene_destination(
            "我让艾达解开锁扣，带她一起去锅炉房；霍恩，你从夹层直接去锅炉房等我们。"
        )
        .as_deref(),
        Some("锅炉房")
    );
    assert_eq!(
        detect_scene_destination("我带着柯拉和艾达去锅炉房检查阀门。").as_deref(),
        Some("锅炉房")
    );
    assert_eq!(
        detect_scene_destination("我和霍恩回齿轮室找福斯对时间。").as_deref(),
        Some("齿轮室")
    );
    // 小说里最常见的两种写法：「往码头走去」「走向码头」。
    assert_eq!(
        detect_scene_destination("我起身推开木门，沿着石阶往码头走去。").as_deref(),
        Some("码头")
    );
    assert_eq!(
        detect_scene_destination("我把刀收回鞘里，走向钟楼。").as_deref(),
        Some("钟楼")
    );
    assert_eq!(detect_scene_destination("我抬手示意工人把灯压暗。"), None);
    // 口语语气词不能粘进地点名，否则“码头了”会和“码头”分成两个地点。
    assert_eq!(
        detect_scene_destination("渔船，我回码头了。").as_deref(),
        Some("码头")
    );
    assert_eq!(
        detect_scene_destination("我先去酒馆吧。").as_deref(),
        Some("酒馆")
    );

    let mut chat = ChatFile::default();
    assert!(apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
    assert_eq!(chat.scene_state().unwrap().location, "旧巷道");
    assert!(!apply_user_scene_cue(&mut chat, "我钻进旧巷道。"));
}

#[test]
fn place_alias_keeps_the_full_location_name() {
    assert!(same_place("大钟楼齿轮室", "齿轮室"));
    assert!(same_place("旧巷道·塌方段", "旧巷道"));
    assert!(!same_place("塔顶夹层", "锅炉房"));

    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "塔顶夹层".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "大钟楼齿轮室");
    chat.set_scene_state(&scene);
    let shift = apply_user_scene_cue_shift(&mut chat, "我顺着检修梯回到齿轮室。").unwrap();
    assert_eq!(shift.from, "塔顶夹层");
    assert_eq!(shift.to, "大钟楼齿轮室");
    assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
}

#[test]
fn moving_between_places_only_changes_location() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        weather: "细雨".into(),
        ..Default::default()
    };
    scene.set_story_clock(1440 + 17 * 60 + 50);
    chat.set_scene_state(&scene);

    let shift = apply_user_scene_cue_shift(&mut chat, "我推门走进锅炉房。").unwrap();
    assert!(shift.clock.is_none(), "换场不推进故事时间");
    let scene = chat.scene_state().unwrap();
    assert_eq!(scene.location, "锅炉房");
    assert_eq!(scene.story_clock(), 1440 + 17 * 60 + 50, "时钟保持原值");
    assert_eq!(scene.weather, "细雨", "天气不再跟随换场");
}

#[test]
fn follow_and_stay_cues_split_the_party_before_generation() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "大钟楼齿轮室");
    scene.pin_actor("horn", "大钟楼齿轮室");
    chat.set_scene_state(&scene);

    let shift = apply_user_scene_cue_shift(
        &mut chat,
        "我钻进塔顶夹层。霍恩，你跟上来；艾达，你留在齿轮室看着锁链。",
    )
    .unwrap();
    pin_actors_to_location(&mut chat, &["aida".into(), "horn".into()], &shift.from);
    assert!(apply_follow_cue(
        &mut chat,
        "我钻进塔顶夹层。霍恩，你跟上来；艾达，你留在齿轮室看着锁链。",
        &[
            ("aida".into(), "艾达".into()),
            ("horn".into(), "霍恩".into()),
        ],
    ));
    assert_eq!(actor_location(&chat, "aida"), "大钟楼齿轮室");
    assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
}

#[test]
fn named_actors_follow_a_move_cue_without_a_follow_word() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "大钟楼齿轮室");
    scene.pin_actor("horn", "大钟楼齿轮室");
    chat.set_scene_state(&scene);
    let input = "我敲掉锁扣铆钉，带艾达一起去锅炉房；霍恩，你从夹层直接去锅炉房等我们。";
    let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
    assert_eq!(shift.to, "锅炉房");
    pin_actors_to_location(&mut chat, &["aida".into(), "horn".into()], &shift.from);
    assert!(apply_follow_cue(
        &mut chat,
        input,
        &[
            ("aida".into(), "艾达".into()),
            ("horn".into(), "霍恩".into()),
        ],
    ));
    assert_eq!(actor_location(&chat, "aida"), "锅炉房");
    assert_eq!(actor_location(&chat, "horn"), "锅炉房");
}

#[test]
fn carry_cue_moves_every_named_companion() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    scene.pin_actor("cora", "大钟楼齿轮室");
    scene.pin_actor("aida", "大钟楼齿轮室");
    scene.pin_actor("horn", "大钟楼齿轮室");
    scene.pin_actor("fuse", "大钟楼齿轮室");
    chat.set_scene_state(&scene);
    let input = "我带着柯拉和艾达去锅炉房检查阀门。福斯、霍恩留在齿轮室守住现场。";
    let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
    apply_follow_cue(
        &mut chat,
        input,
        &[
            ("cora".into(), "柯拉".into()),
            ("aida".into(), "艾达".into()),
            ("fuse".into(), "福斯".into()),
            ("horn".into(), "霍恩".into()),
        ],
    );
    assert_eq!(actor_location(&chat, "cora"), "锅炉房");
    assert_eq!(actor_location(&chat, "aida"), "锅炉房");
    assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
    assert_eq!(actor_location(&chat, "horn"), "大钟楼齿轮室");
    assert_eq!(shift.to, "锅炉房");
}

#[test]
fn directed_move_sends_one_actor_while_player_stays() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    for id in ["horn", "fuse"] {
        scene.pin_actor(id, "大钟楼齿轮室");
    }
    for id in ["cora", "aida"] {
        scene.pin_actor(id, "锅炉房");
    }
    chat.set_scene_state(&scene);
    let input =
        "我让霍恩从齿轮室去塔顶夹层查钟声，自己留在齿轮室盯着福斯；柯拉和艾达继续守锅炉房。";
    assert!(apply_user_scene_cue_shift(&mut chat, input).is_none());
    apply_follow_cue(
        &mut chat,
        input,
        &[
            ("cora".into(), "柯拉".into()),
            ("aida".into(), "艾达".into()),
            ("fuse".into(), "福斯".into()),
            ("horn".into(), "霍恩".into()),
        ],
    );
    assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
    assert_eq!(actor_location(&chat, "cora"), "锅炉房");
    assert_eq!(actor_location(&chat, "aida"), "锅炉房");
    assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
    assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
}

#[test]
fn bare_move_cue_sends_each_actor_to_their_own_destination() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    for id in ["horn", "fuse", "cora", "aida"] {
        scene.pin_actor(id, "大钟楼齿轮室");
    }
    chat.set_scene_state(&scene);
    let input = "我留在齿轮室；霍恩去塔顶夹层查钟绳，艾达去钟摆回廊查齿轮印，柯拉去锅炉房看阀门。";
    assert!(apply_user_scene_cue_shift(&mut chat, input).is_none());
    apply_follow_cue(
        &mut chat,
        input,
        &[
            ("cora".into(), "柯拉".into()),
            ("aida".into(), "艾达".into()),
            ("fuse".into(), "福斯".into()),
            ("horn".into(), "霍恩".into()),
        ],
    );
    assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
    assert_eq!(actor_location(&chat, "aida"), "钟摆回廊");
    assert_eq!(actor_location(&chat, "cora"), "锅炉房");
    assert_eq!(actor_location(&chat, "fuse"), "大钟楼齿轮室");
    assert_eq!(chat.scene_state().unwrap().location, "大钟楼齿轮室");
}

#[test]
fn handoff_object_does_not_follow_the_player() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "锅炉房".into(),
        ..Default::default()
    };
    scene.pin_actor("cora", "锅炉房");
    scene.pin_actor("aida", "锅炉房");
    scene.pin_actor("horn", "大钟楼齿轮室");
    chat.set_scene_state(&scene);
    let input = "我把手轮交给柯拉，沿检修梯回到齿轮室，推门问霍恩：后楼梯的插销到底怎么回事？艾达留在锅炉房盯表。";
    let shift = apply_user_scene_cue_shift(&mut chat, input).unwrap();
    assert_eq!(shift.to, "大钟楼齿轮室");
    apply_follow_cue(
        &mut chat,
        input,
        &[
            ("cora".into(), "柯拉".into()),
            ("aida".into(), "艾达".into()),
        ],
    );
    assert_eq!(actor_location(&chat, "cora"), "锅炉房");
    assert_eq!(actor_location(&chat, "aida"), "锅炉房");
}

#[test]
fn pinning_actor_offscreen_removes_it_from_present() {
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        present: vec!["aida".into(), "horn".into()],
        ..Default::default()
    };
    scene.pin_actor("aida", "大钟楼齿轮室");
    scene.pin_actor("horn", "塔顶夹层");
    assert!(scene.present.iter().any(|id| id == "aida"));
    assert!(!scene.present.iter().any(|id| id == "horn"));
    assert_eq!(scene.actor_location("horn"), "塔顶夹层");
}

#[test]
fn normalize_present_drops_offscreen_actors() {
    let mut locations = BTreeMap::new();
    locations.insert("aida".to_string(), "钟摆回廊".to_string());
    locations.insert("horn".to_string(), "塔顶夹层".to_string());
    locations.insert("fuse".to_string(), "齿轮室门口".to_string());
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        present: vec!["aida".into(), "horn".into(), "fuse".into()],
        actor_locations: locations,
        ..Default::default()
    };
    scene.normalize_present();
    assert_eq!(scene.present, vec!["fuse".to_string()]);
}

#[test]
fn same_place_treats_a_room_door_as_the_same_room() {
    assert!(same_place("大钟楼齿轮室", "齿轮室门口"));
    assert!(same_place("塔顶夹层入口", "塔顶夹层"));
    assert!(!same_place("塔顶夹层", "锅炉房"));
}

#[test]
fn split_scene_messages_are_only_visible_at_their_location() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "塔顶夹层".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "齿轮室");
    scene.pin_actor("horn", "塔顶夹层");
    chat.set_scene_state(&scene);

    let mut user_at_tower = ChatMessage::user("User", "我钻进塔顶夹层。");
    set_message_location(&mut user_at_tower, "塔顶夹层");
    let mut aida_at_gear = ChatMessage::assistant("艾达", "本机还留在齿轮室。");
    aida_at_gear.set_speaker_id("aida");
    set_message_location(&mut aida_at_gear, "齿轮室");
    let mut horn_at_tower = ChatMessage::assistant("霍恩", "我跟上来。");
    horn_at_tower.set_speaker_id("horn");
    set_message_location(&mut horn_at_tower, "塔顶夹层");
    let legacy = ChatMessage::assistant("艾达", "这是没有地点标签的旧消息。");

    assert!(message_visible_at(&user_at_tower, "horn", "塔顶夹层"));
    assert!(!message_visible_at(&user_at_tower, "aida", "齿轮室"));
    assert!(message_visible_at(&aida_at_gear, "aida", "齿轮室"));
    assert!(!message_visible_at(&aida_at_gear, "horn", "塔顶夹层"));
    assert!(message_visible_at(&horn_at_tower, "horn", "塔顶夹层"));
    assert!(message_visible_at(&legacy, "aida", "齿轮室"));
}

#[test]
fn actor_move_and_pin_keep_split_locations_stable() {
    let mut chat = ChatFile::default();
    let mut scene = SceneState {
        location: "塔顶夹层".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "齿轮室");
    chat.set_scene_state(&scene);

    assert!(!move_actor(&mut chat, "aida", "齿轮室"));
    assert!(move_actor(&mut chat, "horn", "塔顶夹层"));
    assert_eq!(actor_location(&chat, "aida"), "齿轮室");
    assert_eq!(actor_location(&chat, "horn"), "塔顶夹层");
    let ids = actors_at_same_location(
        &chat,
        &["aida".into(), "horn".into()],
        "aida",
        &["aida".into(), "horn".into()],
    );
    assert_eq!(ids, vec!["aida".to_string()]);
}
