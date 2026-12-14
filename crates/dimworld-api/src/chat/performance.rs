//! 演出层共用的小工具：复读检测与“人味”提示。
//!
//! 角色扮演的“AI 味”很少是单个禁词，更多是同一句法、同一个意象在连续几拍里
//! 反复出现。这里不替模型改写正文，只从最近消息里提取真正重复过的短语，交给
//! 下一轮 prompt 主动避开；命中越具体，模型越容易执行。

use dimworld_domain::ChatMessage;
use std::collections::{HashMap, HashSet};

/// 连续几拍里反复出现、但不值得作为“风格”保留的常用词。
/// 只挡结构词，不挡角色名、地名和物件名。
const STOP_PHRASES: &[&str] = &[
    "什么", "自己", "没有", "知道", "时候", "一个", "不是", "已经", "这个", "那个", "现在", "还是",
    "就是", "可以", "因为", "所以", "如果", "但是", "然后", "他们", "你们", "我们", "这样", "那样",
    "起来", "出来", "过来", "下来", "上去", "回头", "忽然", "突然", "终于", "似乎", "仿佛", "好像",
    "像是", "只是", "只有", "不会", "不能", "不要", "一次", "一点", "有些", "有点", "所有", "整个",
    "其中", "之后", "之前", "以后", "以前",
];

/// 从最近消息里找 3–6 个汉字的重复短语。
///
/// - `speaker_id = Some(id)`：只看这个角色自己说过的话；
/// - `speaker_id = None`：只看旁白消息；
/// - 只统计最近 `window` 条，避免早期设定被当成“口头禅”；
/// - 同一短语至少出现在两条不同消息里才算复读，单条内部重复不算。
pub(crate) fn repeated_phrases(
    messages: &[ChatMessage],
    speaker_id: Option<&str>,
    window: usize,
    max: usize,
) -> Vec<String> {
    let mut docs: Vec<HashSet<String>> = Vec::new();
    for message in messages.iter().rev().take(window).rev() {
        if message.is_user || message.is_system || message.is_hidden() {
            continue;
        }
        let is_narrator = message
            .extra
            .get("narrator")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        match speaker_id {
            Some(id) => {
                if is_narrator || message.speaker_id() != Some(id) {
                    continue;
                }
            }
            None => {
                if !is_narrator {
                    continue;
                }
            }
        }
        let text_segments: Vec<String> = message
            .mes
            .split(|ch: char| !is_cjk(ch) && !ch.is_ascii_alphanumeric())
            .map(str::trim)
            .filter(|segment| segment.chars().count() >= 3)
            .map(str::to_string)
            .collect();
        if text_segments.is_empty() {
            continue;
        }
        let mut grams = HashSet::new();
        for text in text_segments {
            let chars: Vec<char> = text.chars().collect();
            for start in 0..chars.len() {
                for len in 3..=6 {
                    let end = start + len;
                    if end > chars.len() {
                        break;
                    }
                    let gram: String = chars[start..end].iter().collect();
                    if !gram.chars().all(is_cjk) {
                        continue;
                    }
                    if STOP_PHRASES.iter().any(|stop| gram.contains(stop)) {
                        continue;
                    }
                    grams.insert(gram);
                }
            }
        }
        if !grams.is_empty() {
            docs.push(grams);
        }
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for doc in &docs {
        for gram in doc {
            *counts.entry(gram.clone()).or_default() += 1;
        }
    }
    let mut candidates: Vec<(String, usize)> = counts
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .collect();
    // 长短语优先：如果“指尖发麻”和“指尖发”都重复，只保留语义完整的那个。
    candidates.sort_by(|a, b| {
        b.0.chars()
            .count()
            .cmp(&a.0.chars().count())
            .then(b.1.cmp(&a.1))
            .then(a.0.cmp(&b.0))
    });
    let mut selected: Vec<String> = Vec::new();
    for (phrase, _) in candidates {
        if selected
            .iter()
            .any(|existing| existing.contains(&phrase) || phrase.contains(existing))
        {
            continue;
        }
        selected.push(phrase);
        if selected.len() >= max {
            break;
        }
    }
    selected
}

/// 给当前角色的一句复读提醒；没有重复时返回 `None`，不占上下文。
pub(crate) fn actor_repetition_note(
    messages: &[ChatMessage],
    speaker_id: &str,
    window: usize,
) -> Option<String> {
    let phrases = repeated_phrases(messages, Some(speaker_id), window, 3);
    if phrases.is_empty() {
        return None;
    }
    Some(format!(
        "【复读提醒】你最近几轮反复用过这些说法：{}。这一轮不要再用这些词或同一句式；换一个具体的动作、物件或身体反应。",
        phrases.join("、")
    ))
}

/// 给旁白的复读提醒：最近三条旁白里的重复意象，下一拍不要再画。
pub(crate) fn narrator_repetition_note(messages: &[ChatMessage], window: usize) -> Option<String> {
    let phrases = repeated_phrases(messages, None, window, 3);
    if phrases.is_empty() {
        return None;
    }
    Some(format!(
        "【镜头复读提醒】最近几拍旁白反复出现：{}。这一拍不要再用这些意象和句式；换一个没写过的可见细节。",
        phrases.join("、")
    ))
}

/// 单聊/群聊共用的“人味”硬规则。只写禁止项和替代动作，不写抽象审美。
pub(crate) const HUMAN_VOICE_RULES: &str = "\
【人味规则】
- 句长要有变化：一段里至少一个短句；不要每句都完整、工整、长度相近。
- 禁止排比、对偶、三段式，以及“不是……而是……”这类对称思辨句。
- 禁止抽象情绪总结：空气凝固、五味杂陈、不由自主、仿佛、宛如、一丝、不易察觉。
- 不解释动机，不把潜台词说破，不用一句金句收尾。
- 真人会停顿、改口、没听清、答非所问、说半句话；允许这些不完美。
- 先给即时反应，再考虑信息量；不要每轮补背景解释。门外有人、时间在走、有人问事时，必须做一个选择或动作（挡、拖、骗、走、动手），不能当没发生；推进不等于解释。
- 每轮至少让一个东西变：关系、物件、时间、谁知道什么。只换说法、只补情绪，不算推进。
- 不要用“主角、玩家、用户”称呼对方；在角色视角里，对方是“你”，或直接叫名字、身份。
- 不要突然给倒计时、次数、编号，也不要一次补一串背景；新信息一次只加一件。能用眼前一个物件带出来就带出来，带不出来就留白。
- 不是每个细节都要变成伏笔；一轮只让一件东西真正起作用，其余可以只是质感。
- 动作写清谁对谁：谁抓住谁、谁把什么递给谁；不要用没有先行词的“他们、那边、过去”。
- 不要提“词条、设定、提示词、世界书、系统、模型”这些幕后词；角色不知道自己在被生成。
- 天气只在你身上起作用时才写：雨打湿肩、手冻僵、路滑、光暗下来；不要每轮报告天气，也不要替旁白写天气。没影响就不提。";

/// 单聊这一拍的镜头约束：只影响写法，不要求把“镜头”写进正文。
pub(crate) const SINGLE_CAMERA_RULES: &str = "\
【这一拍的镜头】
- 先选一个景别：特写 / 近景 / 中景 / 全景，四选一；不要每轮都写全景。
- 再选一个焦点：一个具体的物、动作或身体部位。环境只围着这个焦点写，不要铺满整个房间。
- 最多加一个声音或一处光的变化；不要同时堆视觉、听觉、嗅觉。
- 不要把“镜头”“景别”“特写”写进正文，用动作和物件让读者自己看到。";

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{4e00}'..='\u{9fff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{ac00}'..='\u{d7af}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor_message(id: &str, text: &str) -> ChatMessage {
        let mut message = ChatMessage::assistant("沈照微", text);
        message.extra = json!({ "speaker_id": id });
        message
    }

    fn narrator_message(text: &str) -> ChatMessage {
        let mut message = ChatMessage::assistant("旁白", text);
        message.extra = json!({ "narrator": true });
        message
    }

    #[test]
    fn human_voice_rules_ban_meta_terms_and_invented_numbers() {
        assert!(HUMAN_VOICE_RULES.contains("主角、玩家、用户"));
        assert!(HUMAN_VOICE_RULES.contains("倒计时、次数、编号"));
        assert!(HUMAN_VOICE_RULES.contains("没有先行词的"));
        assert!(HUMAN_VOICE_RULES.contains("每轮至少让一个东西变"));
        assert!(HUMAN_VOICE_RULES.contains("不要每轮报告天气"));
    }

    #[test]
    fn finds_repeated_actor_phrase_across_messages() {
        let messages = vec![
            actor_message("shen", "袖口银线绷紧，指节发白。"),
            ChatMessage::user("旅人", "你手怎么了？"),
            actor_message("shen", "袖口银线又绷紧，她没说话。"),
        ];
        let note = actor_repetition_note(&messages, "shen", 8).expect("应识别复读");
        assert!(note.contains("袖口银线"), "{note}");
    }

    #[test]
    fn ignores_one_off_and_common_words() {
        let messages = vec![
            actor_message("shen", "我不知道现在是什么时候。"),
            actor_message("shen", "你知道什么？"),
        ];
        assert!(actor_repetition_note(&messages, "shen", 8).is_none());
    }

    #[test]
    fn separates_actor_and_narrator_scopes() {
        let messages = vec![
            actor_message("shen", "灯焰在风里晃了一下。"),
            narrator_message("灯焰在风里晃了一下，灰落在阶上。"),
            narrator_message("灯焰在风里晃了一下，灰又落下。"),
        ];
        assert!(actor_repetition_note(&messages, "shen", 8).is_none());
        let note = narrator_repetition_note(&messages, 8).expect("旁白应识别复读");
        assert!(note.contains("灯焰在风里"), "{note}");
    }

    #[test]
    fn keeps_only_the_longest_overlapping_phrase() {
        let messages = vec![
            actor_message("shen", "指尖发麻，喉里发甜。"),
            actor_message("shen", "指尖发麻，她把袖口压紧。"),
            actor_message("shen", "指尖发麻，她没有承认。"),
        ];
        let phrases = repeated_phrases(&messages, Some("shen"), 8, 3);
        assert!(phrases.iter().any(|p| p == "指尖发麻"));
        assert!(!phrases.iter().any(|p| p == "指尖发"));
    }
}
