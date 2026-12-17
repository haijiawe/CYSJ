//! `team` 段：从 `mod.rs` 切出来的独立模块。

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use dimworld_agent::{
    AgentPolicy, AgentTeam, AgentToolProfile, LayeredPlanner, SandboxPolicy, TeamMember,
    ToolRegistry,
};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{ApiError, ApiState, reserve_token_quota_for};

use super::*;

pub(super) fn profile_allows(profile: AgentToolProfile, name: &str) -> bool {
    if !is_builtin_tool(name) {
        // Watch 是项目值守，不能因为 MCP/动态工具不在内建清单里就放行；
        // 否则外部工具可能绕过文件/命令限制。其他画像仍保留动态工具。
        return !matches!(
            profile,
            AgentToolProfile::Watch | AgentToolProfile::WatchWrite
        );
    }
    match profile {
        AgentToolProfile::All => true,
        AgentToolProfile::Roleplay => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "worldbook.read"
                | "character.read"
                | "scene.read"
                | "scene.update"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "rag.search"
        ),
        AgentToolProfile::Creator => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "memory.consolidate"
                | "worldbook.read"
                | "worldbook.patch"
                | "character.read"
                | "character.patch"
                | "scene.read"
                | "story.check"
                | "rag.search"
                | "chapter.read"
                | "chapter.patch"
                | "outline.patch"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "image.generate"
                | "image.edit"
                | "tts.speak"
                | "translate"
                | "asr.transcribe"
                | "ocr.extract"
        ),
        AgentToolProfile::Engineering => matches!(
            name,
            "file.list"
                | "file.read"
                | "file.write"
                | "file.edit"
                | "file.glob"
                | "file.grep"
                | "file.delete"
                | "file.move"
                | "file.patch"
                | "file.rollback"
                | "code.search"
                | "code.index"
                | "code.diagnostics"
                | "test.run"
                | "git.status"
                | "git.diff"
                | "git.log"
                | "shell.run"
                | "browser.open"
                | "browser.snapshot"
                | "browser.click"
                | "browser.type"
                | "browser.scroll"
                | "browser.screenshot"
                | "browser.close"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
        AgentToolProfile::General => matches!(
            name,
            "chat.search"
                | "memory.search"
                | "memory.write"
                | "worldbook.read"
                | "character.read"
                | "scene.read"
                | "rag.search"
                | "summary.create"
                | "dice.roll"
                | "observation.read"
                | "context.search"
                | "context.restore"
                | "web.search"
                | "web.fetch"
                | "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "translate"
                | "image.generate"
                | "image.edit"
                | "tts.speak"
                | "asr.transcribe"
                | "ocr.extract"
                | "browser.open"
                | "browser.snapshot"
                | "browser.click"
                | "browser.type"
                | "browser.scroll"
                | "browser.screenshot"
                | "browser.close"
        ),
        AgentToolProfile::Watch => matches!(
            name,
            "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "code.search"
                | "code.index"
                | "git.status"
                | "git.diff"
                | "git.log"
                | "web.search"
                | "web.fetch"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
        AgentToolProfile::WatchWrite => matches!(
            name,
            "file.list"
                | "file.read"
                | "file.glob"
                | "file.grep"
                | "file.write"
                | "file.edit"
                | "file.patch"
                | "file.rollback"
                | "file.delete"
                | "file.move"
                | "code.search"
                | "code.index"
                | "code.diagnostics"
                | "test.run"
                | "shell.run"
                | "git.status"
                | "git.diff"
                | "git.log"
                | "web.search"
                | "web.fetch"
                | "observation.read"
                | "context.search"
                | "context.restore"
        ),
    }
}

pub(super) fn filter_registry_by_profile(
    registry: ToolRegistry,
    profile: AgentToolProfile,
) -> Result<ToolRegistry, ApiError> {
    if profile == AgentToolProfile::All {
        return Ok(registry);
    }
    let mut filtered = ToolRegistry::new();
    for spec in registry.specs() {
        if !profile_allows(profile, &spec.name) {
            continue;
        }
        let tool = registry
            .get(&spec.name)
            .cloned()
            .ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "工具目录不一致"))?;
        filtered.register(tool).map_err(agent_config_error)?;
    }
    Ok(filtered)
}

#[derive(Debug, Deserialize, Default)]
pub struct ListToolsQuery {
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
}

#[derive(Debug, Deserialize)]
pub struct TeamRoleRequest {
    pub name: String,
    pub system: String,
}

#[derive(Debug, Deserialize)]
pub struct RunAgentTeamRequest {
    pub goal: String,
    #[serde(default)]
    pub roles: Vec<TeamRoleRequest>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub concurrency: Option<usize>,
    #[serde(default)]
    pub profile: Option<AgentToolProfile>,
    #[serde(default = "default_team_synthesis")]
    pub synthesize: bool,
}

pub(super) fn default_team_synthesis() -> bool {
    true
}

pub(super) fn read_only_registry(registry: ToolRegistry) -> Result<ToolRegistry, ApiError> {
    let mut filtered = ToolRegistry::new();
    for spec in registry.specs() {
        if spec.permission.is_write() {
            continue;
        }
        let tool = registry
            .get(&spec.name)
            .cloned()
            .ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "工具目录不一致"))?;
        filtered.register(tool).map_err(agent_config_error)?;
    }
    Ok(filtered)
}

/// 多 Agent 并行会诊：成员各自只读执行，再由主模型综合成一份答复。
pub async fn run_agent_team(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<RunAgentTeamRequest>,
) -> Result<Json<Value>, ApiError> {
    let goal = body.goal.trim().to_string();
    if goal.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 不能为空"));
    }
    if goal.chars().count() > 20_000 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "goal 过长"));
    }
    let roles = if body.roles.is_empty() {
        vec![
            TeamRoleRequest {
                name: "规划者".into(),
                system: "你负责拆解目标：列出约束、信息缺口、可选路径和可执行步骤。优先使用只读工具核对事实，不要编造。".into(),
            },
            TeamRoleRequest {
                name: "执行者".into(),
                system: "你负责落地：调用可用的只读工具收集证据，给出具体、可验证的结果和操作步骤。".into(),
            },
            TeamRoleRequest {
                name: "审查者".into(),
                system: "你负责挑错：检查事实、边界、风险和遗漏，指出哪些结论证据不足，并给出修正建议。".into(),
            },
        ]
    } else {
        body.roles
    };
    if roles.len() > 5 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "多 Agent 会诊最多 5 名成员",
        ));
    }
    for role in &roles {
        if role.name.trim().is_empty() || role.system.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "每位成员都需要 name 和 system",
            ));
        }
    }
    let team_profile = resolve_agent_role_profile(&state, Some("team"))?;
    let team_model = team_profile
        .model
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| state.engine.config.model.clone());
    let max_steps = body.max_steps.unwrap_or(5).clamp(1, 12);
    let max_tool_calls = (max_steps * 2).min(12);
    let profile = body.profile.unwrap_or(AgentToolProfile::General);
    let registry = read_only_registry(filter_registry_by_profile(
        build_registry(&state)?,
        profile,
    )?)?;
    let registry = Arc::new(registry);
    let policy = AgentPolicy {
        max_steps,
        max_tool_calls,
        max_parse_errors: 2,
        allow_write: false,
        allowed_tools: Vec::new(),
        denied_tools: Vec::new(),
        sandbox: SandboxPolicy {
            allow_network: true,
            allow_process: false,
            allow_filesystem: true,
        },
        timeout_ms: 180_000,
        auto_repair: false,
        max_repair_attempts: 1,
        tool_profile: profile,
        ..AgentPolicy::default()
    };
    let mut members = Vec::with_capacity(roles.len());
    for role in &roles {
        let planner = LayeredPlanner::new(Arc::clone(&state.engine.model), team_model.clone())
            .with_limits(900, 0.2)
            .with_reasoning_effort(team_profile.reasoning_effort.clone())
            .with_context_budget(team_profile.max_context);
        members.push(
            TeamMember::new(
                role.name.trim(),
                Arc::new(planner),
                Arc::clone(&registry),
                policy.clone(),
            )
            .with_system(role.system.clone()),
        );
    }
    let team = AgentTeam::new(members)
        .map_err(|err| ApiError::new(StatusCode::BAD_REQUEST, err.to_string()))?
        .with_concurrency(
            body.concurrency
                .unwrap_or(roles.len())
                .clamp(1, roles.len()),
        );
    let estimated = 900u64
        .saturating_mul(max_steps as u64)
        .saturating_mul(roles.len() as u64);
    let quota = reserve_token_quota_for(&state, estimated).await?;
    let run = team.run(goal.clone()).await;
    let mut answer = run.answer.clone();
    let mut synthesis_error = None;
    if body.synthesize && run.completed() > 0 {
        let opinions = run
            .members
            .iter()
            .filter_map(|member| {
                member
                    .run
                    .answer
                    .as_deref()
                    .map(|text| format!("【{}】\n{text}", member.name))
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let request = ChatRequest {
            model: team_model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是多 Agent 会诊的主编。综合成员意见，保留分歧和证据缺口，输出一份直接可用的结论；不要复述过程，不要编造成员没给出的事实。",
                ),
                InMessage::new(
                    "user",
                    format!("目标：\n{goal}\n\n成员意见：\n{opinions}\n\n请综合成一份结论。"),
                ),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(1200),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: team_profile.reasoning_effort.clone(),
            stop: Vec::new(),
            tools: Vec::new(),
        };
        match state.engine.model.stream_chat(request).await {
            Ok(mut stream) => {
                let mut text = String::new();
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(ChatDelta::Content(piece)) => text.push_str(&piece),
                        Ok(_) => {}
                        Err(error) => {
                            synthesis_error = Some(error.to_string());
                            break;
                        }
                    }
                }
                if !text.trim().is_empty() {
                    answer = text.trim().to_string();
                }
            }
            Err(error) => synthesis_error = Some(error.to_string()),
        }
    }
    let usage: u64 = run
        .members
        .iter()
        .map(|member| member.run.usage.prompt_tokens + member.run.usage.completion_tokens)
        .sum();
    quota.record_actual(usage);
    quota.settle_agent().await;
    let members = run
        .members
        .iter()
        .map(|member| {
            json!({
                "name": member.name,
                "status": member.run.status,
                "answer": member.run.answer,
                "steps": member.run.steps.len(),
                "tool_calls": member.run.tool_calls,
                "error": member.run.error,
                "usage": member.run.usage,
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({
        "goal": goal,
        "answer": answer,
        "members": members,
        "completed": run.completed(),
        "synthesis_error": synthesis_error,
        "usage": usage,
    })))
}

pub async fn list_tools(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<ListToolsQuery>,
) -> Result<Json<Value>, ApiError> {
    let profile = query.profile.unwrap_or_default();
    let all_registry = build_registry(&state)?;
    let all_count = all_registry.len();
    let registry = filter_registry_by_profile(all_registry, profile)?;
    let mcp_tools = state
        .mcp_tools
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut tools = Vec::new();
    for spec in registry.specs() {
        let source = if state
            .agent_tools
            .iter()
            .chain(mcp_tools.iter())
            .any(|tool| tool.spec().name == spec.name)
        {
            "host"
        } else if is_builtin_tool(&spec.name) {
            "builtin"
        } else {
            "host"
        };
        tools.push(json!({
            "name": spec.name,
            "description": spec.description,
            "permission": spec.permission,
            "capabilities": spec.capabilities,
            "source": source,
        }));
    }
    Ok(Json(json!({
        "count": tools.len(),
        "all_count": all_count,
        "profile": profile.as_str(),
        "tools": tools,
        "workspace": state.agent_workspace.display().to_string(),
        "draft_workspace": state
            .engine
            .store
            .root()
            .join("agent-workspace")
            .display()
            .to_string(),
    })))
}
