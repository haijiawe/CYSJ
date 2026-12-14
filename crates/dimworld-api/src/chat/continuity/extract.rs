// 从 continuity.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn role_from_card(card: &CharacterCard) -> Option<String> {
    let text = card.description.trim();
    if text.is_empty() {
        return None;
    }
    let first = text
        .split(['。', '；', '，', '\n'])
        .next()
        .unwrap_or(text)
        .trim();
    if first.is_empty() {
        None
    } else {
        Some(clip(first, 50))
    }
}

/// 从角色卡里抽“某人随身带的东西”。只收明确带量词或随身位置的短语，
/// 不把“剑气”“剑眉”这类形容词误判成道具。
pub(super) fn extract_props(cards: &[(String, CharacterCard)]) -> Vec<PropFact> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (_, card) in cards {
        let owner = card.name.trim().to_string();
        if owner.is_empty() {
            continue;
        }
        let text = format!(
            "{}\n{}\n{}\n{}",
            card.description, card.personality, card.first_mes, card.scenario
        );
        for prop in props_in_text(&text) {
            if !found.iter().any(|(known, _)| known == &prop) {
                found.push((prop, owner.clone()));
            }
        }
    }
    found
        .into_iter()
        .take(MAX_PROPS)
        .map(|(name, owner)| PropFact {
            name,
            owner,
            note: String::new(),
        })
        .collect()
}

pub(super) fn props_in_text(text: &str) -> Vec<String> {
    const KNOWN: &[&str] = &[
        "风灯",
        "令牌",
        "铁尺",
        "铜铃",
        "剑鞘",
        "药箱",
        "木剑",
        "佩剑",
        "长剑",
        "短剑",
        "玉扣",
        "玉佩",
        "玉牌",
        "符纸",
        "丹炉",
        "药炉",
        "阵盘",
        "罗盘",
        "拂尘",
        "戒尺",
        "灯笼",
        "手炉",
        "酒壶",
        "茶盏",
        "书卷",
        "剑谱",
        "图纸",
        "施工图",
        "怀表",
        "电源",
        "骨片",
        "守则",
        "货箱",
        "钥匙",
        "地图",
        "卷轴",
        "封条",
        "矿灯",
        "报告",
    ];
    let mut props = Vec::new();
    for prop in KNOWN {
        if text.contains(prop) && !props.iter().any(|known| known == prop) {
            props.push((*prop).to_string());
        }
    }
    props
}

pub(super) fn premise_terms(premise: &str, present: &[String]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    // 先抓“私藏魔修 / 藏着令牌 / 提着风灯”这类明确宾语；它们才是主线锚点。
    for marker in [
        "私藏", "藏着", "藏了", "偷了", "发现", "追杀", "护送", "守着", "护着", "押着",
    ] {
        let Some(pos) = premise.find(marker) else {
            continue;
        };
        let after = &premise[pos + marker.len()..];
        let object: String = after.chars().take_while(|ch| is_han(*ch)).take(4).collect();
        if object.chars().count() >= 2
            && !object.chars().any(is_stop_char)
            && !present
                .iter()
                .any(|name| name.contains(&object) || object.contains(name))
        {
            push_unique(&mut terms, object);
        }
    }
    // 其次补地点/器物类锚点。只收 3~4 字词，避免“律堂”“山门”这类
    // 过短的碎片把真正的主线词挤掉。
    const SUFFIXES: &[char] = &[
        '修', '鞘', '牌', '灯', '炉', '纹', '脉', '尺', '铃', '丹', '剑', '刀', '符', '阵', '魔',
        '妖', '鬼', '尸', '毒', '药', '书', '卷', '匣', '珠', '玉', '扣', '环', '佩', '印', '镜',
        '钟', '鼓', '旗', '幡', '图', '纸', '册', '团', '骨', '甲', '枪', '箭', '弓', '盾', '袍',
        '靴', '锁', '钥', '匙', '蛋',
    ];
    for run in premise.split(|ch: char| !is_han(ch)) {
        let chars: Vec<char> = run.chars().collect();
        for len in 3..=4 {
            for window in chars.windows(len) {
                let Some(last) = window.last() else {
                    continue;
                };
                if !SUFFIXES.contains(last) {
                    continue;
                }
                if window.first().copied().is_some_and(|ch| {
                    matches!(
                        ch,
                        '上' | '下'
                            | '进'
                            | '出'
                            | '在'
                            | '到'
                            | '从'
                            | '往'
                            | '朝'
                            | '把'
                            | '被'
                            | '让'
                            | '给'
                            | '对'
                            | '为'
                            | '和'
                            | '跟'
                            | '与'
                            | '一'
                            | '群'
                            | '些'
                            | '这'
                            | '那'
                            | '个'
                            | '有'
                            | '没'
                            | '不'
                            | '着'
                            | '抱'
                            | '护'
                            | '守'
                            | '抓'
                            | '拿'
                            | '提'
                            | '握'
                            | '捏'
                            | '带'
                            | '追'
                            | '杀'
                            | '救'
                            | '扶'
                            | '拽'
                            | '拖'
                            | '推'
                            | '拉'
                            | '背'
                            | '揣'
                            | '顶'
                            | '举'
                            | '捧'
                            | '搂'
                            | '夹'
                            | '踩'
                            | '踢'
                            | '挥'
                            | '指'
                            | '看'
                            | '望'
                            | '听'
                            | '闻'
                            | '咬'
                            | '吃'
                            | '喝'
                            | '睡'
                            | '坐'
                            | '站'
                            | '蹲'
                            | '趴'
                            | '躺'
                            | '跑'
                            | '走'
                            | '跳'
                            | '爬'
                            | '钻'
                            | '翻'
                            | '滚'
                            | '冲'
                            | '退'
                            | '躲'
                            | '塞'
                            | '插'
                            | '挂'
                            | '摘'
                            | '解'
                            | '撬'
                            | '拍'
                            | '敲'
                            | '砸'
                            | '甩'
                            | '抖'
                            | '擦'
                            | '抹'
                            | '裹'
                            | '缠'
                            | '绕'
                            | '系'
                            | '扣'
                    )
                }) {
                    continue;
                }
                let term: String = window.iter().collect();
                if term.chars().any(is_stop_char)
                    || term
                        .chars()
                        .any(|ch| matches!(ch, '魔' | '妖' | '鬼' | '尸' | '修'))
                    || present
                        .iter()
                        .any(|name| name.contains(&term) || term.contains(name))
                {
                    continue;
                }
                push_unique(&mut terms, term);
            }
        }
    }
    // 明确宾语优先；如果长词里已经包含了更短的主线词，只留短词。
    let mut result: Vec<String> = Vec::new();
    for term in terms {
        if result
            .iter()
            .any(|known| known.contains(&term) || term.contains(known))
        {
            continue;
        }
        result.push(term);
    }
    result.truncate(MAX_TERMS);
    result
}
