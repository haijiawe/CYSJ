//! 小说规范化：messages

use super::*;

pub(crate) fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// 按章节标题切块；单章导入时通常只有一块，不做整本抽样。
pub(crate) fn split_chunks(text: &str, chunk_chars: usize, max_chunks: usize) -> Vec<String> {
    if max_chunks <= 1 {
        return vec![text.trim().to_string()];
    }
    let mut rough = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let is_heading = line.trim_start().starts_with("第")
            && (line.contains('章') || line.contains('节') || line.contains('回'));
        if is_heading && current.chars().count() > chunk_chars / 3 {
            rough.push(current.trim().to_string());
            current.clear();
        }
        current.push_str(line);
        current.push('\n');
        if current.chars().count() >= chunk_chars {
            rough.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        rough.push(current.trim().to_string());
    }
    if rough.len() <= max_chunks {
        return rough;
    }
    // 首尾必读，中间均匀抽样；章节标题和人物出场通常都在首尾。
    let mut picked = Vec::new();
    for index in 0..max_chunks {
        let at = if index == max_chunks - 1 {
            rough.len() - 1
        } else {
            index * (rough.len() - 1) / (max_chunks - 1)
        };
        picked.push(rough[at].clone());
    }
    picked
}

pub(crate) fn guess_title(text: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && line.chars().count() <= 40)
        .unwrap_or("小说世界");
    let cleaned = first.trim_matches(|c| c == '《' || c == '》' || c == '#' || c == ' ');
    if cleaned.is_empty() {
        "小说世界".into()
    } else {
        cleaned.chars().take(30).collect()
    }
}

pub(crate) fn chunk_messages(
    title: &str,
    chunk: &str,
    index: usize,
    total: usize,
) -> Vec<InMessage> {
    let system = "你是小说结构化编辑。只提取原文已经写出的信息，不补写、不改剧情走向、不替作者续写。人名、地名、物品名保留原文的指称；原文若是繁体或异体字，统一转成简体常用写法。输出单个 JSON，不要 markdown 代码块。";
    let user = format!(
        "书名或标题线索：{title}\n这是第 {}/{} 段原文：\n---\n{}\n---\n\
         输出 JSON 形状：\n\
         {{\"summary\":\"这一段发生了什么，160字内\",\"tone\":\"叙事语气与类型，20字内\",\
         \"characters\":[{{\"name\":\"\",\"identity\":\"一句话身份\",\"traits\":\"性格与说话方式，80字内\",\"relationships\":\"与主角的关系，60字内\",\"voice\":\"口头禅或语感，40字内\",\"key_lines\":[\"最多2条\"]}}],\
         \"settings\":[{{\"name\":\"\",\"kind\":\"地点|势力|规则|物品|历史\",\"detail\":\"80字内\",\"keys\":[\"\"]}}],\
         \"events\":[{{\"chapter\":\"\",\"what\":\"40字内\",\"turn\":\"40字内\"}}],\
         \"scenes\":[{{\"name\":\"\",\"place\":\"\",\"cast\":[\"\"],\"what\":\"60字内\",\"hook\":\"40字内\"}}]}}\n\
         要求：只写本段实际出场或被明确提到的人物，最多 5 个，主角优先；settings 最多 6 条；events 最多 6 条；scenes 最多 2 个最有戏的场面。summary 只抓本段主线；短篇集按篇名并列，每篇用一句话写清地点、人物、关键动作和结果，不要只列篇名。所有字段都要短，别写小作文。",
        index + 1,
        total,
        chunk
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn chunk_retry_messages(
    title: &str,
    chunk: &str,
    index: usize,
    total: usize,
) -> Vec<InMessage> {
    let mut messages = chunk_messages(title, chunk, index, total);
    messages[1].content.push_str(
        "\n上一次输出被截断或不是完整 JSON。请压缩后重试：summary 80 字内，characters 最多 3 个，settings 最多 4 条，events 最多 4 条，scenes 只留 1 个；所有字段更短，直接输出完整 JSON。",
    );
    messages
}

pub(crate) fn story_map_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
) -> Vec<InMessage> {
    let system = "你是小说改编的分析 Agent。先只做覆盖规划，不写角色卡、不写场景正文。\
                  只以本次分段阅读笔记和原文开头为依据，不凭对原著的记忆补写后文；\
                  把原文拆成可逐段开演的故事单元，标出每个单元必须保留的事实、人物和场面。\
                  所有中文统一为简体，人名地名前后一致。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let shape = json!({
        "title": "书名",
        "kind": "single|anthology",
        "logline": "一句话故事",
        "units": [{
            "name": "单元名",
            "kind": "act|story",
            "summary": "这个单元发生什么，80字内",
            "must_keep": ["必须保留的事实，最多3条"],
            "characters": ["本单元关键人物"],
            "scenes": [{"name": "场面名", "place": "地点", "why": "为什么必须保留，30字内"}]
        }],
        "characters": [{"name": "人物名", "role": "主角|反派|盟友|关键异类", "first_seen": "首次出现单元"}],
        "scene_target": 6,
        "character_target": 6
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文是否被截取：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         分析规则：\n\
         1. 单元 1–6 个，按本章实际内容拆；一章通常 1–3 个，短篇集按篇拆，不要为了凑数把一场戏拆成多个单元。\n\
         2. 每个单元列 1–2 个必须保留的场面，场面名要能直接当角色扮演场景名；place 写原文已有的地点。按实际场面列，不设固定上限，不要只写开篇。\n\
         3. 人物按本章实际出场收，不设 4–8 的固定上限；只收能独立说话的具体人物，不收“众猴”“百官”“士兵”这类群体；多篇短篇集优先每篇一个主角或关键异类，长篇优先主角、反派、关键盟友。\n\
         4. scene_target 按原文实际场面估，不设固定上限；character_target 按原文实际出场人数估，不设固定上限。\n\
         5. 只写笔记和原文开头已经出现的事实；没有依据的外貌、能力、身份、关系不要写。\n\
         6. 这是规划稿，不要输出 world/outline/characters 卡片正文，也不要写开场白。",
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

pub(crate) fn character_graph_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    analyses: &[Value],
    opening: &str,
) -> Vec<InMessage> {
    let system = "你是小说改编的角色图谱编辑，只输出 characters 和 unresolved。\
                  以分段阅读笔记、分析 Agent 的故事单元和原文开头为依据，做全文人物实体归并：\
                  同一个人不同称呼必须合并成一条，群体不能拆成假人名，指代不清楚的放进 unresolved。\
                  只写本次材料里已经出现的事实，不凭对原著的记忆补后文。\
                  所有中文统一为简体，人名前后一致。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_500).collect();
    let shape = json!({
        "characters": [{
            "name": "最常用的具体姓名或固定称号",
            "aliases": ["别名、字、号、尊称、代称"],
            "tier": "core|support|minor",
            "identity": "身份，40字内",
            "first_seen": "首次出现的段落或故事单元",
            "appearance": "原文已经写出的外貌锚点，没有就空字符串",
            "relationships": [{"target": "另一角色名", "relation": "关系，20字内"}],
            "evidence": "支撑这个人存在的原文短句，30字内",
            "speakable": true
        }],
        "unresolved": ["无法确认的指代，例如“那妇人”"]
    })
    .to_string();
    let user = format!(
        "角色图谱任务。\n书名线索：{title}\n改编要求：{}\n分析 Agent 的故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n原文开头（只用于校对，不要续写）：\n---\n{opening}\n---\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         图谱规则：\n\
         1. 只收具体人名或固定称号，不收“众猴”“百官”“士兵”“四客”这类群体；群体里的个体没有名字时，用“蔡店车夫”这种“地名+身份”的固定称呼。\n\
         2. 同一个人不同称呼合并为一条，aliases 写全；不要把一个人拆成两张卡。\n\
         3. core 2–8 个（主角、核心对手、关键盟友），support 最多 6 个（重要配角），minor 最多 6 个（功能角色）；总数不超过 20。原文能确认的人少就少列，宁缺勿编。\n\
         4. 每个角色必须有 evidence，摘原文或笔记里的短句，不能空；appearance 只写原文已经出现的外貌，没写就空字符串。\n\
         5. 指代不清、无法确认是不是同一个人的，写进 unresolved，不要硬猜。\n\
         6. 只输出 JSON。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn world_outline_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    analyses: &[Value],
    opening: &str,
) -> Vec<InMessage> {
    let system = "你是小说改编的世界观与大纲编辑，只负责 world 和 outline 两块。\
                  以分析 Agent 的故事单元为准，每个单元至少对应一幕；不写角色卡，不写场景开场。\
                  只使用分段笔记和故事单元里的事实，不提前写后文，不新增原文没有的设定。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let opening: String = opening.chars().take(1_200).collect();
    let shape = json!({
        "title": "书名",
        "logline": "一句话故事",
        "genre": ["类型"],
        "tone": "叙事语气",
        "world": {
            "book_name": "世界书名",
            "entries": [{
                "comment": "条目标题，16字内，只给自己看",
                "kind": "era|place|faction|society|rule|item|history|conflict|hook|term",
                "keys": ["角色会自然说出的触发词"],
                "secondary_keys": ["可选限定词"],
                "content": "自包含正文，100–220字，复述主体名",
                "constant": false,
                "priority": 60,
                "evidence": "原文依据，30字内"
            }]
        },
        "outline": [{"act": "第一幕", "title": "幕名", "summary": "这一幕发生什么", "beats": ["可演节拍"], "unit": "对应的故事单元名"}]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n原文开头（只用于校对语气，不要续写）：\n---\n{opening}\n---\n\
         分析 Agent 的故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         世界书规则：\n\
         1. 8–16 条；本章信息不足时可以少，但不少于 5 条。一条只讲一个概念，不要把“时代+地点+势力+规则”混进同一条。至少覆盖 era/place、rule、faction 或 society、conflict 或 hook 四类。\n\
         2. comment 是条目标题，16 字内，只给自己看；kind 只能填 era/place/faction/society/rule/item/history/conflict/hook/term。\n\
         3. content 必须自包含：正文里要重复主体名，不能只写“这里/他们/该地”；100–220 字，只写本章已出现的事实；不要写“未载/未详/不详”。\n\
         4. keys 2–6 个，用角色会自然说出的具体名词、地名、称号、别名；不要用“世界/故事/剧情/人物/设定/这里/他们”这类泛词当唯一触发词。secondary_keys 可留空；需要消歧时才填。\n\
         5. constant 只给世界前提、玩家身份、不可违背的硬规则，最多 3 条；地点、势力、物品、历史、冲突一律 false，避免每轮都烧上下文。\n\
         6. priority 0–100：硬规则 90–100；主地点/主势力 60–80；次级地点/组织 30–50；氛围、术语、边角历史 10–20。\n\
         7. 世界书不写角色小传；人物关系、别名、外貌锚点写进 characters/character_graph，避免和角色卡重复。用户要求“系统/金手指”时，把规则写成 rule 条目，不硬造系统人格。\n\
         8. evidence 填原文或笔记里的短依据，不能写“推测/可能/未说明”。\n\
         大纲规则：\n\
         1. 3–6 幕，每个故事单元至少一幕；outline[].unit 必须填对应单元名，幕名可以另起。summary 80 字内，每幕 2–5 个节拍，每个节拍 20 字内。\n\
         2. 保留原著主线和结局方向；不把后文才出现的外貌、能力、身份、关系提前写进世界书或大纲。\n\
         3. 所有中文统一简体，异体字改成现代常用写法；人名、地名、物品名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn characters_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    graph: &Value,
    analyses: &[Value],
    required: &[String],
) -> Vec<InMessage> {
    let system = "你是小说改编的角色卡编辑，只输出 characters。\
                  以分析 Agent 的人物清单为准，优先保留每个故事单元的主角、反派和关键盟友；\
                  只写笔记和故事单元里已经出现的事实，不提前写后文外貌/能力，不把群体写成一个角色。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let graph = serde_json::to_string_pretty(graph).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let required = serde_json::to_string(required).unwrap_or_default();
    let shape = json!({
        "characters": [{
            "name": "",
            "tagline": "一句话身份",
            "role": "protagonist|antagonist|support|npc",
            "description": "身份、外形、来历、当前处境，80字内",
            "personality": "性格与说话方式，40字内",
            "voice": "语感、口头禅、说话节奏，30字内",
            "relationships": "与主角/关键人物的关系，60字内",
            "knows": ["本章内这个角色确实知道的事实，最多3条"],
            "unknown": ["这个角色不知道或误解的事实，最多2条"],
            "scenario": "入场场景，30字内",
            "first_mes": "符合原著语气的开场白，60字内",
            "mes_example": "{{user}}: …\n{{char}}: …，60字内",
            "tags": [""],
            "faction": "",
            "playable": false
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n分析 Agent 要求必须覆盖的人物：\n{required}\n\n角色图谱（别名、层级、外貌锚点以这里为准）：\n{graph}\n\n分析 Agent 的人物与故事单元：\n{map}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 角色数量按本章实际出场来，不设固定上限；先覆盖“必须覆盖的人物”清单，能独立说话、有动作或推动情节的人一个都不能漏。不要为了压到 8 个而删人，也不要为了凑数硬造。原文确实不足时，宁少勿编。\n\
         2. 角色名必须是原文的具体姓名或固定称号；不要用“一客”“逃客”“客”“路人”“众猴”“百官”“士兵”这类无法区分个体或群体的名字。原文没有姓名时，用“蔡店车夫”“莱阳老妪”这种“地名+身份”的固定称呼，保证同一个人前后一致。\n\
         3. 角色图谱里的 aliases 是同一个人的别称，不要另开一张卡；appearance 有的外貌锚点要沿用，没有就空着，不要补写。\n\
         4. 每人必须有 description/personality/scenario/first_mes；description 只写本次原文已经出现的外貌和经历，80 字内；personality 40 字内；scenario 30 字内；first_mes 60 字内；mes_example 60 字内。\n\
         5. role 只能填 protagonist/antagonist/support/npc；主角填 protagonist，主要反派填 antagonist，能推动剧情的配角填 support，功能角色填 npc。playable 只有“玩家可以直接扮演”的角色才填 true，默认只有主角 true；不要把所有角色都标成可扮演。\n\
         6. voice 写这个人的语感，不要写“性格开朗”这种概括；relationships 只写本章已经出现的关系，用角色名；knows/unknown 只写本章有依据的事实，不知道的不要编，最多 3 条知道、2 条不知道。\n\
         7. first_mes 是改编后的开场，不要照抄大段原文；不得提前写后文才出现的能力、身份、关系。\n\
         8. 所有中文统一简体，异体字改成现代常用写法；人名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn scenes_messages(
    title: &str,
    instructions: &str,
    story_map: &Value,
    character_names: &[String],
    analyses: &[Value],
) -> Vec<InMessage> {
    let system = "你是小说改编的场景编辑，只输出 scenes。\
                  以分析 Agent 的 story 单元和场面清单为准，每个单元至少一个场景；\
                  每个单元的 must_keep 必须至少在一个场景的目标或开场里落地，不能只写氛围；\
                  cast 只能填角色表里已有的名字；只写原文和笔记里已有的事实，不新增物件、束缚、伤势、人数、胜负结果。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let map = serde_json::to_string_pretty(story_map).unwrap_or_default();
    let names = serde_json::to_string(character_names).unwrap_or_default();
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let shape = json!({
        "scenes": [{
            "name": "场景名",
            "unit": "对应的故事单元名",
            "mode": "single|group",
            "cast": ["角色名"],
            "place": "地点名，30字内",
            "time": "时间/天气/时段，30字内",
            "scene": "时间、地点、气氛",
            "goal": "玩家在这里要做什么",
            "entry": "什么条件/身份能进入，30字内",
            "exit": "什么条件会结束本场，30字内",
            "opening": "可直接开演的第一段，80–150字",
            "speaker": "第一个说话的角色名",
            "starter": false
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n分析 Agent 的单元与场面：\n{map}\n\n角色表（cast 只能从这里取）：\n{names}\n\n分段阅读笔记：\n{notes}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         规则：\n\
         1. 场景按本章实际发生的场面拆，不设固定上限；按地点、时间、视角或冲突变化切分，每个故事单元至少 1 个核心场景。不要为了压到 6–8 个而合并关键转折，也不要写原文没有的场面。\n\
         2. 每个单元的 must_keep 至少要在该单元某个场景的 goal 或 opening 里成为可演的动作/事实；只写气氛不算落地。\n\
         3. scenes[].unit 必须填对应单元名；每个 cast 只能填角色表里的名字；group 场景至少 2 人，single 场景 1 人；speaker 必须在 cast 里。\n\
         4. place 写具体地点名；time 写时段/天气；scene 只写时间、地点、气氛，不新增事实制造冲突。entry/exit 写玩家能理解的条件，不要写“后续再说”。\n\
         5. 必须且只能有一个 starter=true：放在第一幕第一个可演场景，作为玩家进入世界的起点；其他场景 false。\n\
         6. opening 80–150 字，用第三人称叙述 cast 里的角色，只有结尾一句可以直接问玩家；结尾留一个玩家能接的钩子。\n\
         7. 不得新增原文没有的物件、束缚、伤势、人数、天气结果、胜负方式；不得提前写后文外貌、能力、身份、关系；不得用“未载/未详/不详”占位。\n\
         8. 所有中文统一简体，异体字改成现代常用写法；人名、地名前后一致。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn review_messages(
    title: &str,
    instructions: &str,
    analyses: &[Value],
    draft: &Value,
) -> Vec<InMessage> {
    let system = "你是小说改编的审稿 Agent，只输出 issues。\
                  拿分段阅读笔记、角色图谱和已经生成的草稿对读，只报有证据的问题：漏掉的关键人物、认错的人、原文没有的细节、关键剧情节点没有落成场景、前后矛盾、世界书条目互相打架或缺少必要规则。\
                  不重写草稿，不提出没有原文依据的润色意见，不凭对原著的记忆补后文。\
                  所有中文统一为简体。只输出单个 JSON，不要 markdown 代码块，不要解释。";
    let notes = serde_json::to_string_pretty(analyses).unwrap_or_default();
    let graph = draft
        .get("character_graph")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let world = draft.get("world").cloned().unwrap_or_else(|| json!({}));
    let world_entries: Vec<Value> = array_field(&world, "entries")
        .iter()
        .take(24)
        .map(|entry| {
            json!({
                "comment": string_field(entry, "comment"),
                "kind": string_field(entry, "kind"),
                "keys": entry_keys(entry),
                "secondary_keys": entry_secondary_keys(entry),
                "content": string_field(entry, "content"),
                "constant": entry.get("constant").and_then(Value::as_bool).unwrap_or(false),
                "priority": i64_field(entry, "priority").unwrap_or(50),
                "evidence": string_field(entry, "evidence"),
            })
        })
        .collect();
    let outline = draft.get("outline").cloned().unwrap_or_else(|| json!([]));
    let characters: Vec<Value> = array_field(draft, "characters")
        .iter()
        .map(|character| {
            json!({
                "name": string_field(character, "name"),
                "tagline": string_field(character, "tagline"),
                "role": string_field(character, "role"),
                "description": string_field(character, "description"),
                "personality": string_field(character, "personality"),
                "voice": string_field(character, "voice"),
                "relationships": string_field(character, "relationships"),
                "knows": string_list(character, "knows"),
                "unknown": string_list(character, "unknown"),
                "playable": character.get("playable").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    let scenes: Vec<Value> = array_field(draft, "scenes")
        .iter()
        .map(|scene| {
            json!({
                "name": string_field(scene, "name"),
                "unit": string_field(scene, "unit"),
                "mode": string_field(scene, "mode"),
                "cast": string_list(scene, "cast"),
                "place": string_field(scene, "place"),
                "time": string_field(scene, "time"),
                "scene": string_field(scene, "scene"),
                "goal": string_field(scene, "goal"),
                "entry": string_field(scene, "entry"),
                "exit": string_field(scene, "exit"),
                "opening": string_field(scene, "opening"),
                "speaker": string_field(scene, "speaker"),
                "starter": scene.get("starter").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    let review_draft = json!({
        "title": string_field(draft, "title"),
        "logline": string_field(draft, "logline"),
        "character_graph": graph,
        "world": {
            "book_name": string_field(&world, "book_name"),
            "entries": world_entries,
        },
        "outline": outline,
        "characters": characters,
        "scenes": scenes,
    });
    let review_draft = serde_json::to_string_pretty(&review_draft).unwrap_or_default();
    let shape = json!({
        "issues": [{
            "kind": "missing_character|wrong_identity|unsupported_detail|missing_scene|contradiction|worldbook_gap",
            "severity": "high|medium|low",
            "target_type": "character|scene|worldbook|outline|meta",
            "target_id": "角色名/场景名/世界书 comment/大纲 act；没有就空",
            "field": "cast|description|opening|keys|content|summary 等字段名；没有就空",
            "detail": "问题是什么，60字内",
            "evidence": "原文或笔记里的依据，40字内",
            "fix": "建议补角色/补场景/删细节，40字内"
        }]
    })
    .to_string();
    let user = format!(
        "书名线索：{title}\n改编要求：{}\n\n分段阅读笔记：\n{notes}\n\n待审草稿：\n{review_draft}\n\n\
         输出 JSON 形状：\n{shape}\n\n\
         审稿规则：\n\
         1. 只报能指到具体原文/笔记证据的问题；没有证据的猜测不要报。\n\
         2. 最多 8 条，按 severity 从高到低排；没有问题就输出 {{\"issues\":[]}}。\n\
         3. missing_character 只报“关键剧情必须有、但角色表和场景 cast 都没有”的人；普通路人不要报。\n\
         4. wrong_identity 指把甲的事写到乙身上、或把两个人合并错；unsupported_detail 指 opening/description 里出现原文没有的物件、伤势、能力、关系。\n\
         5. missing_scene 指分析 Agent 的 must_keep 或故事单元主线没有对应场景。\n\
         6. worldbook_gap 只报世界书互相矛盾、关键规则缺失、触发词重复会误触发；不要报“可以更丰富”这种空话。\n\
         7. 每条尽量填 target_type/target_id/field：漏角色填 character + 角色名，漏场景填 scene + 场景名，世界书填 worldbook + comment，认错人填 character + 被写错的人；定位不到才留空。\n\
         8. 只输出 JSON。",
        if instructions.is_empty() {
            "无额外要求"
        } else {
            instructions
        }
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn normalize_review(value: &Value) -> Vec<Value> {
    array_field(value, "issues")
        .iter()
        .filter_map(|issue| {
            let detail = string_field(issue, "detail").trim().to_string();
            if detail.is_empty() {
                return None;
            }
            let kind = match string_field(issue, "kind").as_str() {
                "missing_character" | "wrong_identity" | "unsupported_detail" | "missing_scene"
                | "contradiction" | "worldbook_gap" => string_field(issue, "kind"),
                _ => "contradiction".into(),
            };
            let severity = match string_field(issue, "severity").as_str() {
                "high" => "high",
                "medium" => "medium",
                _ => "low",
            };
            let target_type = match string_field(issue, "target_type").as_str() {
                "character" | "scene" | "worldbook" | "outline" | "meta" => {
                    string_field(issue, "target_type")
                }
                _ => "meta".into(),
            };
            Some(json!({
                "kind": kind,
                "severity": severity,
                "target_type": target_type,
                "target_id": string_field(issue, "target_id"),
                "field": string_field(issue, "field"),
                "detail": detail,
                "evidence": string_field(issue, "evidence"),
                "fix": string_field(issue, "fix"),
            }))
        })
        .take(8)
        .collect()
}
