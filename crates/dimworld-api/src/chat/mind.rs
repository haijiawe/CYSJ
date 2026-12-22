//! 角色心智卡：先由账本做一层确定性归纳，再交给这个角色自己的模型
//! 做一次私密复盘，写回“它此刻真正想要/怕/藏着什么”。
//! 心智卡只进这个角色的行为底色，不进正文；作者不接管，也不手改。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

use dimworld_llm::{ChatRequest, InMessage, ModelPort};

use super::beat::BeatContract;
use super::continuity::SceneLedger;
use super::*;

const MIND_KEY: &str = "dimworld_mind";
const MAX_HISTORY_ACTORS: usize = 24;
const SELF_EDIT_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MindCard {
    pub turn: usize,
    pub desire: String,
    pub fear: String,
    pub secret: String,
    pub stance: String,
    pub mood: String,
    pub unresolved: String,
    pub knowledge_gap: String,
    /// 这张卡已经过角色自己的模型复盘改写，而不是只有账本归纳。
    pub self_authored: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MindBook {
    pub actors: std::collections::BTreeMap<String, MindCard>,
}

impl MindBook {
    fn load(chat: &ChatFile) -> Option<Self> {
        chat.header
            .pointer(&format!("/chat_metadata/{MIND_KEY}"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }

    fn save(&self, chat: &mut ChatFile) {
        if !chat.header.is_object() {
            chat.header = serde_json::json!({});
        }
        let Some(header) = chat.header.as_object_mut() else {
            return;
        };
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        if let Some(slot) = metadata.as_object_mut() {
            slot.insert(MIND_KEY.to_string(), serde_json::json!(self));
        }
    }
}

/// 生成前给演员看的心智卡。只用已经落盘的账本和上一拍，不预支
/// 这一拍还没发生的变化；这一拍的新牌由 `BeatContract` 单独注入。
pub(crate) fn actor_note(
    chat: &ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) -> Option<String> {
    let card = compose(chat, actor_id, actor_name, contract, goal);
    if card.is_empty() {
        None
    } else {
        Some(card.render())
    }
}

/// 正文落盘后把这一拍归纳进心智卡。没有新信息时保留上一张卡的
/// 欲望/恐惧/秘密，避免角色每轮像失忆一样换一套动机。
pub(crate) fn record(
    chat: &mut ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) {
    let card = compose(chat, actor_id, actor_name, contract, goal);
    if card.is_empty() {
        return;
    }
    let mut book = MindBook::load(chat).unwrap_or_default();
    book.actors.insert(actor_id.to_string(), card);
    // 群聊角色多时只保留最近活跃的，header 不能无限长。
    if book.actors.len() > MAX_HISTORY_ACTORS {
        let ids = book.actors.keys().cloned().collect::<Vec<_>>();
        let excess = book.actors.len() - MAX_HISTORY_ACTORS;
        for id in ids.into_iter().take(excess) {
            book.actors.remove(&id);
        }
    }
    book.save(chat);
}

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
            tracing::info!(actor = actor_id.as_str(), "会话一直被占用，跳过这次心智卡落盘");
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

/// 把一张已经生成好的心智卡写回 chat header；不触发模型。
pub(crate) fn put_card(chat: &mut ChatFile, actor_id: &str, card: MindCard) {
    let mut book = MindBook::load(chat).unwrap_or_default();
    if let Some(existing) = book.actors.get(actor_id) {
        // 后置复盘可能比下一拍晚回来；旧拍的卡不能盖掉新拍的卡。
        if existing.turn > card.turn {
            tracing::info!(
                actor_id,
                existing_turn = existing.turn,
                card_turn = card.turn,
                "心智卡比现有卡旧，跳过"
            );
            return;
        }
    }
    book.actors.insert(actor_id.to_string(), card);
    book.save(chat);
}

fn self_edit_request(
    model_name: &str,
    actor_name: &str,
    previous: &MindCard,
    history: &str,
    text: &str,
    goal: Option<&str>,
) -> ChatRequest {
    let card = [
        ("想要", previous.desire.as_str()),
        ("怕", previous.fear.as_str()),
        ("秘密", previous.secret.as_str()),
        ("对那个人", previous.stance.as_str()),
        ("情绪", previous.mood.as_str()),
        ("还欠着", previous.unresolved.as_str()),
        ("你以为", previous.knowledge_gap.as_str()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .map(|(label, value)| format!("- {label}：{}", value.trim()))
    .collect::<Vec<_>>()
    .join("\n");
    let card = if card.is_empty() {
        "（还没有成卡）".to_string()
    } else {
        card
    };
    let goal = goal
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("（没有写明的长期目标）");
    let system = format!(
        "你正在以第一人称扮演{actor_name}。现在没有读者，只有你自己。\n\
         请根据上一拍刚刚发生的事，更新你私密的心智卡。\n\
         规则：\n\
         1. 只写{actor_name}此刻真实的心事，不写剧情梗概，不写旁白，不写给玩家看的话。\n\
         2. 只能使用已经发生、你已经知道的信息；不知道的不要补。不许新造身份、道具、记号、字条、信物，也不许给旧道具加前文没有的秘密。如果你这一拍在离场或别处，只按你那边发生的事更新；不要写主线你不可能知道的事。\n\
         3. 保留仍然成立的旧内容；只有这一拍真的改变了它才改写。mood 尤其不要为了填字段而重置：上一张卡是什么状态，这一拍没有被逼问、失去东西、计划被撞破、危险解除这类强刺激，就原样保留，不要改写成“平静”。某项已经放下，就写“已放下”，不要留空。\n\
         4. secret 只写你前文或这一拍确实做过、但别人没看见的具体动作、物件，或一句没说出口的念头；确实没有才写“没有”，不要把“没有”当默认答案。公开握在手里的工具不算秘密。\n\
         5. 每条不超过三十字，写具体的人、动作或物件，不写抽象情绪词。mood 例外：写一个能演出来的状态，最好带身体细节（如“外松内紧，拇指压着表盖”），不要只写“平静”“紧张”这类空标签。\n\
         6. secret 不是长期状态。上一拍已经写过的同一件旧物/旧动作，这一拍不要再原样抄一遍；最多保留一拍，下一拍必须换成新的私密细节，或写“没有”。\n\
         7. 写卡时先删掉这一拍已经公开发生、别人看见的动作；只留你藏起来的、没说出口的、或别人没注意的细节。不要写“我帮/替/让某人做某事”这类公开动作；那只是场上的动作，不是秘密。\n\
         只输出一个 JSON 对象，不要解释：{{\"desire\":\"…\",\"fear\":\"…\",\"secret\":\"…\",\"stance\":\"…\",\"mood\":\"…\",\"unresolved\":\"…\",\"knowledge_gap\":\"…\"}}"
    );
    let user = format!(
        "[长期目标]\n{goal}\n\n[你上一张卡]\n{card}\n\n[最近对话｜只按你能看见的内容]\n{history}\n\n[这一拍你刚说/刚做]\n{text}\n\n现在更新你的卡。"
    );
    ChatRequest {
        model: model_name.to_string(),
        messages: vec![
            InMessage::new("system", system),
            InMessage::new("user", user),
        ],
        temperature: 0.7,
        top_p: 0.9,
        max_tokens: Some(1200),
        // 自写卡是短复盘，但仍需要一次轻量思考：none 会把秘密写成“没有”，
        // high 又会在上游长思考里超时。low 配 1200 token 能稳定出 JSON；
        // 万一被 reasoning 吃空，第二次才降为 none 保证有卡。
        reasoning_effort: Some("low".to_string()),
        ..Default::default()
    }
}

fn recent_history(chat: &ChatFile, actor_id: &str, limit: usize) -> String {
    // 心智复盘也不该全知：角色只看见自己所在地点发生过的公开消息，
    // 别的分线地点写了什么，不能进它的私密复盘。
    let location = chat
        .scene_state()
        .map(|scene| scene.actor_location(actor_id).trim().to_string())
        .unwrap_or_default();
    let mut rows = Vec::new();
    for message in chat.messages.iter().rev() {
        if message.is_system {
            continue;
        }
        if !message.is_user && !message.is_visible_to(actor_id) {
            continue;
        }
        if !location.is_empty() && !super::scene::message_visible_at(message, actor_id, &location) {
            continue;
        }
        let body = message.active_text().trim();
        if body.is_empty() {
            continue;
        }
        let who = if message.is_user {
            "玩家".to_string()
        } else {
            message.name.trim().to_string()
        };
        rows.push(format!("{who}：{}", clip(body, 160)));
        if rows.len() >= limit {
            break;
        }
    }
    rows.reverse();
    rows.join("\n")
}

fn apply_self_update(card: &mut MindCard, value: &Value) {
    let fields = [
        ("desire", &mut card.desire, 60),
        ("fear", &mut card.fear, 60),
        ("secret", &mut card.secret, 70),
        ("stance", &mut card.stance, 70),
        ("mood", &mut card.mood, 24),
        ("unresolved", &mut card.unresolved, 60),
        ("knowledge_gap", &mut card.knowledge_gap, 70),
    ];
    for (key, slot, limit) in fields {
        let Some(text) = value.get(key).and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        // 空字段通常意味着模型偷懒，不是角色真的“什么都不想”；保留旧值。
        if text.is_empty() {
            continue;
        }
        // mood 是表演状态，不是每拍都要重填的分类标签。旧卡有具体状态时，
        // 不允许模型用“平静/冷静”这类空标签把它冲掉；真的平静下来，
        // 交给下一拍带动作的文本重新写。
        if key == "mood"
            && matches!(
                text,
                "平静" | "冷静" | "淡定" | "正常" | "平淡" | "neutral" | "calm"
            )
            && !slot.trim().is_empty()
            && !matches!(
                slot.trim(),
                "平静" | "冷静" | "淡定" | "正常" | "平淡" | "neutral" | "calm"
            )
        {
            continue;
        }
        *slot = clip(text, limit);
    }
}

fn compose(
    chat: &ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) -> MindCard {
    let ledger = SceneLedger::load(chat).unwrap_or_default();
    let previous = MindBook::load(chat)
        .and_then(|book| book.actors.get(actor_id).cloned())
        .unwrap_or_default();
    let turn = super::director::current_turn(chat) as usize;
    let contract = contract.filter(|contract| contract.is_useable());
    let plan = ledger
        .plans
        .iter()
        .find(|plan| plan.name == actor_name || plan.name == actor_id);

    let desire = first_nonempty([
        contract.map(|card| card.want.as_str()).unwrap_or(""),
        goal.unwrap_or(""),
        plan.map(|plan| plan.goal.as_str()).unwrap_or(""),
        previous.desire.as_str(),
    ]);
    let fear = first_nonempty([
        contract.map(|card| card.obstacle.as_str()).unwrap_or(""),
        plan.map(|plan| plan.blocker.as_str()).unwrap_or(""),
        contract
            .map(|card| card.exit_pressure.as_str())
            .unwrap_or(""),
        previous.fear.as_str(),
    ]);
    let secret = ledger
        .private_facts
        .iter()
        .rev()
        .find(|fact| {
            fact.owners
                .iter()
                .any(|owner| owner == actor_id || owner == actor_name)
        })
        .map(|fact| clip(&fact.text, 60))
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            contract
                .map(|card| clip(&card.subtext, 60))
                .filter(|text| !text.trim().is_empty())
        })
        .unwrap_or_else(|| previous.secret.clone());
    let belief = chat
        .beliefs_for(actor_id)
        .into_iter()
        .max_by_key(|belief| belief.trust.abs());
    let stance = belief
        .map(|belief| {
            let attitude = belief.attitude.trim();
            if attitude.is_empty() {
                format!("{}（信任 {}）", belief.target_id, belief.trust)
            } else {
                format!(
                    "{}：{}（信任 {}）",
                    belief.target_id, attitude, belief.trust
                )
            }
        })
        .unwrap_or_else(|| previous.stance.clone());
    // 上一拍留下的具体状态，不能被一句没有情绪标记的台词冲成“平静”。
    // 群聊里角色常常只写动作、不写“他很难过”，语义情绪会被判成 neutral；
    // 这时保留旧卡，比每拍都重置成同一个空标签更接近人。
    let observed_mood = chat
        .messages
        .iter()
        .rev()
        .find(|message| {
            message.speaker_id() == Some(actor_id)
                && !message.is_user
                && !message.is_system
                && !message.active_text().trim().is_empty()
        })
        .and_then(|message| message.emotion())
        .map(|emotion| dimworld_domain::expression_label(emotion).to_string())
        .filter(|label| !label.trim().is_empty());
    let ledger_mood = {
        let label = ledger.mood.label.trim();
        (!label.is_empty()).then(|| label.to_string())
    };
    let previous_mood = previous.mood.trim();
    let is_flat = |label: &str| {
        matches!(
            label.trim(),
            "平静" | "冷静" | "淡定" | "正常" | "平淡" | "neutral" | "calm"
        )
    };
    let mood = match observed_mood {
        Some(label) if !is_flat(&label) || previous_mood.is_empty() => label,
        Some(_) => previous.mood.clone(),
        None => match ledger_mood {
            Some(label) if !is_flat(&label) || previous_mood.is_empty() => label,
            Some(_) => previous.mood.clone(),
            None => previous.mood.clone(),
        },
    };
    let unresolved = first_nonempty([
        ledger
            .open_questions
            .iter()
            .rev()
            .find(|question| question.status == "open")
            .map(|question| question.text.as_str())
            .unwrap_or(""),
        plan.map(|plan| plan.blocker.as_str()).unwrap_or(""),
        plan.map(|plan| plan.current_step.as_str()).unwrap_or(""),
        previous.unresolved.as_str(),
    ]);
    let knowledge_gap = contract
        .map(|card| clip(&card.knowledge_gap, 60))
        .unwrap_or_else(|| previous.knowledge_gap.clone());

    MindCard {
        turn,
        desire: clip(&desire, 60),
        fear: clip(&fear, 60),
        secret: clip(&secret, 70),
        stance: clip(&stance, 70),
        mood: clip(&mood, 24),
        unresolved: clip(&unresolved, 60),
        knowledge_gap,
        self_authored: false,
    }
}

impl MindCard {
    fn is_empty(&self) -> bool {
        self.desire.is_empty()
            && self.fear.is_empty()
            && self.secret.is_empty()
            && self.stance.is_empty()
            && self.mood.is_empty()
            && self.unresolved.is_empty()
            && self.knowledge_gap.is_empty()
    }

    fn render(&self) -> String {
        let mut lines = vec!["【你此刻的心里｜只作行为底色，不要直接说出来】".to_string()];
        let mut push = |label: &str, value: &str, hint: &str| {
            if !value.trim().is_empty() {
                if hint.is_empty() {
                    lines.push(format!("- {label}：{}", value.trim()));
                } else {
                    lines.push(format!("- {label}：{}（{}）", value.trim(), hint));
                }
            }
        };
        push("想要", &self.desire, "");
        push("怕", &self.fear, "别用台词解释，用动作或停顿");
        push("不能让人知道", &self.secret, "守住它，不要主动公开");
        push("对那个人", &self.stance, "态度会从称呼、距离和让步里露出来");
        push("情绪", &self.mood, "不要报情绪名");
        push("还欠着", &self.unresolved, "");
        push("你以为", &self.knowledge_gap, "可能有误，不要当众说成事实");
        lines.join("\n")
    }
}

fn first_nonempty<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{ActorBelief, ChatMessage};

    fn chat_with_ledger() -> ChatFile {
        let mut chat = ChatFile {
            header: serde_json::json!({
            "chat_metadata": {
                "dimworld_scene_ledger": {
                    "private_facts": [{
                        "text": "炉灰里有半枚残丹。",
                        "owners": ["shen"],
                        "turn": 3
                    }],
                    "plans": [{
                        "name": "沈照微",
                        "goal": "压住魔脉",
                        "current_step": "先确认炉灰里是不是残丹",
                        "blocker": "戒律堂的人在门外",
                        "status": "active"
                    }],
                    "open_questions": [{
                        "text": "她要不要承认炉灰里的残丹？",
                        "asked_turn": 3,
                        "status": "open",
                        "answer": ""
                    }]
                }
            }
            }),
            ..Default::default()
        };
        chat.messages
            .push(ChatMessage::assistant("沈照微", "别出声。"));
        chat.messages
            .last_mut()
            .expect("刚加入的消息")
            .set_speaker_id("shen");
        chat.set_actor_beliefs(&[ActorBelief {
            actor_id: "shen".into(),
            target_id: "lu".into(),
            attitude: "戒备".into(),
            trust: -30,
            knows: vec![],
            notes: String::new(),
        }]);
        chat
    }

    #[test]
    fn mind_card_reads_desire_fear_secret_and_stance() {
        let chat = chat_with_ledger();
        let contract = BeatContract {
            want: "把残丹藏进袖里".into(),
            obstacle: "陆无咎盯着她的手".into(),
            tactic: "假装整理袖口".into(),
            change: "残丹从炉灰到了她袖中".into(),
            knowledge_gap: "她以为没人看见炉灰".into(),
            ..BeatContract::default()
        };
        let note = actor_note(&chat, "shen", "沈照微", Some(&contract), None).expect("应有心智卡");
        assert!(note.contains("把残丹藏进袖里"));
        assert!(note.contains("陆无咎盯着她的手"));
        assert!(note.contains("炉灰里有半枚残丹"));
        assert!(note.contains("戒备"));
        assert!(note.contains("她要不要承认炉灰里的残丹"));
    }

    #[test]
    fn mind_card_records_from_goal_even_without_beat_contract() {
        let mut chat = ChatFile::default();
        record(
            &mut chat,
            "lu",
            "陆无咎",
            None,
            Some("守住山门，不让人半夜下山"),
        );
        let book = MindBook::load(&chat).expect("没有 BeatContract 也应落一张卡");
        assert_eq!(book.actors["lu"].desire, "守住山门，不让人半夜下山");
    }

    #[test]
    fn put_card_does_not_overwrite_a_newer_card() {
        let mut chat = ChatFile::default();
        put_card(
            &mut chat,
            "shen",
            MindCard {
                turn: 5,
                desire: "新的".into(),
                ..MindCard::default()
            },
        );
        put_card(
            &mut chat,
            "shen",
            MindCard {
                turn: 3,
                desire: "旧的后置卡".into(),
                ..MindCard::default()
            },
        );
        let book = MindBook::load(&chat).expect("心智卡应落盘");
        assert_eq!(book.actors["shen"].turn, 5);
        assert_eq!(book.actors["shen"].desire, "新的");
    }

    #[test]
    fn mind_card_keeps_previous_secret_when_no_new_private_fact() {
        let mut chat = chat_with_ledger();
        record(&mut chat, "shen", "沈照微", None, None);
        let before = MindBook::load(&chat).expect("心智卡应落盘");
        assert_eq!(before.actors["shen"].secret, "炉灰里有半枚残丹。");
        // 私密事实被账本清掉后，上一张卡的秘密仍然保留。
        chat.header["chat_metadata"]["dimworld_scene_ledger"]["private_facts"] =
            serde_json::json!([]);
        let after = compose(&chat, "shen", "沈照微", None, None);
        assert_eq!(after.secret, "炉灰里有半枚残丹。");
    }

    #[test]
    fn self_update_only_replaces_fields_the_character_actually_wrote() {
        let mut card = MindCard {
            desire: "把残丹藏进袖里".into(),
            fear: "被戒律堂搜身".into(),
            secret: "炉灰里有半枚残丹。".into(),
            ..MindCard::default()
        };
        apply_self_update(
            &mut card,
            &serde_json::json!({
                "desire": "今晚必须让陆无咎先开口",
                "fear": "",
                "secret": "残丹已经不在炉灰里，在我袖中",
                "mood": "绷着"
            }),
        );
        assert_eq!(card.desire, "今晚必须让陆无咎先开口");
        // 空字段是模型偷懒，不是角色失忆；旧恐惧必须保留。
        assert_eq!(card.fear, "被戒律堂搜身");
        assert_eq!(card.secret, "残丹已经不在炉灰里，在我袖中");
        assert_eq!(card.mood, "绷着");
        assert!(card.knowledge_gap.is_empty());
    }

    #[test]
    fn self_update_keeps_a_specific_mood_against_a_flat_label() {
        let mut card = MindCard {
            mood: "外松内紧，拇指压着表盖".into(),
            ..MindCard::default()
        };
        apply_self_update(
            &mut card,
            &serde_json::json!({
                "mood": "平静"
            }),
        );
        assert_eq!(
            card.mood, "外松内紧，拇指压着表盖",
            "空标签不能把上一拍的具体表演状态冲掉"
        );
    }

    #[test]
    fn compose_keeps_a_specific_mood_when_the_latest_line_has_no_emotion_marker() {
        let mut chat = chat_with_ledger();
        put_card(
            &mut chat,
            "shen",
            MindCard {
                turn: 3,
                mood: "绷着，指节抵着炉沿".into(),
                ..MindCard::default()
            },
        );
        chat.messages
            .last_mut()
            .expect("刚加入的消息")
            .set_emotion_from_text();
        let after = compose(&chat, "shen", "沈照微", None, None);
        assert_eq!(after.mood, "绷着，指节抵着炉沿");
    }

    #[test]
    fn self_edit_prompt_forbids_inventing_new_props_or_secrets() {
        let card = MindCard {
            desire: "让笔先落下".into(),
            ..MindCard::default()
        };
        let request = self_edit_request(
            "test-model",
            "赵怀灯",
            &card,
            "何守拙：笔在你手里。",
            "我按住匣盖。",
            Some("把名字记全"),
        );
        let system = &request.messages[0].content;
        assert!(system.contains("不许新造身份、道具、记号、字条、信物"));
        assert!(system.contains("secret 只写你前文或这一拍确实做过"));
        assert!(system.contains("secret 不是长期状态"));
        assert!(system.contains("公开握在手里的工具不算秘密"));
        assert!(system.contains("公开动作"));
    }

    #[test]
    fn recent_history_does_not_leak_other_locations() {
        let mut chat = ChatFile::default();
        let mut here = ChatMessage::assistant("甲", "甲在齿轮室说的话。");
        here.set_speaker_id("a");
        here.extra["dimworld_scene_location"] = serde_json::json!("齿轮室");
        let mut there = ChatMessage::assistant("乙", "乙在锅炉房说的话。");
        there.set_speaker_id("b");
        there.extra["dimworld_scene_location"] = serde_json::json!("锅炉房");
        chat.messages.push(here);
        chat.messages.push(there);
        chat.header["chat_metadata"]["dimworld_scene_state"] = serde_json::json!({
            "location": "齿轮室",
            "present": ["a"],
            "actor_locations": { "a": "齿轮室", "b": "锅炉房" }
        });
        let history = recent_history(&chat, "b", 4);
        assert!(history.contains("乙在锅炉房说的话"));
        assert!(!history.contains("甲在齿轮室说的话"));
    }

    #[test]
    fn recent_history_hides_private_asides_from_other_actors() {
        let mut chat = ChatFile::default();
        let mut aside = ChatMessage::assistant("陆无咎", "只让沈照微听见：别开那扇门。");
        aside.set_speaker_id("lu");
        aside.set_visibility(true, &["shen".to_string()]);
        chat.messages.push(aside);
        chat.messages
            .push(ChatMessage::assistant("沈照微", "我把钥匙压回袖里。"));
        chat.messages
            .last_mut()
            .expect("刚加入的消息")
            .set_speaker_id("shen");
        let history = recent_history(&chat, "shen", 4);
        assert!(history.contains("别开那扇门"));
        // 陆无咎看不见自己私下说给沈照微的话。
        let history = recent_history(&chat, "lu", 4);
        assert!(!history.contains("别开那扇门"));
    }
}
