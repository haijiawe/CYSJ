//! 场景状态：movement

use super::*;

pub(super) fn apply_update(chat: &mut ChatFile, body: ChatStateUpdate) -> Result<(), ApiError> {
    let update = normalize_update(body)?;
    let now = dimworld_store::current_time_ms();
    chat.set_scene_state(&update.scene);
    crate::relationship::commit_beliefs(chat, &update.beliefs, "manual", now);
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneShift {
    pub from: String,
    pub to: String,
    /// 换场顺带推进的故事时钟；跨午夜时 `crossed_days` 为 1。
    pub clock: Option<dimworld_domain::ClockShift>,
}

/// 玩家这句话如果明确“走进/钻进/穿过/回到”某个地点，就在生成前把
/// 场景地点推进到那里。不能等回复生成完再更新——否则角色会站在旧地点
/// 回应一个已经进新地点的玩家，场景会永远慢一拍。换场只改地点，
/// 不推进任何故事时钟。
pub(crate) fn apply_user_scene_cue(chat: &mut ChatFile, input: &str) -> bool {
    apply_user_scene_cue_shift(chat, input).is_some()
}

pub(crate) fn apply_user_scene_cue_shift(chat: &mut ChatFile, input: &str) -> Option<SceneShift> {
    // “我让霍恩去塔顶，自己留在齿轮室”不是在说玩家移动；玩家留在原地，
    // 只把被派遣的角色挪走。否则主场景会被错误推到塔顶。
    if ["我留在", "我留下", "我守在", "我待", "我自己留", "自己留在"]
        .iter()
        .any(|word| input.contains(word))
    {
        return None;
    }
    let destination = detect_scene_destination(input)?;
    let mut scene = chat.scene_state().unwrap_or_default();
    // 如果已知角色地点里有一个更完整的写法（“大钟楼齿轮室”），优先沿用，
    // 不要让“齿轮室”把同一个地点拆成两个场景。
    let destination = scene
        .actor_locations
        .values()
        .find(|known| same_place(known, &destination))
        .map(|known| known.trim().to_string())
        .unwrap_or(destination);
    let from = scene.location.trim().to_string();
    if same_place(&destination, &from) {
        return None;
    }
    scene.location = destination.clone();
    // 场景只记地点；不再跟故事时钟和天气。
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    Some(SceneShift {
        from,
        to: destination,
        clock: None,
    })
}

/// 解析“让 X 从 A 去 B”里的 B。不能直接对整句调用
/// `detect_scene_destination`，否则会先命中“从齿轮室”把出发地当目的地。
pub(super) fn directed_destination(after: &str) -> Option<String> {
    let text = after.trim_start_matches(|c: char| "，,：:。. ".contains(c));
    if text.is_empty() {
        return None;
    }
    const MOVE_MARKERS: &[char] = &['去', '到', '回', '往'];
    let start = if text.starts_with('从') || text.starts_with('由') {
        text.char_indices()
            .skip(1)
            .find(|(_, ch)| MOVE_MARKERS.contains(ch))
            .map(|(index, _)| index)?
    } else {
        text.char_indices()
            .find(|(_, ch)| MOVE_MARKERS.contains(ch))
            .map(|(index, _)| index)?
    };
    detect_scene_destination(&text[start..])
}

/// 玩家移动时顺带说的“霍恩跟上 / 艾达留下”是硬调度，不能只靠演员
/// 自己在 JSON 里填 `move_to`。在生成前先把被点名跟随的人挪到新地点，
/// 被点名留守的人保持旧地点；演员之后再填 `move_to` 仍然有效。
pub(crate) fn apply_follow_cue(
    chat: &mut ChatFile,
    input: &str,
    actors: &[(String, String)],
) -> bool {
    let Some(scene) = chat.scene_state() else {
        return false;
    };
    let destination = scene
        .actor_locations
        .values()
        .find(|known| same_place(known, &scene.location))
        .map(|known| known.trim().to_string())
        .unwrap_or_else(|| scene.location.trim().to_string());
    if destination.is_empty() {
        return false;
    }
    const FOLLOW: &[&str] = &[
        "跟上", "跟来", "跟着", "一起", "随我", "过来", "也来", "带上", "带我", "带着", "带著",
        "带同", "同行",
    ];
    const STAY: &[&str] = &[
        "留在",
        "留下",
        "守着",
        "别动",
        "待在这",
        "留在这",
        "看住",
        "原地",
    ];
    let mut moved_any = false;
    let mut named = false;
    for (actor_id, actor_name) in actors {
        let name = actor_name.trim();
        if name.is_empty() || !input.contains(name) {
            continue;
        }
        named = true;
        let offset = input.find(name).unwrap_or(0);
        let before = input[..offset]
            .chars()
            .rev()
            .take(8)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>();
        let after = input[offset + name.len()..]
            .trim_start_matches(|c: char| "，,：:。. ".contains(c))
            .split(['；', ';', '。', '，', ','])
            .next()
            .unwrap_or("")
            .chars()
            .take(24)
            .collect::<String>();
        if STAY.iter().any(|word| after.contains(word)) {
            continue;
        }
        // “我把手轮交给柯拉，自己回齿轮室”里，柯拉是交接对象，不是移动的人。
        // 只有明确的跟随词（带着/带上/跟上/一起…）才允许越过交接、吩咐类动词。
        let window = format!("{before}{after}");
        let explicit_follow = FOLLOW.iter().any(|word| window.contains(word));
        let handoff_before = [
            "交给", "递给", "给", "问", "对", "叫", "让", "请", "找", "替", "帮", "通知", "告诉",
        ]
        .iter()
        .any(|word| before.ends_with(word));
        // “让霍恩从齿轮室去塔顶夹层”“派福斯到锅炉房”是明确的派遣移动；
        // 而“让柯拉把手轮松开”只是吩咐，不能把柯拉挪走。
        let directed_target = if ["让", "叫", "请", "派"]
            .iter()
            .any(|word| before.ends_with(word))
        {
            directed_destination(&after)
        } else {
            None
        };
        // “霍恩去塔顶夹层”“柯拉去锅炉房看阀门”即使没有“让/派”，
        // 句首的“去/到/回”也是这个角色自己的移动目的地。不能退回
        // 玩家当前地点，否则角色只会被钉在原地。
        let after_target = directed_destination(&after);
        let directed_move =
            directed_target.is_some() || (after_target.is_some() && !handoff_before);
        let wants_move = explicit_follow
            || directed_move
            || (detect_scene_destination(&after).is_some() && !handoff_before)
            || before.ends_with("带");
        if wants_move {
            let actor_target = if let Some(value) = directed_target.or(after_target) {
                crate::ensemble::sanitize_move_to(&value)
            } else {
                destination.clone()
            };
            moved_any |= move_actor(chat, actor_id, &actor_target);
        }
    }
    // “我们一起走”没有点名时，默认全队跟随；有明确留守指令时不触发。
    if !named && input.contains("一起") && !STAY.iter().any(|word| input.contains(word)) {
        for (actor_id, _) in actors {
            moved_any |= move_actor(chat, actor_id, &destination);
        }
    }
    // 旧数据里 `present` 可能还留着已经分出去的人；即便这一拍没人移动，
    // 也要按 actor_locations 校正一次，避免玩家消息带上全群成员。
    if let Some(mut latest) = chat.scene_state() {
        latest.normalize_present();
        chat.set_scene_state(&latest);
    }
    moved_any
}

/// 玩家离开旧地点时，把还没单独定位的群成员钉在旧地点。
/// 之后谁在回复里声明 `move_to`，谁才真正跟过去；没声明的就留在原地。
pub(crate) fn pin_actors_to_location(chat: &mut ChatFile, actor_ids: &[String], location: &str) {
    let location = location.trim();
    if location.is_empty() || actor_ids.is_empty() {
        return;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    for actor_id in actor_ids {
        if scene
            .actor_locations
            .get(actor_id)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
        {
            continue;
        }
        scene.pin_actor(actor_id, location);
    }
    chat.set_scene_state(&scene);
}

/// 角色在回复里声明自己移动到了新地点。只认短地点名，防止把整句解释
/// 写进场景字段。
pub(crate) fn move_actor(chat: &mut ChatFile, actor_id: &str, location: &str) -> bool {
    let location = location.trim();
    if location.is_empty() || location.chars().count() > 24 {
        return false;
    }
    let mut scene = chat.scene_state().unwrap_or_default();
    if scene
        .actor_locations
        .get(actor_id)
        .map(|value| value.trim() == location)
        .unwrap_or(false)
    {
        return false;
    }
    scene.pin_actor(actor_id, location);
    scene.updated_at_ms = dimworld_store::current_time_ms();
    chat.set_scene_state(&scene);
    true
}

/// 角色现在在哪个地点；旧数据没有分区时回落到全局地点。
pub(crate) fn actor_location(chat: &ChatFile, actor_id: &str) -> String {
    chat.scene_state()
        .map(|scene| scene.actor_location(actor_id).trim().to_string())
        .unwrap_or_default()
}

/// 同一地点里的角色 id。`fallback` 用于旧数据：没有 actor_locations 时
/// 沿用调用方原来的在场名单，不突然把所有人拆散。
pub(crate) fn actors_at_same_location(
    chat: &ChatFile,
    members: &[String],
    actor_id: &str,
    fallback: &[String],
) -> Vec<String> {
    let Some(scene) = chat.scene_state() else {
        return fallback.to_vec();
    };
    if scene.actor_locations.is_empty() {
        return fallback.to_vec();
    }
    let location = scene.actor_location(actor_id).trim();
    let mut ids: Vec<String> = members
        .iter()
        .filter(|id| same_place(scene.actor_location(id), location))
        .cloned()
        .collect();
    if !ids.iter().any(|id| id == actor_id) {
        ids.push(actor_id.to_string());
    }
    ids
}

/// 把演员副本里的全局场景改成他自己的地点；清掉全场景的 recent_events，
/// 防止把别处的“刚发生的事”塞进他的提示词。聊天历史里的地点标签会做
/// 第二层隔离。
pub(crate) fn localize_scene_for_actor(chat: &mut ChatFile, actor_id: &str) {
    let Some(mut scene) = chat.scene_state() else {
        return;
    };
    let location = scene.actor_location(actor_id).trim().to_string();
    if location.is_empty() {
        return;
    }
    if !same_place(&location, &scene.location) {
        scene.location = location;
        scene.recent_events.clear();
        scene.notes.clear();
        scene.present.clear();
    }
    chat.set_scene_state(&scene);
}

/// 消息落盘时记下它发生在哪个地点。旧消息没有这个字段时按公开历史处理。
pub(crate) fn set_message_location(message: &mut ChatMessage, location: &str) {
    set_message_location_with_also(message, location, &[]);
}

/// 移动中的一条消息同时属于新旧两个地点：新地点的人看到“玩家到了”，
/// 旧地点的人看到“玩家走了”。这样旧场景的角色能对离开有反应，但不会
/// 看到之后新场景里发生的事。
pub(crate) fn set_message_location_with_also(
    message: &mut ChatMessage,
    location: &str,
    also: &[String],
) {
    let location = location.trim();
    if location.is_empty() {
        return;
    }
    if !message.extra.is_object() {
        message.extra = json!({});
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_scene_location".into(),
            json!(location.to_string()),
        );
        let also: Vec<&str> = also
            .iter()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty() && *value != location)
            .collect();
        if !also.is_empty() {
            object.insert("dimworld_scene_location_also".into(), json!(also));
        }
    }
}

pub(crate) fn message_location(message: &ChatMessage) -> Option<&str> {
    message
        .extra
        .get("dimworld_scene_location")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// 演员能不能看到这条消息：同地点，或这条消息是自己的，或旧数据没标地点。
pub(crate) fn message_visible_at(message: &ChatMessage, actor_id: &str, location: &str) -> bool {
    if message.speaker_id() == Some(actor_id) {
        return true;
    }
    match message_location(message) {
        Some(message_location) => {
            if same_place(message_location, location) {
                return true;
            }
            message
                .extra
                .get("dimworld_scene_location_also")
                .and_then(Value::as_array)
                .map(|also| {
                    also.iter()
                        .filter_map(Value::as_str)
                        .any(|value| same_place(value, location))
                })
                .unwrap_or(false)
        }
        None => true,
    }
}

/// 摘要用：这条消息是否属于这个地点（不按某个演员的私密可见性算）。
pub(crate) fn message_visible_at_location(message: &ChatMessage, location: &str) -> bool {
    message_visible_at(message, "", location)
}
