//! 上下文预览、记忆召回入口与后台自动维护。

use super::*;

/// `/context` 的查询参数：预览读多少条尾巴。
///
/// 真实生成只用得上最近的若干条（被 `max_context` 的 token 预算卡住），
/// 没必要为了看一眼预览把一万条会话整份读出来再序列化。
#[derive(Debug, Deserialize)]
pub(crate) struct ContextPreviewQuery {
    /// 预览窗口上限，默认 2000 条；会话比它短时就是整份，与真实生成一致。
    pub(crate) tail: Option<usize>,
}

/// 调试接口：`stats` 跟着提示词分段策略走，字段随版本变，所以刻意保持
/// `Value`——把它钉死等于每次调 prompt 都要改一次契约。
pub(crate) async fn context_preview(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
    Query(query): Query<ContextPreviewQuery>,
    Json(body): Json<ContextRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let window = query.tail.unwrap_or(2000).clamp(1, 2000);
    let page = state
        .engine
        .store
        .load_chat_tail(&character, &chat, window)
        .map_err(ApiError::from_store)?;
    let total = page.total;
    let offset = page.offset;
    let shown = page.messages.len();
    let chat_file = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    let memory = recall_memory_bundle(&state, &character, &chat, &body.user_input).await;
    let build = state
        .engine
        .build_context_from_chat_memory(ChatContextInput {
            character_id: &character,
            chat: &chat_file,
            user_input: &body.user_input,
            author_note: body.author_note.as_deref(),
            continue_mode: false,
            generation_type: "normal",
            memory: &memory,
            extra_memory: &[],
            vectorized_world_info: &[],
        })
        .map_err(ApiError::from_engine)?;
    let entries = state
        .engine
        .world_info(&character)
        .map_err(ApiError::from_engine)?;
    let activated: Vec<_> = build
        .plan
        .activated_world_info
        .iter()
        .filter_map(|uid| {
            entries.iter().find(|entry| entry.uid == *uid).map(|entry| {
                json!({
                    "uid": entry.uid,
                    "label": if entry.comment.trim().is_empty() {
                        entry.key.first().cloned().unwrap_or_else(|| format!("条目 {uid}"))
                    } else {
                        entry.comment.clone()
                    },
                })
            })
        })
        .collect();
    Ok(Json(json!({
        "stats": build.plan.stats,
        "budget_tokens": build.plan.budget_tokens,
        "activated_world_info": activated,
        "messages": build.plan.messages,
        "preview_window": {
            "total": total,
            "offset": offset,
            "shown": shown,
            "truncated": offset > 0,
        },
        "memory": memory_hits_json(&state, &build.memory),
        "vector_memory": memory.chat.iter().filter(|hit| hit.reason.contains("语义")).map(|hit| hit.record.text.clone()).collect::<Vec<_>>(),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}

/// 生成前检索本会话的向量记忆，复用调用方已经算好的查询向量。索引不存在、
/// 未配置嵌入或检索失败时返回空，不让记忆层把聊天打挂。
pub(crate) fn recall_memory_with_vector(
    state: &ApiState,
    character: &str,
    chat_id: &str,
    query_vector: &[f32],
) -> Vec<crate::recall::SemanticCandidate> {
    if query_vector.is_empty() {
        return Vec::new();
    }
    let chat = match state.engine.store.load_chat_header(character, chat_id) {
        Ok(header) => ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        },
        Err(_) => return Vec::new(),
    };
    if !chat.settings().vector_memory_enabled.unwrap_or(true) {
        return Vec::new();
    }
    let (count, _) = match state.services.vectors.status(character, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    match state
        .services
        .vectors
        .search_with_skipped(character, chat_id, query_vector, 4)
    {
        Ok((hits, skipped)) => {
            if skipped > 0 {
                tracing::warn!(
                    character = %character,
                    chat = %chat_id,
                    skipped,
                    query_dim = query_vector.len(),
                    "角色向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该角色索引"
                );
            }
            hits.into_iter()
                .map(|hit| crate::recall::SemanticCandidate {
                    text: hit.text,
                    score: hit.score,
                })
                .collect()
        }
        Err(_) => Vec::new(),
    }
}

pub(crate) fn recall_group_chat_memory_with_vector(
    state: &ApiState,
    group_id: &str,
    chat_id: &str,
    query_vector: &[f32],
) -> Vec<crate::recall::SemanticCandidate> {
    if query_vector.is_empty() {
        return Vec::new();
    }
    let chat = match state.engine.store.load_group_chat_header(group_id, chat_id) {
        Ok(header) => ChatFile {
            header,
            messages: Vec::new(),
            timing_len_hint: None,
        },
        Err(_) => return Vec::new(),
    };
    if !chat.settings().vector_memory_enabled.unwrap_or(true) {
        return Vec::new();
    }
    let namespace = group_vector_namespace(group_id);
    let (count, _) = match state.services.vectors.status(&namespace, chat_id) {
        Ok(status) => status,
        Err(_) => return Vec::new(),
    };
    if count == 0 {
        return Vec::new();
    }
    match state
        .services
        .vectors
        .search_with_skipped(&namespace, chat_id, query_vector, 4)
    {
        Ok((hits, skipped)) => {
            if skipped > 0 {
                tracing::warn!(
                    group = %group_id,
                    chat = %chat_id,
                    skipped,
                    query_dim = query_vector.len(),
                    "群向量索引存在维度不一致的条目（已跳过）；切换 embedding 模型或来源后需要重建该群索引"
                );
            }
            hits.into_iter()
                .map(|hit| crate::recall::SemanticCandidate {
                    text: hit.text,
                    score: hit.score,
                })
                .collect()
        }
        Err(_) => Vec::new(),
    }
}

/// 自动摘要的默认比例在 `EngineConfig` 里：512K 窗口在 70% 触发，
/// 保留最近 15% 原文，新增 25% 后才再次压缩；这里只做 clamp 兜底。
pub(super) fn plan_auto_summary(
    token_costs: &[usize],
    covered: usize,
    threshold: usize,
    max_context: usize,
    trigger_ratio: f64,
    keep_ratio: f64,
    min_new_ratio: f64,
) -> Option<usize> {
    if threshold == 0 || max_context == 0 {
        return None;
    }
    let total = token_costs.len();
    if total < threshold + 2 || total.saturating_sub(covered) < threshold {
        return None;
    }
    let used: usize = token_costs.iter().sum();
    let trigger = (max_context as f64 * trigger_ratio.clamp(0.1, 0.95)) as usize;
    if used < trigger {
        return None;
    }
    let new_since_last: usize = token_costs
        .get(covered.min(total)..)
        .unwrap_or_default()
        .iter()
        .sum();
    let min_new = (max_context as f64 * min_new_ratio.clamp(0.05, 0.9)) as usize;
    if new_since_last < min_new {
        return None;
    }
    // 保留最近一段完整原文，按 token 而不是按条数算；长回复不该把
    // 预算一口气吃光，短回复也不该只留两三条。
    let keep_budget = (max_context as f64 * keep_ratio.clamp(0.05, 0.5)).max(600.0) as usize;
    let mut keep = 0usize;
    let mut kept_tokens = 0usize;
    for cost in token_costs.iter().rev() {
        kept_tokens += *cost;
        keep += 1;
        if kept_tokens >= keep_budget {
            break;
        }
    }
    Some(keep.clamp(6, 200))
}

/// 后台任务写回会话 header 的统一入口。
///
/// 摘要/抽取这类后台任务在模型调用期间可能长达几十秒，期间用户完全可能
/// 继续发消息或触发下一次生成。所以写回一律：先抢生成租约（抢不到就放弃
/// 这次写回）→ 重新读盘 → 只通过 `patch` 修改自己负责的字段 → 保存。
/// 绝不能用任务开始前加载的快照整份覆盖会话，否则会丢消息或回退状态。
async fn patch_chat_under_lease<F>(
    state: &Arc<ApiState>,
    target: crate::scene::ChatTarget,
    chat_id: &str,
    patch: F,
) -> bool
where
    F: FnOnce(&mut ChatFile) -> bool,
{
    let (lease_kind, lease_id) = match &target {
        crate::scene::ChatTarget::Character(character_id) => ("chat", character_id.clone()),
        crate::scene::ChatTarget::Group(group_id) => ("group", group_id.clone()),
    };
    // 短暂重试：自动摘要/场景/心智复盘是同一轮生成后并发落盘的后台任务，
    // 临界区只有几毫秒，撞车时等一小会儿再抢；前台生成进行中则重试窗口后放弃。
    let lease = crate::acquire_generation_lease(
        state,
        lease_kind,
        &lease_id,
        chat_id,
        std::time::Duration::from_millis(1500),
    )
    .await;
    if lease.is_none() {
        tracing::debug!(chat = chat_id, "后台写回跳过：会话正在生成");
        return false;
    }
    let mut latest = match crate::scene::load_chat(state, target.clone(), chat_id) {
        Ok(chat) => chat,
        Err(err) => {
            tracing::warn!(error = %err.message, chat = chat_id, "后台写回重读会话失败");
            return false;
        }
    };
    if !patch(&mut latest) {
        return false;
    }
    match crate::scene::save_chat(state, target, chat_id, &latest) {
        Ok(()) => {
            drop(lease);
            true
        }
        Err(err) => {
            tracing::warn!(error = %err.message, chat = chat_id, "后台写回保存会话失败");
            false
        }
    }
}

/// 单聊自动摘要：只改 `memory_summary` 与已摘要条数，写回走租约+重读+打补丁。
fn write_auto_summary_patch(
    latest: &mut ChatFile,
    summary: String,
    covered: usize,
) -> bool {
    let mut latest_settings = latest.settings();
    latest_settings.memory_summary = Some(summary);
    latest.set_settings(&latest_settings);
    latest.set_auto_summary_count(covered);
    true
}

/// 生成完成后按会话设置做自动摘要和增量向量索引。失败只记日志，不影响回复。
pub(crate) fn spawn_auto_memory_maintenance(
    state: Arc<ApiState>,
    character: String,
    chat_id: String,
) {
    tokio::spawn(async move {
        let chat = match state.engine.store.load_chat(&character, &chat_id) {
            Ok(chat) => chat,
            Err(_) => return,
        };
        let settings = chat.settings();
        let total = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .count();
        let token_costs: Vec<usize> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .map(|m| state.engine.count_tokens(m.active_text()) + 4)
            .collect();
        // 0 表示用户显式关闭；未设置时默认 16 条，但只有上下文用到
        // 75% 才会真正压缩，平时保留完整原文。
        let threshold = settings.auto_summarize_after.unwrap_or(16);
        if let Some(keep_recent) = plan_auto_summary(
            &token_costs,
            chat.auto_summary_count(),
            threshold,
            state.engine.config.max_context,
            state.engine.config.summary_trigger_ratio as f64,
            state.engine.config.summary_keep_ratio as f64,
            state.engine.config.summary_min_new_ratio as f64,
        ) {
            match state
                .engine
                .summarize_memory(&character, &chat_id, keep_recent)
                .await
            {
                Ok(result) => {
                    if let Some(usage) = result.usage {
                        crate::record_generation_usage_tokens_for(
                            &state.engine,
                            &state.engine.config.model,
                            "memory_summary",
                            &character,
                            &chat_id,
                            usage.prompt_tokens,
                            usage.completion_tokens,
                            usage.cached_tokens,
                        )
                        .await;
                    }
                    patch_chat_under_lease(
                        &state,
                        crate::scene::ChatTarget::Character(character.clone()),
                        &chat_id,
                        |latest| {
                            write_auto_summary_patch(latest, result.summary, total)
                        },
                    )
                    .await;
                }
                Err(dimworld_core::EngineError::NotEnoughHistory) => {}
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        character,
                        chat = chat_id,
                        "自动摘要失败"
                    );
                }
            }
        }
        if settings.auto_vector_index.unwrap_or(true)
            && state.services.embedding.is_some()
            && let Err(err) = index_chat_vectors(&state, &character, &chat_id).await
        {
            tracing::warn!(
                error = %err.message,
                character,
                chat = chat_id,
                "自动向量索引失败"
            );
        }
    });
}

/// 群聊生成完成后的自动维护：按群会话设置做共享摘要和群向量索引。
/// 与单聊隔离，使用 `group-<id>` 命名空间保存向量，避免和角色向量串目录。
pub(crate) fn spawn_group_auto_memory_maintenance(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
) {
    tokio::spawn(async move {
        let chat = match state.engine.store.load_group_chat(&group_id, &chat_id) {
            Ok(chat) => chat,
            Err(_) => return,
        };
        let settings = chat.settings();
        let threshold = settings.auto_summarize_after.unwrap_or(16);
        // 有地点分线时，记忆摘要必须按地点拆开：B 地点的人不能从群摘要里
        // 读到玩家在 A 地点做了什么。没有地点状态的老会话仍走原来的群摘要。
        let scene_scope = chat.scene_state();
        let mut locations: Vec<String> = Vec::new();
        if let Some(scene) = &scene_scope {
            for location in std::iter::once(&scene.location).chain(scene.actor_locations.values()) {
                let location = location.trim();
                if !location.is_empty()
                    && !locations
                        .iter()
                        .any(|known| scene::same_place(known, location))
                {
                    locations.push(location.to_string());
                }
            }
            for message in &chat.messages {
                if let Some(location) = scene::message_location(message)
                    && !locations
                        .iter()
                        .any(|known| scene::same_place(known, location))
                {
                    locations.push(location.to_string());
                }
            }
        }
        // 每条消息只分词一次；后面按地点过滤时直接复用成本，避免"地点数 ×
        // 消息数"次重复分词。地点判定本身也只对非系统且有正文的消息做。
        let costed: Vec<(usize, usize)> = chat
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.is_system && !m.active_text().trim().is_empty())
            .map(|(index, m)| (index, state.engine.count_tokens(m.active_text()) + 4))
            .collect();
        if locations.is_empty() {
            let token_costs: Vec<usize> = costed.iter().map(|(_, cost)| *cost).collect();
            // 与单聊同一条触发线：默认 16 条只是最小间隔，上下文到 75% 才压缩。
            if let Some(keep_recent) = plan_auto_summary(
                &token_costs,
                chat.auto_summary_count(),
                threshold,
                state.engine.config.max_context,
                state.engine.config.summary_trigger_ratio as f64,
                state.engine.config.summary_keep_ratio as f64,
                state.engine.config.summary_min_new_ratio as f64,
            ) {
                match state
                    .engine
                    .summarize_group_memory(&group_id, &chat_id, keep_recent, None)
                    .await
                {
                    Ok(result) => {
                        if let Some(usage) = result.usage {
                            crate::record_generation_usage_tokens_for(
                                &state.engine,
                                &state.engine.config.model,
                                "memory_summary",
                                &group_id,
                                &chat_id,
                                usage.prompt_tokens,
                                usage.completion_tokens,
                                usage.cached_tokens,
                            )
                            .await;
                        }
                        let covered = result.total_messages;
                        patch_chat_under_lease(
                            &state,
                            crate::scene::ChatTarget::Group(group_id.clone()),
                            &chat_id,
                            |latest| write_auto_summary_patch(latest, result.summary, covered),
                        )
                        .await;
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            group = group_id,
                            chat = chat_id,
                            "群自动摘要失败"
                        );
                    }
                }
            }
        } else {
            let snapshot_scene = scene_scope.clone().unwrap_or_default();
            // 摘要模型调用可能持续几十秒，期间不持租约；先把结果攒起来，
            // 全部算完后再抢一次租约，基于最新会话只打 location_summary 补丁。
            let mut done: Vec<(String, String, usize)> = Vec::new();
            for location in &locations {
                let token_costs: Vec<usize> = costed
                    .iter()
                    .filter(|(index, _)| {
                        scene::message_visible_at_location(&chat.messages[*index], location)
                    })
                    .map(|(_, cost)| *cost)
                    .collect();
                let covered = snapshot_scene.location_summary_count(location);
                let Some(keep_recent) = plan_auto_summary(
                    &token_costs,
                    covered,
                    threshold,
                    state.engine.config.max_context,
                    state.engine.config.summary_trigger_ratio as f64,
                    state.engine.config.summary_keep_ratio as f64,
                    state.engine.config.summary_min_new_ratio as f64,
                ) else {
                    continue;
                };
                match state
                    .engine
                    .summarize_group_memory_at(&group_id, &chat_id, keep_recent, location)
                    .await
                {
                    Ok(result) => {
                        if let Some(usage) = result.usage {
                            crate::record_generation_usage_tokens_for(
                                &state.engine,
                                &state.engine.config.model,
                                "memory_summary",
                                &group_id,
                                &chat_id,
                                usage.prompt_tokens,
                                usage.completion_tokens,
                                usage.cached_tokens,
                            )
                            .await;
                        }
                        done.push((
                            location.clone(),
                            result.summary,
                            result.total_messages,
                        ));
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            group = group_id,
                            chat = chat_id,
                            location = %location,
                            "分地点摘要失败"
                        );
                    }
                }
            }
            if !done.is_empty() {
                patch_chat_under_lease(
                    &state,
                    crate::scene::ChatTarget::Group(group_id.clone()),
                    &chat_id,
                    |latest| {
                        let mut scene = latest.scene_state().unwrap_or_default();
                        for (location, summary, total) in &done {
                            scene.set_location_summary(location, summary, *total);
                        }
                        latest.set_scene_state(&scene);
                        true
                    },
                )
                .await;
            }
        }
        if settings.auto_vector_index.unwrap_or(true) && state.services.embedding.is_some() {
            let namespace = group_vector_namespace(&group_id);
            let latest = match state.engine.store.load_group_chat(&group_id, &chat_id) {
                Ok(chat) => chat,
                Err(_) => return,
            };
            if let Err(err) =
                index_chat_file_vectors(&state, &namespace, &chat_id, &latest, false, true).await
            {
                tracing::warn!(
                    error = %err.message,
                    group = group_id,
                    chat = chat_id,
                    "群自动向量索引失败"
                );
            }
        }
    });
}
