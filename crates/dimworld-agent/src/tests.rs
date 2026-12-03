    );
    let err = runtime
        .resume(AgentRunRequest::new("继续"), prior)
        .await
        .unwrap_err();
    assert!(matches!(err, AgentError::NotResumable(_)));
}

#[test]
fn file_run_store_roundtrips_and_rejects_traversal() {
    let root = std::env::temp_dir().join(format!("dimworld-agent-{}", uuid::Uuid::new_v4()));
    let store = FileAgentRunStore::new(&root);
    let run = AgentRun {
        id: "run-1".into(),
        goal: "测试落盘".into(),
        status: AgentStatus::Completed,
        answer: Some("完成".into()),
        steps: vec![],
        usage: AgentUsage {
            prompt_tokens: 12,
            completion_tokens: 3,
            cached_tokens: 0,
        },
        tool_calls: 1,
        error: None,
        started_at_ms: 10,
        finished_at_ms: 20,
        limits: None,
    };
    store.save(&run).unwrap();
    let loaded = store.get("run-1").unwrap().unwrap();
    assert_eq!(loaded.goal, "测试落盘");
    assert_eq!(loaded.usage.total(), 15);
    assert_eq!(store.list(10).unwrap().len(), 1);
    assert!(store.get("../escape").is_err());
    let _ = std::fs::remove_dir_all(&root);
}
