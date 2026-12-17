//! 小说规范化：value

use super::*;

pub(crate) fn final_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
) -> Vec<InMessage> {
    let system = "你是小说改编主编。把分段阅读笔记合并成一套可直接在角色扮演舞台开演的故事圣经。\
                  只以本次提供的分段阅读笔记和原文开头为依据，不凭对原著的记忆补写后文；\
                  忠实保留原著的人物关系、关键事件和结局方向；可以压缩、合并重复信息，但不能改主线、不能新增本次输入没有的具体事实或重要设定。\
                  所有中文统一为简体，异体字用现代常用写法；人名、地名、物品名前后一致。\
                  只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文是否被截取：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n\
         {{\"title\":\"书名\",\"logline\":\"一句话故事\",\"genre\":[\"类型\"],\"tone\":\"叙事语气\",\
         \"world\":{{\"book_name\":\"世界书名\",\"entries\":[{{\"comment\":\"条目标题\",\"kind\":\"era|place|faction|society|rule|item|history|conflict|hook|term\",\"keys\":[\"触发词\"],\"secondary_keys\":[\"可选限定词\"],\"content\":\"自包含正文，100–220字\",\"constant\":false,\"priority\":60,\"evidence\":\"原文依据\"}}]}},\
         \"outline\":[{{\"act\":\"第一幕\",\"title\":\"幕名\",\"summary\":\"这一幕发生什么\",\"beats\":[\"可演节拍\"]}}],\
         \"characters\":[{{\"name\":\"\",\"tagline\":\"一句话身份\",\"role\":\"protagonist|antagonist|support|npc\",\"description\":\"身份、外形、来历、当前处境\",\"personality\":\"性格与说话方式\",\"voice\":\"语感/口头禅\",\"relationships\":\"与关键人物的关系\",\"knows\":[\"知道的事实\"],\"unknown\":[\"不知道或误解的事实\"],\"scenario\":\"在改编世界里的入场场景\",\"first_mes\":\"符合原著语气的开场白\",\"mes_example\":\"{{{{user}}}}: …\\n{{{{char}}}}: …\",\"tags\":[\"\"],\"faction\":\"\",\"playable\":false}}],\
         \"scenes\":[{{\"name\":\"场景名\",\"mode\":\"single|group\",\"cast\":[\"角色名\"],\"place\":\"地点\",\"time\":\"时间/天气\",\"scene\":\"时间、地点、气氛\",\"goal\":\"玩家在这里要做什么\",\"entry\":\"入场条件\",\"exit\":\"退场条件\",\"opening\":\"可直接开演的第一段\",\"speaker\":\"第一个说话的角色名\",\"starter\":false}}]}}\n\
         硬性要求：\n\
         1. 世界书 8–16 条，信息不足时不少于 5 条；一条只讲一个概念，至少覆盖时代/地点、规则、势力或社会、冲突或钩子。content 100–220 字，必须自包含；keys 用具体名词；constant 最多 3 条。\n\
         2. 大纲 3–6 幕，summary 80 字内，每幕 2–5 个节拍，每个节拍 20 字内，必须保留原著主线和结局方向。\n\
         3. 角色按本章实际出场，不设固定上限；优先主角、反派、关键盟友。每人必须有 description/personality/scenario/first_mes；补 role/voice/relationships/knows/unknown/playable。description 80 字内，personality 40 字内（只写行为倾向，不复述 description），scenario 30 字内，first_mes 60 字内，mes_example 60 字内。first_mes 是改编后的开场，不要照抄大段原文。characters 只收能独立说话的具体人物，不要把“众猴”“百官”“士兵”这类群体写成一个角色。\n\
         4. 场景按本章实际场面拆，不设固定上限；至少一个 starter=true。每个 cast 只能填角色表里的名字；group 场景至少 2 人，single 场景 1 人；opening 80–150 字，结尾留一个玩家能接的钩子。\n\
         5. 不写小说章节，不写创作方法，不输出图片提示词。所有字段短而具体，别写小作文。\n\
         6. 角色和场景只能使用原文或分段笔记中已经出现的事实。opening 可以补气氛和衔接动作，但不得新增原文没有的具体物件、束缚、伤势、人数、天气结果、胜负方式；不得把后文才出现的外貌、能力、身份、关系提前写入。\n\
         7. 所有中文统一为简体，异体字改成现代常用写法（例如“水臓洞”写“水脏洞”）；人名、地名、物品名必须前后一致。\n\
         8. 角色 description 只写本次原文已经出现的外貌和经历；不确定的不要写。scene 只写时间、地点、气氛，不要用新增事实制造冲突；场景名必须与 scene 写的地点一致，不要用本场没有出场的地点命名。\n\
         9. opening 用第三人称叙述 cast 里的角色，不要用“你”代替角色行动；结尾可以留一句直接问玩家的钩子。角色名用原文的具体姓名或固定称号，不要用“客”“路人”这类无法区分个体的泛称。\n\
         10. 不得用“未载”“未详”“不详”“时间地点未详”占位；已知事实不足时只写已知的动作、地点和结果，不要解释资料缺失。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        },
        if truncated {
            "是，只读了开头、中段抽样和结尾"
        } else {
            "否，全文已读"
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn repair_messages(
    system: &str,
    previous_user: &str,
    issues: &[String],
) -> Vec<InMessage> {
    let user = if issues.is_empty() {
        format!(
            "上一版不是完整 JSON，可能在中途被截断。保留已有内容，补齐 world/outline/characters/scenes 四块，重新输出单个完整 JSON。\n\n上一版输入：\n{previous_user}"
        )
    } else {
        format!(
            "上一版按故事圣经检查出这些问题：\n- {}\n只修这些点，其他字段原样保留，重新输出单个完整 JSON。\n\n上一版输入：\n{previous_user}",
            issues.join("\n- ")
        )
    };
    vec![
        InMessage::new("system", system.to_string()),
        InMessage::new("user", user),
    ]
}

pub(crate) fn normalize_variant_chars(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '臟' | '臓' => '脏',
            '髴' => '佛',
            '迺' => '乃',
            '倶' => '俱',
            '灋' => '法',
            '刦' | '刼' => '劫',
            '靑' => '青',
            '淸' => '清',
            '羣' => '群',
            '峯' => '峰',
            '牀' => '床',
            '箇' => '个',
            '麽' => '么',
            '裏' => '里',
            '祕' => '秘',
            '粧' => '妆',
            '巖' => '岩',
            '綵' => '彩',
            _ => ch,
        })
        .collect()
}

pub(crate) fn normalize_value_text(value: &mut Value) {
    match value {
        Value::String(text) => *text = normalize_variant_chars(text),
        Value::Array(items) => {
            for item in items {
                normalize_value_text(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                normalize_value_text(item);
            }
        }
        _ => {}
    }
}

pub(crate) fn normalize_world_entries(draft: &mut Value) {
    let Some(world) = draft.get_mut("world").and_then(Value::as_object_mut) else {
        return;
    };
    let entries = world
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let normalized = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| normalize_world_entry(entry, index))
        .collect::<Vec<_>>();
    world.insert("entries".into(), Value::Array(normalized));
}

pub(crate) fn normalize_world_entry(entry: &Value, index: usize) -> Option<Value> {
    if !entry.is_object() {
        return None;
    }
    let content = string_field(entry, "content");
    if content.trim().is_empty() {
        return None;
    }
    let keys = entry_keys(entry);
    let secondary = entry_secondary_keys(entry);
    let kind = normalize_world_kind(&string_field(entry, "kind"));
    let comment = {
        let raw = string_field(entry, "comment");
        if raw.is_empty() {
            format!("{} {}", world_kind_label(&kind), index + 1)
        } else {
            raw
        }
    };
    let priority = i64_field(entry, "priority")
        .unwrap_or_else(|| default_world_priority(&kind))
        .clamp(0, 100);
    let constant = entry
        .get("constant")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(json!({
        "comment": comment,
        "kind": kind,
        "keys": keys,
        "secondary_keys": secondary,
        "content": content,
        "constant": constant,
        "priority": priority,
        "evidence": string_field(entry, "evidence"),
    }))
}

pub(crate) fn normalize_world_kind(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "era" | "时代" => "era",
        "place" | "地点" | "场景" => "place",
        "faction" | "势力" | "组织" => "faction",
        "society" | "社会" | "日常" => "society",
        "rule" | "规则" | "法则" => "rule",
        "item" | "物品" | "道具" => "item",
        "history" | "历史" | "往事" => "history",
        "conflict" | "冲突" | "禁忌" => "conflict",
        "hook" | "钩子" | "主线" => "hook",
        "term" | "术语" | "概念" => "term",
        _ => "term",
    }
    .to_string()
}

pub(crate) fn world_kind_label(kind: &str) -> &'static str {
    match kind {
        "era" => "时代",
        "place" => "地点",
        "faction" => "势力",
        "society" => "社会",
        "rule" => "规则",
        "item" => "物品",
        "history" => "历史",
        "conflict" => "冲突",
        "hook" => "钩子",
        _ => "设定",
    }
}

pub(crate) fn default_world_priority(kind: &str) -> i64 {
    match kind {
        "rule" => 90,
        "era" | "place" | "faction" => 65,
        "society" | "conflict" | "hook" => 55,
        "history" | "item" => 35,
        _ => 25,
    }
}

pub(crate) fn entry_keys(entry: &Value) -> Vec<String> {
    merge_keys(string_list(entry, "keys"), string_list(entry, "key"))
}

pub(crate) fn entry_secondary_keys(entry: &Value) -> Vec<String> {
    merge_keys(
        string_list(entry, "secondary_keys"),
        string_list(entry, "keysecondary"),
    )
}

pub(crate) fn merge_keys(primary: Vec<String>, secondary: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    primary
        .into_iter()
        .chain(secondary)
        .filter(|key| !key.trim().is_empty())
        .filter(|key| seen.insert(key.to_lowercase()))
        .collect()
}
