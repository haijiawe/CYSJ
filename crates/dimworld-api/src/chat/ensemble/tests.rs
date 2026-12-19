// 从 ensemble.rs 拆出的单元测试：use super::* 仍指向 ensemble 模块，可见性不变。

use super::*;
use futures_util::StreamExt;

#[test]
fn sanitize_move_to_keeps_place_name_only() {
    assert_eq!(sanitize_move_to("锅炉房检查阀门"), "锅炉房");
    assert_eq!(sanitize_move_to("塔顶夹层找福斯"), "塔顶夹层");
    assert_eq!(sanitize_move_to("大钟楼齿轮室，守着血迹"), "大钟楼齿轮室");
    assert_eq!(sanitize_move_to("检修口"), "检修口");
    assert_eq!(sanitize_move_to("锅炉房"), "锅炉房");
}

#[test]
fn local_memory_notes_follow_the_current_location() {
    use dimworld_domain::SceneState;

    let mut chat = ChatFile {
        header: json!({ "chat_metadata": {} }),
        messages: Vec::new(),
        timing_len_hint: None,
    };
    let mut scene = SceneState {
        location: "锅炉房".into(),
        ..Default::default()
    };
    scene.set_location_summary("锅炉房", "柯拉发现阀杆裂纹。", 3);
    scene.set_location_summary("大钟楼齿轮室", "福斯发现插销从外头能推开。", 4);
    chat.set_scene_state(&scene);

    let notes = local_memory_notes(&chat);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("锅炉房"));
    assert!(notes[0].contains("柯拉发现阀杆裂纹"));
    assert!(!notes[0].contains("插销"));

    let mut scene = chat.scene_state().unwrap();
    scene.location = "大钟楼齿轮室".into();
    chat.set_scene_state(&scene);
    let notes = local_memory_notes(&chat);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("福斯发现插销从外头能推开"));
    assert!(!notes[0].contains("阀杆"));

    let mut scene = chat.scene_state().unwrap();
    scene.location = "塔顶夹层".into();
    chat.set_scene_state(&scene);
    assert!(local_memory_notes(&chat).is_empty());
}

#[test]
fn split_scene_offscreen_target_rotates_between_locations() {
    use dimworld_domain::SceneState;

    let mut chat = ChatFile {
        header: json!({ "chat_metadata": {} }),
        messages: Vec::new(),
        timing_len_hint: None,
    };
    let mut scene = SceneState {
        location: "大钟楼齿轮室".into(),
        ..Default::default()
    };
    scene.pin_actor("aida", "锅炉房");
    scene.pin_actor("horn", "塔顶夹层");
    chat.set_scene_state(&scene);
    let group = Group {
        members: vec!["aida".into(), "horn".into(), "fuse".into()],
        ..Default::default()
    };
    let targets = choose_offscreen_targets(&chat, &group);
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].location, "塔顶夹层");
    assert_eq!(targets[0].actor_id, "horn");
    assert_eq!(targets[1].location, "锅炉房");
    assert_eq!(targets[1].actor_id, "aida");

    let first = choose_offscreen_target(&chat, &group).expect("应选出一条分线");
    assert_eq!(first.location, "塔顶夹层");
    assert_eq!(first.actor_id, "horn");

    let mut beat = ChatMessage::assistant("霍恩", "我把烟斗磕了磕。");
    beat.set_speaker_id("horn");
    scene::set_message_location(&mut beat, "塔顶夹层");
    if !beat.extra.is_object() {
        beat.extra = json!({});
    }
    beat.extra["dimworld_offscreen"] = Value::Bool(true);
    chat.messages.push(beat);
    let second = choose_offscreen_target(&chat, &group).expect("另一条分线仍应可选");
    assert_eq!(second.location, "锅炉房");
    assert_eq!(second.actor_id, "aida");
}

#[test]
fn streamed_text_wins_when_saved_actor_text_is_a_truncated_prefix() {
    let full = "我把半瓶松节油搁在齿槽边，瓶口冲着艾达：“别看我，闻。”";
    let cut = "我把半瓶松节油搁在齿槽边，瓶口冲着艾达";
    assert_eq!(prefer_streamed_text(cut, full), full);
    assert_eq!(prefer_streamed_text("完整一句。", "完整"), "完整一句。");
    assert_eq!(prefer_streamed_text("半句", "另半句"), "半句");
}

#[test]
fn perspective_defaults_to_first_person_and_round_trips() {
    let mut chat = ChatFile {
        header: json!({ "chat_metadata": {} }),
        messages: Vec::new(),
        timing_len_hint: None,
    };
    assert_eq!(
        perspective_from_header(&chat),
        ScenePerspective::FirstPerson
    );
    set_perspective_in_header(&mut chat, ScenePerspective::ThirdLimited);
    assert_eq!(
        perspective_from_header(&chat),
        ScenePerspective::ThirdLimited
    );
    assert_eq!(
        chat.header
            .pointer("/chat_metadata/dimworld_perspective")
            .and_then(Value::as_str),
        Some("third_limited")
    );
}

#[test]
fn live_perspective_rejects_omniscient_and_downgrades_legacy_header() {
    assert_eq!(
        resolve_live_perspective(
            Some(ScenePerspective::ThirdOmniscient),
            ScenePerspective::FirstPerson
        ),
        Err("实时场景不支持第三人称全知；请切到第一人称或第三人称有限。全知只用于回放/小说化。")
    );
    assert_eq!(
        resolve_live_perspective(None, ScenePerspective::ThirdOmniscient),
        Ok(ScenePerspective::ThirdLimited)
    );
    assert_eq!(
        resolve_live_perspective(
            Some(ScenePerspective::ThirdLimited),
            ScenePerspective::FirstPerson
        ),
        Ok(ScenePerspective::ThirdLimited)
    );
    assert_eq!(
        resolve_live_perspective(None, ScenePerspective::FirstPerson),
        Ok(ScenePerspective::FirstPerson)
    );
}

#[test]
fn group_scene_request_accepts_optional_perspective() {
    let request: GroupSceneRequest = serde_json::from_value(json!({
        "user_input": "我推门进去。",
        "perspective": "third_omniscient"
    }))
    .expect("场景请求应接受视角字段");
    assert_eq!(request.perspective, Some(ScenePerspective::ThirdOmniscient));
}

#[test]
fn parse_actor_decision_accepts_fenced_json() {
    let decision = parse_actor_decision(
        "```json\n{\"speak\":true,\"text\":\"你等等。\",\"delay_ms\":420,\"to\":\"巴伦\",\"aside\":true}\n```",
    );
    assert!(decision.speak);
    assert_eq!(decision.text, "你等等。");
    assert_eq!(decision.delay_ms, 420);
    assert_eq!(decision.reply_to.as_deref(), Some("巴伦"));
    assert!(decision.aside);
}

#[test]
fn parse_actor_decision_honors_pass() {
    let decision = parse_actor_decision("{\"speak\":false}");
    assert!(!decision.speak);
    let decision = parse_actor_decision("[pass]");
    assert!(!decision.speak);
}

#[test]
fn parse_actor_decision_keeps_first_complete_object() {
    let decision =
        parse_actor_decision("{\"speak\":true,\"text\":\"我退半步。\"}\n{\"speak\":false}");
    assert!(decision.speak);
    assert_eq!(decision.text, "我退半步。");
}

#[test]
fn parse_actor_decision_falls_back_to_plain_text() {
    let decision = parse_actor_decision("都快晌午了。");
    assert!(decision.speak);
    assert_eq!(decision.text, "都快晌午了。");
}

#[test]
fn actor_stream_text_reads_partial_json() {
    let raw = "```json\n{\"speak\":true,\"text\":\"地下迷宫";
    assert_eq!(actor_stream_text(raw).as_deref(), Some("地下迷宫"));
    let raw = "{\"speak\":true,\"text\":\"他说：\\\"别动。\\\"\"}";
    assert_eq!(actor_stream_text(raw).as_deref(), Some("他说：\"别动。\""));
    let raw = "{\"speak\":true,\"text\":\"第一行\\n第二行\"}";
    assert_eq!(actor_stream_text(raw).as_deref(), Some("第一行\n第二行"));
}

#[test]
fn actor_stream_text_waits_for_complete_escape() {
    assert_eq!(
        actor_stream_text("{\"text\":\"半截\\").as_deref(),
        Some("半截")
    );
    assert_eq!(
        actor_stream_text("{\"text\":\"半截\\u4e2").as_deref(),
        Some("半截")
    );
    assert_eq!(
        actor_stream_text("{\"text\":\"半截\\u4e2d\"}").as_deref(),
        Some("半截中")
    );
    assert_eq!(actor_stream_text("{\"speak\":false}"), None);
}

#[test]
fn parse_actor_decision_recovers_truncated_json() {
    let decision = parse_actor_decision(
        "{\"speak\":true,\"text\":\"我按紧剑柄。我最在意戒律堂别往我身后看。活下来，丹药我给你双份；丹和",
    );
    assert!(decision.speak);
    assert_eq!(
        decision.text,
        "我按紧剑柄。我最在意戒律堂别往我身后看。活下来，丹药我给你双份；丹和"
    );
    assert!(!decision.text.contains("\"speak\""));
}

#[test]
fn ensemble_note_keeps_stage_before_rules() {
    let note = ensemble_author_note(
        Some("[暗场] 当前时间：晌午。"),
        false,
        false,
        ScenePerspective::FirstPerson,
    );
    assert!(note.starts_with("[当前舞台]"));
    assert!(note.contains("晌午"));
    assert!(note.contains("群聊接话规则"));
    assert!(note.contains("主接话人"));
    assert!(note.contains("第一人称在场"));
    assert!(!note.contains("[多人接话模式]"));
}

#[test]
fn ensemble_note_allows_multi_speaker_when_requested() {
    let note = ensemble_author_note(None, false, true, ScenePerspective::ThirdLimited);
    assert!(note.contains("[多人接话模式]"));
    assert!(note.contains("不是每个人都必须说"));
    assert!(note.contains("只有明确补充、反对或追问才开口"));
    assert!(note.contains("第三人称有限"));
    assert!(!note.contains("不要因为主接话人已经开口就默认 pass"));
}

#[test]
fn baton_note_only_gives_the_floor_to_one_actor() {
    let note = ensemble_author_note(None, false, false, ScenePerspective::FirstPerson);
    assert!(
        actor_baton_note(&note, true, "米拉", false, true, false, false).contains("主接话人是你")
    );
    assert!(
        actor_baton_note(&note, true, "米拉", false, false, false, false).contains("也可以 pass")
    );
    assert!(
        actor_baton_note(&note, false, "米拉", false, true, false, false).contains("你默认 pass")
    );
    assert!(
        actor_baton_note(&note, false, "米拉", true, true, false, false).contains("允许少量插话")
    );
    let reaction = actor_baton_note(&note, false, "米拉", false, true, true, true);
    assert!(reaction.contains("本轮你只做反应"));
    assert!(reaction.contains("不能 pass"));
    assert!(reaction.contains("不要回答玩家的问题"));
    assert!(reaction_only_allows(
        TurnType::Reaction,
        "嗯。",
        false,
        false
    ));
    assert!(reaction_only_allows(
        TurnType::Full,
        "不知道。",
        false,
        false
    ));
    assert!(reaction_only_allows(
        TurnType::Full,
        "（按剑不动）灯铃都没响清，师叔就别拿含混话当证了。",
        false,
        false
    ));
    // 一个动作加半句话，长度 36 左右，是现场旁听能接受的即时反应，
    // 不该因为旧 28 字上限在落盘时被删掉。
    assert!(reaction_only_allows(
        TurnType::Full,
        "我摸了下腰间铜哨，又矮身退了半步——这火可别赖我头上，炉子不是我添的柴。",
        false,
        false
    ));
    assert!(!reaction_only_allows(
        TurnType::Full,
        "我觉得这件事要从长计议，先看看柴够不够，再决定今晚怎么安排，另外还得问问其他人有没有别的想法，免得临时出岔子。",
        false,
        false
    ));
    assert!(!reaction_only_allows(
        TurnType::Reaction,
        "这句话虽然标了短反应，但实际上已经远远超过四十四个字，不能再算即时反应，否则旁听者会借机写出一整段完整回答，把多人对话又变成轮流发言。",
        false,
        false
    ));
    // 导演点名要反应时，一个 30 字的动作应该能过，而不是被 12 字上限误杀。
    assert!(reaction_only_allows(
        TurnType::Full,
        "（用剑鞘拨开丹炉那边飘来的毒烟，退半步）",
        false,
        true
    ));
}

#[test]
fn ensemble_rules_cover_prop_boundary_and_default_pass() {
    assert!(ENSEMBLE_RULES.contains("不要拿别人的"));
    assert!(ENSEMBLE_RULES.contains("默认 pass"));
    assert!(ENSEMBLE_RULES.contains("短反应"));
    assert!(ENSEMBLE_RULES.contains("[本轮已说]"));
    assert!(ENSEMBLE_RULES.contains("不要借用其他角色的自称"));
    assert!(ENSEMBLE_RULES.contains("不要每拍都用同一个身体动作开场"));
}

#[test]
fn duplicate_actor_text_is_detected() {
    assert!(text_too_similar(
        "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。",
        "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。"
    ));
    assert!(!text_too_similar(
        "（把剑放下）不是搪塞。明天公所里，你当面问，我当面答。",
        "（把烟袋收好）天亮再走。雾里别答应叫你名字的人。"
    ));
}

#[test]
fn collective_reply_requests_open_more_than_two_slots() {
    assert!(wants_collective_reply(
        "你们三个，各自用一句话说，今晚最该先查什么。"
    ));
    assert!(wants_collective_reply(
        "好。那今晚先查令牌，谁赞成，谁反对？"
    ));
    assert!(wants_collective_reply("每个人说一句。"));
    assert!(wants_collective_reply("你们两位分别说。"));
    assert!(!wants_collective_reply("陆无咎，你怎么看？"));
    assert!(!wants_collective_reply("你们听见有人在哭吗？"));
    assert!(!wants_collective_reply(
        "都别动。先把丹炉的火压下去，再说话。"
    ));
}

#[test]
fn addressed_speakers_only_counts_vocatives() {
    let names = vec!["艾琳".to_string(), "巴伦".to_string(), "米拉".to_string()];
    assert_eq!(addressed_speakers("艾琳，帮我看看。", &names), vec!["艾琳"]);
    assert_eq!(
        addressed_speakers("巴伦，最后一句忠告是什么？", &names),
        vec!["巴伦"]
    );
    assert_eq!(
        addressed_speakers("巴伦爷爷，出发前还要找谁盖章？", &names),
        vec!["巴伦"]
    );
    assert!(addressed_speakers("巴伦爷爷说得对。", &names).is_empty());
    assert!(addressed_speakers("你们听见有人在哭吗？", &names).is_empty());
    assert!(addressed_speakers("艾琳说得对。", &names).is_empty());
    assert_eq!(
        addressed_speakers("再见，艾琳。再见，巴伦。", &names),
        vec!["艾琳", "巴伦"]
    );
    let split_names = vec!["艾达".to_string(), "霍恩".to_string(), "柯拉".to_string()];
    assert_eq!(
        addressed_speakers("我问霍恩：刚才你们这边问出什么了？", &split_names),
        vec!["霍恩"]
    );
    assert_eq!(
        addressed_speakers("艾达，别碰手轮。", &split_names),
        vec!["艾达"]
    );
}

#[test]
fn addressed_speakers_recognizes_surname_and_title() {
    let names = vec![
        "何守拙".to_string(),
        "沈照微".to_string(),
        "周铁栓".to_string(),
    ];
    assert_eq!(
        addressed_speakers("何执事，册子还差哪一页？", &names),
        vec!["何守拙"]
    );
    assert_eq!(
        addressed_speakers("沈师姐，封条按哪边？", &names),
        vec!["沈照微"]
    );
    assert_eq!(
        addressed_speakers("周师兄和沈师姐都来看看。", &names),
        vec!["周铁栓", "沈照微"]
    );
    // 同姓时不能靠“姓+职衔”猜人，避免把话错派给另一个同姓角色。
    let same_surname = vec!["沈照微".to_string(), "沈照白".to_string()];
    assert!(addressed_speakers("沈师姐，封条按哪边？", &same_surname).is_empty());
}

#[test]
fn scene_addressees_prefer_vocative_then_pronoun_then_group() {
    let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
    let directed = resolve_scene_addressees("哦。你不想活了", &names, Some("沈照微"));
    assert_eq!(directed.names, vec!["沈照微"]);
    assert!(!directed.group);
    assert!(directed.expects_reply);

    let explicit = resolve_scene_addressees("陆无咎，你怎么看？", &names, Some("沈照微"));
    assert_eq!(explicit.names, vec!["陆无咎"]);

    let group = resolve_scene_addressees("你们也是这么想的么", &names, Some("沈照微"));
    assert!(group.group);
    assert!(group.names.is_empty());
    assert!(group.expects_reply);

    let quiet = resolve_scene_addressees("嗯", &names, Some("沈照微"));
    assert!(quiet.names.is_empty());
    assert!(!quiet.group);
    assert!(!quiet.expects_reply);
    assert!(is_short_reaction("嗯"));
    assert!(is_short_reaction("哈哈"));
    assert!(!is_short_reaction("嗯，你不想活了"));
}

#[test]
fn reply_target_normalization_accepts_names_and_players() {
    let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
    assert_eq!(
        normalize_reply_to(Some("回复 沈照微"), "陆无咎", &names, "旅人"),
        Some("沈照微".to_string())
    );
    assert_eq!(
        normalize_reply_to(Some("玩家"), "沈照微", &names, "旅人"),
        Some("旅人".to_string())
    );
    assert_eq!(
        normalize_reply_to(Some("沈照微"), "沈照微", &names, "旅人"),
        None
    );
    assert_eq!(
        normalize_reply_to(Some("无关的人"), "陆无咎", &names, "旅人"),
        None
    );
}

#[test]
fn requested_aside_target_reads_explicit_stage_direction() {
    let names = vec!["沈照微".to_string(), "陆无咎".to_string()];
    assert_eq!(
        requested_aside_target(
            "陆无咎，你压低声音，只让沈照微一个人听见：今晚别信何守拙。",
            &names,
            "旅人"
        ),
        Some("沈照微".to_string())
    );
    assert_eq!(
        requested_aside_target("你低声对陆无咎说一句。", &names, "旅人"),
        Some("陆无咎".to_string())
    );
    assert_eq!(
        requested_aside_target(
            "沈照微，你压低声音，只让我一个人听见：别回头。",
            &names,
            "旅人"
        ),
        Some("旅人".to_string())
    );
    assert_eq!(
        requested_aside_target("你耳语给玩家听。", &names, "旅人"),
        Some("旅人".to_string())
    );
    assert_eq!(
        requested_aside_target(
            "隼，你过来，低声只告诉我：公路下面到底埋了什么？",
            &names,
            "旅人"
        ),
        Some("旅人".to_string())
    );
    assert_eq!(
        requested_aside_target(
            "陆无咎，你过来，低声只告诉我一个人：这炉子是谁添的柴？",
            &names,
            "旅人"
        ),
        Some("旅人".to_string())
    );
    assert_eq!(
        requested_aside_target("你别低声下气地对陆无咎说话。", &names, "旅人"),
        None
    );
    assert_eq!(
        requested_aside_target(
            "刚才陆无咎对沈照微低声说了句话，你听见了吗？",
            &names,
            "旅人"
        ),
        None
    );
    assert_eq!(
        requested_aside_target("他低声对沈照微说了什么？", &names, "旅人"),
        None
    );
    assert_eq!(
        requested_aside_target("今晚大家怎么看？", &names, "旅人"),
        None
    );
}

#[test]
fn actor_stream_speaking_reads_partial_json() {
    assert_eq!(
        actor_stream_speaking(r#"{"speak":false,"text":"我退半步。"#),
        Some(false)
    );
    assert_eq!(
        actor_stream_speaking(r#"{"speak": true, "text":"我退半步。"#),
        Some(true)
    );
    assert_eq!(actor_stream_speaking(r#"{"text":"我退半步。"#), None);
    assert_eq!(
        actor_stream_speaking(r#"{"aside":false,"speak":false}"#),
        Some(false)
    );
}

#[test]
fn aside_earshot_only_includes_speaker_and_target() {
    let cast = vec![
        ("沈照微".to_string(), "shen".to_string()),
        ("陆无咎".to_string(), "lu".to_string()),
    ];
    assert_eq!(
        aside_earshot("lu", "沈照微", &cast, "旅人"),
        Some(vec!["lu".to_string(), "shen".to_string()])
    );
    assert_eq!(
        aside_earshot("lu", "旅人", &cast, "旅人"),
        Some(vec!["lu".to_string(), "user".to_string()])
    );
    assert_eq!(aside_earshot("lu", "不在场", &cast, "旅人"), None);
}

#[test]
fn message_earshot_filters_listener_context() {
    let mut message = ChatMessage::assistant("陆无咎", "别让她听见。");
    assert!(message_heard_by(&message, "沈照微"));
    set_message_earshot(
        &mut message,
        Some("沈照微"),
        Some(&["lu".to_string(), "shen".to_string()]),
    );
    assert!(message_heard_by(&message, "lu"));
    assert!(message_heard_by(&message, "shen"));
    assert!(!message_heard_by(&message, "he"));
    assert_eq!(message.extra["dimworld_aside_to"], "沈照微");
}

#[test]
fn scene_round_context_carries_prior_lines_and_baton_fallback() {
    let said = vec![
        SaidLine {
            speaker_id: "erin".to_string(),
            name: "艾琳".to_string(),
            text: "我听见了。".to_string(),
            reply_to: None,
            aside_to: None,
            turn_type: TurnType::Full,
            thread_id: None,
            earshot: None,
        },
        SaidLine {
            speaker_id: "baron".to_string(),
            name: "巴伦".to_string(),
            text: "别急。".to_string(),
            reply_to: Some("艾琳".to_string()),
            aside_to: None,
            turn_type: TurnType::Full,
            thread_id: None,
            earshot: None,
        },
    ];
    let context = scene_round_context(&said, "米拉", false, "米拉");
    assert!(context.contains("[本轮已说]"));
    assert!(context.contains("艾琳：我听见了。"));
    assert!(context.contains("巴伦（回艾琳）：别急。"));
    assert!(context.contains("主接话人米拉没有开口"));
    assert!(context.contains("不要复述"));
    assert!(context.contains("只写当前角色"));
    assert!(context.contains("不要写其他角色"));
}

#[test]
fn scene_round_context_hides_aside_from_other_listeners() {
    let said = vec![
        SaidLine {
            speaker_id: "baron".to_string(),
            name: "巴伦".to_string(),
            text: "别走。".to_string(),
            reply_to: Some("艾琳".to_string()),
            aside_to: Some("艾琳".to_string()),
            turn_type: TurnType::Full,
            thread_id: Some("aside-1-baron-erin".to_string()),
            earshot: Some(vec!["baron".into(), "erin".into()]),
        },
        SaidLine {
            speaker_id: "erin".to_string(),
            name: "艾琳".to_string(),
            text: "我不走。".to_string(),
            reply_to: Some("巴伦".to_string()),
            aside_to: None,
            turn_type: TurnType::Full,
            thread_id: Some("turn-1".to_string()),
            earshot: None,
        },
    ];
    let listener = scene_round_context(&said, "米拉", false, "米拉");
    assert!(!listener.contains("别走。"));
    assert!(listener.contains("艾琳（回巴伦）：我不走。"));
    let target = scene_round_context(&said, "米拉", false, "erin");
    assert!(target.contains("巴伦（低声给艾琳）：别走。"));
}

#[test]
fn actor_text_drops_own_prefix_and_other_speaker_tail() {
    let names = vec![
        "艾琳".to_string(),
        "巴伦".to_string(),
        "米拉".to_string(),
        "沈照微".to_string(),
    ];
    assert_eq!(
        sanitize_actor_text("我看向沈照微：她走了。", "米拉", &names),
        "我看向沈照微"
    );
    assert_eq!(
        sanitize_actor_text(
            "[米拉] [米拉] （把药箱放下）我答过了。\n[巴伦] 别问了。\n[艾琳] 走吧。",
            "米拉",
            &names
        ),
        "（把药箱放下）我答过了。"
    );
    assert_eq!(sanitize_actor_text("【巴伦】别问了。", "米拉", &names), "");
    assert_eq!(
        sanitize_actor_text("[场景] 雨夜。\n（她抬眼）我说。", "米拉", &names),
        "[场景] 雨夜。\n（她抬眼）我说。"
    );
    assert_eq!(
        sanitize_actor_text("[米拉] （她抬眼）我说。[巴伦] 别问了。", "米拉", &names),
        "（她抬眼）我说。"
    );
    assert_eq!(
        sanitize_actor_text("米拉：我答过了。\n巴伦：别问了。", "米拉", &names),
        "我答过了。"
    );
    assert_eq!(sanitize_actor_text("巴伦：别问了。", "米拉", &names), "");
}

#[test]
fn scene_attempts_respect_cost_cap_and_explicit_override() {
    assert_eq!(scene_max_attempts(false, 4, 8), 4);
    assert_eq!(scene_max_attempts(false, 1, 8), 1);
    assert_eq!(scene_max_attempts(true, 4, 8), 8);
    assert_eq!(scene_max_attempts(false, 6, 3), 3);
}

#[test]
fn set_message_reply_to_keeps_existing_extra_fields() {
    let mut message = ChatMessage::assistant("米拉", "别告诉别人。");
    message.extra = serde_json::json!({"speaker_id": "mira"});
    set_message_reply_to(&mut message, Some("巴伦"));
    assert_eq!(message.extra["speaker_id"], "mira");
    assert_eq!(message.extra["dimworld_reply_to"], "巴伦");
}

#[test]
fn set_message_present_keeps_existing_extra_fields() {
    let mut message = ChatMessage::assistant("米拉", "别告诉别人。");
    message.extra = serde_json::json!({"speaker_id": "mira"});
    set_message_present(&mut message, &["mira".to_string(), "lyra".to_string()]);
    assert_eq!(message.extra["speaker_id"], "mira");
    assert_eq!(message.extra["present"][0], "mira");
    assert_eq!(message.extra["present"][1], "lyra");
}

#[test]
fn turn_type_prefers_explicit_but_blocks_hidden_long_lines() {
    assert_eq!(
        TurnType::resolve(Some("reaction"), "嗯。"),
        TurnType::Reaction
    );
    assert_eq!(
        TurnType::resolve(Some("reaction"), "我把剑横在门口，谁也别想进来。"),
        TurnType::Full
    );
    assert_eq!(
        TurnType::resolve(Some("nonverbal"), "（把伞收起）"),
        TurnType::Nonverbal
    );
    assert_eq!(
        TurnType::resolve(Some("pass"), "我还在这里。"),
        TurnType::Full
    );
    assert_eq!(TurnType::resolve(None, "（沉默）"), TurnType::Nonverbal);
    assert_eq!(TurnType::resolve(None, "好。"), TurnType::Reaction);
}

#[test]
fn private_thread_ids_pair_both_directions() {
    let actors = vec![
        ("沈照微".to_string(), "shen".to_string()),
        ("陆无咎".to_string(), "lu".to_string()),
    ];
    let left = thread_id_for_reply(3, "turn-3", "shen", Some("陆无咎"), &actors);
    let right = thread_id_for_reply(3, "turn-3", "lu", Some("沈照微"), &actors);
    assert_eq!(left, right);
    assert_eq!(left, "aside-3-lu-shen");
}

#[test]
fn active_private_thread_continues_alternating_aside() {
    let thread = "aside-3-lu-shen".to_string();
    let said = vec![
        SaidLine {
            speaker_id: "shen".to_string(),
            name: "沈照微".to_string(),
            text: "别出声。".to_string(),
            reply_to: None,
            aside_to: Some("陆无咎".to_string()),
            turn_type: TurnType::Full,
            thread_id: Some(thread.clone()),
            earshot: Some(vec!["shen".into(), "lu".into()]),
        },
        SaidLine {
            speaker_id: "lu".to_string(),
            name: "陆无咎".to_string(),
            text: "怎么了。".to_string(),
            reply_to: None,
            aside_to: Some("沈照微".to_string()),
            turn_type: TurnType::Full,
            thread_id: Some(thread),
            earshot: Some(vec!["shen".into(), "lu".into()]),
        },
    ];
    let actors = vec![
        ("沈照微".to_string(), "shen".to_string()),
        ("陆无咎".to_string(), "lu".to_string()),
    ];
    let active = active_private_thread(&said, &actors).expect("侧对话应续写");
    assert_eq!(active.next_id, "shen");
    assert_eq!(active.other_id, "lu");
    assert_eq!(active.other_name, "陆无咎");
}

#[test]
fn active_private_thread_starts_from_single_aside() {
    let said = vec![SaidLine {
        speaker_id: "lyra".to_string(),
        name: "Lyra".to_string(),
        text: "今晚谁在门外？".to_string(),
        reply_to: Some("Rowan".to_string()),
        aside_to: Some("Rowan".to_string()),
        turn_type: TurnType::Full,
        thread_id: Some("aside-1-lyra-rowan".to_string()),
        earshot: Some(vec!["lyra".into(), "rowan".into()]),
    }];
    let actors = vec![
        ("Lyra".to_string(), "lyra".to_string()),
        ("Rowan".to_string(), "rowan".to_string()),
    ];
    let active = active_private_thread(&said, &actors).expect("第一句低声后应让目标回应");
    assert_eq!(active.next_id, "rowan");
    assert_eq!(active.other_name, "Lyra");
}

#[test]
fn large_cast_focus_keeps_small_cluster_and_saved_focus() {
    let cards: Vec<(String, CharacterCard)> = (0..10)
        .map(|index| {
            (
                format!("id{index}"),
                CharacterCard {
                    id: format!("id{index}"),
                    name: format!("角色{index}"),
                    ..Default::default()
                },
            )
        })
        .collect();
    let group = Group {
        id: "inn".into(),
        members: cards.iter().map(|(id, _)| id.clone()).collect(),
        ..Default::default()
    };
    let silence = HashMap::new();
    let focus = select_scene_focus(
        &cards,
        &["角色9".to_string()],
        "id0",
        None,
        &["id1".to_string()],
        &group,
        "角色9 在吗",
        &silence,
        None,
        3,
    );
    assert_eq!(focus.len(), 3);
    assert!(focus.iter().any(|id| id == "id9"));
    assert!(focus.iter().any(|id| id == "id0"));
    assert!(focus.iter().any(|id| id == "id1"));
    assert_eq!(scene_focus_limit(3), 3);
    assert_eq!(scene_focus_limit(6), 4);
    assert_eq!(scene_focus_limit(10), 3);
}

#[test]
fn actor_priority_rotates_away_from_last_public_speaker() {
    let mut group = Group {
        id: "inn".into(),
        members: vec!["lyra".into(), "rowan".into()],
        ..Default::default()
    };
    group.member_config.insert(
        "lyra".into(),
        dimworld_domain::GroupMemberConfig {
            weight: 2,
            ..Default::default()
        },
    );
    let fresh = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, None, 0);
    let rotated = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, Some("lyra"), 0);
    assert_eq!(fresh - rotated, 180);
    // 久未开口的人要压过刚刚说过话的人，避免只有最近两三个人轮流开口。
    let silent = actor_priority(&group, "今晚怎么样", "lyra", "Lyra", 0, Some("lyra"), 12);
    assert!(silent > rotated);
}

#[test]
fn actor_priority_breakdown_cools_recent_speakers_with_decay() {
    let group = Group {
        id: "inn".into(),
        members: vec!["a".into(), "b".into(), "c".into(), "d".into()],
        ..Default::default()
    };
    let context = DirectorContext {
        recent_speakers: vec!["a".into(), "b".into(), "c".into()],
        ..Default::default()
    };
    let a = actor_priority_breakdown(
        &group,
        "今晚怎么样",
        "a",
        "阿",
        0,
        Some("a"),
        0,
        Some(&context),
    );
    let b = actor_priority_breakdown(
        &group,
        "今晚怎么样",
        "b",
        "白",
        0,
        Some("a"),
        0,
        Some(&context),
    );
    let c = actor_priority_breakdown(
        &group,
        "今晚怎么样",
        "c",
        "迟",
        0,
        Some("a"),
        0,
        Some(&context),
    );
    let d = actor_priority_breakdown(
        &group,
        "今晚怎么样",
        "d",
        "丁",
        0,
        Some("a"),
        0,
        Some(&context),
    );
    assert_eq!(a.recency, -180);
    assert_eq!(b.recency, -125);
    assert_eq!(c.recency, -70);
    assert_eq!(d.recency, 0);
    assert!(d.total > a.total && d.total > b.total && d.total > c.total);
}

#[test]
fn director_context_relation_and_goal_tilt_priority() {
    let group = Group {
        id: "inn".into(),
        members: vec!["rowan".into(), "lyra".into(), "guard".into()],
        ..Default::default()
    };
    let belief = |actor: &str, trust: i32| dimworld_domain::ActorBelief {
        actor_id: actor.into(),
        target_id: "lyra".into(),
        trust,
        ..Default::default()
    };
    let mut wants = HashMap::new();
    wants.insert("rowan".to_string(), "去钟楼帮 Lyra 找回钥匙".to_string());
    let context = DirectorContext {
        recent_speakers: vec!["lyra".into()],
        beliefs: vec![belief("rowan", 85), belief("guard", -80)],
        wants,
        target_ids: vec!["lyra".into()],
    };
    // 不点名 Lyra，让关系与目标成为区分项；Lyra 本身刚说过话被冷却。
    let rowan = actor_priority_breakdown(
        &group,
        "钟楼的钥匙还在吗",
        "rowan",
        "Rowan",
        0,
        Some("lyra"),
        0,
        Some(&context),
    );
    let guard = actor_priority_breakdown(
        &group,
        "钟楼的钥匙还在吗",
        "guard",
        "Guard",
        0,
        Some("lyra"),
        0,
        Some(&context),
    );
    let lyra = actor_priority_breakdown(
        &group,
        "钟楼的钥匙还在吗",
        "lyra",
        "Lyra",
        0,
        Some("lyra"),
        0,
        Some(&context),
    );
    assert!(rowan.relational > 0, "高信任会主动帮腔：{rowan:?}");
    assert!(guard.relational > 0, "高敌意也会主动拆台：{guard:?}");
    assert!(lyra.relational == 0, "被讨论者本人不吃关系加成");
    assert!(rowan.goal > 0, "beat 欲望与玩家话题重合应加分：{rowan:?}");
    assert_eq!(guard.goal, 0);
    let plain_rowan = actor_priority(
        &group,
        "钟楼的钥匙还在吗",
        "rowan",
        "Rowan",
        0,
        Some("lyra"),
        0,
    );
    assert!(
        rowan.total > plain_rowan,
        "导演上下文应让相关演员更容易接话"
    );
    assert_eq!(
        rowan.total,
        rowan.mentioned
            + rowan.weight
            + rowan.order
            + rowan.recency
            + rowan.silence
            + rowan.relational
            + rowan.goal
    );
}

struct PacedActorModel {
    chunks: Vec<(ChatDelta, u64)>,
}

#[async_trait::async_trait]
impl ModelPort for PacedActorModel {
    async fn stream_chat(
        &self,
        _request: ChatRequest,
    ) -> Result<dimworld_llm::ChatStream, dimworld_llm::LlmError> {
        let items: Vec<(Result<ChatDelta, dimworld_llm::LlmError>, u64)> = self
            .chunks
            .iter()
            .cloned()
            .map(|(chunk, delay)| (Ok(chunk), delay))
            .collect();
        let stream = futures_util::stream::iter(items).then(|(item, delay)| async move {
            sleep(Duration::from_millis(delay)).await;
            item
        });
        Ok(dimworld_llm::ChatStream::new(stream))
    }
}

#[tokio::test]
async fn actor_attempt_stops_when_same_beat_speaker_adds_twelve_chars() {
    let model: Arc<dyn ModelPort> = Arc::new(PacedActorModel {
        chunks: vec![
            (
                ChatDelta::Content("{\"speak\":true,\"text\":\"我先说一句".into()),
                5,
            ),
            (ChatDelta::Content("话，你等".into()), 5),
            (ChatDelta::Content("我把这句说完。\"}".into()), 5),
            (ChatDelta::Reasoning("还在想".into()), 500),
        ],
    });
    let (baton_tx, baton_rx) = tokio::sync::watch::channel(String::new());
    let (tx, _rx) = tokio::sync::mpsc::channel(64);
    let partial = Arc::new(std::sync::Mutex::new(String::new()));
    let attempt = run_actor_attempt(
        model,
        ChatRequest::default(),
        "shen",
        "沈照微",
        true,
        false,
        None,
        partial.clone(),
        Some(baton_rx),
        &tx,
    );
    let trigger = async {
        sleep(Duration::from_millis(60)).await;
        baton_tx
            .send("主接话人又说了十二个字以上的新内容".into())
            .expect("baton watch 应仍开着");
    };
    let ((result, interrupted), _) = tokio::join!(attempt, trigger);
    assert!(interrupted, "同拍新增 12 字且自己已开口时应打断");
    assert!(result.is_err());
    let draft = partial.lock().map(|text| text.clone()).unwrap_or_default();
    assert!(
        draft.chars().count() >= 8,
        "打断时应已经有可替换的草稿：{draft}"
    );
}

#[test]
fn actor_replace_wire_event_is_explicit() {
    let event = StreamEvent::ActorReplace {
        speaker_id: "shen".into(),
        speaker_name: "沈照微".into(),
        text: "我改口。".into(),
    };
    let value = serde_json::to_value(&event).expect("事件应能序列化");
    assert_eq!(value["type"], "actor_replace");
    assert_eq!(value["speaker_name"], "沈照微");
    assert_eq!(value["text"], "我改口。");
}

#[test]
fn actor_revision_context_keeps_draft_and_heard_line() {
    let context = actor_revision_context("我先说一句", "后面那句已经说完了");
    assert!(context.contains("我先说一句"));
    assert!(context.contains("后面那句已经说完了"));
    assert!(context.contains("不要复述"));
}

struct RewritingActorModel {
    calls: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl ModelPort for RewritingActorModel {
    async fn stream_chat(
        &self,
        _request: ChatRequest,
    ) -> Result<dimworld_llm::ChatStream, dimworld_llm::LlmError> {
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let chunks: Vec<(ChatDelta, u64)> = if call == 0 {
            vec![
                (
                    ChatDelta::Content("{\"speak\":true,\"text\":\"我先说一句".into()),
                    5,
                ),
                (ChatDelta::Content("话，你等".into()), 5),
                (ChatDelta::Reasoning("还在想".into()), 500),
            ]
        } else {
            vec![(
                ChatDelta::Content(
                    "{\"speak\":true,\"text\":\"我改口了。这才是我最后说的。\",\"turn_type\":\"full\"}"
                        .into(),
                ),
                1,
            )]
        };
        let items: Vec<(Result<ChatDelta, dimworld_llm::LlmError>, u64)> = chunks
            .into_iter()
            .map(|(chunk, delay)| (Ok(chunk), delay))
            .collect();
        let stream = futures_util::stream::iter(items).then(|(item, delay)| async move {
            sleep(Duration::from_millis(delay)).await;
            item
        });
        Ok(dimworld_llm::ChatStream::new(stream))
    }
}

#[tokio::test]
async fn actor_plan_rewrites_once_and_returns_the_new_line() {
    let root = std::env::temp_dir().join(format!(
        "dimworld-actor-rewrite-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).expect("临时目录应能创建");
    let store = dimworld_store::Store::new(&root).expect("临时 store 应能打开");
    let model: Arc<dyn ModelPort> = Arc::new(RewritingActorModel {
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let engine = Engine::new(store, model.clone(), dimworld_core::EngineConfig::default());
    let plan = SceneActorPlan {
        id: "shen".into(),
        name: "沈照微".into(),
        card: CharacterCard::default(),
        request: ChatRequest {
            messages: vec![InMessage::new("user", "丹炉里有什么？")],
            ..ChatRequest::default()
        },
        timed_world_info: TimedWorldInfo::default(),
        variables: std::collections::BTreeMap::new(),
        user_name: "玩家".into(),
        prompt_tokens: 0,
        order: 0,
        priority: 0,
        reaction_only: false,
        reaction_required: false,
        progress: None,
        beat_contract: None,
    };
    let (baton_tx, baton_rx) = tokio::sync::watch::channel(String::new());
    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let run = run_actor_plan(
        &engine,
        model,
        &[],
        &[],
        "test-chat",
        plan,
        Some("[同拍已开口] 主接话人刚说到：「丹炉里」。".into()),
        Some(baton_rx),
        &tx,
    );
    let trigger = async {
        sleep(Duration::from_millis(60)).await;
        baton_tx
            .send("主接话人又说了十二个字以上的新内容".into())
            .expect("baton watch 应仍开着");
    };
    let (outcome, _) = tokio::join!(run, trigger);
    if let ActorOutcome::Draft(draft) = outcome {
        assert_eq!(draft.text, "我改口了。这才是我最后说的。");
    } else {
        panic!("应返回改写后的草稿");
    }
    let mut wire = String::new();
    while let Ok(item) = rx.try_recv() {
        let event = item.expect("SSE 事件应可发送");
        let response = axum::response::Sse::new(futures_util::stream::iter(vec![Ok::<
            _,
            std::convert::Infallible,
        >(event)]))
        .into_response();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("SSE body 应可读取");
        wire.push_str(&String::from_utf8_lossy(&bytes));
    }
    assert!(
        wire.contains("\"type\":\"actor_replace\""),
        "重写后应发出 actor_replace 事件：{wire}"
    );
    let _ = std::fs::remove_dir_all(root);
}
