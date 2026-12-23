//! 场景状态提取的转录、归一化与解析辅助。

use super::*;

pub(crate) fn transcript(
    chat: &ChatFile,
    names: &BTreeMap<String, String>,
    limit: usize,
    location: Option<&str>,
) -> String {
    let start = chat.messages.len().saturating_sub(limit);
    let latest_from = chat.messages.len().saturating_sub(4);
    chat.messages[start..]
        .iter()
        .enumerate()
        // 低声话只属于说话人和目标，不能变成所有人都能读到的场景事件。
        .filter(|(_, message)| message.extra.get("dimworld_earshot").is_none())
        // 分线场景只把玩家当前地点的消息交给状态提取器；否则 B 地点的
        // 暗线会把全局地点/在场名单写回玩家所在的 A 地点。
        .filter(|(_, message)| match location {
            Some(location) if !location.trim().is_empty() => {
                message_visible_at(message, "", location)
            }
            _ => true,
        })
        .filter_map(|(offset, message)| {
            let text = clip(message.active_text().trim(), 500);
            if text.is_empty() {
                return None;
            }
            let speaker = if message.is_system {
                "旁白".to_string()
            } else if message.is_user {
                "用户(user)".to_string()
            } else {
                let name = names
                    .get(&message.name)
                    .cloned()
                    .unwrap_or_else(|| message.name.clone());
                format!("{name}({})", message.name)
            };
            // 让提取器分得清“最近一轮”和更早的背景，避免旧地点的权重压过
            // 刚发生的移动。
            let marker = if start + offset >= latest_from {
                "【最新】"
            } else {
                ""
            };
            Some(format!("{marker}[{speaker}] {text}"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn location_mentioned(location: &str, text: &str) -> bool {
    // 地点名常带“·”分段，例如“旧巷道·塌方段”。只要最新一轮提到其中
    // 一个有辨识度的片段，就认为这次 location 变化有对话依据。
    location
        .split(|c: char| {
            c == '·'
                || c == '/'
                || c == '-'
                || c == '—'
                || c == '，'
                || c == ','
                || c == ' '
                || c == '：'
                || c == ':'
                || c == '（'
                || c == '('
                || c == '）'
                || c == ')'
        })
        .map(str::trim)
        .filter(|part| part.chars().count() >= 2)
        .any(|part| text.contains(part))
}

pub(crate) fn cast_list(names: &BTreeMap<String, String>) -> String {
    let mut cast = names
        .iter()
        .map(|(id, name)| format!("{id}（{name}）"))
        .collect::<Vec<_>>();
    cast.push("user（用户）".into());
    cast.join("、")
}

pub(crate) fn parse_json_object(text: &str) -> Result<serde_json::Value, ApiError> {
    let start = text.find('{');
    let end = text.rfind('}');
    let Some((start, end)) = start.zip(end).filter(|(start, end)| end > start) else {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "模型没有返回 JSON 对象",
        ));
    };
    serde_json::from_str(&text[start..=end])
        .map_err(|_| ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "模型返回的 JSON 无法解析"))
}

pub(crate) fn normalize_scene(mut scene: SceneState) -> SceneState {
    // 时间与天气已从叙事面移除；旧会话里带过来的字段在这里清掉，
    // 避免它们继续被接口返回或被后续逻辑捡起来。
    scene.day = None;
    scene.time_of_day.clear();
    scene.weather.clear();
    scene.location_weather.clear();
    scene.clock_minutes = 0;
    scene.location = clip(scene.location.trim(), 200);
    let mut locations = BTreeMap::new();
    for (actor_id, location) in std::mem::take(&mut scene.actor_locations) {
        let actor_id = clip(actor_id.trim(), 120);
        let location = clip(location.trim(), 200);
        if actor_id.is_empty() || location.is_empty() {
            continue;
        }
        locations.insert(actor_id, location);
        if locations.len() >= 200 {
            break;
        }
    }
    scene.actor_locations = locations;
    scene.notes = clip(scene.notes.trim(), 2000);
    scene.present = dedupe_trimmed(scene.present, 40, 80);
    scene.recent_events = dedupe_trimmed(scene.recent_events, 30, 500);
    scene
}

pub(crate) fn normalize_beliefs(beliefs: Vec<ActorBelief>) -> Result<Vec<ActorBelief>, ApiError> {
    if beliefs.len() > 200 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "角色认知最多 200 条",
        ));
    }
    let mut out = Vec::with_capacity(beliefs.len());
    for mut belief in beliefs {
        belief.actor_id = clip(belief.actor_id.trim(), 120);
        belief.target_id = clip(belief.target_id.trim(), 120);
        if belief.actor_id.is_empty() || belief.target_id.is_empty() {
            continue;
        }
        belief.attitude = clip(belief.attitude.trim(), 500);
        belief.notes = clip(belief.notes.trim(), 1000);
        belief.trust = belief.trust.clamp(-100, 100);
        belief.knows = dedupe_trimmed(belief.knows, 30, 500);
        // 同一个 actor→target 只保留最后一条，避免提示词里出现互相矛盾的两份态度。
        if let Some(existing) = out.iter_mut().find(|item: &&mut ActorBelief| {
            item.actor_id == belief.actor_id && item.target_id == belief.target_id
        }) {
            *existing = belief;
        } else {
            out.push(belief);
        }
    }
    Ok(out)
}

pub(crate) fn dedupe_trimmed(items: Vec<String>, limit: usize, max_chars: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let item = clip(item.trim(), max_chars);
        if item.is_empty() || out.iter().any(|existing| existing == &item) {
            continue;
        }
        out.push(item);
        if out.len() >= limit {
            break;
        }
    }
    out
}

pub(crate) fn clip(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}
