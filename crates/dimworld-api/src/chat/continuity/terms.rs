// 从 continuity.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn push_unique(items: &mut Vec<String>, value: String) {
    if !value.trim().is_empty() && !items.iter().any(|known| known == &value) {
        items.push(value);
    }
}

pub(super) fn user_message_index(messages: &[ChatMessage], turn: usize) -> Option<usize> {
    let mut count = 0;
    for (index, message) in messages.iter().enumerate() {
        if message.is_user {
            count += 1;
            if count == turn {
                return Some(index);
            }
        }
    }
    None
}

pub(super) fn is_public_message(message: &ChatMessage) -> bool {
    if message.extra.get("dimworld_earshot").is_some() {
        return false;
    }
    !matches!(
        message.extra.get("visibility").and_then(Value::as_str),
        Some(value) if value != "public"
    )
}

pub(super) fn speaker_name(message: &ChatMessage) -> String {
    let name = message.name.trim();
    if name.is_empty() {
        "角色".into()
    } else {
        name.into()
    }
}

pub(super) fn mood_intensity(emotion: &str, text: &str) -> u8 {
    let base = match emotion {
        "laugh" | "angry" | "surprised" => 4,
        "shy" | "sad" => 3,
        _ => 2,
    };
    let exclamations = text.matches('！').count() + text.matches('!').count();
    let strong = [
        "一把", "猛地", "死死", "咬牙", "吼", "喊", "摔", "攥紧", "浑身",
    ]
    .iter()
    .filter(|marker| text.contains(**marker))
    .count();
    (base + (exclamations + strong).min(2) as u8).min(5)
}

pub(super) fn summarize_line(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // 括号里的动作往往比台词更能说明站位变化；先取第一个完整动作。
    if let Some(start) = trimmed.find(['（', '('])
        && let Some(end) = trimmed[start..].find(['）', ')'])
    {
        let open = trimmed[start..].chars().next().unwrap_or('（');
        let inside = &trimmed[start + open.len_utf8()..start + end];
        if inside.chars().count() >= 4 {
            return clip(inside, 60);
        }
    }
    let first = trimmed
        .split(['。', '！', '？', '!', '?', '\n'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    clip(first, 60)
}

pub(super) fn extract_question(text: &str) -> Option<String> {
    let clauses = text
        .split_inclusive(['。', '！', '？', '!', '?', '\n'])
        .map(str::trim)
        .filter(|clause| !clause.is_empty());
    let mut fallback = None;
    for clause in clauses {
        let has_mark = clause.contains('？') || clause.contains('?');
        let has_word = clause.contains("谁")
            || clause.contains("什么")
            || clause.contains("为什么")
            || clause.contains("怎么")
            || clause.contains("哪")
            || clause.contains("多少")
            || clause.contains("多久")
            || clause.contains("是不是")
            || clause.contains("有没有")
            || clause.contains("对不对")
            || clause.contains("能不能")
            || clause.contains("要不要");
        if has_mark || has_word {
            if has_mark {
                return Some(clip(clause.trim_end_matches(['？', '?']), 80) + "？");
            }
            let question = format!("{}？", clause.trim_end_matches(['。', '！', '!']));
            fallback.get_or_insert(clip(&question, 80));
        }
    }
    fallback
}

pub(super) fn stage_cue(text: &str) -> Option<String> {
    for (needle, value) in [
        ("到廊口", "有人已到廊口"),
        ("到门口", "有人已到门口"),
        ("进院", "有人已进院"),
        ("上阶", "有人已上阶"),
        ("进殿", "有人已进殿"),
        ("走进", "有人已经走进场内"),
    ] {
        if text.contains(needle) {
            return Some(value.to_string());
        }
    }
    None
}

/// 角色承认玩家已经把东西拿走：“矿灯被你从我角上摘走了”。
/// 这与“递给你”一样是接住玩家的动作，只是角色没亲手交。
pub(super) fn actor_accepts_user_take(text: &str) -> bool {
    let Some(pos) = text.find("被你") else {
        return false;
    };
    [
        "摘走", "拿走", "抢走", "夺走", "抽走", "收走", "顺走", "摸走",
    ]
    .iter()
    .any(|verb| text[pos..].contains(verb))
}

pub(super) fn actor_takes_prop(text: &str, item: &str) -> bool {
    let mut markers = vec![format!("把{item}"), format!("将{item}")];
    // “她把图纸捞起来”里的“她”不是名字，仍按说话人自己处理。
    markers.push(format!("{item}捞"));
    markers.push(format!("{item}拿"));
    markers.push(format!("{item}卷"));
    if !markers.iter().any(|marker| text.contains(marker)) {
        return false;
    }
    [
        "捞", "拿", "抓", "卷", "收", "揣", "别", "捡", "拾", "抽", "夺", "塞", "放", "按", "捏",
        "提", "抱", "夹", "摘", "拍", "甩", "墩",
    ]
    .iter()
    .any(|verb| text.contains(verb))
}

pub(super) fn handoff_target(text: &str, present: &[String]) -> Option<String> {
    // “拍在碎石上/铺在你面前”是把东西摊到玩家可用的工作面上，
    // 不等于还攥在自己手里；后面玩家接着画、接着拿就不该再报冲突。
    if ["拍在", "铺在", "摊在", "放在"]
        .iter()
        .any(|verb| text.contains(verb))
        && ["碎石上", "石面上", "你面前", "你手边"]
            .iter()
            .any(|spot| text.contains(spot))
    {
        return Some("你".into());
    }
    // “往你手边推/往你怀里塞”没有“递给/塞进”这种固定搭配，但语义上
    // 已经把东西交到玩家跟前；先认这一类朝向玩家的动作。
    if ["往你", "到你", "给你", "朝你"]
        .iter()
        .any(|marker| text.contains(marker))
        && ["推", "递", "塞", "放", "送", "按", "挪", "甩", "拍", "交"]
            .iter()
            .any(|verb| text.contains(verb))
    {
        return Some("你".into());
    }
    let verbs = [
        "递给", "交给", "塞给", "抛给", "扔给", "送到", "塞进", "放进", "拍到", "拍给", "甩给",
        "推到", "推给", "放到", "按到", "按给", "放在", "摆在", "铺在", "摊在", "拍在", "塞回",
        "递回", "放回", "交回",
    ];
    for verb in verbs {
        let Some(pos) = text.find(verb) else {
            continue;
        };
        let after = &text[pos + verb.len()..];
        let rest = after.trim_start();
        // 只认这个动作后面紧跟的一小句。否则“塞进怀里……冲工人喊”
        // 会把后面提到的工人误当成接收者。
        let clause = rest
            .split(['。', '，', '！', '？', '；', ';', '\n', '、'])
            .next()
            .unwrap_or(rest);
        if clause.starts_with('你') {
            return Some("你".into());
        }
        for name in present {
            if clause.starts_with(name) {
                return Some(name.clone());
            }
        }
        // 没有名字的临时第三人（工人/守卫/侍从）也要能记账，否则道具
        // 会一直挂在说话人身上，下一拍用户再拿就被误判。
        for label in [
            "魔族工人",
            "矮个子工人",
            "工人",
            "守卫",
            "士兵",
            "侍从",
            "护卫",
            "随从",
            "旁人",
        ] {
            if clause.contains(label) {
                return Some(label.into());
            }
        }
    }
    None
}

pub(super) fn noun_before(text: &str, marker: &str) -> Option<String> {
    let pos = text.find(marker)?;
    let chars: Vec<char> = text[..pos].chars().collect();
    let mut start = chars.len();
    while start > 0 && chars.len() - start < 3 {
        let ch = chars[start - 1];
        if !is_han(ch) || is_stop_char(ch) {
            break;
        }
        start -= 1;
    }
    let noun: String = chars[start..].iter().collect();
    if noun.chars().count() >= 2 {
        Some(noun)
    } else {
        None
    }
}

pub(super) fn prop_names_match(a: &str, b: &str) -> bool {
    a == b || matches!((a, b), ("施工图", "图纸") | ("图纸", "施工图"))
}

/// 道具的口语别名只用于“确认这一段在说它”，不改账本名。
/// 返回最后一次提及的位置和实际写法的字节长度。
pub(super) fn prop_mention_pos(text: &str, name: &str) -> Option<(usize, usize)> {
    if let Some(pos) = text.rfind(name) {
        return Some((pos, name.len()));
    }
    let aliases: &[&str] = match name {
        "矿灯" => &["灯绳", "提灯", "灯罩"],
        _ => &[],
    };
    for alias in aliases {
        if let Some(pos) = text.rfind(alias) {
            return Some((pos, alias.len()));
        }
    }
    None
}

pub(super) fn term_seen(term: &str, text: &str) -> bool {
    if text.contains(term) {
        return true;
    }
    match term {
        "魔修" => ["魔气", "魔道", "魔息", "私藏", "暗处那个", "后心底下"]
            .iter()
            .any(|alias| text.contains(alias)),
        "戒律堂" => text.contains("戒律"),
        // 施工图和图纸是同一件东西；玩家/角色常只用其中一种叫法。
        "施工图" => text.contains("图纸"),
        // 骑士团这条线在场景里常被说成“骑士”“莉泽”“巡道队”，不能只认全称。
        "骑士团" => ["骑士", "莉泽", "巡道", "教会", "守卫"]
            .iter()
            .any(|alias| text.contains(alias)),
        _ => false,
    }
}

/// “能不能堵住”经常只回答一个“堵”；去掉趋向/结果补语后再匹配，
/// 避免把明确答复当成没回答。
pub(super) fn soft_term_match(term: &str, body: &str) -> bool {
    if body.contains(term) {
        return true;
    }
    [
        "住", "上", "下", "开", "掉", "死", "紧", "走", "进", "出", "回", "起", "过",
    ]
    .iter()
    .filter_map(|suffix| term.strip_suffix(suffix))
    .any(|base| !base.is_empty() && body.contains(base))
}
