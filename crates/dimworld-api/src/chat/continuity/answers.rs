// 从 continuity.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn answer_in_replies(
    question: &OpenQuestion,
    replies: &[&ChatMessage],
    present: &[String],
) -> Option<String> {
    let text = question.text.trim();
    let wh_person = text.contains("谁") || text.contains("哪位");
    let perception = text.contains("听见")
        || text.contains("听到")
        || text.contains("看见")
        || text.contains("看到")
        || text.contains("知道");
    let yes_no = text.contains("吗")
        || text.contains("是不是")
        || text.contains("有没有")
        || text.contains("对不对")
        || text.contains("能不能")
        || text.contains("要不要")
        || perception;
    let how = text.contains("怎么") || text.contains("如何") || text.contains("打算");
    let why = text.contains("为什么") || text.contains("为何") || text.contains("原因");
    let what_did = text.contains("做了什么") || text.contains("做什么") || text.contains("干什么");
    let terms = question_terms(text);
    for reply in replies {
        let body = reply.mes.trim();
        if body.is_empty() {
            continue;
        }
        let evasive = is_evasive(body);
        let names_person = present.iter().any(|name| mentions_person(body, name));
        let explicit_self = body.contains("是我")
            || body.contains("我先")
            || body.contains("他先")
            || body.contains("她先")
            || body.contains("他先")
            || body.contains("她先");
        let motion = body.contains("先动")
            || body.contains("先走")
            || body.contains("先站")
            || body.contains("先退")
            || body.contains("先迈")
            || body.contains("先开口");
        if wh_person && motion && (names_person || explicit_self) {
            // 即使句子里有“没看清”，只要同时点名了谁先动，仍算答了；
            // 这句会进账本，后面再检查有没有别人改口。
            return Some(clip(body, 90));
        }
        if perception {
            // “听见了吗/看见了吗”这种感知问题，明确说“没听见/没看见”
            // 本身就是有效回答，不能再当成回避。
            let direct = ["听见", "听到", "看见", "看到", "知道"]
                .iter()
                .any(|verb| body.contains(verb));
            let negative = [
                "没听见",
                "没听到",
                "没看见",
                "没看到",
                "不知道",
                "没有听见",
                "没有看到",
            ]
            .iter()
            .any(|marker| body.contains(marker));
            if direct && (negative || body.chars().count() >= 8) {
                return Some(clip(body, 90));
            }
        }
        if why
            && !evasive
            && body.chars().count() >= 8
            && [
                "因为", "所以", "才", "免得", "怕", "总得", "不然", "还能", "得先",
            ]
            .iter()
            .any(|marker| body.contains(marker))
        {
            return Some(clip(body, 90));
        }
        if what_did
            && !evasive
            && (body.contains("他") || body.contains("她") || body.contains("我"))
            && body.chars().count() >= 8
        {
            return Some(clip(body, 90));
        }
        if how && !evasive && body.chars().count() >= 10 && has_action(body) {
            return Some(clip(body, 90));
        }
        if yes_no && !evasive {
            let stem = ["能不能", "会不会", "想不想", "要不要", "有没有"]
                .iter()
                .find_map(|marker| {
                    let pos = text.find(marker)?;
                    let after = &text[pos + marker.len()..];
                    after
                        .chars()
                        .find(|ch| is_han(*ch) && !is_stop_char(*ch))
                        .map(|ch| ch.to_string())
                });
            if let Some(stem) = stem
                && body.contains(&stem)
            {
                return Some(clip(body, 90));
            }
        }
        if yes_no && !evasive && terms.iter().any(|term| soft_term_match(term, body)) {
            return Some(clip(body, 90));
        }
        if !evasive
            && terms.iter().any(|term| soft_term_match(term, body))
            && (body.contains("是")
                || body.contains("不是")
                || body.contains("没有")
                || body.contains("在")
                || body.contains("有"))
        {
            return Some(clip(body, 90));
        }
    }
    None
}

pub(super) fn mentions_person(body: &str, name: &str) -> bool {
    if body.contains(name) {
        return true;
    }
    let Some(first) = name.chars().next() else {
        return false;
    };
    [
        "师姐", "师兄", "师叔", "师伯", "师父", "师妹", "师弟", "前辈", "姑娘", "公子", "执事",
        "掌门", "长老", "道友",
    ]
    .iter()
    .any(|title| body.contains(&format!("{first}{title}")))
}

pub(super) fn has_any_marker(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.contains(marker))
}

pub(super) fn has_action(text: &str) -> bool {
    [
        "我来", "我先", "先把", "先记", "先报", "先验", "先问", "先查", "先停", "先封", "要", "得",
        "让", "报", "记", "验", "封", "带", "守", "挡", "问", "领", "交", "按", "锁", "撤", "走",
        "退", "站", "开口", "应", "回", "备",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

pub(super) fn shares_question_term(question: &str, body: &str) -> bool {
    question_terms(question)
        .iter()
        .any(|term| soft_term_match(term, body))
}

pub(super) fn question_terms(question: &str) -> Vec<String> {
    let clean: String = question
        .chars()
        .filter(|ch| is_han(*ch))
        .collect::<String>();
    let chars: Vec<char> = clean.chars().collect();
    let mut terms = BTreeSet::new();
    for len in 2..=3 {
        for window in chars.windows(len) {
            let term: String = window.iter().collect();
            if term.chars().any(is_stop_char) {
                continue;
            }
            if matches!(
                term.as_str(),
                "刚才"
                    | "现在"
                    | "已经"
                    | "还是"
                    | "就是"
                    | "可是"
                    | "但是"
                    | "因为"
                    | "所以"
                    | "如果"
                    | "然后"
                    | "这样"
                    | "那样"
                    | "这里"
                    | "那里"
                    | "什么"
                    | "怎么"
                    | "多少"
                    | "多久"
                    | "是不是"
                    | "有没有"
                    | "对不对"
                    | "能不能"
                    | "要不要"
                    | "听见"
                    | "看见"
                    | "知道"
                    | "觉得"
                    | "认为"
            ) {
                continue;
            }
            terms.insert(term);
        }
    }
    terms.into_iter().take(10).collect()
}

pub(super) fn is_evasive(text: &str) -> bool {
    [
        "没看清",
        "没看见",
        "没听到",
        "没听见",
        "不知道",
        "不记得",
        "说不清",
        "没注意",
        "没印象",
        "没听清",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

pub(super) fn looks_mechanical(noun: &str) -> bool {
    [
        "轴", "轮", "卡", "杆", "泵", "阀", "管", "绳", "链", "钩", "锁", "钳", "锹", "镐", "锤",
        "锯", "车", "机", "表", "轨", "枕", "架", "板", "梁", "柱", "门", "窗", "锈", "裂", "坏",
        "碎", "断", "漏", "堵",
    ]
    .iter()
    .any(|suffix| noun.ends_with(suffix))
}

/// “X死了”是不是口语程度补语。只用于豁免“死了”这个标记，
/// 真正的“人死了/工人死了”仍要走事实检查。
pub(super) fn is_figurative_death(prefix: &str) -> bool {
    const COMPLEMENTS: &[&str] = &[
        "锈", "卡", "堵", "锁", "裂", "断", "坏", "冻", "烧", "憋", "挤", "压", "累", "笑", "急",
        "吓", "气", "忙", "吵", "烦", "困", "馋", "撑",
    ];
    let tail: String = prefix.chars().rev().take(6).collect();
    COMPLEMENTS.iter().any(|word| tail.contains(word))
}

pub(super) fn looks_action_prefix(noun: &str) -> bool {
    noun.contains('朝')
        || noun.contains('向')
        || noun.contains('往')
        || [
            "挡住", "堵住", "遮住", "拦住", "推开", "拉开", "走进", "走出", "进入", "退回", "来到",
            "靠近", "离开", "回到", "探进", "钻进", "跳进", "滚进", "落进", "看向", "望向",
        ]
        .iter()
        .any(|prefix| noun.starts_with(prefix))
}

pub(super) fn is_han(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fff}')
}

pub(super) fn is_stop_char(ch: char) -> bool {
    matches!(
        ch,
        '你' | '我'
            | '他'
            | '她'
            | '它'
            | '们'
            | '的'
            | '了'
            | '吗'
            | '呢'
            | '吧'
            | '啊'
            | '这'
            | '那'
            | '是'
            | '在'
            | '有'
            | '没'
            | '不'
            | '就'
            | '都'
            | '也'
            | '还'
            | '又'
            | '和'
            | '跟'
            | '对'
            | '把'
            | '被'
            | '让'
            | '给'
            | '从'
            | '到'
            | '去'
            | '来'
            | '往'
            | '进'
            | '退'
            | '回'
            | '里'
            | '内'
            | '外'
            | '说'
            | '问'
            | '看'
            | '听'
            | '见'
            | '知'
            | '道'
            | '想'
            | '要'
            | '会'
            | '能'
            | '可'
            | '以'
            | '个'
            | '哪'
            | '谁'
            | '什'
            | '么'
            | '怎'
            | '为'
            | '多'
            | '少'
            | '几'
            | '久'
    )
}
