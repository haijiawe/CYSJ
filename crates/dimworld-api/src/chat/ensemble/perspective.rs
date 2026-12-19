// 从 ensemble.rs 拆出的视角、轮次类型与焦点选择：函数体原样搬移。

use super::*;

/// 场景镜头层。角色始终是自己的第一人称；这里控制旁白能知道多少、
/// 以及画面是贴着玩家还是可以切到别处。默认第一人称在场。
///
/// 实时演出只允许有限视角：第一人称在场、第三人称有限。第三人称全知
/// 会让镜头知道角色私有记忆和镜头外的事，只保留给回放/小说化，不进入
/// 正在发生的场景。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScenePerspective {
    #[default]
    FirstPerson,
    ThirdLimited,
    ThirdOmniscient,
}

impl ScenePerspective {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::FirstPerson => "first_person",
            Self::ThirdLimited => "third_limited",
            Self::ThirdOmniscient => "third_omniscient",
        }
    }

    pub(crate) fn from_key(value: &str) -> Option<Self> {
        match value.trim() {
            "first_person" => Some(Self::FirstPerson),
            "third_limited" => Some(Self::ThirdLimited),
            "third_omniscient" => Some(Self::ThirdOmniscient),
            _ => None,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::FirstPerson => "第一人称在场",
            Self::ThirdLimited => "第三人称有限",
            Self::ThirdOmniscient => "第三人称全知",
        }
    }

    /// 全知镜头只用于回放/小说化，不参与正在发生的实时场景。
    pub(crate) fn is_replay_only(self) -> bool {
        matches!(self, Self::ThirdOmniscient)
    }
}

/// 实时场景的视角闸门：显式请求全知会被拒绝；旧会话 header 里的全知
/// 自动降为第三人称有限，避免打开旧场就报错。
pub(crate) fn resolve_live_perspective(
    requested: Option<ScenePerspective>,
    stored: ScenePerspective,
) -> Result<ScenePerspective, &'static str> {
    let perspective = requested.unwrap_or(stored);
    if perspective.is_replay_only() {
        if requested.is_some() {
            return Err(
                "实时场景不支持第三人称全知；请切到第一人称或第三人称有限。全知只用于回放/小说化。",
            );
        }
        return Ok(ScenePerspective::ThirdLimited);
    }
    Ok(perspective)
}

/// 一次演员输出的正式形态。`pass` 不进消息文件；另外三种都会落盘并带在消息里。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TurnType {
    #[default]
    Full,
    /// “嗯”“好”“哈哈”这类短反应；一轮最多两句，避免全员附和。
    Reaction,
    /// 只有动作/神态，没有台词。
    Nonverbal,
    Pass,
}

impl TurnType {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Reaction => "reaction",
            Self::Nonverbal => "nonverbal",
            Self::Pass => "pass",
        }
    }

    pub(crate) fn from_key(value: &str) -> Option<Self> {
        match value.trim() {
            "full" => Some(Self::Full),
            "reaction" => Some(Self::Reaction),
            "nonverbal" => Some(Self::Nonverbal),
            "pass" => Some(Self::Pass),
            _ => None,
        }
    }

    /// 模型没写 `turn_type` 时按正文推断；显式字段仍优先，但不允许
    /// 用 `reaction` 藏一整段话，或用 `nonverbal` 藏引号台词。
    pub(crate) fn resolve(explicit: Option<&str>, text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::Pass;
        }
        let inferred = infer_turn_type(text);
        match explicit.and_then(Self::from_key) {
            Some(Self::Pass) => Self::Full,
            Some(Self::Reaction) if inferred == Self::Full => Self::Full,
            Some(Self::Nonverbal) if inferred == Self::Full => Self::Full,
            Some(value) => value,
            None => inferred,
        }
    }
}

pub(crate) fn infer_turn_type(text: &str) -> TurnType {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TurnType::Pass;
    }
    if is_nonverbal_text(trimmed) {
        return TurnType::Nonverbal;
    }
    let visible: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    if visible.chars().count() <= 4
        && !visible.contains(['？', '?'])
        && !visible.contains("说")
        && !visible.contains("问")
    {
        return TurnType::Reaction;
    }
    TurnType::Full
}

/// 非被点名者只能做“旁边的人”会做的事：极短插话、一个动作，或对旁人低声一句。
/// 这个上限是硬闸，防止模型用 `full` 或 `reaction` 偷偷写一整段回答。
pub(crate) fn reaction_only_allows(
    turn_type: TurnType,
    text: &str,
    has_aside: bool,
    required: bool,
) -> bool {
    let len = text.trim().chars().count();
    let action_led = text.trim_start().starts_with('（') || text.trim_start().starts_with('(');
    if required {
        // 被导演点名的旁听者要给一个“看得见”的反应。真人不会只回
        // 两个字，但也不会借机回答整段；60 字能容纳一个动作加半句话。
        return match turn_type {
            TurnType::Pass => false,
            TurnType::Nonverbal => len <= 60,
            TurnType::Reaction => len <= 60,
            TurnType::Full => {
                (if action_led { len <= 60 } else { len <= 44 }) || (has_aside && len <= 72)
            }
        };
    }
    match turn_type {
        TurnType::Pass => false,
        TurnType::Nonverbal => len <= 60,
        TurnType::Reaction => len <= 44,
        // 带括号动作的旁听反应可以到 60 字；纯说话仍然卡 40 字，
        // 防止模型借“反应”写一段没有动作的完整回答。
        TurnType::Full => {
            (if action_led { len <= 60 } else { len <= 40 }) || (has_aside && len <= 72)
        }
    }
}

/// 整条正文只由括号动作组成，才算非语言；括号里夹台词仍按完整发言。
pub(crate) fn is_nonverbal_text(text: &str) -> bool {
    let mut depth = 0usize;
    let mut outside = String::new();
    for ch in text.chars() {
        match ch {
            '（' | '(' => depth += 1,
            '）' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => outside.push(ch),
            _ => {}
        }
    }
    outside.trim().is_empty()
        && !text.contains(['“', '”', '"', '「', '」'])
        && text.chars().any(|ch| matches!(ch, '（' | '('))
}

pub(crate) const PERSPECTIVE_KEY: &str = "dimworld_perspective";

/// 视角跟着聊天文件走；旧会话没有这个字段时按第一人称处理。
pub(crate) fn perspective_from_header(chat: &ChatFile) -> ScenePerspective {
    chat.header
        .pointer("/chat_metadata/dimworld_perspective")
        .and_then(Value::as_str)
        .and_then(ScenePerspective::from_key)
        .unwrap_or_default()
}

pub(crate) fn set_perspective_in_header(chat: &mut ChatFile, perspective: ScenePerspective) {
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
        .insert(PERSPECTIVE_KEY.into(), json!(perspective.as_str()));
}

pub(crate) fn focus_from_header(chat: &ChatFile) -> Vec<String> {
    chat.header
        .pointer("/chat_metadata/dimworld_focus")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// 焦点簇跟着会话走。十余人场景下一轮仍从同一小簇里接话，
/// 不会每轮都随机换一批人，除非玩家点名了别人。
pub(crate) fn set_focus_in_header(chat: &mut ChatFile, focus: &[String]) -> bool {
    if focus.is_empty() || focus_from_header(chat) == focus {
        return false;
    }
    if !chat.header.is_object() {
        chat.header = json!({ "chat_metadata": {} });
    }
    let header = chat.header.as_object_mut().expect("header 已确保为对象");
    let metadata = header.entry("chat_metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata
        .as_object_mut()
        .expect("chat_metadata 已确保为对象")
        .insert(FOCUS_KEY.into(), json!(focus));
    true
}

pub(crate) fn scene_focus_limit(cast_len: usize) -> usize {
    if cast_len >= LARGE_CAST_THRESHOLD {
        LARGE_CAST_FOCUS
    } else if cast_len >= MEDIUM_CAST_THRESHOLD {
        MEDIUM_CAST_FOCUS
    } else {
        cast_len
    }
}

/// 焦点簇 = 被点名的人 + 主接话人 + 上一句公开说话人 + 已保存焦点 + 权重高的人。
/// 背景簇不会进入模型调用，只记 pass；这样十余人不会变成十几个并发 Agent。
#[allow(clippy::too_many_arguments)]
pub(crate) fn select_scene_focus(
    cast_cards: &[(String, CharacterCard)],
    addressed_names: &[String],
    baton_id: &str,
    last_speaker: Option<&str>,
    saved_focus: &[String],
    group: &Group,
    user_input: &str,
    silence: &HashMap<String, i32>,
    context: Option<&DirectorContext>,
    limit: usize,
) -> Vec<String> {
    let mut focus: Vec<String> = Vec::new();
    let push = |id: &str, focus: &mut Vec<String>| {
        if focus.len() < limit
            && cast_cards.iter().any(|(cast_id, _)| cast_id == id)
            && !focus.iter().any(|known| known == id)
        {
            focus.push(id.to_string());
        }
    };
    for name in addressed_names {
        if let Some((id, _)) = cast_cards.iter().find(|(_, card)| &card.name == name) {
            push(id, &mut focus);
        }
    }
    push(baton_id, &mut focus);
    if let Some(last) = last_speaker {
        push(last, &mut focus);
    }
    // 没有新点名时保持原来的焦点簇，人物关系不会每轮重置。
    if addressed_names.is_empty() {
        for id in saved_focus {
            push(id, &mut focus);
        }
    }
    let mut rest: Vec<&(String, CharacterCard)> = cast_cards
        .iter()
        .filter(|(id, _)| !focus.iter().any(|known| known == id))
        .collect();
    rest.sort_by_key(|(id, card)| {
        std::cmp::Reverse(
            actor_priority_breakdown(
                group,
                user_input,
                id,
                &card.name,
                0,
                last_speaker,
                silence.get(id).copied().unwrap_or(99),
                context,
            )
            .total,
        )
    });
    for (id, _) in rest {
        if focus.len() >= limit {
            break;
        }
        focus.push(id.clone());
    }
    focus
}
