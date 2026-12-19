//! 记忆总览、校验、命中 JSON 与召回包裁剪/召回。

use super::context::{recall_group_chat_memory, recall_memory};
use super::handlers::{MemoryListQuery, visible_memory_records};
use super::*;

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

pub(crate) async fn recall_memory_bundle(
    state: &ApiState,
    character_id: &str,
    chat_id: &str,
    query: &str,
) -> MemoryBundle {
    let mut bundle = MemoryBundle::default();
    let limit = 6usize;
    let viewer = load_optional_actor(&state.engine.store, character_id);
    let faction = viewer.as_ref().and_then(|actor| actor.faction.as_deref());
    let perspective = crate::recall::RecallPerspective {
        viewer_id: character_id.to_string(),
        viewer_name: viewer
            .as_ref()
            .map(|actor| actor.display_name.clone())
            .unwrap_or_default(),
    };

    if let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global) {
        bundle.global = rank_memory_records_for(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    let character_scope = MemoryScope::Character {
        character_id: character_id.to_string(),
    };
    if let Ok(records) = state.engine.store.load_memory(&character_scope) {
        bundle.character = rank_memory_records_for(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    // 单聊角色如果挂了 actor.world_id，也召回世界记忆；没有挂就不跨世界串记忆。
    if let Some(world_id) = viewer
        .as_ref()
        .and_then(|actor| actor.world_id.as_deref())
        .filter(|v| !v.trim().is_empty())
    {
        let world_scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        if let Ok(records) = state.engine.store.load_memory(&world_scope) {
            bundle.world = rank_memory_records_for(
                visible_memory_records(records, character_id, faction),
                query,
                None,
                limit,
                Some(&perspective),
            );
        }
    }
    let chat_scope = MemoryScope::Chat {
        character_id: character_id.to_string(),
        chat_id: chat_id.to_string(),
    };
    // `memory_summary` 只存在 header 的 settings 里：读 header 就够，
    // 四十万条的会话整份读一遍要好几秒。
    if let Ok(header) = state.engine.store.load_chat_header(character_id, chat_id)
        && let Some(summary) = (ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        })
        .settings()
        .memory_summary
    {
        let _ = state
            .engine
            .store
            .import_chat_summary(character_id, chat_id, &summary);
    }
    if let Ok(records) = state.engine.store.load_memory(&chat_scope) {
        bundle.chat = rank_memory_records_for(
            visible_memory_records(records, character_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }

    // 兼容现有聊天向量索引：命中也参与同一套分数带排序，文本近似时与关键词
    // 命中合并，避免同一段对话在记忆块里出现两次。
    let vector_hits = recall_memory(state, character_id, chat_id, query).await;
    let now = current_time_ms();
    let semantic: Vec<MemoryHit> = vector_hits
        .into_iter()
        .enumerate()
        .map(|(index, candidate)| MemoryHit {
            record: MemoryRecord {
                id: format!("vector-{index}"),
                scope: chat_scope.clone(),
                kind: MemoryKind::Fact,
                text: candidate.text,
                importance: 50,
                confidence: 0.8,
                visibility: MemoryVisibility::Shared,
                source: MemorySource {
                    chat_kind: "chat".into(),
                    character_id: Some(character_id.to_string()),
                    chat_id: chat_id.to_string(),
                    ..Default::default()
                },
                created_at_ms: now,
                updated_at_ms: now,
                ..Default::default()
            },
            score: semantic_hit_score(candidate.score),
            reason: "语义".into(),
        })
        .collect();
    bundle.chat = merge_semantic_hits(bundle.chat, semantic, limit);

    let budget = (state.engine.config.max_context * 15 / 100).clamp(600, 2048);
    cap_memory_bundle(&state.engine, bundle, budget)
}

pub(crate) async fn recall_group_memory_bundle(
    state: &ApiState,
    group: &Group,
    chat_id: &str,
    speaker_id: &str,
    query: &str,
) -> MemoryBundle {
    let mut bundle = MemoryBundle::default();
    let limit = 6usize;
    let actor = load_optional_actor(&state.engine.store, speaker_id);
    let faction = actor.as_ref().and_then(|actor| actor.faction.as_deref());
    let policy = actor
        .as_ref()
        .map(|actor| actor.memory_policy.clone())
        .unwrap_or_default();
    let perspective = crate::recall::RecallPerspective {
        viewer_id: speaker_id.to_string(),
        viewer_name: actor
            .as_ref()
            .map(|actor| actor.display_name.clone())
            .unwrap_or_default(),
    };
    if policy.allow_global
        && let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global)
    {
        bundle.global = rank_memory_records_for(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    let character_scope = MemoryScope::Character {
        character_id: speaker_id.to_string(),
    };
    if policy.allow_character
        && let Ok(records) = state.engine.store.load_memory(&character_scope)
    {
        bundle.character = rank_memory_records_for(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    let group_scope = MemoryScope::Group {
        group_id: group.id.clone(),
    };
    if policy.allow_group_shared
        && let Ok(records) = state.engine.store.load_memory(&group_scope)
    {
        bundle.group = rank_memory_records_for(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    let member_scope = MemoryScope::GroupMember {
        group_id: group.id.clone(),
        character_id: speaker_id.to_string(),
    };
    if policy.allow_group_private
        && let Ok(records) = state.engine.store.load_memory(&member_scope)
    {
        bundle.group_member = rank_memory_records_for(
            visible_memory_records(records, speaker_id, faction),
            query,
            None,
            limit,
            Some(&perspective),
        );
    }
    if let Some(world_id) = group.world_id.as_deref().filter(|v| !v.trim().is_empty()) {
        let world_scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        if let Ok(records) = state.engine.store.load_memory(&world_scope) {
            bundle.world = rank_memory_records_for(
                visible_memory_records(records, speaker_id, faction),
                query,
                None,
                limit,
                Some(&perspective),
            );
        }
    }
    // 群聊向量索引属于群共享记忆，只有导演/舞台层能看；演员策略关闭时
    // 不能把命中塞进演员的 memory 块。
    if policy.allow_group_shared {
        let vector_hits = recall_group_chat_memory(state, &group.id, chat_id, query).await;
        let now = current_time_ms();
        let semantic: Vec<MemoryHit> = vector_hits
            .into_iter()
            .enumerate()
            .map(|(index, candidate)| MemoryHit {
                record: MemoryRecord {
                    id: format!("group-vector-{index}"),
                    scope: group_scope.clone(),
                    kind: MemoryKind::Fact,
                    text: candidate.text,
                    importance: 50,
                    confidence: 0.8,
                    visibility: MemoryVisibility::Shared,
                    source: MemorySource {
                        chat_kind: "group".into(),
                        character_id: None,
                        chat_id: chat_id.to_string(),
                        ..Default::default()
                    },
                    created_at_ms: now,
                    updated_at_ms: now,
                    ..Default::default()
                },
                score: semantic_hit_score(candidate.score),
                reason: "语义".into(),
            })
            .collect();
        bundle.chat = merge_semantic_hits(bundle.chat, semantic, limit);
    }

    let budget = (state.engine.config.max_context * 18 / 100).clamp(700, 2200);
    cap_memory_bundle(&state.engine, bundle, budget)
}
