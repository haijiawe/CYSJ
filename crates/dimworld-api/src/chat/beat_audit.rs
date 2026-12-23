//! 节拍记录落盘与自检辅助。

use super::*;

pub(super) fn apply_record(
    memory: &mut BeatMemory,
    turn: usize,
    contract: &BeatContract,
    text: &str,
) {
    let issues = audit(contract, text);
    apply_record_issues(memory, turn, contract, issues);
}

pub(super) fn apply_record_issues(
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
pub(super) fn audit(contract: &BeatContract, text: &str) -> Vec<String> {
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

pub(super) fn recent_transcript(chat: &ChatFile, limit: usize) -> String {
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

pub(super) fn field(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, MAX_FIELD_CHARS))
        .unwrap_or_default()
}

pub(super) fn metadata_slot(chat: &mut ChatFile) -> &mut Map<String, Value> {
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

pub(super) fn truncate_chars(text: &str, limit: usize) -> String {
    let chars: Vec<char> = text.trim().chars().collect();
    if chars.len() <= limit {
        return chars.iter().collect();
    }
    let mut out: String = chars[..limit].iter().collect();
    out.push('…');
    out
}
