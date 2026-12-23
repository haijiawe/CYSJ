//! 记忆总览、校验、命中 JSON 与召回包裁剪/召回。

use super::context::{recall_group_chat_memory_with_vector, recall_memory_with_vector};
use super::embedding::{embed_memory_query, memory_semantic_scores};
use super::handlers::{MemoryListQuery, visible_memory_records};
use super::*;

/// 给一个 scope 的可见记录算记忆条目语义分，再走统一的召回排序。
async fn rank_scope_records(
    state: &ApiState,
    scope: &MemoryScope,
    records: Vec<MemoryRecord>,
    query: &str,
    limit: usize,
    perspective: &crate::recall::RecallPerspective,
    query_vector: Option<&[f32]>,
) -> Vec<MemoryHit> {
    let semantic = match query_vector {
        Some(vector) => memory_semantic_scores(state, scope, &records, vector).await,
        None => Default::default(),
    };
    rank_memory_records_with_semantics(records, query, None, limit, Some(perspective), &semantic)
}

pub(crate) async fn memory_overview(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<MemoryListQuery>,
) -> Result<Json<MemoryOverviewResponse>, ApiError> {
    state
        .blocking(move |state| {
            let mut scopes = vec![(MemoryScope::Global, "全局".to_string())];
            if query.all {
                let characters = state
                    .engine
                    .store
                    .list_characters()
                    .map_err(ApiError::from_store)?;
                for card in &characters {
                    scopes.push((
                        MemoryScope::Character {
                            character_id: card.id.clone(),
                        },
                        format!("角色 · {}", card.name),
                    ));
                    for chat_id in state
                        .engine
                        .store
                        .list_chats(&card.id)
                        .map_err(ApiError::from_store)?
                    {
                        scopes.push((
                            MemoryScope::Chat {
                                character_id: card.id.clone(),
                                chat_id: chat_id.clone(),
                            },
                            format!("会话 · {} / {chat_id}", card.name),
                        ));
                    }
                }
                for group in state
                    .engine
                    .store
                    .list_groups()
                    .map_err(ApiError::from_store)?
                {
                    for member in &group.members {
                        let name = characters
                            .iter()
                            .find(|card| card.id == *member)
                            .map(|card| card.name.as_str())
                            .unwrap_or(member);
                        scopes.push((
                            MemoryScope::GroupMember {
                                group_id: group.id.clone(),
                                character_id: member.clone(),
                            },
                            format!("成员 · {name} @ {}", group.name),
                        ));
                    }
                    scopes.push((
                        MemoryScope::Group {
                            group_id: group.id.clone(),
                        },
                        format!("群 · {}", group.name),
                    ));
                }
                let mut worlds = Vec::new();
                for entry in std::fs::read_dir(state.engine.store.worlds_dir()).map_err(|e| {
                    ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("读取世界书目录失败: {e}"),
                    )
                })? {
                    let path = entry
                        .map_err(|e| {
                            ApiError::new(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                format!("读取世界书目录失败: {e}"),
                            )
                        })?
                        .path();
                    if path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                        && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    {
                        worlds.push(stem.to_string());
                    }
                }
                worlds.sort();
                for world in worlds {
                    scopes.push((
                        MemoryScope::World {
                            world_id: world.clone(),
                        },
                        format!("世界 · {world}"),
                    ));
                }
            } else {
                if let Some(character_id) = query
                    .character_id
                    .as_deref()
                    .filter(|v| !v.trim().is_empty())
                {
                    scopes.push((
                        MemoryScope::Character {
                            character_id: character_id.into(),
                        },
                        "角色".into(),
                    ));
                    if let Some(chat_id) = query.chat_id.as_deref().filter(|v| !v.trim().is_empty())
                    {
                        scopes.push((
                            MemoryScope::Chat {
                                character_id: character_id.into(),
                                chat_id: chat_id.into(),
                            },
                            "本会话".into(),
                        ));
                    }
                    if let Some(group_id) =
                        query.group_id.as_deref().filter(|v| !v.trim().is_empty())
                    {
                        scopes.push((
                            MemoryScope::GroupMember {
                                group_id: group_id.into(),
                                character_id: character_id.into(),
                            },
                            "成员私有".into(),
                        ));
                    }
                }
                if let Some(group_id) = query.group_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    scopes.push((
                        MemoryScope::Group {
                            group_id: group_id.into(),
                        },
                        "群共享".into(),
                    ));
                }
                if let Some(world_id) = query.world_id.as_deref().filter(|v| !v.trim().is_empty()) {
                    scopes.push((
                        MemoryScope::World {
                            world_id: world_id.into(),
                        },
                        "世界".into(),
                    ));
                }
            }
            let mut out: Vec<MemoryScopeSummary> = Vec::new();
            for (scope, label) in scopes {
                let records = state
                    .engine
                    .store
                    .load_memory(&scope)
                    .map_err(ApiError::from_store)?;
                let tokens = records
                    .iter()
                    .map(|record| state.engine.count_tokens(&record.text))
                    .sum::<usize>();
                out.push(MemoryScopeSummary {
                    owner: scope.owner_key(),
                    scope,
                    label,
                    count: records.len(),
                    tokens,
                });
            }
            Ok(Json(MemoryOverviewResponse { scopes: out }))
        })
        .await
}

pub(crate) fn validate_memory_record(record: &MemoryRecord) -> Result<(), ApiError> {
    if record.text.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "记忆内容不能为空"));
    }
    if record.text.chars().count() > 4000 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "单条记忆不能超过 4000 字符",
        ));
    }
    if record.importance > 100 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "importance 必须在 0..=100",
        ));
    }
    if !(0.0..=1.0).contains(&record.confidence) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "confidence 必须在 0..=1",
        ));
    }
    if record.visible_to.len() > 50 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "visible_to 最多 50 项",
        ));
    }
    if record
        .visible_to
        .iter()
        .any(|value| value.trim().is_empty() || value.chars().count() > 200)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "visible_to 每项必须是非空且不超过 200 字符",
        ));
    }
    Ok(())
}

pub(crate) fn memory_hits_json(state: &ApiState, bundle: &MemoryBundle) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for hits in [
        &bundle.global,
        &bundle.character,
        &bundle.chat,
        &bundle.group,
        &bundle.group_member,
        &bundle.world,
    ] {
        for hit in hits {
            out.push(json!({
                "scope": hit.record.scope,
                "owner": hit.record.owner_key(),
                "subject": hit.record.subject,
                "kind": hit.record.kind,
                "text": hit.record.text,
                "score": hit.score,
                "reason": hit.reason,
                "tokens": state.engine.count_tokens(&hit.record.text),
            }));
        }
    }
    out
}

pub(crate) fn cap_memory_bundle(
    engine: &Engine,
    bundle: MemoryBundle,
    max_tokens: usize,
) -> MemoryBundle {
    let mut out = MemoryBundle::default();
    let mut remaining = max_tokens;
    let take = |hits: &Vec<MemoryHit>, out: &mut Vec<MemoryHit>, remaining: &mut usize| {
        for hit in hits {
            let tokens = engine.count_tokens(&hit.record.text);
            if tokens > *remaining {
                break;
            }
            *remaining = remaining.saturating_sub(tokens);
            out.push(hit.clone());
        }
    };
    take(&bundle.global, &mut out.global, &mut remaining);
    take(&bundle.character, &mut out.character, &mut remaining);
    take(&bundle.chat, &mut out.chat, &mut remaining);
    take(&bundle.group, &mut out.group, &mut remaining);
    take(&bundle.group_member, &mut out.group_member, &mut remaining);
    take(&bundle.world, &mut out.world, &mut remaining);
    out
}

#[path = "overview_bundle.rs"]
mod bundle;
pub(crate) use bundle::*;
