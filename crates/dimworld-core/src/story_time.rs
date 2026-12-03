//! 故事内时间轴：给每条消息打一个「第几天」，让「昨天」能落到消息区间。
//!
//! 不引入会话级状态。每条消息在 `extra.story_day` 存一个 `f64`，
//! 当前时间就是最后一条带标记的消息的值——删消息、回滚、分支都不用额外同步，
//! 也不会出现「会话头里的时钟和消息对不上」这种状态。

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use dimworld_domain::ChatMessage;

/// 消息 `extra` 上的时间标记键。
pub const STORY_DAY_KEY: &str = "story_day";

/// 一次文本扫描推出的时间变化。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeAdvance {
    /// 没有时间线索，沿用前一条。
    None,
    /// 相对推进：+1 天、+3 天。
    Relative(f64),
    /// 绝对定位：「第三天」。
    Absolute(f64),
}

/// 读出消息上的时间标记。
pub fn story_day(message: &ChatMessage) -> Option<f64> {
    message.extra.get(STORY_DAY_KEY).and_then(Value::as_f64)
}

/// 写入时间标记。规则打标和用户手改共用这一个入口。
pub fn set_story_day(message: &mut ChatMessage, day: f64) {
    if !message.extra.is_object() {
        message.extra = Value::Object(serde_json::Map::new());
    }
    if let Some(object) = message.extra.as_object_mut() {
        object.insert(STORY_DAY_KEY.to_string(), Value::from(day));
    }
}

/// 清掉时间标记，让它重新参与规则打标。
pub fn clear_story_day(message: &mut ChatMessage) {
    if let Some(object) = message.extra.as_object_mut() {
        object.remove(STORY_DAY_KEY);
    }
}

/// 把成对引号里的内容换成空格。
///
/// 这一步是必需的：「他三天后回来」是台词里的未来，不代表现在过了三天。
/// 不剔掉对话，几乎每段对白都会被当成时间推进。
fn strip_dialogue(text: &str) -> String {
    const PAIRS: [(char, char); 4] = [('"', '"'), ('“', '”'), ('「', '」'), ('『', '』')];
    let mut out = String::with_capacity(text.len());
    let mut closing: Option<char> = None;
    for ch in text.chars() {
        match closing {
            Some(close) => {
                if ch == close {
                    closing = None;
                }
                out.push(' ');
            }
            None => match PAIRS.iter().find(|(open, _)| *open == ch) {
                Some((_, close)) => {
                    closing = Some(*close);
                    out.push(' ');
                }
                None => out.push(ch),
            },
        }
    }
    out
}

/// 中文数字和小整数。支持「一」到「九十九」，以及「两」。
fn parse_number(token: &str) -> Option<f64> {
    const DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    if let Ok(value) = token.parse::<f64>() {
        return Some(value);
    }
    let mut total = 0.0;
    let mut current = 0.0;
    let mut seen = false;
    for ch in token.chars() {
        if ch == '两' {
            current = 2.0;
            seen = true;
        } else if let Some(digit) = DIGITS.iter().position(|c| *c == ch) {
            current = digit as f64;
            seen = true;
        } else if ch == '十' || ch == '百' {
            let unit = if ch == '十' { 10.0 } else { 100.0 };
            let base = if current == 0.0 { 1.0 } else { current };
            total += base * unit;
            current = 0.0;
            seen = true;
        } else {
            return None;
        }
    }
    if seen { Some(total + current) } else { None }
}

/// `3天后` / `三天之后` / `两周后` / `两个月后`
fn relative_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"([0-9]+|[一二三四五六七八九十两]+)\s*(个月|星期|周|天|日)\s*(?:之?后|过去)")
            .expect("相对时间正则")
    })
}

/// `第三天` / `第 3 日`
fn absolute_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"第\s*([0-9]+|[一二三四五六七八九十两]+)\s*(天|日)").expect("绝对时间正则")
    })
}

/// 从一段叙事里推出时间变化。
///
/// 判断顺序是有讲究的：「第二天」必须先被当成 +1 抓走，否则会被
/// `第 N 天` 的绝对匹配读成「第 2 天」，在已经过了三天的剧情里直接倒退。
pub fn advance_from_text(text: &str) -> TimeAdvance {
    let narration = strip_dialogue(text);

    // 「第二天」「次日」是相对推进，不是绝对定位。
    for phrase in ["次日", "翌日", "隔天", "第二天", "第二天一早"] {
        if narration.contains(phrase) {
            return TimeAdvance::Relative(1.0);
        }
    }
    if narration.contains("明日") || narration.contains("明天一早") {
        return TimeAdvance::Relative(1.0);
    }

    if let Some(captures) = relative_pattern().captures(&narration) {
        let amount = captures.get(1).and_then(|m| parse_number(m.as_str()));
        let unit = captures.get(2).map(|m| m.as_str()).unwrap_or("天");
        if let Some(amount) = amount {
            let days = match unit {
                "个月" => amount * 30.0,
                "周" | "星期" => amount * 7.0,
                _ => amount,
            };
            return TimeAdvance::Relative(days);
        }
    }

    // 模糊表达：「数日后」「过了几天」。取 3 天，宁可偏小也不要一次跳太远。
    if narration.contains("数日后")
        || narration.contains("几天后")
        || narration.contains("过了几天")
    {
        return TimeAdvance::Relative(3.0);
    }

    if let Some(captures) = absolute_pattern().captures(&narration)
        && let Some(day) = captures.get(1).and_then(|m| parse_number(m.as_str()))
    {
        return TimeAdvance::Absolute(day);
    }

    // 同一场景里的换场：天气、光线变了，但没过夜。
    for phrase in [
        "当天",
        "同日",
        "同一天",
        "当晚",
        "是夜",
        "夜里",
        "入夜",
        "黄昏",
    ] {
        if narration.contains(phrase) {
            return TimeAdvance::Relative(0.0);
        }
    }

    TimeAdvance::None
}

/// 给还没有标记的消息补 `story_day`，返回补了多少条。
///
/// 幂等：已经有标记的消息原样保留，所以用户手改过的时间不会被覆盖，
/// 重复调用只会处理新增的那几条。
pub fn stamp_story_days(messages: &mut [ChatMessage]) -> usize {
    let mut current: Option<f64> = None;
    let mut changed = 0;
    for message in messages.iter_mut() {
        if let Some(day) = story_day(message) {
            current = Some(day);
            continue;
        }
        if message.active_text().trim().is_empty() {
            continue;
        }
        let next = match (current, advance_from_text(message.active_text())) {
            (Some(base), TimeAdvance::Relative(delta)) => base + delta,
            // 绝对定位只允许往前走，否则「回忆里的第三天」会把时间拉回去。
            (Some(base), TimeAdvance::Absolute(day)) => {
                if day > base {
                    day
                } else {
                    base
                }
            }
            (None, TimeAdvance::Absolute(day)) => day,
            (None, TimeAdvance::Relative(_)) => 0.0,
            (value, TimeAdvance::None) => value.unwrap_or(0.0),
        };
        set_story_day(message, next);
        current = Some(next);
        changed += 1;
    }
    changed
}

/// 时间轴上连续的一段：同一天的消息区间（闭区间，下标按消息数组算）。
#[derive(Debug, Clone, PartialEq)]
pub struct DaySlice {
    pub day: f64,
    pub from: usize,
    pub to: usize,
}

/// 故事内的一段天数区间，闭区间。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayRange {
    pub from: f64,
    pub to: f64,
}

/// 把查询里的相对时间词翻译成天数区间。
///
/// 这是「昨天」能落到消息上的那一半：时间轴负责给消息标天数，
/// 这里负责把人的说法换算成天数。两边合起来才闭环。
pub fn day_range_from_query(query: &str, current: f64) -> Option<DayRange> {
    // 顺序不能换：「大前天」必须先于「前天」，「最近三天」必须先于「三天」。
    const TABLE: [(&str, f64, f64); 11] = [
        ("大前天", -3.0, -3.0),
        ("前天", -2.0, -2.0),
        ("昨天", -1.0, -1.0),
        ("昨日", -1.0, -1.0),
        ("今晚", 0.0, 0.0),
        ("今天", 0.0, 0.0),
        ("今日", 0.0, 0.0),
        ("刚才", 0.0, 0.0),
        ("明天", 1.0, 1.0),
        ("这两天", -1.0, 0.0),
        ("最近三天", -2.0, 0.0),
    ];
    for (phrase, start, end) in TABLE {
        if query.contains(phrase) {
            return Some(DayRange {
                from: current + start,
                to: current + end,
            });
        }
    }
    None
}

/// 用户问「昨天」时，把那段时间的消息原文拼成一段背景。
///
/// 是**追加**而不是替换：问「昨天她说了什么」时，模型仍然需要最近几轮
/// 才能听懂「她」指谁。把最近历史换成昨天，指代就断了。
pub fn transcript_for_query(messages: &[ChatMessage], query: &str) -> Option<String> {
    const LIMIT: usize = 12;
    const CHARS: usize = 200;
    let current = current_day(messages)?;
    let range = day_range_from_query(query, current)?;
    let picked: Vec<&ChatMessage> = messages
        .iter()
        .filter(|message| !message.active_text().trim().is_empty())
        .filter(|message| {
            story_day(message).is_some_and(|day| day >= range.from && day <= range.to)
        })
        .collect();
    if picked.is_empty() {
        return None;
    }
    // 「最近三天」这种宽区间可能命中很多条，只取最近的一部分，别把预算吃光。
    let start = picked.len().saturating_sub(LIMIT);
    let mut out = String::from("【用户提到的这段时间的原始记录】\n");
    for message in &picked[start..] {
        let who = if message.is_user {
            "用户"
        } else {
            message.name.as_str()
        };
        let text: String = message.active_text().chars().take(CHARS).collect();
        let day = story_day(message).unwrap_or(current);
        out.push_str(&format!("- 第{day}天 {who}：{text}\n"));
    }
    out.push_str("以上只是背景，回答当前这句时不要复述它们。");
    Some(out)
}

/// 把消息压成按天分组的区间。
pub fn timeline(messages: &[ChatMessage]) -> Vec<DaySlice> {
    let mut slices: Vec<DaySlice> = Vec::new();
    for (index, message) in messages.iter().enumerate() {
        let Some(day) = story_day(message) else {
            continue;
        };
        match slices.last_mut() {
            Some(last) if (last.day - day).abs() < 1e-9 => last.to = index,
            _ => slices.push(DaySlice {
                day,
                from: index,
                to: index,
            }),
        }
    }
    slices
}

/// 当前故事时间：最后一条带标记的消息。
pub fn current_day(messages: &[ChatMessage]) -> Option<f64> {
    messages.iter().rev().find_map(story_day)
}

/// 按已有消息推出下一条的时间并写到 `message` 上。
///
/// 生成流程里每条新消息都是单独追加的（`append_chat_line`），
/// 所以标记必须随消息一起写进去，不能等事后再整份重写补。
pub fn stamp_next(messages: &[ChatMessage], message: &mut ChatMessage) {
    let base = current_day(messages).unwrap_or(0.0);
    let next = match advance_from_text(message.active_text()) {
        TimeAdvance::Relative(delta) => base + delta,
        TimeAdvance::Absolute(day) if day > base => day,
        _ => base,
    };
    set_story_day(message, next);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> ChatMessage {
        ChatMessage::assistant("旁白", text)
    }

    #[test]
    fn relative_phrases_advance_by_expected_days() {
        assert_eq!(
            advance_from_text("第二天清晨，雪停了。"),
            TimeAdvance::Relative(1.0)
        );
        assert_eq!(
            advance_from_text("次日他们就出发了。"),
            TimeAdvance::Relative(1.0)
        );
        assert_eq!(
            advance_from_text("三天后，旅店门口多了一封信。"),
            TimeAdvance::Relative(3.0)
        );
        assert_eq!(
            advance_from_text("两周之后她回来了。"),
            TimeAdvance::Relative(14.0)
        );
        assert_eq!(
            advance_from_text("当晚，炉火烧到很晚。"),
            TimeAdvance::Relative(0.0)
        );
        assert_eq!(
            advance_from_text("她推开门，没有说别的。"),
            TimeAdvance::None
        );
    }

    #[test]
    fn second_day_is_relative_not_absolute() {
        // 「第二天」必须给 +1，不能被「第 N 天」读成绝对第 2 天，
        // 否则在已经过了三天的剧情里时间会倒退。
        let advance = advance_from_text("第二天，他回来了。");
        assert_eq!(advance, TimeAdvance::Relative(1.0));
        assert_eq!(advance_from_text("第三天傍晚"), TimeAdvance::Absolute(3.0));
    }

    #[test]
    fn dialogue_inside_quotes_does_not_advance_time() {
        // 台词里的「三天后」是人物在说未来，不是过了三天。
        assert_eq!(
            advance_from_text("“他三天后回来。”她说。"),
            TimeAdvance::None
        );
        assert_eq!(
            advance_from_text("「三天后见。」他挥手走了。"),
            TimeAdvance::None
        );
    }

    #[test]
    fn stamp_advances_and_keeps_existing_marks() {
        let mut messages = vec![
            message("Seraphina 擦着杯子，抬头看了一眼门口。"),
            message("第二天清晨，雪停了。"),
            message("“三天后回来。”他说。"),
        ];
        set_story_day(&mut messages[2], 9.0);

        let changed = stamp_story_days(&mut messages);
        assert_eq!(changed, 2, "手改过的第 3 条不该被重算");
        assert_eq!(story_day(&messages[0]), Some(0.0));
        assert_eq!(story_day(&messages[1]), Some(1.0));
        assert_eq!(story_day(&messages[2]), Some(9.0));
        assert_eq!(current_day(&messages), Some(9.0));

        // 幂等：再跑一次什么都不改。
        assert_eq!(stamp_story_days(&mut messages), 0);
    }

    #[test]
    fn absolute_day_never_moves_backwards() {
        let mut messages = vec![message("第四天了。"), message("第三天他来过。")];
        stamp_story_days(&mut messages);
        assert_eq!(story_day(&messages[0]), Some(4.0));
        assert_eq!(story_day(&messages[1]), Some(4.0), "回忆不能把时间拉回去");
    }

    #[test]
    fn timeline_groups_consecutive_messages() {
        let mut messages = vec![
            message("第一段"),
            message("第二段"),
            message("第二天"),
            message("第三段"),
        ];
        stamp_story_days(&mut messages);
        let slices = timeline(&messages);
        assert_eq!(
            slices,
            vec![
                DaySlice {
                    day: 0.0,
                    from: 0,
                    to: 1
                },
                DaySlice {
                    day: 1.0,
                    from: 2,
                    to: 3
                },
            ]
        );
    }

    #[test]
    fn chinese_numbers_parse() {
        assert_eq!(parse_number("三"), Some(3.0));
        assert_eq!(parse_number("十"), Some(10.0));
        assert_eq!(parse_number("十一"), Some(11.0));
        assert_eq!(parse_number("二十"), Some(20.0));
        assert_eq!(parse_number("两"), Some(2.0));
        assert_eq!(parse_number("12"), Some(12.0));
    }

    #[test]
    fn transcript_carries_only_the_asked_day() {
        let mut messages = vec![
            message("开场，她站在柜台后面。"),
            message("第二天他来了，带了封信。"),
            message("他们聊了很久。"),
            message("夜里下雪了。"),
        ];
        stamp_story_days(&mut messages);
        // 时间轴：0, 1, 1, 1
        let today = transcript_for_query(&messages, "今天聊了什么").unwrap();
        assert!(today.contains("带了封信"));
        assert!(today.contains("夜里下雪了"));
        assert!(!today.contains("站在柜台后面"));

        let yesterday = transcript_for_query(&messages, "昨天有人来过吗").unwrap();
        assert!(yesterday.contains("站在柜台后面"));
        assert!(!yesterday.contains("夜里下雪了"));

        // 没有时间指代就不该多塞东西。
        assert!(transcript_for_query(&messages, "她叫什么").is_none());
    }

    #[test]
    fn query_time_words_map_to_day_ranges() {
        assert_eq!(
            day_range_from_query("她昨天说了什么", 5.0),
            Some(DayRange { from: 4.0, to: 4.0 })
        );
        // 「大前天」必须先于「前天」匹配，否则会被读成 -2。
        assert_eq!(
            day_range_from_query("大前天他就走了", 5.0),
            Some(DayRange { from: 2.0, to: 2.0 })
        );
        assert_eq!(
            day_range_from_query("最近三天有谁来过", 5.0),
            Some(DayRange { from: 3.0, to: 5.0 })
        );
        assert_eq!(
            day_range_from_query("今晚住店吗", 5.0),
            Some(DayRange { from: 5.0, to: 5.0 })
        );
        assert_eq!(day_range_from_query("她叫什么名字", 5.0), None);
    }
}
