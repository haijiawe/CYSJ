use super::*;

use super::*;

    #[test]
    fn parses_fenced_json() {
        let value = parse_draft("```json\n{\"name\":\"林砚\"}\n```").unwrap();
        assert_eq!(value["name"], "林砚");
    }

    #[test]
    fn keeps_prose_out_of_the_way() {
        assert!(parse_draft("先说明一下：\n{\"name\":\"林砚\"}\n以上。").is_some());
        assert!(parse_draft("完全没有 JSON").is_none());
    }

    #[test]
    fn prompt_carries_brief_and_context() {
        let context = CreatorContext {
            scene: "打烊后的书店".into(),
            cast: vec!["林砚".into()],
            recent: vec!["雨这么大".into()],
        };
        let text = user_prompt("克制一点", &context, None);
        assert!(text.contains("克制一点"));
        assert!(text.contains("打烊后的书店"));
        assert!(text.contains("林砚"));
    }

    #[test]
    fn ensemble_prompt_requires_a_playable_cast_and_opening() {
        let limits = CreatorConstraints::default();
        let prompt = system_prompt("ensemble", &limits);
        assert!(prompt.contains("只做三件事"));
        assert!(prompt.contains("世界观"));
        assert!(prompt.contains("场景"));
        assert!(prompt.contains("角色恰好 3 个"));
        assert!(prompt.contains("first_mes"));
        assert!(prompt.contains("opening.speaker"));
        assert!(prompt.contains("单人可开演"));
        assert!(prompt.contains("1200"));
    }

    #[test]
    fn ensemble_issues_checks_world_cast_and_scene() {
        let valid = serde_json::json!({
            "world": {
                "book_name": "雪线",
                "entries": [
                    {"keys": ["铜钟"], "content": "当众说谎，铜钟会自己响半声，说谎的人要补写一条真话。"},
                    {"keys": ["三号房"], "content": "三号房每年换一次房牌，住进去的人第二天会少一个。"},
                    {"keys": ["铁炉"], "content": "铁炉只烧桦木，烧带字的木头会把上面的字念给全堂听。"}
                ]
            },
            "characters": [
                {"name": "柳三更", "tagline": "掌柜", "description": "守着账本", "personality": "笑着算账", "scenario": "柜台后擦账本", "first_mes": "住店先写字。"},
                {"name": "贺兰缺", "tagline": "猎户", "description": "抱着木匣", "personality": "话少", "scenario": "进门坐在炉边", "first_mes": "住到雪停。"},
                {"name": "阿箬", "tagline": "找哥哥的姑娘", "description": "兜帽滴水", "personality": "先笑后问", "scenario": "推门看房牌", "first_mes": "三号房住过谁？"}
            ],
            "opening": {
                "speaker": "柳三更",
                "scene": "冬至夜，雪线客栈大堂，三个人先后进门。",
                "text": "门被风撞开，柳三更把账本推到柜台外沿。",
                "beats": ["写下真名", "问房牌", "烧掉带字的木头"]
            }
        });
        assert!(ensemble_issues(&valid).is_empty());

        let weak = serde_json::json!({
            "world": {"book_name": "雪线", "entries": []},
            "characters": [
                {"name": "甲", "tagline": "掌柜", "description": "守着账本", "personality": "笑着算账", "scenario": "", "first_mes": ""}
            ],
            "opening": {"speaker": "乙", "scene": "", "text": "", "beats": []}
        });
        let issues = ensemble_issues(&weak);
        assert!(issues.iter().any(|issue| issue.contains("世界观少于 3 条")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("角色需要恰好 3 个"))
        );
        assert!(issues.iter().any(|issue| issue.contains("缺入场场景")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("第一幕缺时间地点"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("说话人不在角色表里"))
        );
    }

    #[test]
    fn repair_prompt_carries_the_missing_parts() {
        let messages = repair_messages(
            "ensemble",
            &CreatorConstraints::default(),
            r#"{"characters":[{"name":"林砚"}]}"#,
            &["林砚缺入场场景".into(), "第一幕缺时间地点".into()],
        );
        assert!(messages[1].content.contains("林砚缺入场场景"));
        assert!(messages[1].content.contains("第一幕缺时间地点"));
        assert!(messages[1].content.contains("上一版原文"));
        assert!(messages[1].content.contains("单个完整 JSON"));
    }

    #[test]
    fn ensemble_prompt_splits_character_fields() {
        let prompt = system_prompt("ensemble", &CreatorConstraints::default());
        assert!(prompt.contains("字段分工"));
        assert!(prompt.contains("personality 只写短行为倾向"));
        assert!(prompt.contains("不复述 description"));
        let single = system_prompt("character", &CreatorConstraints::default());
        assert!(single.contains("字段分工"));
        assert!(single.contains("personality 只写短行为倾向"));
    }

    #[test]
    fn ensemble_issues_rejects_personality_that_repeats_description() {
        let description = "柳三更在北境开了十七年客栈，左眉有一道旧疤，右手总按着账本，见到熟客会先让半步，遇到生人先看鞋。";
        let draft = serde_json::json!({
            "world": {"book_name": "雪线", "entries": [
                {"keys": ["铜钟"], "content": "当众说谎，铜钟会自己响半声，说谎的人要补写一条真话。"},
                {"keys": ["三号房"], "content": "三号房每年换一次房牌，住进去的人第二天会少一个。"},
                {"keys": ["铁炉"], "content": "铁炉只烧桦木，烧带字的木头会把上面的字念给全堂听。"}
            ]},
            "characters": [
                {"name": "柳三更", "tagline": "掌柜", "description": description, "personality": description, "scenario": "柜台后擦账本", "first_mes": "住店先写字。"},
                {"name": "贺兰缺", "tagline": "猎户", "description": "抱着木匣", "personality": "话少", "scenario": "进门坐在炉边", "first_mes": "住到雪停。"},
                {"name": "阿箬", "tagline": "找哥哥的姑娘", "description": "兜帽滴水", "personality": "先笑后问", "scenario": "推门看房牌", "first_mes": "三号房住过谁？"}
            ],
            "opening": {"speaker": "柳三更", "scene": "冬至夜，雪线客栈大堂。", "text": "门被风撞开。", "beats": ["写下真名"]}
        });
        let issues = ensemble_issues(&draft);
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("性格直接复述了描述")
                    || issue.contains("性格与描述大面积重复"))
        );
    }

    #[test]
    fn parses_ensemble_shape() {
        let value = parse_draft(
            r#"{"world":{"book_name":"雪灯"},"characters":[{"name":"林砚"},{"name":"阿栖"},{"name":"白鹭"}],"opening":{"speaker":"林砚","text":"雪落下来。"}}"#,
        )
        .unwrap();
        assert_eq!(value["characters"].as_array().unwrap().len(), 3);
        assert_eq!(value["opening"]["speaker"], "林砚");
    }
