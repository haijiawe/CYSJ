// 从 continuity.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn causal_visible_to(beat: &CausalBeat, actor_id: &str, actor_name: &str) -> bool {
    if actor_id.trim().is_empty() && actor_name.trim().is_empty() {
        return true;
    }
    match beat.source.as_str() {
        "actor" => {
            beat.from == actor_name
                || beat.to == actor_name
                || beat.from == actor_id
                || beat.to == actor_id
        }
        "player" => {
            beat.actors.is_empty()
                || beat
                    .actors
                    .iter()
                    .any(|actor| actor == actor_name || actor == actor_id)
        }
        _ => true,
    }
}

pub(super) fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

pub(super) fn trim_vec<T>(items: &mut Vec<T>, max: usize) {
    if items.len() > max {
        let drain = items.len() - max;
        items.drain(0..drain);
    }
}

/// 开场/首段里高置信度的“埋线”：数量 + 威胁/未来动作。只抓这种组合，
/// 不把“一盏矿灯”“三块废铁”这种环境数量误当成剧情承诺。
pub(super) fn extract_scene_threads(text: &str, turn: usize) -> Vec<SceneThread> {
    const MARKERS: &[&str] = &[
        "要杀",
        "追杀",
        "杀了你",
        "要你命",
        "来找",
        "会来",
        "等我",
        "三天",
        "今晚",
        "明天",
        "之后",
        "回头",
        "别走",
        "有人要",
        "不来了",
    ];
    let mut threads = Vec::new();
    for marker in MARKERS {
        let Some(pos) = text.find(marker) else {
            continue;
        };
        // 只认“这句话之后”的数量词。开场里常有“的一声”“一盏灯”，
        // 它们不是剧情线；零的“要杀你。三个”才是。
        let after = &text[pos..];
        let Some(count) = count_phrase(after) else {
            continue;
        };
        let Some(rel) = after.find(&count) else {
            continue;
        };
        let snippet = text_around(text, pos + rel, 24, 30);
        let terms = thread_terms(&snippet, &count);
        if terms.is_empty()
            || threads.iter().any(|known: &SceneThread| {
                known
                    .terms
                    .iter()
                    .any(|term| terms.iter().any(|other| other == term))
            })
        {
            continue;
        }
        threads.push(SceneThread {
            text: clip(&snippet, 120),
            terms,
            opened_turn: turn,
            last_seen: turn,
            status: "open".into(),
            note: String::new(),
        });
        if threads.len() >= MAX_THREADS {
            break;
        }
    }
    threads
}

pub(super) fn text_around(text: &str, pos: usize, before: usize, after: usize) -> String {
    let start = text[..pos]
        .char_indices()
        .rev()
        .nth(before.saturating_sub(1))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let end = text[pos..]
        .char_indices()
        .nth(after)
        .map(|(index, _)| pos + index)
        .unwrap_or(text.len());
    text[start..end].trim().to_string()
}

pub(super) fn count_phrase(text: &str) -> Option<String> {
    const QUANTIFIERS: &[char] = &[
        '个', '名', '位', '人', '天', '日', '年', '次', '把', '条', '只', '件', '双', '步', '层',
        '支', '张', '块', '袋', '瓶', '颗', '枚', '盏', '声', '眼',
    ];
    let chars: Vec<char> = text.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if !is_numeral(*ch) {
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end <= index + 2 && is_numeral(chars[end]) {
            end += 1;
        }
        if end < chars.len() && QUANTIFIERS.contains(&chars[end]) {
            return Some(chars[index..=end].iter().collect());
        }
    }
    None
}

pub(super) fn is_numeral(ch: char) -> bool {
    matches!(
        ch,
        '0'..='9'
            | '一'
            | '二'
            | '三'
            | '四'
            | '五'
            | '六'
            | '七'
            | '八'
            | '九'
            | '十'
            | '百'
            | '千'
            | '万'
            | '两'
            | '半'
    )
}

pub(super) fn thread_terms(text: &str, count: &str) -> Vec<String> {
    let mut terms = vec![count.to_string()];
    let mut push = |term: &str| {
        let term = term.trim();
        if !term.is_empty() && !terms.iter().any(|known| known == term) {
            terms.push(term.to_string());
        }
    };
    // 数量后面的名词，例如“三个杀手”“三天后的追兵”。
    if let Some(pos) = text.find(count) {
        let after = &text[pos + count.len()..];
        let noun: String = after
            .chars()
            .skip_while(|ch| !is_han(*ch))
            .take_while(|ch| is_han(*ch))
            .take(2)
            .collect();
        if noun.chars().count() >= 2 {
            push(&noun);
        }
    }
    push("他们");
    // “三个”后面可能被写成“三串脚印/脚步声少一个”，数量词本身
    // 也要能把它重新拉回舞台，不能只认原句。
    if let Some(first) = count.chars().next()
        && is_numeral(first)
        && count.chars().count() > 1
    {
        push(&first.to_string());
    }
    push("少一");
    if text.contains("杀") {
        push("杀");
        push("杀手");
        push("脚步");
    }
    if text.contains("来") {
        push("来");
    }
    if text.contains("找") {
        push("找");
    }
    terms.truncate(6);
    terms
}

pub(super) fn thread_is_resolved(text: &str, thread: &SceneThread) -> bool {
    let mentioned = thread
        .terms
        .iter()
        .any(|term| !term.is_empty() && text.contains(term));
    if !mentioned {
        return false;
    }
    [
        "来了",
        "到了",
        "近了",
        "快到了",
        "解决",
        "处理",
        "走了",
        "死了",
        "没来",
        "不来了",
        "撤了",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

pub(super) fn allows_item_transfer(clause: &str) -> bool {
    [
        "从",
        "接过",
        "拿过",
        "借",
        "递给我",
        "给我",
        "还给我",
        "放回",
        "收进",
        "塞给我",
    ]
    .iter()
    .any(|marker| clause.contains(marker))
}

/// 这些词只属于“镜头外”的说法，不能当成剧情锚点去催角色。
pub(super) fn is_meta_term(term: &str) -> bool {
    term.contains("主角") || term.contains("玩家") || term.contains("用户")
}

/// 开场里这件东西是不是明确交到玩家手里/让玩家拿起来。
pub(super) fn opening_gives_to_player(text: &str, item: &str) -> bool {
    let Some(pos) = text.find(item) else {
        return false;
    };
    let window = text_around(text, pos, 8, 24);
    [
        "给你",
        "到你",
        "塞进你",
        "放进你",
        "拍到你",
        "捡起来",
        "拿起来",
    ]
    .iter()
    .any(|marker| window.contains(marker))
}
