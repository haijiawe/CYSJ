//! 跨进程子代理的真实进程测试：起第二个进程，走一行 JSON 协议，不经过模型。

use std::sync::Arc;

use async_trait::async_trait;
use dimworld_agent::{
    AgentDecision, AgentError, AgentPlanner, AgentPolicy, PlannerOutput, PlannerRequest,
    ProcessBackend, SubagentPool, SubagentTool, Tool, ToolContext, ToolRegistry,
};
use serde_json::json;

struct FixedPlanner;

#[async_trait]
impl AgentPlanner for FixedPlanner {
    async fn decide(&self, _request: &PlannerRequest) -> Result<PlannerOutput, AgentError> {
        Ok(PlannerOutput {
            decision: AgentDecision::Finish {
                answer: "父代理没有用到".into(),
                thought: None,
            },
            usage: Default::default(),
        })
    }
}

fn tool() -> SubagentTool {
    let backend = Arc::new(ProcessBackend::new(
        env!("CARGO_BIN_EXE_subagent_test_worker"),
        Vec::new(),
    ));
    SubagentTool::new(
        Arc::new(ToolRegistry::new()),
        Arc::new(FixedPlanner),
        AgentPolicy {
            max_steps: 2,
            max_tool_calls: 0,
            ..AgentPolicy::default()
        },
        SubagentPool::new(1, 1),
        0,
        None,
    )
    .with_backend(backend)
}

#[tokio::test]
async fn a_child_can_run_in_a_second_process() {
    let context = ToolContext {
        run_id: "parent-1".into(),
        ..ToolContext::default()
    };
    let output = tool()
        .call(json!({"prompt": "在吗"}), &context)
        .await
        .unwrap();
    assert_eq!(output["backend"], "process");
    assert_eq!(output["answer"], "第二进程: 在吗");
    assert_eq!(output["status"], "completed");
    assert_eq!(output["parent_run_id"], "parent-1");
    assert_eq!(output["steps"], 1);
}

#[tokio::test]
async fn a_structured_child_must_return_its_object() {
    let context = ToolContext {
        run_id: "parent-2".into(),
        ..ToolContext::default()
    };
    let output = tool()
        .call(
            json!({
                "prompt": "交回城市",
                "schema": {"type": "object", "required": ["city"]}
            }),
            &context,
        )
        .await
        .unwrap();
    assert_eq!(output["structured"]["city"], "宿州");
}

#[tokio::test]
async fn a_failed_worker_is_reported_not_hidden() {
    let context = ToolContext {
        run_id: "parent-3".into(),
        ..ToolContext::default()
    };
    let output = tool()
        .call(json!({"prompt": "请失败"}), &context)
        .await
        .unwrap();
    assert_eq!(output["status"], "failed");
    assert!(
        output["error"]
            .as_str()
            .unwrap()
            .contains("worker 被要求失败")
    );
}
