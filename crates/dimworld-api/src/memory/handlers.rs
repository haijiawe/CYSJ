//! 记忆库 CRUD、列表、图谱、归档、删除与 API 召回。

use super::embedding::{embed_memory_query, memory_semantic_scores};
use super::*;

// ---------------------------------------------------------------------------
// 记忆库 API
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub(crate) struct MemoryListQuery {
    pub(super) scope_type: String,
    pub(super) character_id: Option<String>,
    pub(super) chat_id: Option<String>,
    pub(super) group_id: Option<String>,
    pub(super) world_id: Option<String>,
    pub(super) subject: Option<String>,
    pub(super) q: Option<String>,
    pub(super) limit: Option<usize>,
    /// 可选状态过滤：active / superseded / archived；不传则返回全部。
    pub(super) status: Option<String>,
    /// 后台记忆总览：列出所有角色 / 最近会话 / 群 / 世界的作用域，而不只当前上下文。
    pub(super) all: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryArchiveRequest {
    scope: MemoryScope,
    id: String,
    #[serde(default = "default_archive_state")]
    archived: bool,
    #[serde(default)]
    reason: Option<String>,
}

pub(super) fn default_archive_state() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryRecallRequest {
    scope: MemoryScope,
    #[serde(default)]
    query: String,
    pub(super) subject: Option<String>,
    pub(super) limit: Option<usize>,
    /// 可选：按某个角色/阵营的访问边界过滤；后台总览不传时返回全部。
    actor_id: Option<String>,
    faction: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryDeleteRequest {
    scope: MemoryScope,
    id: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MemoryPurgeRequest {
    scope: MemoryScope,
    id: String,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) fn scope_from_query(query: &MemoryListQuery) -> Result<MemoryScope, ApiError> {
    let required = |value: &Option<String>, name: &str| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("缺少 {name}")))
    };
    match query.scope_type.as_str() {
        "global" => Ok(MemoryScope::Global),
        "character" => Ok(MemoryScope::Character {
            character_id: required(&query.character_id, "character_id")?,
        }),
        "chat" => Ok(MemoryScope::Chat {
            character_id: required(&query.character_id, "character_id")?,
            chat_id: required(&query.chat_id, "chat_id")?,
        }),
        "group" => Ok(MemoryScope::Group {
            group_id: required(&query.group_id, "group_id")?,
        }),
        "group_member" => Ok(MemoryScope::GroupMember {
            group_id: required(&query.group_id, "group_id")?,
            character_id: required(&query.character_id, "character_id")?,
        }),
        "world" => Ok(MemoryScope::World {
            world_id: required(&query.world_id, "world_id")?,
        }),
        other => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("未知记忆 scope: {other}"),
        )),
    }
}

pub(crate) fn filter_memory_records(
    mut records: Vec<MemoryRecord>,
    subject: Option<&str>,
    q: Option<&str>,
    status: Option<&str>,
    limit: usize,
) -> Vec<MemoryRecord> {
    records.retain(|record| {
        if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
            let matches = match status {
                "active" => record.status == MemoryStatus::Active,
                "superseded" => record.status == MemoryStatus::Superseded,
                "archived" => record.status == MemoryStatus::Archived,
                _ => true,
            };
            if !matches {
                return false;
            }
        }
        if let Some(subject) = subject.map(str::trim).filter(|s| !s.is_empty())
            && record.subject.as_deref() != Some(subject)
            && !record
                .subject
                .as_deref()
                .is_some_and(|value| value.contains(subject))
        {
            return false;
        }
        if let Some(q) = q.map(str::trim).filter(|s| !s.is_empty())
            && !record.text.to_lowercase().contains(&q.to_lowercase())
        {
            return false;
        }
        true
    });
    records.into_iter().take(limit).collect()
}

/// 生成上下文必须按“当前说话者”过滤，不能只按 scope 过滤：
/// 同一个群共享 scope 里可能有 faction/character-only 记录。
pub(crate) fn visible_memory_records(
    records: Vec<MemoryRecord>,
    actor_id: &str,
    faction: Option<&str>,
) -> Vec<MemoryRecord> {
    records
        .into_iter()
        .filter(|record| record.is_visible_to(actor_id, faction))
        .collect()
}

/// 事实的字段定义在 `dimworld-core`，契约层不引 core（会把 engine 拖进前端依赖），
/// 所以这里统一转成 JSON 再交出去。
pub(crate) fn facts_json(facts: Vec<ExtractedFact>) -> Vec<serde_json::Value> {
    facts
        .into_iter()
        .filter_map(|fact| serde_json::to_value(fact).ok())
        .collect()
}

pub(crate) async fn list_memory(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryListResponse>, ApiError> {
    let scope = scope_from_query(&query)?;
    // 单聊旧摘要第一次被打开记忆页时迁移，不要求用户手动点一次按钮。
    if let MemoryScope::Chat {
        character_id,
        chat_id,
    } = &scope
        && let Ok(chat) = state.engine.store.load_chat(character_id, chat_id)
        && let Some(summary) = chat.settings().memory_summary
    {
        let _ = state
            .engine
            .store
            .import_chat_summary(character_id, chat_id, &summary);
    }
    let records = state
        .engine
        .store
        .load_memory(&scope)
        .map_err(ApiError::from_store)?;
    let records = filter_memory_records(
        records,
        query.subject.as_deref(),
        query.q.as_deref(),
        query.status.as_deref(),
        query.limit.unwrap_or(100).min(500),
    );
    let owner = scope.owner_key();
    Ok(Json(MemoryListResponse {
        scope,
        owner,
        records,
    }))
}

pub(crate) async fn memory_graph(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryGraphResponse>, ApiError> {
    let scope = scope_from_query(&query)?;
    let records = state
        .engine
        .store
        .load_memory(&scope)
        .map_err(ApiError::from_store)?;
    let status = query.status.as_deref().unwrap_or("active");
    let records = filter_memory_records(
        records,
        query.subject.as_deref(),
        query.q.as_deref(),
        Some(status),
        query.limit.unwrap_or(100).min(500),
    );
    let root_label = match &scope {
        MemoryScope::Character { character_id } | MemoryScope::Chat { character_id, .. } => state
            .engine
            .store
            .load_character(character_id)
            .map(|card| card.name)
            .unwrap_or_else(|_| character_id.clone()),
        MemoryScope::Group { group_id } => state
            .engine
            .store
            .load_group(group_id)
            .map(|group| group.name)
            .unwrap_or_else(|_| group_id.clone()),
        MemoryScope::GroupMember {
            group_id,
            character_id,
        } => format!("{group_id} / {character_id}"),
        MemoryScope::World { world_id } => world_id.clone(),
        MemoryScope::Global => "全局".into(),
    };
    let root_subject = match &scope {
        MemoryScope::Character { character_id } | MemoryScope::Chat { character_id, .. } => {
            Some(format!("character:{character_id}"))
        }
        MemoryScope::Group { group_id } => Some(format!("group:{group_id}")),
        _ => None,
    };
    Ok(Json(build_memory_graph(
        scope,
        root_label,
        root_subject.as_deref(),
        records,
    )))
}

pub(super) fn graph_kind(record: &MemoryRecord) -> &'static str {
    match &record.kind {
        MemoryKind::Relationship => "relationship",
        MemoryKind::Promise => "task",
        MemoryKind::Event => "event",
        MemoryKind::WorldState => "state",
        MemoryKind::Fact | MemoryKind::Preference | MemoryKind::Secret | MemoryKind::Summary => {
            if graph_is_item(record) {
                "item"
            } else {
                "fact"
            }
        }
    }
}

pub(super) fn graph_kind_label(kind: &str) -> &'static str {
    match kind {
        "relationship" => "关系",
        "task" => "任务",
        "item" => "物品",
        "event" => "事件",
        "state" => "状态",
        _ => "事实",
    }
}

pub(super) fn graph_is_item(record: &MemoryRecord) -> bool {
    if record
        .tags
        .iter()
        .any(|tag| matches!(tag.as_str(), "物品" | "道具" | "item"))
    {
        return true;
    }
    const ITEM_WORDS: &[&str] = &[
        "灵石",
        "丹药",
        "伤药",
        "药膏",
        "令牌",
        "符",
        "剑",
        "刀",
        "匕首",
        "硬币",
        "铜钱",
        "银两",
        "地图",
        "钥匙",
        "储物袋",
        "法宝",
        "玉佩",
        "玉简",
        "书",
        "卷轴",
        "酒",
        "茶",
    ];
    ITEM_WORDS.iter().any(|word| record.text.contains(word))
}

pub(super) fn graph_label(value: &str, max_chars: usize) -> String {
    let text = value.trim();
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

pub(super) fn graph_subject_label(subject: &str) -> String {
    match subject {
        "user" => "用户".into(),
        value => value
            .strip_prefix("character:")
            .or_else(|| value.strip_prefix("group:"))
            .or_else(|| value.strip_prefix("world:"))
            .unwrap_or(value)
            .to_string(),
    }
}

pub(super) fn build_memory_graph(
    scope: MemoryScope,
    root_label: String,
    root_subject: Option<&str>,
    records: Vec<MemoryRecord>,
) -> MemoryGraphResponse {
    let mut nodes = vec![MemoryGraphNode {
        id: "root".into(),
        label: root_label,
        kind: "character".into(),
        detail: scope.owner_key(),
        importance: 100,
        record_id: None,
    }];
    let mut edges = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut seen_subjects = std::collections::BTreeSet::new();
    for record in records {
        let kind = graph_kind(&record);
        *counts.entry(kind.to_string()).or_insert(0) += 1;
        let node_id = format!("memory:{}", record.id);
        nodes.push(MemoryGraphNode {
            id: node_id.clone(),
            label: graph_label(&record.text, 44),
            kind: kind.into(),
            detail: record.text.clone(),
            importance: record.importance,
            record_id: Some(record.id.clone()),
        });
        edges.push(MemoryGraphEdge {
            source: "root".into(),
            target: node_id.clone(),
            label: graph_kind_label(kind).into(),
            kind: kind.into(),
        });
        if let Some(subject) = record
            .subject
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            && root_subject != Some(subject)
        {
            let subject_id = format!("subject:{subject}");
            if seen_subjects.insert(subject_id.clone()) {
                nodes.push(MemoryGraphNode {
                    id: subject_id.clone(),
                    label: graph_subject_label(subject),
                    kind: "entity".into(),
                    detail: subject.to_string(),
                    importance: 60,
                    record_id: None,
                });
            }
            edges.push(MemoryGraphEdge {
                source: subject_id.clone(),
                target: node_id,
                label: "关于".into(),
                kind: "subject".into(),
            });
            if kind == "relationship" {
                edges.push(MemoryGraphEdge {
                    source: "root".into(),
                    target: subject_id,
                    label: graph_label(&record.text, 22),
                    kind: "relationship".into(),
                });
            }
        }
    }
    let owner = scope.owner_key();
    MemoryGraphResponse {
        scope,
        owner,
        nodes,
        edges,
        counts,
    }
}

pub(crate) async fn create_memory(
    State(state): State<Arc<ApiState>>,
    Json(mut record): Json<MemoryRecord>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    validate_memory_record(&record)?;
    record.id.clear();
    record.status = MemoryStatus::Active;
    record.audit.clear();
    record.audit("create", Some("api".into()), None);
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

pub(crate) async fn update_memory(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut record): Json<MemoryRecord>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    validate_memory_record(&record)?;
    record.id = id.clone();
    let existing = state
        .engine
        .store
        .load_memory(&record.scope)
        .map_err(ApiError::from_store)?
        .into_iter()
        .find(|item| item.id == id);
    if let Some(existing) = existing {
        record.created_at_ms = existing.created_at_ms;
        record.audit = existing.audit;
    }
    record.audit("update", Some("api".into()), None);
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

/// 软归档：保留记录和审计，不物理删除，召回时自动跳过。
pub(crate) async fn archive_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryArchiveRequest>,
) -> Result<Json<MemoryRecordResponse>, ApiError> {
    let mut record = state
        .engine
        .store
        .load_memory(&body.scope)
        .map_err(ApiError::from_store)?
        .into_iter()
        .find(|item| item.id == body.id)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"))?;
    record.status = if body.archived {
        MemoryStatus::Archived
    } else {
        MemoryStatus::Active
    };
    record.audit(
        if body.archived { "archive" } else { "restore" },
        Some("api".into()),
        body.reason,
    );
    let saved = state
        .engine
        .store
        .save_memory_record(&record)
        .map_err(ApiError::from_store)?;
    Ok(Json(MemoryRecordResponse { record: saved }))
}

pub(crate) async fn delete_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryDeleteRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let removed = state
        .engine
        .store
        .delete_memory(&body.scope, &body.id)
        .map_err(ApiError::from_store)?;
    if !removed {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"));
    }
    Ok(Json(OkResponse::default()))
}

/// 隐私删除：不仅移除记录，还从同 scope 的覆盖链里清掉 id。
/// 只影响这条记录本身；已生成的摘要文本不会被猜测性改写。
pub(crate) async fn purge_memory(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryPurgeRequest>,
) -> Result<Json<OkResponse>, ApiError> {
    let removed = state
        .engine
        .store
        .purge_memory(&body.scope, &body.id)
        .map_err(ApiError::from_store)?;
    if !removed {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "记忆不存在"));
    }
    tracing::info!(
        scope = body.scope.owner_key(),
        id = body.id.as_str(),
        reason = body.reason.as_deref().unwrap_or(""),
        "记忆已隐私删除"
    );
    Ok(Json(OkResponse::default()))
}

pub(crate) async fn recall_memory_api(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<MemoryRecallRequest>,
) -> Result<Json<RecallResponse>, ApiError> {
    let records = state
        .engine
        .store
        .load_memory(&body.scope)
        .map_err(ApiError::from_store)?;
    let records = match body
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(actor_id) => visible_memory_records(records, actor_id, body.faction.as_deref()),
        None => records,
    };
    let query_vector = embed_memory_query(&state, &body.query).await;
    let semantic = match query_vector.as_deref() {
        Some(vector) => memory_semantic_scores(&state, &body.scope, &records, vector).await,
        None => Default::default(),
    };
    let hits = rank_memory_records_with_semantics(
        records,
        &body.query,
        body.subject.as_deref(),
        body.limit.unwrap_or(8).clamp(1, 30),
        None,
        &semantic,
    );
    Ok(Json(RecallResponse {
        scope: body.scope,
        hits,
    }))
}
