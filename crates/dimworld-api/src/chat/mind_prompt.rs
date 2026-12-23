//! 心智卡提示词拼接与自我复盘更新。

use super::*;

pub(super) fn self_edit_request(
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

pub(super) fn recent_history(chat: &ChatFile, actor_id: &str, limit: usize) -> String {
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

pub(super) fn apply_self_update(card: &mut MindCard, value: &Value) {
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

pub(super) fn compose(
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
    pub(super) fn is_empty(&self) -> bool {
        self.desire.is_empty()
            && self.fear.is_empty()
            && self.secret.is_empty()
            && self.stance.is_empty()
            && self.mood.is_empty()
            && self.unresolved.is_empty()
            && self.knowledge_gap.is_empty()
    }

    pub(super) fn render(&self) -> String {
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

pub(super) fn first_nonempty<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

pub(super) fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}
