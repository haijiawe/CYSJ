    use super::{
        PROMPT_OBSERVATION_BUDGET_CHARS, PROMPT_STEP_SUMMARY_CHARS, build_messages,
        build_messages_with_budget, build_native_messages, clip_for_prompt, extract_json,
        observation_limits, prompt_observation, unclipped_observation_budget,
    };
    use crate::{AgentAction, AgentHistoryMessage, AgentStep, PlannerRequest, ToolSpec};
    use serde_json::json;

    #[test]
    fn keeps_completed_turns_before_the_current_goal() {
        let request = PlannerRequest {
            goal: "继续".into(),
            system: None,
            history: vec![
                AgentHistoryMessage {
                    role: "user".into(),
                    content: "我叫阿澈".into(),
                },
                AgentHistoryMessage {
                    role: "assistant".into(),
                    content: "记住了，阿澈。".into(),
                },
                AgentHistoryMessage {
                    role: "system".into(),
                    content: "不该进入提示词".into(),
                },
            ],
            tools: Vec::new(),
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        let messages = build_native_messages(&request);
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[1].content, "我叫阿澈");
        assert_eq!(messages[2].role, "assistant");
        assert_eq!(messages[2].content, "记住了，阿澈。");
        assert_eq!(messages[3].role, "user");
        assert!(messages[3].content.contains("目标：\n继续"));
        assert!(
            !messages
                .iter()
                .any(|message| message.content.contains("不该进入"))
        );
    }

    #[test]
    fn injects_image_guide_only_when_image_tools_exist() {
        let with_image = PlannerRequest {
            goal: "画一只猫".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read(
                "image.generate",
                "生成图片",
                json!({"type": "object"}),
            )],
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        let without_image = PlannerRequest {
            goal: "总结".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps: Vec::new(),
            step: 0,
            context_note: None,
            todos: None,
        };
        for messages in [
            build_native_messages(&with_image),
            build_messages(&with_image),
        ] {
            assert!(messages[0].content.contains("图像工具约定"));
            assert!(messages[0].content.contains("image.generate"));
            assert!(messages[0].content.contains("media/images"));
        }
        for messages in [
            build_native_messages(&without_image),
            build_messages(&without_image),
        ] {
            assert!(!messages[0].content.contains("图像工具约定"));
        }
    }

    #[test]
    fn extracts_fenced_json() {
        let text = "```json\n{\"action\":\"finish\",\"answer\":\"好\"}\n```";
        let value = extract_json(text).unwrap();
        assert!(value.starts_with('{'));
        assert!(value.contains("\"finish\""));
    }

    #[test]
    fn rejects_non_object() {
        assert!(extract_json("[1,2,3]").is_none());
        assert!(extract_json("plain text").is_none());
    }

    #[test]
    fn clips_large_observation_for_prompt() {
        let value = json!({ "text": "x".repeat(8_000) });
        let clipped = prompt_observation(&value, Some(4_000), 0);
        assert!(clipped.chars().count() < 4_100);
        assert!(clipped.contains("输出已截断"));
        assert!(clipped.contains("原始"));
        assert!(clipped.contains("observation.read"));
        assert!(clipped.contains("\"step\": 1"));
    }

    #[test]
    fn keeps_observation_full_when_total_is_within_budget() {
        let steps = vec![AgentStep {
            index: 0,
            thought: None,
            action: AgentAction::Tool {
                name: "echo".into(),
                arguments: json!({}),
            },
            observation: Some(json!({ "text": "x".repeat(PROMPT_OBSERVATION_BUDGET_CHARS / 2) })),
            error: None,
            duration_ms: 1,
        }];
        let request = PlannerRequest {
            goal: "正常预算".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps,
            step: 1,
            context_note: None,
            todos: None,
        };
        assert!(unclipped_observation_budget(&request));
        for prompt in [build_native_messages(&request), build_messages(&request)] {
            assert!(
                prompt
                    .iter()
                    .any(|message| message.content.contains("x".repeat(1_000).as_str())),
                "未超预算时原生与 JSON 提示词都应保留完整 observation"
            );
        }
    }

    #[test]
    fn old_observations_shrink_before_recent_ones() {
        let steps: Vec<AgentStep> = (0..8)
            .map(|index| AgentStep {
                index,
                thought: None,
                action: AgentAction::Tool {
                    name: "file.read".into(),
                    arguments: json!({"path": format!("doc-{index}.md")}),
                },
                observation: Some(json!({ "text": "x".repeat(5_000) })),
                error: None,
                duration_ms: 1,
            })
            .collect();
        let request = PlannerRequest {
            goal: "读八份材料再总结".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read(
                "file.read",
                "读文件",
                json!({"type": "object"}),
            )],
            steps,
            step: 8,
            context_note: None,
            todos: None,
        };
        // 预算 20k 字符 → observation 预算 12k，而八步原始总量 40k。
        let limits = observation_limits(&request, Some(20_000));
        assert_eq!(limits[0], Some(240), "最早的步骤只留识别用的下限");
        assert!(limits[7].is_none(), "最近一步应完整保留");
        assert!(
            limits[0].unwrap() < limits[6].unwrap_or(usize::MAX),
            "越早的步骤额度不应高于更新的步骤"
        );

        let prompt_messages = build_messages_with_budget(&request, Some(20_000));
        let prompt: usize = prompt_messages
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        assert!(
            prompt < 20_000,
            "裁剪后提示词应落在上下文预算内，实际 {prompt} 字符"
        );
        let text = prompt_messages
            .iter()
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("输出已截断"));
        assert!(text.contains("observation.read"));
    }

    #[test]
    fn keeps_small_observation_untouched() {
        let text = "短输出";
        assert_eq!(
            clip_for_prompt(text, PROMPT_STEP_SUMMARY_CHARS),
            text.to_string()
        );
    }

    #[test]
    fn large_observations_do_not_blow_up_planner_prompt() {
        let steps = (0..10)
            .map(|index| AgentStep {
                index,
                thought: None,
                action: AgentAction::Tool {
                    name: "echo".into(),
                    arguments: json!({}),
                },
                observation: Some(json!({ "text": "x".repeat(50_000) })),
                error: None,
                duration_ms: 1,
            })
            .collect();
        let request = PlannerRequest {
            goal: "大输出压测".into(),
            system: None,
            history: Vec::new(),
            tools: vec![ToolSpec::read("echo", "回显", json!({"type": "object"}))],
            steps,
            step: 10,
            context_note: None,
            todos: None,
        };

        let native_chars: usize = build_native_messages(&request)
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        let json_messages = build_messages(&request);
        let json_chars: usize = json_messages
            .iter()
            .map(|message| message.content.chars().count())
            .sum();
        println!("planner prompt chars: native={native_chars}, json={json_chars}");
        assert!(
            native_chars < 60_000,
            "native 提示词仍随原始输出膨胀: {native_chars} 字符"
        );
        assert!(
            json_chars < 60_000,
            "JSON 提示词仍随原始输出膨胀: {json_chars} 字符"
        );
        assert!(
            json_messages
                .iter()
                .any(|message| message.content.contains("observation.read")),
            "JSON fallback 压缩后也必须提示可取回完整输出"
        );
    }
