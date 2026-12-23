    use super::*;

    fn history(text: &str) -> Vec<AgentHistoryMessage> {
        vec![AgentHistoryMessage {
            role: "user".into(),
            content: text.into(),
        }]
    }

    fn request(text: &str) -> PlannerRequest {
        PlannerRequest {
            goal: "测试".into(),
            system: Some("保持角色".into()),
            history: history(text),
            tools: vec![ToolSpec::read("read", "读", json!({"type": "object"}))],
            steps: vec![],
            step: 1,
            context_note: None,
            todos: None,
        }
    }

    fn call(name: &str) -> ToolCall {
        ToolCall {
            name: name.into(),
            arguments: json!({"path": "NOTES.md"}),
        }
    }

    #[test]
    fn the_phase_set_is_closed_and_named() {
        assert!(is_hook_phase("pre-step"));
        assert!(is_hook_phase("request"));
        assert!(is_hook_phase("request-error"));
        assert!(is_hook_phase("pre-tool"));
        assert!(is_hook_phase("post-tool"));
        assert!(!is_hook_phase("during-breakfast"));
        assert_eq!(HOOK_PHASES.len(), 5);
    }

    #[test]
    fn config_plugins_are_closed_and_phase_checked() {
        let config = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "deny-rm".into(),
                phase: "pre-tool".into(),
                kind: "deny-args".into(),
                enabled: true,
                params: json!({"needle": "rm -rf", "message": "危险命令"}),
            }],
        };
        let hooks = Hooks::from_config(&config).unwrap();
        let call = ToolCall {
            name: "exec".into(),
            arguments: json!({"command": "rm -rf /tmp/x"}),
        };
        let denied = hooks.run_pre_tool(0, &call).unwrap().unwrap();
        assert_eq!(denied.code.as_deref(), Some(CODE_HOOK_DENIED));
        assert!(denied.error.as_deref().unwrap().contains("危险命令"));
        let wrong = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "bad".into(),
                phase: "post-tool".into(),
                kind: "deny-args".into(),
                enabled: true,
                params: json!({"needle": "x"}),
            }],
        };
        assert!(Hooks::from_config(&wrong).is_err());
    }

    #[test]
    fn config_redact_output_rewrites_only_matching_text() {
        let config = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "redact-key".into(),
                phase: "post-tool".into(),
                kind: "redact-output".into(),
                enabled: true,
                params: json!({"needle": "sk-abc", "replacement": "[key]"}),
            }],
        };
        let hooks = Hooks::from_config(&config).unwrap();
        let call = ToolCall {
            name: "read_file".into(),
            arguments: json!({}),
        };
        let result = ToolResult::success("read_file", json!("token=sk-abc"), 0);
        let (next, changed) = hooks.run_post_tool(0, &call, result).unwrap();
        assert_eq!(next.output, json!("token=[key]"));
        assert_eq!(changed, vec!["redact-key".to_string()]);
    }

    #[test]
    fn no_hooks_is_inert() {
        let hooks = Hooks::none();
        assert!(hooks.is_empty());
        let input = history("原始");
        let (out, changed) = hooks.run_pre_step(1, &input).unwrap();
        assert_eq!(out, input);
        assert!(changed.is_empty());
        let req = request("原始");
        let (out, changed) = hooks.run_request(1, &req).unwrap();
        assert_eq!(out.history, req.history);
        assert_eq!(out.tools, req.tools);
        assert!(changed.is_empty());
    }

    #[test]
    fn pre_step_config_plugins_trim_history_and_inject_a_note() {
        let limit = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "keep-two".into(),
                phase: "pre-step".into(),
                kind: "history-limit".into(),
                enabled: true,
                params: json!({"max_messages": 2}),
            }],
        };
        let input = vec![
            AgentHistoryMessage {
                role: "user".into(),
                content: "第一句".into(),
            },
            AgentHistoryMessage {
                role: "assistant".into(),
                content: "第二句".into(),
            },
            AgentHistoryMessage {
                role: "user".into(),
                content: "第三句".into(),
            },
        ];
        let (trimmed, changed) = Hooks::from_config(&limit)
            .unwrap()
            .run_pre_step(1, &input)
            .unwrap();
        assert_eq!(trimmed.len(), 2);
        assert_eq!(trimmed[0].content, "第二句");
        assert_eq!(trimmed[1].content, "第三句");
        assert_eq!(changed, vec!["keep-two".to_string()]);

        let note = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "stage-note".into(),
                phase: "pre-step".into(),
                kind: "context-note".into(),
                enabled: true,
                params: json!({"text": "当前只在驿站，不要提城外的事", "position": "append"}),
            }],
        };
        let hooks = Hooks::from_config(&note).unwrap();
        let (injected, changed) = hooks.run_pre_step(1, &input).unwrap();
        assert_eq!(injected.len(), 4);
        assert_eq!(injected[3].content, "当前只在驿站，不要提城外的事");
        assert_eq!(changed, vec!["stage-note".to_string()]);
        let (again, changed) = hooks.run_pre_step(1, &injected).unwrap();
        assert_eq!(again.len(), 4);
        assert!(changed.is_empty(), "同一段历史不应重复追加同一条提示");
    }

    #[test]
    fn config_hooks_only_fire_in_their_declared_phase() {
        let config = HookConfig {
            version: 1,
            hooks: vec![
                HookSpec {
                    id: "keep-two".into(),
                    phase: "pre-step".into(),
                    kind: "history-limit".into(),
                    enabled: true,
                    params: json!({"max_messages": 2}),
                },
                HookSpec {
                    id: "stage-note".into(),
                    phase: "pre-step".into(),
                    kind: "context-note".into(),
                    enabled: true,
                    params: json!({"text": "只在当前场景"}),
                },
                HookSpec {
                    id: "no-notes".into(),
                    phase: "pre-tool".into(),
                    kind: "deny-args".into(),
                    enabled: true,
                    params: json!({"needle": "NOTES.md"}),
                },
            ],
        };
        let hooks = Hooks::from_config(&config).unwrap();
        let mut request = request("测试");
        request.history = vec![
            AgentHistoryMessage {
                role: "user".into(),
                content: "一".into(),
            },
            AgentHistoryMessage {
                role: "assistant".into(),
                content: "二".into(),
            },
            AgentHistoryMessage {
                role: "user".into(),
                content: "三".into(),
            },
        ];
        let (history, changed) = hooks.run_pre_step(1, &request.history).unwrap();
        assert_eq!(history.len(), 3, "两条消息 + 一条场景提示");
        assert_eq!(
            changed,
            vec!["keep-two".to_string(), "stage-note".to_string()]
        );
        // pre-step 插件不应该在 request 相位报“只能装在 pre-step”。
        hooks.run_request(1, &request).unwrap();
        hooks.run_request_error(1, 0, "上游失败").unwrap();
        let denied = hooks.run_pre_tool(1, &call("write")).unwrap();
        assert!(denied.is_some(), "pre-tool 插件应只在自己的相位生效");
        let result = ToolResult::success("read", json!({"ok": true}), 1);
        hooks.run_post_tool(1, &call("read"), result).unwrap();
    }

    #[test]
    fn pre_step_plugins_reject_bad_params_and_phases() {
        let bad_limit = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "bad-limit".into(),
                phase: "pre-step".into(),
                kind: "history-limit".into(),
                enabled: true,
                params: json!({"max_messages": 0}),
            }],
        };
        assert!(Hooks::from_config(&bad_limit).is_err());
        let bad_note = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "bad-note".into(),
                phase: "request".into(),
                kind: "context-note".into(),
                enabled: true,
                params: json!({"text": "x"}),
            }],
        };
        assert!(Hooks::from_config(&bad_note).is_err());
        let bad_role = HookConfig {
            version: 1,
            hooks: vec![HookSpec {
                id: "bad-role".into(),
                phase: "pre-step".into(),
                kind: "context-note".into(),
                enabled: true,
                params: json!({"text": "x", "role": "system"}),
            }],
        };
        assert!(Hooks::from_config(&bad_role).is_err());
    }

    #[test]
    fn pre_step_hooks_rewrite_in_install_order() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("first", |call| match call {
            HookCall::PreStep { .. } => Ok(HookOutcome::History(history("first"))),
            _ => Ok(HookOutcome::Unchanged),
        }));
        hooks.push(Hook::new("second", |call| match call {
            HookCall::PreStep {
                history: messages, ..
            } => {
                assert_eq!(messages[0].content, "first");
                Ok(HookOutcome::History(history("second")))
            }
            _ => Ok(HookOutcome::Unchanged),
        }));
        let (out, changed) = hooks.run_pre_step(1, &history("original")).unwrap();
        assert_eq!(out[0].content, "second");
        assert_eq!(changed, vec!["first".to_string(), "second".to_string()]);
    }

    #[test]
    fn request_hooks_replace_history_and_tools_but_preserve_goal_and_system() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("rewriter", |call| match call {
            HookCall::Request { .. } => Ok(HookOutcome::Request {
                history: history("改写"),
                tools: vec![ToolSpec::read(
                    "only",
                    "只留一个",
                    json!({"type": "object"}),
                )],
            }),
            _ => Ok(HookOutcome::Unchanged),
        }));
        let input = request("原始");
        let (out, changed) = hooks.run_request(1, &input).unwrap();
        assert_eq!(out.goal, "测试");
        assert_eq!(out.system.as_deref(), Some("保持角色"));
        assert_eq!(out.history[0].content, "改写");
        assert_eq!(out.tools.len(), 1);
        assert_eq!(out.tools[0].name, "only");
        assert_eq!(changed, vec!["rewriter".to_string()]);
    }

    #[test]
    fn request_error_hook_can_override_one_failure() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("flaky", |call| match call {
            HookCall::RequestError { attempt, .. } if *attempt == 0 => Ok(HookOutcome::Retry),
            _ => Ok(HookOutcome::Unchanged),
        }));
        assert!(hooks.run_request_error(1, 0, "临时故障").unwrap());
        assert!(!hooks.run_request_error(1, 1, "还是不行").unwrap());
    }

    #[test]
    fn a_hook_that_returns_a_wrong_phase_is_named_and_rejected() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("confused", |_call| {
            Ok(HookOutcome::Request {
                history: Vec::new(),
                tools: Vec::new(),
            })
        }));
        let err = hooks.run_pre_step(1, &history("x")).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("confused"), "{text}");
        assert!(text.contains("pre-step"), "{text}");
    }

    #[test]
    fn a_hook_error_aborts_with_its_name() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("broken", |_call| Err("boom".into())));
        let err = hooks.run_pre_step(1, &history("x")).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("broken"), "{text}");
        assert!(text.contains("boom"), "{text}");
    }

    #[test]
    fn a_pre_tool_hook_can_veto_with_a_named_result() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("guard", |call| match call {
            HookCall::PreTool { call, .. } if call.name == "shell" => Ok(HookOutcome::DenyTool {
                code: String::new(),
                message: "shell is not allowed".into(),
            }),
            _ => Ok(HookOutcome::Unchanged),
        }));
        let denied = hooks
            .run_pre_tool(1, &call("shell"))
            .unwrap()
            .expect("must veto");
        assert!(!denied.ok);
        assert_eq!(denied.code.as_deref(), Some(CODE_HOOK_DENIED));
        assert_eq!(denied.error.as_deref(), Some("shell is not allowed"));
        assert_eq!(denied.hook_rewrites, vec!["guard".to_string()]);
        assert!(hooks.run_pre_tool(1, &call("read")).unwrap().is_none());
    }

    #[test]
    fn post_tool_hooks_rewrite_and_audit_in_order() {
        let mut hooks = Hooks::none();
        hooks.push(Hook::new("first", |call| match call {
            HookCall::PostTool { result, .. } => Ok(HookOutcome::ToolResult(ToolResult {
                output: json!(format!(
                    "{} + first",
                    result.output.as_str().unwrap_or_default()
                )),
                ..(*result).clone()
            })),
            _ => Ok(HookOutcome::Unchanged),
        }));
        hooks.push(Hook::new("second", |call| match call {
            HookCall::PostTool { result, .. } => {
                assert_eq!(result.output.as_str(), Some("raw + first"));
                Ok(HookOutcome::ToolResult(ToolResult {
                    output: json!(format!(
                        "{} + second",
                        result.output.as_str().unwrap_or_default()
                    )),
                    ..(*result).clone()
                }))
            }
            _ => Ok(HookOutcome::Unchanged),
        }));
        let original = ToolResult::success("read", json!("raw"), 5);
        let (result, changed) = hooks.run_post_tool(1, &call("read"), original).unwrap();
        assert_eq!(result.output.as_str(), Some("raw + first + second"));
        assert_eq!(changed, vec!["first".to_string(), "second".to_string()]);
        assert_eq!(
            result.hook_rewrites,
            vec!["first".to_string(), "second".to_string()]
        );
    }

    #[test]
    fn a_post_tool_hook_crash_leaves_a_failed_result() {
        let result = hook_failed_result("read", "redactor", "boom");
        assert!(!result.ok);
        assert_eq!(result.code.as_deref(), Some(CODE_HOOK_FAILED));
        assert_eq!(result.hook_rewrites, vec!["redactor".to_string()]);
    }

    #[test]
    fn a_denied_tool_result_is_still_paired_and_visible() {
        let denied = ToolResult::failure("shell", json!({"error": "no"}), "no", 0)
            .with_code(CODE_HOOK_DENIED);
        assert!(!denied.ok);
        assert_eq!(denied.tool, "shell");
    }
