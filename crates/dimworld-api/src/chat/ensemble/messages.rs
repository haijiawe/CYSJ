// 从 ensemble.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn fallback_context(baton_name: &str) -> String {
    format!(
        "[本轮主接话] 主接话人{baton_name}没有先开口。现在轮到你判断：有必须说的就接；没有就 pass。"
    )
}

pub(super) fn scene_round_context(
    said: &[SaidLine],
    baton_name: &str,
    baton_spoke: bool,
    listener_id: &str,
) -> String {
    let mut context = String::from(
        "[本轮已说]\n这是同一轮里已经发生的话。你可以回应他们，也可以 pass；不要重复。\n\
         群聊历史里，你的旧发言是 assistant；其他角色的发言是 user，并以 [名字] 开头。\n\
         你只写当前角色自己的动作和台词。那些 [名字] 只是说话人标记，不是正文；不要输出 [名字]，不要写其他角色的动作或台词。\n\
         不要替其他角色拿他们的随身物品；只写你自己的东西。\n\
         如果你没有新的动作或台词，直接 pass；不要为了接话而复述，也不要替别人补台词。\n",
    );
    if !baton_spoke {
        context.push_str(&format!("主接话人{baton_name}没有开口。\n"));
    }
    for line in said {
        // 低声话只有说话人和目标知道。其他演员既看不到正文，
        // 也不能在下一句里“恰好”回应没听见的内容。
        if let Some(earshot) = line.earshot.as_deref()
            && !earshot.iter().any(|id| id == listener_id)
        {
            continue;
        }
        let clipped: String = line.text.chars().take(280).collect();
        let label = match line
            .aside_to
            .as_deref()
            .filter(|target| !target.trim().is_empty())
        {
            Some(target) => format!("{}（低声给{target}）", line.name),
            None => match line
                .reply_to
                .as_deref()
                .filter(|target| !target.trim().is_empty())
            {
                Some(target) => format!("{}（回{target}）", line.name),
                None => line.name.clone(),
            },
        };
        let label = match line.turn_type {
            TurnType::Reaction => format!("{label}（短反应）"),
            TurnType::Nonverbal => format!("{label}（动作）"),
            _ => label,
        };
        context.push_str(&format!("{label}：{clipped}\n"));
    }
    context.push_str("如果你要接，只回最后一条或玩家，不要复述。");
    context
}

pub(super) fn side_thread_context(
    thread: &PrivateThread,
    said: &[SaidLine],
    listener_id: &str,
) -> String {
    let mut context = scene_round_context(said, &thread.other_name, true, listener_id);
    context.push_str(&format!(
        "\n[侧对话线程] 你和{}正在低声交谈，只有你们两人听得见。上一句是{}说的；你可以回一句，也可以结束。\n\
         如果回，必须写 `aside:true`、`to:\"{}\"`；不要公开，不要替别人说话，不要写旁白。\n",
        thread.other_name, thread.other_name, thread.other_name
    ));
    context
}

pub(super) fn split_speaker_tag(value: &str) -> Option<(&str, &str)> {
    let trimmed = value.trim_start();
    let (body, close) = if let Some(body) = trimmed.strip_prefix('[') {
        (body, ']')
    } else {
        let body = trimmed.strip_prefix('【')?;
        (body, '】')
    };
    let (tag, rest) = body.split_once(close)?;
    Some((tag.trim(), rest.trim_start()))
}

pub(super) fn split_speaker_colon<'a>(
    value: &'a str,
    names: &'a [String],
) -> Option<(&'a str, &'a str)> {
    let trimmed = value.trim_start();
    for name in names {
        if name.trim().is_empty() {
            continue;
        }
        for sep in ['：', ':'] {
            if let Some(rest) = trimmed
                .strip_prefix(name.as_str())
                .and_then(|rest| rest.strip_prefix(sep))
            {
                return Some((name.as_str(), rest.trim_start()));
            }
        }
    }
    None
}

/// 玩家明确要求“你们几个各说一句 / 谁赞成谁反对”时，这一拍不是普通旁听。
/// 导演仍负责选具体的人，但不能再按默认的“最多两个人”截断。
pub(super) fn wants_collective_reply(input: &str) -> bool {
    [
        "你们三个",
        "你们几个",
        "你们俩",
        "你们两位",
        "每个人",
        "每一位",
        "各自",
        "各说一句",
        "逐个",
        "一个一个",
        "分别说",
        "谁赞成",
        "谁反对",
        "表态",
    ]
    .iter()
    .any(|needle| input.contains(needle))
}

pub(super) fn addressed_speakers(input: &str, actor_names: &[String]) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    // 命中位置用于把“先叫到的人”排在前面；全名和称谓都记出现位置。
    let mut hits: Vec<(String, usize)> = Vec::new();
    let honorifics = [
        "爷爷", "奶奶", "叔叔", "阿姨", "大哥", "大姐", "先生", "小姐", "大人", "前辈", "老师",
    ];
    // 中文群聊里玩家很少叫全名：何执事、沈师姐、赵师兄都是点名。
    // 只在姓氏唯一时启用，避免“沈师姐”同时命中两个姓沈的人。
    let role_suffixes = [
        "执事", "师姐", "师兄", "师妹", "师弟", "师叔", "师伯", "师父", "师尊", "长老", "掌门",
        "真人", "道长", "公子", "姑娘", "老板", "掌柜", "大夫", "将军", "统领", "队长", "护法",
        "堂主", "舵主", "帮主", "庄主", "城主", "谷主", "岛主",
    ];
    for name in actor_names {
        if hits.iter().any(|(hit, _)| hit == name) {
            continue;
        }
        let name_chars: Vec<char> = name.chars().collect();
        if name_chars.is_empty() || name_chars.len() > chars.len() {
            continue;
        }
        let delimiter = |ch: char| {
            matches!(
                ch,
                '，' | ',' | '。' | '.' | '！' | '!' | '？' | '?' | '；' | ';' | '：' | ':' | '\n'
            )
        };
        let mut hit_pos: Option<usize> = None;
        for start in 0..=chars.len() - name_chars.len() {
            if chars[start..start + name_chars.len()] != name_chars[..] {
                continue;
            }
            let after_start = start + name_chars.len();
            let before_ok = chars[..start]
                .iter()
                .rev()
                .find(|ch| !ch.is_whitespace())
                .map(|ch| {
                    delimiter(*ch)
                        // “问霍恩：”“对艾达说”“跟福斯走”都是点名；
                        // 中文里动词和名字之间通常没有逗号。
                        || matches!(
                            *ch,
                            '问' | '对' | '跟' | '与' | '给' | '叫' | '让' | '请' | '找'
                        )
                })
                .unwrap_or(true);
            // “巴伦爷爷，……”这种称呼也算点名；但“巴伦爷爷说……”不算。
            let honorific_ok = honorifics.iter().any(|honorific| {
                let suffix: Vec<char> = honorific.chars().collect();
                let end = after_start + suffix.len();
                if end > chars.len() || chars[after_start..end] != suffix {
                    return false;
                }
                chars[end..]
                    .iter()
                    .find(|ch| !ch.is_whitespace())
                    .map(|ch| delimiter(*ch))
                    .unwrap_or(true)
            });
            let after_ok = chars[after_start..]
                .iter()
                .find(|ch| !ch.is_whitespace())
                .map(|ch| delimiter(*ch))
                .unwrap_or(true);
            // 只把“艾琳，……”或“……，艾琳。”这种称呼当成点名；
            // “艾琳说得对”这类提及不算。
            if before_ok && (after_ok || honorific_ok) {
                hit_pos = Some(input.find(name).unwrap_or(usize::MAX));
                break;
            }
        }
        if hit_pos.is_none() {
            // “何执事 / 沈师姐”这类姓氏+职衔也要算点名；只在姓氏唯一时命中。
            let surname_count = actor_names
                .iter()
                .filter(|other| other.starts_with(*name_chars.first().unwrap_or(&' ')))
                .count();
            if surname_count == 1 {
                for role in role_suffixes {
                    let title = format!("{}{}", name_chars[0], role);
                    if let Some(pos) = input.find(&title) {
                        hit_pos = Some(pos);
                        break;
                    }
                }
            }
        }
        if let Some(pos) = hit_pos {
            hits.push((name.clone(), pos));
        }
    }
    // 多个称呼按在输入里第一次出现的位置排，确保先叫到的人先接。
    hits.sort_by_key(|(_, pos)| *pos);
    hits.into_iter().map(|(name, _)| name).collect()
}

pub(super) fn text_too_similar(a: &str, b: &str) -> bool {
    fn normalized(text: &str) -> Vec<char> {
        text.chars()
            .filter(|ch| {
                !ch.is_whitespace()
                    && !matches!(
                        ch,
                        '，' | ',' | '。' | '.' | '！' | '!' | '？' | '?' | '；' | ';' | '：' | ':'
                    )
            })
            .collect()
    }
    let left = normalized(a);
    let right = normalized(b);
    if left.len() < 12 || right.len() < 12 {
        return false;
    }
    let grams = |chars: &[char]| {
        chars
            .windows(2)
            .map(|pair| (pair[0], pair[1]))
            .collect::<std::collections::HashSet<_>>()
    };
    let left_grams = grams(&left);
    let right_grams = grams(&right);
    let intersection = left_grams.intersection(&right_grams).count();
    let union = left_grams.union(&right_grams).count();
    union > 0 && intersection as f32 / union as f32 >= 0.72
}

/// 群聊演员偶尔会把历史里的 `[角色名]` 前缀原样吐出来，甚至接着写别人的台词。
/// 这里只保留当前演员的正文：去掉自己的前导标签，遇到其他演员的标签就截断。
pub(super) fn sanitize_actor_text(text: &str, speaker: &str, actor_names: &[String]) -> String {
    let mut current = text.trim();
    loop {
        if let Some((tag, rest)) = split_speaker_tag(current)
            && tag == speaker
        {
            current = rest;
            continue;
        }
        if let Some((tag, rest)) = split_speaker_colon(current, actor_names)
            && tag == speaker
        {
            current = rest;
            continue;
        }
        break;
    }
    if current.trim().is_empty() {
        return String::new();
    }

    let mut out = String::new();
    for line in current.lines() {
        if let Some((tag, rest)) = split_speaker_tag(line) {
            if tag == speaker {
                if !rest.trim().is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(rest.trim_end());
                }
                continue;
            }
            if actor_names.iter().any(|name| name == tag) {
                break;
            }
        }
        if let Some((tag, rest)) = split_speaker_colon(line, actor_names) {
            if tag == speaker {
                if !rest.trim().is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(rest.trim_end());
                }
                continue;
            }
            if actor_names.iter().any(|name| name == tag) {
                break;
            }
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line.trim_end());
    }

    let mut cut = out.len();
    for other in actor_names {
        if other.trim().is_empty() || other == speaker {
            continue;
        }
        for (pattern, keep_bytes) in [
            (format!("[{other}]"), 0),
            (format!("【{other}】"), 0),
            // 保留“我看向沈照微”里的名字，只切掉后面的冒号和别人的台词。
            (format!("{other}："), other.len()),
            (format!("{other}:"), other.len()),
        ] {
            if let Some(pos) = out.find(&pattern) {
                let line_start = out[..pos].rfind('\n').map(|index| index + 1).unwrap_or(0);
                let at_line_start = out[line_start..pos].trim().is_empty();
                let keep = if at_line_start { 0 } else { keep_bytes };
                cut = cut.min(pos + keep);
            }
        }
    }
    out[..cut].trim_end().to_string()
}

pub(super) fn clamp_actor_text(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.trim().to_string();
    }
    let mut cut = max_chars;
    let window: String = chars[..max_chars].iter().collect();
    if let Some(pos) = window.rfind(['。', '！', '？', '\n']) {
        let boundary = window[..=pos].chars().count();
        if boundary >= max_chars / 2 {
            cut = boundary;
        }
    }
    chars[..cut]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
}

pub(super) fn set_message_reply_to(message: &mut ChatMessage, target: Option<&str>) {
    let Some(target) = target.map(str::trim).filter(|target| !target.is_empty()) else {
        return;
    };
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_reply_to".into(),
            serde_json::json!(target.to_string()),
        );
    } else {
        message.extra = serde_json::json!({ "dimworld_reply_to": target });
    }
}

pub(super) fn set_message_turn_type(message: &mut ChatMessage, turn_type: TurnType) {
    if !message.extra.is_object() {
        message.extra = serde_json::json!({});
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_turn_type".into(),
            serde_json::json!(turn_type.as_str()),
        );
    }
}

pub(super) fn set_message_thread(message: &mut ChatMessage, thread_id: Option<&str>) {
    let Some(thread_id) = thread_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return;
    };
    if !message.extra.is_object() {
        message.extra = serde_json::json!({});
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(
            "dimworld_thread".into(),
            serde_json::json!(thread_id.to_string()),
        );
    }
}

pub(super) fn set_message_earshot(
    message: &mut ChatMessage,
    aside_to: Option<&str>,
    earshot: Option<&[String]>,
) {
    let Some(earshot) = earshot.filter(|ids| !ids.is_empty()) else {
        return;
    };
    if let Some(object) = message.extra.as_object_mut() {
        object.insert("dimworld_earshot".into(), serde_json::json!(earshot));
        if let Some(target) = aside_to.map(str::trim).filter(|target| !target.is_empty()) {
            object.insert(
                "dimworld_aside_to".into(),
                serde_json::json!(target.to_string()),
            );
        }
    } else {
        message.extra = serde_json::json!({
            "dimworld_earshot": earshot,
            "dimworld_aside_to": aside_to,
        });
    }
}

pub(super) fn message_heard_by(message: &ChatMessage, listener_id: &str) -> bool {
    let Some(earshot) = message
        .extra
        .get("dimworld_earshot")
        .and_then(Value::as_array)
    else {
        // 没有 earshot 字段的历史消息按公开消息处理。
        return true;
    };
    earshot
        .iter()
        .filter_map(Value::as_str)
        .any(|id| id == listener_id)
}

/// 给某个演员看的历史：公开消息 + 明确包含他的低声话。
/// 不改原 chat，避免影响本轮后续落盘和别的演员。
pub(super) fn chat_for_listener(chat: &ChatFile, listener_id: &str) -> ChatFile {
    let actor_location = scene::actor_location(chat, listener_id);
    let mut heard = chat.clone();
    heard.messages.retain(|message| {
        message_heard_by(message, listener_id)
            && (actor_location.trim().is_empty()
                || scene::message_visible_at(message, listener_id, &actor_location))
    });
    heard
}

/// 旁白的“镜头”只跟玩家当前地点：其他地点的分线消息不能进入旁白上下文，
/// 否则旁白会写出玩家根本看不见的别人动作。
pub(super) fn chat_for_location(chat: &ChatFile, location: &str) -> ChatFile {
    let mut local = chat.clone();
    let location = location.trim();
    if !location.is_empty() {
        local
            .messages
            .retain(|message| scene::message_visible_at(message, "user", location));
    }
    local
}

pub(super) fn set_message_present(message: &mut ChatMessage, present_ids: &[String]) {
    if present_ids.is_empty() {
        return;
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert("present".into(), serde_json::json!(present_ids));
    } else {
        message.extra = serde_json::json!({ "present": present_ids });
    }
}
