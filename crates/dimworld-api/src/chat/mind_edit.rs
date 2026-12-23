//! 角色心跳后的私密复盘与心智卡改写。

use super::*;

/// 正文落盘后，让这个角色用自己的模型复盘一次，把账本归纳出来的卡
/// 改写成它自己的话。失败就保留确定性归纳，不阻塞这一拍。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn self_edit(
    model: Arc<dyn ModelPort>,
    model_name: &str,
    chat: &mut ChatFile,
    actor_id: &str,
    actor_name: &str,
    text: &str,
    goal: Option<&str>,
    engine: &Engine,
    chat_id: &str,
) -> bool {
    let Some(card) = self_edit_card(
        model, model_name, chat, actor_id, actor_name, text, goal, engine, chat_id,
    )
    .await
    else {
        return false;
    };
    put_card(chat, actor_id, card);
    true
}

/// 回复已落盘并发出 Done 之后再跑心智复盘：模型阶段不占生成租约，
/// 算完后抢一次租约、重读最新 chat 再合并写回；抢不到（下一拍已开始）就放弃，
/// `record` 落下的确定性骨架卡仍在。`owner_kind` 为 `"chat"`（单聊，owner 是角色 id）
/// 或 `"group"`（群聊，owner 是群 id）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_self_edit_after_reply(
    state: Arc<ApiState>,
    owner_kind: &'static str,
    owner_id: String,
    chat_id: String,
    actor_id: String,
    actor_name: String,
    model_name: String,
    text: String,
    goal: Option<String>,
) {
    tokio::spawn(async move {
        let engine = &state.engine;
        let load = |engine: &Engine| {
            if owner_kind == "group" {
                engine.store.load_group_chat(&owner_id, &chat_id)
            } else {
                engine.store.load_chat(&owner_id, &chat_id)
            }
        };
        let Ok(base) = load(engine) else {
            tracing::warn!(actor = actor_id.as_str(), "心智复盘读取会话失败，跳过");
            return;
        };
        let Some(card) = self_edit_card(
            engine.model.clone(),
            &model_name,
            &base,
            &actor_id,
            &actor_name,
            &text,
            goal.as_deref(),
            engine,
            &chat_id,
        )
        .await
        else {
            return;
        };
        // 和自动场景更新/摘要/账本共用写锁：短暂重试，避免毫秒级临界区撞车；
        // 若下一拍生成已经开始，重试窗口过后放弃这次卡片落盘（骨架卡仍在）。
        let Some(_lease) = crate::acquire_generation_lease(
            &state,
            owner_kind,
            &owner_id,
            &chat_id,
            Duration::from_millis(1500),
        )
        .await
        else {
            tracing::info!(
                actor = actor_id.as_str(),
                "会话一直被占用，跳过这次心智卡落盘"
            );
            return;
        };
        if let Ok(mut latest) = load(engine) {
            put_card(&mut latest, &actor_id, card);
            let saved = if owner_kind == "group" {
                engine.store.save_group_chat(&owner_id, &chat_id, &latest)
            } else {
                engine.store.save_chat(&owner_id, &chat_id, &latest)
            };
            if let Err(err) = saved {
                tracing::warn!(error = %err, "心智卡合并落盘失败");
            }
        }
    });
}

/// 只跑模型、返回新卡，不写 chat。分线可以把多个角色的复盘并发跑完，
/// 再由主流程把卡逐张合并到最后一份 chat 里，避免并发写 header。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn self_edit_card(
    model: Arc<dyn ModelPort>,
    model_name: &str,
    chat: &ChatFile,
    actor_id: &str,
    actor_name: &str,
    text: &str,
    goal: Option<&str>,
    engine: &Engine,
    chat_id: &str,
) -> Option<MindCard> {
    if std::env::var("DIMWORLD_MIND_SELF_EDIT").ok().as_deref() == Some("0") {
        return None;
    }
    let previous = MindBook::load(chat).and_then(|book| book.actors.get(actor_id).cloned())?;
    let history = recent_history(chat, actor_id, 7);
    let mut request = self_edit_request(model_name, actor_name, &previous, &history, text, goal);
    // 一次只吐 reasoning 或 JSON 被 700 token 截断，都会让这张卡停在旧值。
    // 空输出/截断时把预算加宽再复盘一次；这不是换模型，只是给同一角色补一次呼吸。
    let mut parsed = None;
    for attempt in 0..2 {
        match crate::aux_stream::collect_stream(model.clone(), request.clone(), SELF_EDIT_TIMEOUT)
            .await
        {
            Ok((output, usage)) => {
                // 自写心智卡也是模型调用，按角色模型入账；之前这里丢掉 Usage，
                // 用量统计和日限额都会漏算这一块。
                if let Some(usage) = usage {
                    crate::record_generation_usage_tokens_for(
                        engine,
                        model_name,
                        "mind_self_edit",
                        actor_name,
                        chat_id,
                        usage.prompt_tokens,
                        usage.completion_tokens,
                        usage.cached_tokens,
                    )
                    .await;
                }
                parsed = super::director::parse_json(&output);
                if parsed.is_some() {
                    break;
                }
                tracing::warn!(
                    actor = actor_name,
                    attempt = attempt + 1,
                    output = output.chars().take(120).collect::<String>(),
                    "角色自写心智卡没有完整 JSON，加预算重试"
                );
                if attempt == 0 {
                    request.max_tokens = Some(900);
                    request.reasoning_effort = Some("none".to_string());
                }
            }
            Err(err) => {
                tracing::warn!(
                    actor = actor_name,
                    attempt = attempt + 1,
                    ?err,
                    "角色自写心智卡失败"
                );
                if attempt == 0 {
                    request.max_tokens = Some(900);
                    request.reasoning_effort = Some("none".to_string());
                }
            }
        }
    }
    let Some(value) = parsed else {
        tracing::warn!(
            actor = actor_name,
            "角色自写心智卡两次都没有完整 JSON，保留账本归纳"
        );
        return None;
    };
    let mut card = MindBook::load(chat).and_then(|book| book.actors.get(actor_id).cloned())?;
    apply_self_update(&mut card, &value);
    card.turn = super::director::current_turn(chat) as usize;
    card.self_authored = true;
    Some(card)
}
