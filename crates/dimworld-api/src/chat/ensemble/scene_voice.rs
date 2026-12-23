//! 群聊演员口吻与局部文本记录辅助。

use super::*;

pub(crate) fn actor_voice_note(
    note: &str,
    chat: &ChatFile,
    speaker_id: &str,
    is_baton: bool,
    reaction_only: bool,
) -> String {
    let mut prefix = if last_actor_used_action(chat, speaker_id) {
        "你上一条已经用过括号动作；这一条直接说话，不要再写动作。".to_string()
    } else {
        "这条如果要写动作，最多一句；能直接说就直说。".to_string()
    };
    prefix.push_str(" 你是当前角色本人，不是旁白，也不是导演：只写自己的第一人称动作和台词，禁止写其他角色的动作、台词、心理或用“他/她”叙述别人。");
    if reaction_only {
        prefix.push_str(" 你这一轮是旁边接话的人：最多两句、60 字以内，要接住刚才的话头；可以是一个动作加半句话，不要写成整段回答。");
    } else if !is_baton {
        prefix.push_str(" 你是插话，最多两句。");
    }
    // 群聊主发言者也要守同一套人声规则：短句、少解释、别把潜台词说破。
    // 之前只有单聊有这套规则，群聊容易写成“这不合规矩，我知道不合规矩”
    // 这种自我解释。接话位不塞，避免 60 字预算被规则吃光。
    if !reaction_only {
        prefix.push_str("\n\n");
        prefix.push_str(performance::HUMAN_VOICE_RULES);
    }
    if let Some(repetition) = performance::actor_repetition_note(&chat.messages, speaker_id, 8) {
        prefix.push('\n');
        prefix.push_str(&repetition);
    }
    format!("{prefix}\n\n{note}")
}

pub(crate) fn remember_partial(partial: Option<&Arc<Mutex<String>>>, text: &str) {
    if let Some(partial) = partial
        && let Ok(mut slot) = partial.lock()
    {
        *slot = text.to_string();
    }
}

/// 演员的 `move_to` 只该是地点名，不该带“检查阀门”“找福斯”“守着”这类动作。
/// 模型经常把“我到了锅炉房检查阀门”整句塞进来；不清理会让同一个地点在
/// `actor_locations` 里裂成“锅炉房”和“锅炉房检查阀门”两个场景。
pub(crate) fn sanitize_move_to(raw: &str) -> String {
    let mut text = raw
        .trim()
        .trim_matches(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '“' | '”'
                        | '"'
                        | '\''
                        | '「'
                        | '」'
                        | '，'
                        | ','
                        | '。'
                        | '；'
                        | ';'
                        | '：'
                        | ':'
                )
        })
        .to_string();
    // 先掐掉地点后面的从句/补充说明。
    if let Some(pos) = text
        .char_indices()
        .find(|(_, ch)| {
            matches!(
                ch,
                '，' | ',' | '。' | '；' | ';' | '：' | ':' | '（' | '(' | '—' | '…'
            )
        })
        .map(|(pos, _)| pos)
    {
        text = text[..pos].trim().to_string();
    }
    // 再掐掉地点后的动作。只在动作词不位于开头时截断，
    // 避免把“检修口”这种本身带动词的地点名砍没。
    const ACTIONS: &[&str] = &[
        "检查", "查看", "巡查", "巡视", "搜查", "搜索", "寻找", "调查", "探查", "查", "找", "守着",
        "守", "盯着", "盯", "等着", "等", "看看",
    ];
    let mut cut = text.chars().count();
    for action in ACTIONS {
        if let Some(pos) = text.find(action) {
            let before = text[..pos].chars().count();
            if before >= 2 {
                cut = cut.min(text[..pos].trim_end().chars().count());
            }
        }
    }
    if cut < text.chars().count() {
        text = text.chars().take(cut).collect::<String>();
    }
    text.trim().to_string()
}
