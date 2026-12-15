use super::*;
use dimworld_agent::{
    AgentAction, AgentDecision, AgentPlanner, AgentPolicy, AgentRunRequest, AgentRuntime,
    AgentStatus, AgentStep, AgentUsage, PlannerOutput, PlannerRequest, ToolRegistry,
};
use dimworld_store::Store;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
async fn browser_url_guard_allows_blank_and_blocks_loopback() {
    assert!(ensure_browser_url_allowed("about:blank").await.is_ok());
    for url in [
        "http://127.0.0.1:8014/api/health",
        "http://localhost:8014/api/health",
        "file:///C:/Windows/win.ini",
    ] {
        assert!(
            ensure_browser_url_allowed(url).await.is_err(),
            "{url} 不应通过浏览器地址校验"
        );
    }
}

#[test]
fn image_backend_facts_cloud_only_tells_local_is_missing() {
    let facts = image_backend_facts(false, true, false, "auto", "workbuddy/hunyuan-image-alpha");
    assert!(facts.contains("本地图像后端：未配置"));
    assert!(facts.contains("云端图像 API：可用"));
    assert!(facts.contains("当前只有云端可用"));
    assert!(facts.contains("云端图像模型：`workbuddy/hunyuan-image-alpha`"));
    assert!(facts.contains("未提供厂商元数据"));
    assert!(!facts.contains("混元"));
    assert!(facts.contains("不要只报工具名"));
}

#[test]
fn image_backend_facts_does_not_guess_vendor_from_alias() {
    let facts = image_backend_facts(false, true, false, "cloud", "workbuddy/hunyuan-image-alpha");
    assert!(facts.contains("不能据此确认具体厂商或底座"));
    assert!(!facts.contains("转发的混元"));
}

#[test]
fn image_backend_facts_free_cloud_tells_user_where_to_go() {
    let facts = image_backend_facts(false, true, true, "auto", "pollinations/sana");
    assert!(facts.contains("免费云端"));
    assert!(facts.contains("Pollinations SANA"));
    assert!(facts.contains("https://pollinations.ai"));
    assert!(facts.contains("https://bigmodel.cn"));
    assert!(facts.contains("https://modelscope.cn/aigc"));
    assert!(facts.contains("仅支持文生图"));
}

#[test]
fn image_backend_facts_both_backends_explains_auto_and_forced_modes() {
    let facts = image_backend_facts(true, true, false, "auto", "workbuddy/hunyuan-image-alpha");
    assert!(facts.contains("本地图像后端：可用"));
    assert!(facts.contains("云端图像 API：可用"));
    assert!(facts.contains("优先本地，失败回退云端"));
    assert!(facts.contains("observation.backend"));
}

#[test]
fn agent_system_without_image_service_keeps_user_constraints() {
    let services = crate::MediaServices::disabled(std::env::temp_dir());
    assert_eq!(
        agent_system_with_image_facts(&services, Some("保持自定义约束".into())),
        Some("保持自定义约束".into())
    );
    assert_eq!(agent_system_with_image_facts(&services, None), None);
}

struct ReadObservationPlanner {
    calls: AtomicUsize,
    expected_chars: usize,
}

#[async_trait]
impl AgentPlanner for ReadObservationPlanner {
    async fn decide(
        &self,
        request: &PlannerRequest,
    ) -> Result<PlannerOutput, dimworld_agent::AgentError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            return Ok(PlannerOutput {
                decision: AgentDecision::Tool {
                    tool: "observation.read".into(),
                    arguments: json!({"step": 1}),
                    thought: None,
                },
                usage: AgentUsage::default(),
            });
        }
        let observation = request.steps[0]
            .observation
            .as_ref()
            .expect("observation.read 应写回完整结果");
        assert_eq!(
            observation["observation"]["text"]
                .as_str()
                .expect("observation 文本")
                .chars()
                .count(),
            self.expected_chars
        );
        Ok(PlannerOutput {
            decision: AgentDecision::Finish {
                answer: "已拿到完整输出".into(),
                thought: None,
            },
            usage: AgentUsage::default(),
        })
    }
}

fn test_run(id: &str) -> AgentRun {
    AgentRun {
        id: id.into(),
        session_id: String::new(),
        goal: "读取完整 observation".into(),
        status: AgentStatus::Running,
        answer: None,
        steps: vec![AgentStep {
            index: 0,
            thought: None,
            action: AgentAction::Tool {
                name: "echo".into(),
                arguments: json!({}),
            },
            observation: Some(json!({"text": "完整输出"})),
            error: None,
            duration_ms: 3,
        }],
        usage: AgentUsage::default(),
        tool_calls: 1,
        error: None,
        started_at_ms: 1,
        finished_at_ms: 0,
        limits: None,
        context_note: None,
        compacted_steps: 0,
        child_usage: None,
    }
}

#[tokio::test]
async fn observation_read_returns_full_step_for_current_run() {
    let dir = std::env::temp_dir().join(format!(
        "dimworld-observation-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let store = FileAgentRunStore::new(&dir);
    let run = test_run("obs-run");
    store.save(&run).unwrap();
    let tool = ObservationReadTool {
        store: store.clone(),
    };
    let context = ToolContext {
        run_id: run.id.clone(),
        step: 1,
        ..Default::default()
    };
    let result = tool
        .call(json!({"step": 1}), &context)
        .await
        .expect("完整 observation 应可读取");
    assert_eq!(result["step"], json!(1));
    assert_eq!(result["observation"]["text"], json!("完整输出"));

    let missing = tool
        .call(json!({"step": 2}), &context)
        .await
        .expect_err("不存在的步骤应报错");
    assert!(matches!(missing, ToolError::Failed(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn subagent_read_returns_child_session_and_respects_catalog() {
    let dir = std::env::temp_dir().join(format!(
        "dimworld-subagent-read-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let store = FileAgentRunStore::new(&dir);
    let parent_id = "parent-run";
    let child_id = "child-run-1";

    let parent = test_run(parent_id);
    store.save(&parent).unwrap();
    let mut child = test_run(child_id);
    child.session_id = "session-child".into();
    child.goal = "查北境的雪线".into();
    child.status = AgentStatus::Completed;
    child.answer = Some("雪线在北坡".into());
    child.steps[0].thought = Some("先看地图".into());
    store.save(&child).unwrap();
    // 目录（子代理家谱）由 subagent 工具写进父 run 的日志。
    store
        .journal_for(parent_id)
        .unwrap()
        .append_subagent(
            parent_id,
            dimworld_agent::SubagentCatalog {
                name: "agent-1".into(),
                child_run_id: child_id.into(),
                session_id: "session-child".into(),
                label: Some("查北境".into()),
            },
        )
        .unwrap();

    let tool = SubagentReadTool {
        store: store.clone(),
    };
    let context = ToolContext {
        run_id: parent_id.into(),
        ..Default::default()
    };

    let by_run = tool
        .call(json!({"id": child_id}), &context)
        .await
        .expect("按 child_run_id 应能读");
    assert_eq!(by_run["child_run_id"], json!(child_id));
    assert_eq!(by_run["session_id"], json!("session-child"));
    assert_eq!(by_run["name"], json!("agent-1"));
    assert_eq!(by_run["answer"], json!("雪线在北坡"));
    assert_eq!(by_run["steps"][0]["thought"], json!("先看地图"));

    let by_session = tool
        .call(json!({"id": "session-child"}), &context)
        .await
        .expect("按 session_id 也应能读");
    assert_eq!(by_session["child_run_id"], json!(child_id));

    let step_two = tool
        .call(json!({"id": child_id, "step": 2}), &context)
        .await
        .expect_err("只有 1 步时第 2 步应报错");
    assert!(matches!(step_two, ToolError::Failed(_)));

    // 不是本次运行派出去的 child：拒绝，避免拿别人的轨迹当上下文。
    let foreign = tool
        .call(json!({"id": "parent-run"}), &context)
        .await
        .expect_err("目录里没有的 id 应拒绝");
    assert!(matches!(foreign, ToolError::Failed(_)));

    let other_parent = ToolContext {
        run_id: "another-parent".into(),
        ..Default::default()
    };
    let cross = tool
        .call(json!({"id": child_id}), &other_parent)
        .await
        .expect_err("别的父 run 不该读到这个 child");
    assert!(matches!(cross, ToolError::Failed(_)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn runtime_can_read_a_full_observation_via_the_builtin_tool() {
    let dir = std::env::temp_dir().join(format!(
        "dimworld-observation-runtime-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let store = FileAgentRunStore::new(&dir);
    let full_text = "x".repeat(50_000);
    let run_id = "obs-runtime";
    let mut saved = test_run(run_id);
    saved.steps[0].observation = Some(json!({"text": full_text}));
    store.save(&saved).unwrap();

    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(ObservationReadTool {
            store: store.clone(),
        }))
        .unwrap();
    let planner = Arc::new(ReadObservationPlanner {
        calls: AtomicUsize::new(0),
        expected_chars: 50_000,
    });
    let runtime = AgentRuntime::new(
        planner,
        Arc::new(registry),
        AgentPolicy {
            max_steps: 2,
            max_tool_calls: 1,
            ..Default::default()
        },
    );
    let mut request = AgentRunRequest::new("读取完整 observation");
    request.run_id = Some(run_id.into());
    let run = runtime.run(request).await;

    assert_eq!(run.status, AgentStatus::Completed);
    assert_eq!(run.steps.len(), 2);
    assert_eq!(run.tool_calls, 1);
    assert_eq!(
        run.steps[0].observation.as_ref().unwrap()["observation"]["text"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        50_000
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn new_test_store(label: &str) -> (Store, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "dimworld-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let store = Store::new(&dir).expect("创建测试存储");
    (store, dir)
}

#[test]
fn builtin_tool_names_cover_the_roleplay_toolset() {
    for name in [
        "worldbook.read",
        "character.read",
        "scene.read",
        "scene.update",
        "summary.create",
        "image.generate",
        "image.edit",
        "tts.speak",
        "translate",
        "asr.transcribe",
        "ocr.extract",
        "browser.open",
        "browser.snapshot",
        "browser.click",
        "browser.type",
        "browser.scroll",
        "browser.screenshot",
        "browser.close",
        "web.search",
        "web.fetch",
        "file.list",
        "file.read",
        "file.write",
        "code.index",
        "git.status",
        "shell.run",
        "worldbook.patch",
        "character.patch",
        "story.check",
        "rag.search",
        "memory.consolidate",
        "chapter.read",
        "chapter.patch",
        "outline.patch",
    ] {
        assert!(is_builtin_tool(name), "{name} 应被标记为 builtin");
    }
}

#[test]
fn tool_profiles_keep_roleplay_creator_and_engineering_separate() {
    assert!(profile_allows(AgentToolProfile::Roleplay, "memory.write"));
    assert!(profile_allows(AgentToolProfile::Roleplay, "scene.update"));
    assert!(!profile_allows(
        AgentToolProfile::Roleplay,
        "worldbook.patch"
    ));
    assert!(!profile_allows(AgentToolProfile::Roleplay, "shell.run"));

    assert!(profile_allows(AgentToolProfile::Creator, "worldbook.patch"));
    assert!(profile_allows(AgentToolProfile::Creator, "character.patch"));
    assert!(profile_allows(AgentToolProfile::Creator, "chapter.patch"));
    assert!(profile_allows(AgentToolProfile::Creator, "outline.patch"));
    assert!(profile_allows(AgentToolProfile::Creator, "image.edit"));
    assert!(profile_allows(AgentToolProfile::Creator, "translate"));
    assert!(profile_allows(AgentToolProfile::Creator, "asr.transcribe"));
    assert!(profile_allows(AgentToolProfile::Creator, "ocr.extract"));
    assert!(!profile_allows(AgentToolProfile::Creator, "file.write"));
    assert!(!profile_allows(AgentToolProfile::Creator, "shell.run"));

    assert!(profile_allows(AgentToolProfile::Engineering, "file.patch"));
    assert!(profile_allows(AgentToolProfile::Engineering, "git.log"));
    assert!(profile_allows(
        AgentToolProfile::Engineering,
        "browser.open"
    ));
    assert!(profile_allows(
        AgentToolProfile::Engineering,
        "browser.screenshot"
    ));
    assert!(!profile_allows(
        AgentToolProfile::Engineering,
        "worldbook.patch"
    ));

    assert!(profile_allows(AgentToolProfile::General, "web.search"));
    assert!(profile_allows(AgentToolProfile::General, "memory.write"));
    assert!(profile_allows(AgentToolProfile::General, "translate"));
    assert!(profile_allows(AgentToolProfile::General, "ocr.extract"));
    assert!(!profile_allows(AgentToolProfile::General, "shell.run"));

    assert!(profile_allows(AgentToolProfile::Watch, "file.read"));
    assert!(profile_allows(AgentToolProfile::Watch, "file.grep"));
    assert!(profile_allows(AgentToolProfile::Watch, "code.index"));
    assert!(profile_allows(AgentToolProfile::Watch, "git.log"));
    assert!(profile_allows(AgentToolProfile::Watch, "web.search"));
    assert!(!profile_allows(AgentToolProfile::Watch, "file.write"));
    assert!(!profile_allows(AgentToolProfile::Watch, "shell.run"));
    assert!(!profile_allows(AgentToolProfile::Watch, "memory.write"));
    // 动态/MCP 工具不在内建清单里，Watch 不能因此无条件放行。
    assert!(!profile_allows(
        AgentToolProfile::Watch,
        "mcp.demo.write_file"
    ));
    assert!(profile_allows(
        AgentToolProfile::General,
        "mcp.demo.read_file"
    ));
    assert!(profile_allows(AgentToolProfile::WatchWrite, "file.write"));
    assert!(profile_allows(AgentToolProfile::WatchWrite, "file.patch"));
    assert!(profile_allows(AgentToolProfile::WatchWrite, "shell.run"));
    assert!(profile_allows(AgentToolProfile::WatchWrite, "test.run"));
    assert!(profile_allows(
        AgentToolProfile::WatchWrite,
        "code.diagnostics"
    ));
    assert!(!profile_allows(
        AgentToolProfile::WatchWrite,
        "memory.write"
    ));
    assert!(!profile_allows(
        AgentToolProfile::WatchWrite,
        "worldbook.patch"
    ));
    assert!(!profile_allows(
        AgentToolProfile::WatchWrite,
        "mcp.demo.write_file"
    ));
    assert!(profile_allows(AgentToolProfile::All, "shell.run"));
}

#[tokio::test]
async fn worldbook_read_filters_entries_and_hides_disabled_by_default() {
    use dimworld_domain::{WorldInfoBook, WorldInfoEntry};
    let (store, dir) = new_test_store("worldbook-tool");
    let mut book = WorldInfoBook::default();
    book.entries.insert(
        "0".into(),
        WorldInfoEntry {
            key: vec!["星港".into()],
            content: "星港是北境最大的港口。".into(),
            ..Default::default()
        },
    );
    book.entries.insert(
        "1".into(),
        WorldInfoEntry {
            key: vec!["旧设定".into()],
            content: "这条已经禁用。".into(),
            disable: true,
            ..Default::default()
        },
    );
    store.save_world("夜航", &book).unwrap();
    let tool = WorldBookReadTool {
        store: store.clone(),
        default_world: "夜航".into(),
    };
    let result = tool
        .call(json!({"query": "星港"}), &ToolContext::default())
        .await
        .expect("世界书应可读取");
    assert_eq!(result["total"], json!(2));
    assert_eq!(result["count"], json!(1));
    assert_eq!(
        result["entries"][0]["entry"]["content"],
        json!("星港是北境最大的港口。")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn character_read_uses_current_actor_and_returns_the_card() {
    use dimworld_domain::CharacterCard;
    let (store, dir) = new_test_store("character-tool");
    let saved = store
        .save_character_json(&CharacterCard {
            name: "阿澈".into(),
            description: "夜航船的领航员。".into(),
            ..Default::default()
        })
        .unwrap();
    let tool = CharacterReadTool {
        store: store.clone(),
    };
    let context = ToolContext {
        actor_id: Some(saved.id.clone()),
        ..Default::default()
    };
    let result = tool
        .call(json!({}), &context)
        .await
        .expect("角色卡应可读取");
    assert_eq!(result["character"]["name"], json!("阿澈"));
    assert_eq!(
        result["character"]["description"],
        json!("夜航船的领航员。")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn scene_update_round_trips_through_the_chat_header() {
    use dimworld_domain::ChatFile;
    let (store, dir) = new_test_store("scene-tool");
    store
        .save_chat("阿澈", "chat-1", &ChatFile::default())
        .unwrap();
    let context = ToolContext {
        actor_id: Some("阿澈".into()),
        chat_id: Some("chat-1".into()),
        ..Default::default()
    };
    let tool = SceneUpdateTool {
        store: store.clone(),
    };
    let updated = tool
        .call(
            json!({
                "location": "码头",
                "present": ["阿澈"],
                "append_event": "船靠岸"
            }),
            &context,
        )
        .await
        .expect("场景应可更新");
    assert_eq!(updated["scene"]["location"], json!("码头"));
    assert_eq!(updated["scene"]["recent_events"], json!(["船靠岸"]));

    let read = SceneReadTool { store };
    let current = read.call(json!({}), &context).await.expect("场景应可读取");
    assert!(current["rendered"].as_str().unwrap().contains("码头"));
    assert!(!current["rendered"].as_str().unwrap().contains("时间："));
    assert!(!current["rendered"].as_str().unwrap().contains("天气："));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn scene_update_ignores_time_and_weather() {
    use dimworld_domain::ChatFile;
    let (store, dir) = new_test_store("scene-no-clock");
    store
        .save_chat("阿澈", "chat-clock", &ChatFile::default())
        .unwrap();
    let context = ToolContext {
        actor_id: Some("阿澈".into()),
        chat_id: Some("chat-clock".into()),
        ..Default::default()
    };
    let tool = SceneUpdateTool {
        store: store.clone(),
    };
    let first = tool
        .call(
            json!({
                "day": 2,
                "time_of_day": "黄昏",
                "advance_minutes": 60,
                "weather": "细雨",
                "location": "码头"
            }),
            &context,
        )
        .await
        .expect("时间天气参数应被忽略而不是报错");
    assert_eq!(first["scene"]["clock_minutes"], json!(0));
    assert!(first["scene"]["weather"].as_str().unwrap().is_empty());
    assert!(first.get("story_time").is_none());
    let rendered = first["rendered"].as_str().unwrap();
    assert!(rendered.contains("码头"));
    assert!(!rendered.contains("时间："));
    assert!(!rendered.contains("天气："));

    let _ = std::fs::remove_dir_all(&dir);
}
