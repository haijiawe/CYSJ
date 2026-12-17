//! 连续性账本测试：part3

use super::*;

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
