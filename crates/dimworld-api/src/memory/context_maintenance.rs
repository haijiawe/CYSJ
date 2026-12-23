//! 自动摘要规划、会话补丁写入与后台记忆维护。

use super::*;

/// 自动摘要的默认比例在 `EngineConfig` 里：512K 窗口在 70% 触发，
/// 保留最近 15% 原文，新增 25% 后才再次压缩；这里只做 clamp 兜底。
pub(crate) fn plan_auto_summary(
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
