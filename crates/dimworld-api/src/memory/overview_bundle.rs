//! 角色与群聊记忆包召回。

use super::*;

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
    let query_vector = embed_memory_query(state, query).await;

    if let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global) {
        let scope = MemoryScope::Global;
        bundle.global = rank_scope_records(
            state,
            &scope,
            visible_memory_records(records, character_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }
    let character_scope = MemoryScope::Character {
        character_id: character_id.to_string(),
    };
    if let Ok(records) = state.engine.store.load_memory(&character_scope) {
        bundle.character = rank_scope_records(
            state,
            &character_scope,
            visible_memory_records(records, character_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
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
            bundle.world = rank_scope_records(
                state,
                &world_scope,
                visible_memory_records(records, character_id, faction),
                query,
                limit,
                &perspective,
                query_vector.as_deref(),
            )
            .await;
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
        bundle.chat = rank_scope_records(
            state,
            &chat_scope,
            visible_memory_records(records, character_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }

    // 兼容现有聊天向量索引：命中也参与同一套分数带排序，文本近似时与关键词
    // 命中合并，避免同一段对话在记忆块里出现两次。
    let vector_hits = query_vector
        .as_deref()
        .map(|vector| recall_memory_with_vector(state, character_id, chat_id, vector))
        .unwrap_or_default();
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
    let query_vector = embed_memory_query(state, query).await;
    if policy.allow_global
        && let Ok(records) = state.engine.store.load_memory(&MemoryScope::Global)
    {
        let scope = MemoryScope::Global;
        bundle.global = rank_scope_records(
            state,
            &scope,
            visible_memory_records(records, speaker_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }
    let character_scope = MemoryScope::Character {
        character_id: speaker_id.to_string(),
    };
    if policy.allow_character
        && let Ok(records) = state.engine.store.load_memory(&character_scope)
    {
        bundle.character = rank_scope_records(
            state,
            &character_scope,
            visible_memory_records(records, speaker_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }
    let group_scope = MemoryScope::Group {
        group_id: group.id.clone(),
    };
    if policy.allow_group_shared
        && let Ok(records) = state.engine.store.load_memory(&group_scope)
    {
        bundle.group = rank_scope_records(
            state,
            &group_scope,
            visible_memory_records(records, speaker_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }
    let member_scope = MemoryScope::GroupMember {
        group_id: group.id.clone(),
        character_id: speaker_id.to_string(),
    };
    if policy.allow_group_private
        && let Ok(records) = state.engine.store.load_memory(&member_scope)
    {
        bundle.group_member = rank_scope_records(
            state,
            &member_scope,
            visible_memory_records(records, speaker_id, faction),
            query,
            limit,
            &perspective,
            query_vector.as_deref(),
        )
        .await;
    }
    if let Some(world_id) = group.world_id.as_deref().filter(|v| !v.trim().is_empty()) {
        let world_scope = MemoryScope::World {
            world_id: world_id.to_string(),
        };
        if let Ok(records) = state.engine.store.load_memory(&world_scope) {
            bundle.world = rank_scope_records(
                state,
                &world_scope,
                visible_memory_records(records, speaker_id, faction),
                query,
                limit,
                &perspective,
                query_vector.as_deref(),
            )
            .await;
        }
    }
    // 群聊向量索引属于群共享记忆，只有导演/舞台层能看；演员策略关闭时
    // 不能把命中塞进演员的 memory 块。
    if policy.allow_group_shared {
        let vector_hits = query_vector
            .as_deref()
            .map(|vector| recall_group_chat_memory_with_vector(state, &group.id, chat_id, vector))
            .unwrap_or_default();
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
