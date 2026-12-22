//! 一拍之内的场景调度：生成前先让导演定一张“戏眼”，生成后把变化与
//! 编辑意见写成短卡，供下一拍使用。
//!
//! 这里刻意不写剧情摘要：摘要会把因果压平，也会把细节变成模型自己的话。
//! 我们只记“谁想要什么、做了什么、改变了什么、留下什么压力”，事实仍由
//! `SceneLedger` 管，原文仍由 320K 上下文保底。

use crate::ApiState;
use dimworld_domain::{CharacterCard, ChatFile};
use dimworld_llm::{ChatDelta, ChatRequest, InMessage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const MAX_HISTORY: usize = 12;
const MAX_FIELD_CHARS: usize = 72;
const MAX_NOTE_CHARS: usize = 1_200;
const PLANNER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

/// 单聊一拍的内在调度。字段都短，只给演员看，不进入正文。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct BeatContract {
    pub driver: String,
    pub want: String,
    pub obstacle: String,
    pub tactic: String,
    pub subtext: String,
    pub knowledge_gap: String,
    pub change: String,
    pub exit_pressure: String,
}

impl BeatContract {
    fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let contract = Self {
            driver: field(object, "driver"),
            want: field(object, "want"),
            obstacle: field(object, "obstacle"),
            tactic: field(object, "tactic"),
            subtext: field(object, "subtext"),
            knowledge_gap: field(object, "knowledge_gap"),
            change: field(object, "change"),
            exit_pressure: field(object, "exit_pressure"),
        };
        contract.is_useable().then_some(contract)
    }

    /// 至少要有“想要什么、用什么手段、改变了什么”，否则这张牌只会污染提示词。
    pub(crate) fn is_useable(&self) -> bool {
        !self.want.is_empty() && !self.tactic.is_empty() && !self.change.is_empty()
    }

    /// 给演员的调度注。不要把字段名或“潜台词”写进正文。
    pub(crate) fn render_actor_note(&self) -> String {
        let mut lines = vec!["【这一拍的调度】只有你能看见。".to_string()];
        let mut push = |label: &str, value: &str| {
            if !value.trim().is_empty() {
                lines.push(format!("- {label}：{}", value.trim()));
            }
        };
        push("谁先动", &self.driver);
        push("你此刻要什么", &self.want);
        push("什么挡着你", &self.obstacle);
        push("你用的手段", &self.tactic);
        push("你不会说出口的", &self.subtext);
        push("你不知道或误以为", &self.knowledge_gap);
        push("这一拍必须改变", &self.change);
        push("留下的新压力", &self.exit_pressure);
        lines.push(
            "这不是台词。不要把“要什么、手段、潜台词”写出来；用动作、物件、停顿、答非所问、改口演出来。不要替玩家做决定，也不要解释给玩家听。"
                .to_string(),
        );
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BeatCard {
    pub turn: usize,
    pub want: String,
    pub change: String,
    pub exit_pressure: String,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BeatMemory {
    pub turn: usize,
    pub latest: BeatContract,
    pub issues: Vec<String>,
    pub history: Vec<BeatCard>,
}

/// 群聊里每个角色一份独立的变化卡历史，按角色 id 存。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GroupBeatMemory {
    pub actors: std::collections::BTreeMap<String, BeatMemory>,
}

impl GroupBeatMemory {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        let value = chat
            .header
            .get("chat_metadata")?
            .get("dimworld_group_beat")?
            .clone();
        serde_json::from_value(value).ok()
    }

    fn render_for_actor(&self, actor_id: &str) -> Option<String> {
        self.actors
            .get(actor_id)
            .and_then(BeatMemory::render_memory_note)
    }
}

impl BeatMemory {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        let value = chat
            .header
            .get("chat_metadata")?
            .get("dimworld_beat")?
            .clone();
        serde_json::from_value(value).ok()
    }

    fn render_memory_note(&self) -> Option<String> {
        if self.history.is_empty() && self.issues.is_empty() {
            return None;
        }
        let mut lines = vec!["【最近几拍的变化卡】".to_string()];
        for card in self.history.iter().rev().take(5).rev() {
            let want = truncate_chars(&card.want, 24);
            let change = truncate_chars(&card.change, 34);
            let exit = truncate_chars(&card.exit_pressure, 24);
            if want.is_empty() && change.is_empty() {
                continue;
            }
            let mut line = format!("第{}拍：{}", card.turn, want);
            if !change.is_empty() {
                line.push_str(" → ");
                line.push_str(&change);
            }
            if !exit.is_empty() {
                line.push_str("；留下：");
                line.push_str(&exit);
            }
            lines.push(format!("- {line}"));
        }
        if !self.issues.is_empty() {
            lines.push(format!(
                "【上一拍编辑意见】{}。这一拍要避开，不要重演同一个问题。",
                self.issues.join("；")
            ));
        }
        Some(lines.join("\n"))
    }
}

/// 生成前跑一次导演小调用；失败、超时或 JSON 不完整都返回 `None`，绝不阻断正文。
pub(crate) async fn plan(
    api: &ApiState,
    card: &CharacterCard,
    chat: &ChatFile,
    user_input: &str,
    stage_note: Option<&str>,
    chat_id: &str,
) -> Option<BeatContract> {
    let memory = BeatMemory::load(chat);
    let recent = recent_transcript(chat, 6);
    let stage = truncate_chars(stage_note.unwrap_or(""), MAX_NOTE_CHARS);
    let memory_note = memory
        .as_ref()
        .and_then(BeatMemory::render_memory_note)
        .unwrap_or_default();
    let personality = truncate_chars(
        [card.description.as_str(), card.personality.as_str()]
            .iter()
            .filter(|part| !part.trim().is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("；")
            .as_str(),
        240,
    );
    let prompt = format!(
        "你是这场戏的导演。只排这一拍，不写任何台词。\n\
         【角色】{}：{}\n\
         【最近几拍】\n{}\n\
         【当前舞台与账本】\n{}\n\
         【上一拍变化卡】\n{}\n\
          【玩家这一句】\n{}\n\
          只输出一个 JSON 对象，不要解释，不要 markdown。字段：\n\
          {{\"driver\":\"谁先动，玩家还是角色\",\"want\":\"角色此刻具体要什么\",\"obstacle\":\"挡着他的具体人事/物\",\"tactic\":\"试探/躲闪/威胁/交换/示弱/拖时间/离开，选一个具体的\",\"subtext\":\"他不会说出口的那句话\",\"knowledge_gap\":\"谁知道什么、谁误以为什么\",\"change\":\"这一拍必须改变的一个事实/关系/位置/代价/承诺\",\"exit_pressure\":\"留下的新压力或新问题\"}}\n\
          每条不超过 24 个汉字；必须具体到在场的人、物、动作；不要写玩家没说出口的心理；不要替玩家做决定；不要写台词；不要写“暗牌、潜台词、导演”这些词。",
        truncate_chars(&card.name, 20),
        personality,
        recent,
        stage,
        memory_note,
        truncate_chars(user_input, 240)
    );
    run_planner(
        api,
        prompt,
        "你是角色扮演的导演，只做场景调度，不给演员写台词。输出严格 JSON。",
        chat_id,
    )
    .await
}

/// 群聊里每个演员各有一张牌。除了自己的卡和账本，还把同场角色的
/// 最新“想要什么”放进去，避免三个人同时抢同一件事。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn plan_group(
    api: &ApiState,
    card: &CharacterCard,
    chat: &ChatFile,
    user_input: &str,
    stage_note: Option<&str>,
    actor_id: &str,
    roster_note: &str,
    chat_id: &str,
) -> Option<BeatContract> {
    let memory =
        GroupBeatMemory::load(chat).and_then(|memory| memory.actors.get(actor_id).cloned());
    let recent = recent_transcript(chat, 6);
    let stage = truncate_chars(stage_note.unwrap_or(""), MAX_NOTE_CHARS);
    let memory_note = memory
        .as_ref()
        .and_then(BeatMemory::render_memory_note)
        .unwrap_or_default();
    let personality = truncate_chars(
        [card.description.as_str(), card.personality.as_str()]
            .iter()
            .filter(|part| !part.trim().is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("；")
            .as_str(),
        240,
    );
    let prompt = format!(
        "你是这场多人戏的导演。只给「{}」排这一拍，不写任何台词。\n\
         【角色】{}：{}\n\
         【同场角色与本拍欲望】\n{}\n\
         【最近几拍】\n{}\n\
         【当前舞台与账本】\n{}\n\
         【这个角色上一拍的变化卡】\n{}\n\
         【玩家这一句】\n{}\n\
         只输出一个 JSON 对象，不要解释，不要 markdown。字段：\n\
         {{\"driver\":\"这一拍谁先动\",\"want\":\"这个角色此刻具体要什么\",\"obstacle\":\"挡着他的具体人事/物\",\"tactic\":\"试探/躲闪/威胁/交换/示弱/拖时间/离开，选一个具体的\",\"subtext\":\"他不会说出口的那句话\",\"knowledge_gap\":\"这个角色知道什么、误以为什么\",\"change\":\"这一拍必须改变的一个事实/关系/位置/代价/承诺\",\"exit_pressure\":\"留下的新压力或新问题\"}}\n\
         每条不超过 24 个汉字；必须具体到在场的人、物、动作；不要写玩家没说出口的心理；不要替玩家做决定；不要写台词；不要写“暗牌、潜台词、导演”这些词。",
        truncate_chars(&card.name, 20),
        truncate_chars(&card.name, 20),
        personality,
        roster_note,
        recent,
        stage,
        memory_note,
        truncate_chars(user_input, 240)
    );
    run_planner(
        api,
        prompt,
        "你是多人角色扮演的导演，只给指定角色做这一拍的调度，不给演员写台词。输出严格 JSON。",
        chat_id,
    )
    .await
}

async fn run_planner(api: &ApiState, prompt: String, system: &str, chat_id: &str) -> Option<BeatContract> {
    // 与暗场导演共用「导演」角色配置：模型设置里单独配了导演工作区时优先用，
    // 没配置时才回落到本场演员模型；之前这里写死 actor_model()，配置形同虚设。
    let profile =
        crate::agent::resolve_agent_role_profile(api, Some("director")).unwrap_or_default();
    let model_name = profile
        .model
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(crate::ensemble::actor_model);
    let reasoning_effort = Some(
        profile
            .reasoning_effort
            .clone()
            .unwrap_or_else(|| "none".to_string()),
    );
    let request = ChatRequest {
        model: model_name.clone(),
        messages: vec![
            InMessage::new("system", system),
            InMessage::new("user", prompt),
        ],
        temperature: 0.45,
        top_p: 0.9,
        max_tokens: Some(420),
        frequency_penalty: 0.0,
        presence_penalty: 0.0,
        top_k: None,
        min_p: 0.0,
        repetition_penalty: 1.0,
        dynatemp_range: 0.0,
        dynatemp_exponent: 1.0,
        logit_bias: Default::default(),
        reasoning_effort,
        stop: vec![],
        tools: vec![],
    };
    let model = std::sync::Arc::clone(&api.engine.model);
    let result = tokio::time::timeout(PLANNER_TIMEOUT, async move {
        let mut stream = model
            .stream_chat(request)
            .await
            .map_err(|err| err.to_string())?;
        let mut out = String::new();
        let mut reasoning = String::new();
        let mut usage = None;
        while let Some(item) = stream.next().await {
            match item {
                Ok(ChatDelta::Content(text)) => out.push_str(&text),
                Ok(ChatDelta::Reasoning(text)) => reasoning.push_str(&text),
                Ok(ChatDelta::Usage(value)) => usage = Some(value),
                Ok(ChatDelta::ToolCall(_)) => {}
                Err(err) => return Err(err.to_string()),
            }
        }
        // 推理模型有时把 JSON 放进 reasoning；正文为空时兜底。
        if out.trim().is_empty() {
            out = reasoning;
        }
        Ok::<(String, Option<dimworld_llm::ChatUsage>), String>((out, usage))
    })
    .await;
    let (text, usage) = match result {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "beat planner failed");
            return None;
        }
        Err(_) => {
            tracing::warn!("beat planner timed out");
            return None;
        }
    };
    // 节拍规划和正文一样花 token，必须入账；之前这里把 Usage 直接扔掉，
    // 日限额和用量统计都漏了这一块。
    if let Some(usage) = usage {
        crate::record_generation_usage_tokens(
            &api.engine,
            "beat_planner",
            "导演节拍",
            chat_id,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.cached_tokens,
        )
        .await;
    }
    let value = super::director::parse_json(&text)?;
    BeatContract::from_value(&value)
}

/// 取上一拍已存的调度，供重生成/续写继续使用同一张牌。
pub(crate) fn latest(chat: &ChatFile) -> Option<BeatContract> {
    BeatMemory::load(chat)
        .map(|memory| memory.latest)
        .filter(BeatContract::is_useable)
}

/// 正文落盘后写变化卡与编辑意见。没有合同就不写，避免凭空造账。
pub(crate) fn record(chat: &mut ChatFile, contract: &BeatContract, text: &str) {
    if !contract.is_useable() {
        return;
    }
    let turn = super::director::current_turn(chat) as usize;
    let mut memory = BeatMemory::load(chat).unwrap_or_default();
    apply_record(&mut memory, turn, contract, text);
    let slot = metadata_slot(chat);
    slot.insert("dimworld_beat".to_string(), json!(memory));
}

/// 群聊：每个角色的牌分开记，同拍重写覆盖而不是追加，
/// 否则一个角色重生成一次就会把历史堆成两遍。
pub(crate) fn record_group(
    chat: &mut ChatFile,
    actor_id: &str,
    contract: &BeatContract,
    text: &str,
) {
    if !contract.is_useable() {
        return;
    }
    let turn = super::director::current_turn(chat) as usize;
    let mut memory = GroupBeatMemory::load(chat).unwrap_or_default();
    let entry = memory.actors.entry(actor_id.to_string()).or_default();
    let issues = audit(contract, text)
        .into_iter()
        .filter(|issue| !issue.starts_with("这一拍太短"))
        .collect();
    apply_record_issues(entry, turn, contract, issues);
    let slot = metadata_slot(chat);
    slot.insert("dimworld_group_beat".to_string(), json!(memory));
}

/// 给群聊演员注入他自己前几拍的牌，不泄漏别人的牌。
pub(crate) fn group_actor_note(chat: &ChatFile, actor_id: &str) -> Option<String> {
    GroupBeatMemory::load(chat).and_then(|memory| memory.render_for_actor(actor_id))
}

/// 群聊导演排这一拍时，看同场每个角色上一拍想要什么。
pub(crate) fn group_latest(chat: &ChatFile, actor_id: &str) -> Option<BeatContract> {
    GroupBeatMemory::load(chat)
        .and_then(|memory| {
            memory
                .actors
                .get(actor_id)
                .map(|entry| entry.latest.clone())
        })
        .filter(BeatContract::is_useable)
}

fn apply_record(memory: &mut BeatMemory, turn: usize, contract: &BeatContract, text: &str) {
    let issues = audit(contract, text);
    apply_record_issues(memory, turn, contract, issues);
}

fn apply_record_issues(
    memory: &mut BeatMemory,
    turn: usize,
    contract: &BeatContract,
    issues: Vec<String>,
) {
    memory.turn = turn;
    memory.latest = contract.clone();
    memory.issues = issues.clone();
    let card = BeatCard {
        turn,
        want: contract.want.clone(),
        change: contract.change.clone(),
        exit_pressure: contract.exit_pressure.clone(),
        issues,
    };
    // Continue / Swipe / 重生成没有新增玩家回合，仍在同一拍里改词。
    // 同一拍只保留最后落地的版本，不能把旧重生成结果也堆进历史。
    if let Some(last) = memory.history.last_mut().filter(|card| card.turn == turn) {
        *last = card;
    } else {
        memory.history.push(card);
        if memory.history.len() > MAX_HISTORY {
            let excess = memory.history.len() - MAX_HISTORY;
            memory.history.drain(0..excess);
        }
    }
}

/// 确定性编辑审查：只抓“把戏演成说明书”的硬信号，不做主观润色。
fn audit(contract: &BeatContract, text: &str) -> Vec<String> {
    let text = text.trim();
    let mut issues = Vec::new();
    let chars = text.chars().count();
    if chars < 50 {
        issues.push("这一拍太短，只有一句话，没有可见动作或变化".to_string());
    }
    if [
        "暗牌",
        "潜台词",
        "我的目标",
        "我的计划",
        "我的手段",
        "这一拍",
        "导演",
        "读者",
        "提示词",
        "设定里",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        issues.push("正文漏出了幕后调度词，角色不该知道这些".to_string());
    }
    if [
        "我感到",
        "我觉得",
        "我有点",
        "我有些",
        "我很难过",
        "我很害怕",
        "我松了口气",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        issues.push("把情绪直接说出来了，改用动作、物件或停顿".to_string());
    }
    if [
        "仿佛",
        "宛如",
        "一丝",
        "不易察觉",
        "空气凝固",
        "五味杂陈",
        "不由自主",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        issues.push("用了 AI 套话，换一个具体的可见细节".to_string());
    }
    if !contract.subtext.trim().is_empty() {
        let subtext = contract.subtext.trim();
        if subtext.chars().count() >= 5 && text.contains(subtext) {
            issues.push("把不会说出口的那句直接说了，潜台词被说破".to_string());
        }
    }
    if !contract.change.trim().is_empty()
        && ![
            "了", "掉", "开", "进", "出", "上", "下", "过", "给", "拿", "递", "推", "拉",
        ]
        .iter()
        .any(|marker| text.contains(marker))
    {
        issues.push("这一拍没有可见变化，补一个动作或交接".to_string());
    }
    issues.truncate(5);
    issues
}

fn recent_transcript(chat: &ChatFile, limit: usize) -> String {
    let visible: Vec<&dimworld_domain::ChatMessage> = chat
        .messages
        .iter()
        .filter(|message| !message.is_system && !message.is_hidden())
        .collect();
    let start = visible.len().saturating_sub(limit);
    let mut lines = Vec::new();
    for message in &visible[start..] {
        let who = if message.is_user {
            "玩家"
        } else {
            message.name.trim()
        };
        let text = truncate_chars(&message.mes, 120);
        if !text.is_empty() {
            lines.push(format!("{who}：{text}"));
        }
    }
    lines.join("\n")
}

fn field(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, MAX_FIELD_CHARS))
        .unwrap_or_default()
}

fn metadata_slot(chat: &mut ChatFile) -> &mut Map<String, Value> {
    if !chat.header.is_object() {
        chat.header = json!({});
    }
    let root = chat.header.as_object_mut().expect("header object");
    let metadata = root
        .entry("chat_metadata".to_string())
        .or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata.as_object_mut().expect("chat_metadata object")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.len() <= limit {
        return chars.iter().collect();
    }
    let mut out: String = chars[..limit].iter().collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_useable_contract_and_rejects_empty_ones() {
        let value = json!({
            "driver": "玩家先动",
            "want": "把图纸留在自己身上",
            "obstacle": "莉泽要进来查",
            "tactic": "拖时间",
            "subtext": "她其实怕图纸被看见",
            "knowledge_gap": "莉泽不知道纸在玩家外套里",
            "change": "图纸从手里转移到玩家外套",
            "exit_pressure": "莉泽已经走到车板边"
        });
        let contract = BeatContract::from_value(&value).expect("应可解析");
        assert!(contract.is_useable());
        let value = json!({"want": "活着"});
        assert!(BeatContract::from_value(&value).is_none());
    }

    #[test]
    fn actor_note_carries_the_contract_but_never_asks_for_a_script() {
        let contract = BeatContract {
            driver: "玩家先动".into(),
            want: "把图纸藏住".into(),
            obstacle: "莉泽要查".into(),
            tactic: "拖时间".into(),
            subtext: "她怕被看见".into(),
            knowledge_gap: "莉泽不知道纸在玩家身上".into(),
            change: "图纸转移到玩家外套".into(),
            exit_pressure: "莉泽走近".into(),
        };
        let note = contract.render_actor_note();
        assert!(note.contains("把图纸藏住"));
        assert!(note.contains("只有你能看见"));
        assert!(note.contains("不要把"));
        assert!(!note.contains("台词示例"));
    }

    #[test]
    fn audit_flags_meta_emotion_and_ai_cliches() {
        let contract = BeatContract {
            want: "藏纸".into(),
            tactic: "拖时间".into(),
            change: "纸转移".into(),
            subtext: "她怕被看见".into(),
            ..Default::default()
        };
        let issues = audit(
            &contract,
            "我感到很害怕。我的潜台词是她怕被看见。仿佛空气凝固了，这一拍导演让我藏纸。",
        );
        assert!(issues.iter().any(|issue| issue.contains("幕后")));
        assert!(issues.iter().any(|issue| issue.contains("情绪")));
        assert!(issues.iter().any(|issue| issue.contains("潜台词")));
        assert!(issues.iter().any(|issue| issue.contains("AI 套话")));
    }

    #[test]
    fn record_keeps_the_latest_card_and_caps_history() {
        let mut chat = ChatFile {
            header: json!({"chat_metadata": {}}),
            messages: vec![
                dimworld_domain::ChatMessage::user("旅人", "我把纸塞进外套。"),
                dimworld_domain::ChatMessage::assistant("阿尔缇", "我把碎石拨开，挡住她的手。"),
            ],
            timing_len_hint: None,
        };
        let contract = BeatContract {
            want: "挡住她的视线".into(),
            tactic: "用身体挡".into(),
            change: "纸进了玩家外套".into(),
            ..Default::default()
        };
        record(&mut chat, &contract, "我把碎石拨开，挡住她的手。");
        let memory = BeatMemory::load(&chat).expect("应写入");
        assert_eq!(memory.latest.want, "挡住她的视线");
        assert_eq!(memory.history.len(), 1);
        for turn in 1..=20 {
            chat.messages.push(dimworld_domain::ChatMessage::user(
                "旅人",
                format!("第 {turn} 次追问。"),
            ));
            chat.messages.push(dimworld_domain::ChatMessage::assistant(
                "阿尔缇",
                "我把碎石拨开，挡住她的手。",
            ));
            record(&mut chat, &contract, "我把碎石拨开，挡住她的手。");
        }
        assert_eq!(BeatMemory::load(&chat).unwrap().history.len(), MAX_HISTORY);
    }

    #[test]
    fn record_replaces_the_card_when_the_same_turn_rewrites() {
        let mut chat = ChatFile {
            header: json!({"chat_metadata": {}}),
            messages: vec![
                dimworld_domain::ChatMessage::user("旅人", "我把纸塞进外套。"),
                dimworld_domain::ChatMessage::assistant("阿尔缇", "我把碎石拨开。"),
            ],
            timing_len_hint: None,
        };
        let first = BeatContract {
            want: "先挡住".into(),
            tactic: "用身体挡".into(),
            change: "纸进了外套".into(),
            ..Default::default()
        };
        let second = BeatContract {
            want: "改成拖住".into(),
            tactic: "改口拖时间".into(),
            change: "她把话咽回去".into(),
            ..Default::default()
        };
        record(&mut chat, &first, "我把碎石拨开，挡住她的手。");
        record(&mut chat, &second, "我改口说没看见，把话题拖住。");
        let memory = BeatMemory::load(&chat).expect("应写入");
        assert_eq!(memory.history.len(), 1, "同一拍不该留两张卡");
        assert_eq!(memory.latest.want, "改成拖住");
        assert_eq!(memory.history[0].want, "改成拖住");
    }

    #[test]
    fn group_records_are_per_actor_and_idempotent_within_a_turn() {
        let mut chat = ChatFile {
            header: json!({"chat_metadata": {}}),
            messages: vec![dimworld_domain::ChatMessage::user(
                "旅人",
                "你们谁去过丹房？",
            )],
            timing_len_hint: None,
        };
        let shen = BeatContract {
            want: "把残丹藏起来".into(),
            tactic: "整理袖口".into(),
            change: "残丹进了她的袖中".into(),
            ..Default::default()
        };
        let lu = BeatContract {
            want: "逼她先开口".into(),
            tactic: "把灯往前递".into(),
            change: "灯照到她袖口".into(),
            ..Default::default()
        };
        record_group(&mut chat, "shen", &shen, "她低头整理袖口。");
        record_group(&mut chat, "lu", &lu, "他把灯往前递了半寸。");
        let memory = GroupBeatMemory::load(&chat).expect("群聊应写入 per-actor 账本");
        assert_eq!(memory.actors.len(), 2);
        assert!(
            memory.actors["shen"]
                .issues
                .iter()
                .all(|issue| !issue.contains("太短")),
            "群聊的短反应不该被按单聊长度标准打回"
        );
        assert_eq!(memory.actors["shen"].latest.want, "把残丹藏起来");
        assert_eq!(memory.actors["lu"].latest.want, "逼她先开口");
        // 同一个角色在同一拍重生成：只覆盖自己的卡，不串到别人。
        let rewritten = BeatContract {
            want: "把残丹踩进灰里".into(),
            tactic: "用鞋底碾".into(),
            change: "残丹变成了灰".into(),
            ..Default::default()
        };
        record_group(&mut chat, "shen", &rewritten, "她鞋底一碾。");
        let memory = GroupBeatMemory::load(&chat).expect("群聊应保留账本");
        assert_eq!(memory.actors["shen"].history.len(), 1);
        assert_eq!(memory.actors["shen"].latest.want, "把残丹踩进灰里");
        assert_eq!(memory.actors["lu"].latest.want, "逼她先开口");
        assert!(
            group_actor_note(&chat, "shen")
                .expect("应渲染自己的卡")
                .contains("把残丹踩进灰里")
        );
    }
}
