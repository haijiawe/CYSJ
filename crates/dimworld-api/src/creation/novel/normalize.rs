use super::*;

pub(super) fn normalize_text(text: &str) -> String {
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
pub(super) fn split_chunks(text: &str, chunk_chars: usize, max_chunks: usize) -> Vec<String> {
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

pub(super) fn guess_title(text: &str) -> String {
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

pub(super) fn chunk_messages(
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

pub(super) fn chunk_retry_messages(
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

pub(super) fn story_map_messages(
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

pub(super) fn character_graph_messages(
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

pub(super) fn world_outline_messages(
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

pub(super) fn characters_messages(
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

pub(super) fn scenes_messages(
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

pub(super) fn review_messages(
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

pub(super) fn normalize_review(value: &Value) -> Vec<Value> {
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

pub(super) async fn run_json_stage(
    state: &Arc<ApiState>,
    messages: Vec<InMessage>,
    max_tokens: u32,
    temperature: f32,
    timeout: Duration,
    label: &str,
) -> Option<Value> {
    for attempt in 1..=2 {
        let estimated = estimate_prompt_tokens(state, &messages).saturating_add(max_tokens as u64);
        let quota = reserve_token_quota_for(state, estimated).await.ok()?;
        match run_model_with(
            state.as_ref(),
            messages.clone(),
            max_tokens,
            temperature,
            timeout,
            label,
            None,
        )
        .await
        {
            Ok((output, usage)) => {
                record_aux_usage(state.as_ref(), "小说导入", &messages, &output, usage).await;
                quota.settle().await;
                match parse_draft(&output) {
                    Some(parsed) => return Some(parsed),
                    None => {
                        tracing::warn!(
                            stage = label,
                            attempt,
                            chars = output.chars().count(),
                            usage = ?usage,
                            head = %output.chars().take(1_200).collect::<String>(),
                            "小说分段 Agent 没有解析出 JSON"
                        );
                    }
                }
            }
            Err(err) => {
                quota.settle().await;
                tracing::warn!(stage = label, attempt, error = %err.message(), "小说分段 Agent 调用失败");
            }
        }
    }
    None
}

pub(super) fn merge_agentic_sections(
    world: &Value,
    graph: &Value,
    characters: &Value,
    scenes: &Value,
) -> Value {
    json!({
        "title": world.get("title").cloned().unwrap_or_else(|| json!("")),
        "logline": world.get("logline").cloned().unwrap_or_else(|| json!("")),
        "genre": world.get("genre").cloned().unwrap_or_else(|| json!([])),
        "tone": world.get("tone").cloned().unwrap_or_else(|| json!("")),
        "world": world.get("world").cloned().unwrap_or_else(|| json!({})),
        "outline": world.get("outline").cloned().unwrap_or_else(|| json!([])),
        "character_graph": graph.clone(),
        "characters": characters.get("characters").cloned().unwrap_or_else(|| json!([])),
        "scenes": scenes.get("scenes").cloned().unwrap_or_else(|| json!([]))
    })
}

pub(super) fn agentic_coverage_issues(story_map: &Value, draft: &Value) -> Vec<String> {
    let units = array_field(story_map, "units");
    let outline = array_field(draft, "outline");
    let scenes = array_field(draft, "scenes");
    let mut issues = Vec::new();
    if units.is_empty() {
        issues.push("分析 Agent 没有拆出故事单元".into());
        return issues;
    }
    for unit in units {
        let name = string_field(unit, "name");
        if name.trim().is_empty() {
            issues.push("分析 Agent 的故事单元缺名字".into());
            continue;
        }
        let has_act = outline
            .iter()
            .any(|act| string_field(act, "unit") == name || string_field(act, "act") == name);
        if !has_act {
            issues.push(format!("故事单元「{name}」没有对应大纲幕"));
        }
        let has_scene = scenes
            .iter()
            .any(|scene| string_field(scene, "unit") == name);
        if !has_scene {
            issues.push(format!("故事单元「{name}」没有对应场景"));
        }
    }
    for scene in scenes {
        let unit = string_field(scene, "unit");
        if !unit.trim().is_empty()
            && !units
                .iter()
                .any(|candidate| string_field(candidate, "name") == unit)
        {
            issues.push(format!("场景引用了不存在的故事单元「{unit}」"));
        }
    }
    issues
}

pub(super) fn is_group_like_name(name: &str) -> bool {
    matches!(
        name.trim(),
        "众猴"
            | "群猴"
            | "众仙"
            | "百官"
            | "士兵"
            | "众人"
            | "村民"
            | "百姓"
            | "群妖"
            | "妖怪"
            | "群众"
            | "众将"
            | "将士"
            | "路人"
            | "客"
            | "一客"
            | "逃客"
            | "众客"
            | "四客"
    )
}

pub(super) fn normalize_character_graph(value: &Value) -> Value {
    let mut characters = Vec::new();
    let mut seen = HashSet::new();
    for character in array_field(value, "characters") {
        let name = string_field(character, "name").trim().to_string();
        if name.is_empty() || is_group_like_name(&name) || !seen.insert(name.clone()) {
            continue;
        }
        let tier = match string_field(character, "tier").as_str() {
            "core" => "core",
            "support" => "support",
            _ => "minor",
        };
        let aliases: Vec<String> = string_list(character, "aliases")
            .into_iter()
            .map(|alias| alias.trim().to_string())
            .filter(|alias| !alias.is_empty() && alias != &name && !is_group_like_name(alias))
            .collect();
        let relationships: Vec<Value> = array_field(character, "relationships")
            .iter()
            .filter_map(|relation| {
                let target = string_field(relation, "target").trim().to_string();
                if target.is_empty() {
                    return None;
                }
                Some(json!({
                    "target": target,
                    "relation": string_field(relation, "relation"),
                }))
            })
            .collect();
        characters.push(json!({
            "name": name,
            "aliases": aliases,
            "tier": tier,
            "identity": string_field(character, "identity"),
            "first_seen": string_field(character, "first_seen"),
            "appearance": string_field(character, "appearance"),
            "relationships": relationships,
            "evidence": string_field(character, "evidence"),
            "speakable": character.get("speakable").and_then(Value::as_bool).unwrap_or(true),
        }));
    }
    json!({
        "characters": characters,
        "unresolved": string_list(value, "unresolved"),
    })
}

pub(super) fn graph_required_names(graph: &Value, story_map: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for tier in ["core", "support"] {
        for character in array_field(graph, "characters") {
            if string_field(character, "tier") != tier {
                continue;
            }
            let name = string_field(character, "name").trim().to_string();
            if !name.is_empty() && !is_group_like_name(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    for name in story_character_names(story_map) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub(super) fn story_character_names(story_map: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for unit in array_field(story_map, "units") {
        for name in string_list(unit, "characters") {
            let name = name.trim().to_string();
            if !name.is_empty() && !is_group_like_name(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

pub(super) fn sanitize_scene_cast(scenes: &mut Value, names: &[String]) -> usize {
    let allowed: HashSet<&str> = names.iter().map(String::as_str).collect();
    let Some(list) = scenes.get_mut("scenes").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut dropped = 0;
    for scene in list {
        let cast = string_list(scene, "cast");
        let kept: Vec<String> = cast
            .iter()
            .filter(|name| allowed.contains(name.trim()))
            .cloned()
            .collect();
        dropped += cast.len().saturating_sub(kept.len());
        if let Some(first) = kept.first() {
            let speaker = string_field(scene, "speaker");
            if !kept.iter().any(|name| name == &speaker) {
                scene["speaker"] = json!(first);
            }
            if scene.get("mode").and_then(Value::as_str) == Some("group") && kept.len() < 2 {
                scene["mode"] = json!("single");
            }
            scene["cast"] = json!(kept);
        }
    }
    dropped
}

pub(super) async fn run_agentic_pipeline(
    state: &Arc<ApiState>,
    title: &str,
    instructions: &str,
    analyses: &[Value],
    opening: &str,
    truncated: bool,
    min_scenes: usize,
) -> Option<(Value, usize)> {
    let story_map = run_json_stage(
        state,
        story_map_messages(title, instructions, analyses, opening, truncated),
        STORY_MAP_MAX_TOKENS,
        0.25,
        STORY_MAP_TIMEOUT,
        "小说分析 Agent",
    )
    .await?;
    let unit_count = array_field(&story_map, "units").len();
    if unit_count == 0 {
        tracing::warn!("小说分析 Agent 没有拆出故事单元");
        return None;
    }

    let graph = match run_json_stage(
        state,
        character_graph_messages(title, instructions, &story_map, analyses, opening),
        GRAPH_MAX_TOKENS,
        0.2,
        GRAPH_TIMEOUT,
        "小说角色图谱 Agent",
    )
    .await
    {
        Some(value) => normalize_character_graph(&value),
        None => {
            tracing::warn!("小说角色图谱 Agent 没有返回结果，改用故事单元人物清单");
            json!({"characters": [], "unresolved": []})
        }
    };
    let graph_count = array_field(&graph, "characters").len();
    if graph_count == 0 {
        tracing::warn!("小说角色图谱为空，角色 Agent 只依赖故事单元清单");
    }
    let world = run_json_stage(
        state,
        world_outline_messages(title, instructions, &story_map, analyses, opening),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说世界观大纲 Agent",
    )
    .await?;
    let required_characters = graph_required_names(&graph, &story_map);
    if required_characters.is_empty() {
        tracing::warn!("角色图谱和故事单元都没有给出可覆盖人物");
        return None;
    }
    let characters = run_json_stage(
        state,
        characters_messages(
            title,
            instructions,
            &story_map,
            &graph,
            analyses,
            &required_characters,
        ),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说角色 Agent",
    )
    .await?;
    let character_names: Vec<String> = array_field(&characters, "characters")
        .iter()
        .map(|character| string_field(character, "name"))
        .filter(|name| !name.trim().is_empty())
        .collect();
    if character_names.is_empty() {
        tracing::warn!("小说角色 Agent 没有返回角色");
        return None;
    }

    let scenes = run_json_stage(
        state,
        scenes_messages(title, instructions, &story_map, &character_names, analyses),
        SECTION_MAX_TOKENS,
        0.35,
        SECTION_TIMEOUT,
        "小说场景 Agent",
    )
    .await?;
    let mut scenes = scenes;
    let dropped = sanitize_scene_cast(&mut scenes, &character_names);
    if dropped > 0 {
        tracing::warn!(
            dropped,
            "小说场景 Agent 的 cast 有角色表外的人名，已从场景成员中剔除"
        );
    }

    let mut draft = merge_agentic_sections(&world, &graph, &characters, &scenes);
    normalize_draft(&mut draft, title);
    let mut issues = novel_issues_with_min(&draft, min_scenes);
    issues.extend(agentic_coverage_issues(&story_map, &draft));
    if !issues.is_empty() {
        tracing::warn!(
            issues = ?issues,
            units = unit_count,
            "小说分段 Agent 结果没有通过校验，回退合并管线"
        );
        return None;
    }
    if let Some(review) = run_json_stage(
        state,
        review_messages(title, instructions, analyses, &draft),
        REVIEW_MAX_TOKENS,
        0.2,
        REVIEW_TIMEOUT,
        "小说审稿 Agent",
    )
    .await
    {
        let review = normalize_review(&review);
        if !review.is_empty() {
            tracing::warn!(issues = review.len(), "小说审稿 Agent 标记了待确认问题");
            draft["review"] = json!(review);
        }
    }
    Some((draft, unit_count))
}

pub(super) fn final_messages(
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

pub(super) fn repair_messages(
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

pub(super) fn normalize_variant_chars(text: &str) -> String {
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

pub(super) fn normalize_value_text(value: &mut Value) {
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

pub(super) fn normalize_world_entries(draft: &mut Value) {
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

pub(super) fn normalize_world_entry(entry: &Value, index: usize) -> Option<Value> {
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

pub(super) fn normalize_world_kind(raw: &str) -> String {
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

pub(super) fn world_kind_label(kind: &str) -> &'static str {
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

pub(super) fn default_world_priority(kind: &str) -> i64 {
    match kind {
        "rule" => 90,
        "era" | "place" | "faction" => 65,
        "society" | "conflict" | "hook" => 55,
        "history" | "item" => 35,
        _ => 25,
    }
}

pub(super) fn entry_keys(entry: &Value) -> Vec<String> {
    merge_keys(string_list(entry, "keys"), string_list(entry, "key"))
}

pub(super) fn entry_secondary_keys(entry: &Value) -> Vec<String> {
    merge_keys(
        string_list(entry, "secondary_keys"),
        string_list(entry, "keysecondary"),
    )
}

pub(super) fn merge_keys(primary: Vec<String>, secondary: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    primary
        .into_iter()
        .chain(secondary)
        .filter(|key| !key.trim().is_empty())
        .filter(|key| seen.insert(key.to_lowercase()))
        .collect()
}

pub(super) fn normalize_characters(draft: &mut Value) {
    let graph_tiers = draft
        .get("character_graph")
        .map(|graph| {
            array_field(graph, "characters")
                .iter()
                .filter_map(|item| {
                    let name = string_field(item, "name");
                    (!name.is_empty()).then(|| (name, string_field(item, "tier")))
                })
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    let characters = draft
        .get("characters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let normalized = characters
        .iter()
        .filter_map(|item| {
            let mut object = item.as_object()?.clone();
            let name = string_field(item, "name");
            let tags = string_list(item, "tags").join(" ");
            let role = normalize_character_role(&string_field(item, "role"));
            let role = if role == "npc" {
                let inferred = if tags.contains("主角") || name == "主角" {
                    "protagonist"
                } else if tags.contains("反派") {
                    "antagonist"
                } else {
                    match graph_tiers.get(&name).map(String::as_str) {
                        Some("core") | Some("support") => "support",
                        _ => "npc",
                    }
                };
                inferred.to_string()
            } else {
                role
            };
            let playable = item
                .get("playable")
                .and_then(Value::as_bool)
                .unwrap_or(role == "protagonist");
            object.insert("role".into(), json!(role));
            object.insert("playable".into(), json!(playable));
            object.insert("voice".into(), json!(string_field(item, "voice")));
            object.insert(
                "relationships".into(),
                json!(string_field(item, "relationships")),
            );
            object.insert("knows".into(), json!(string_list(item, "knows")));
            object.insert("unknown".into(), json!(string_list(item, "unknown")));
            Some(Value::Object(object))
        })
        .collect::<Vec<_>>();
    draft["characters"] = Value::Array(normalized);
}

pub(super) fn normalize_character_role(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "protagonist" | "主角" => "protagonist",
        "antagonist" | "反派" => "antagonist",
        "support" | "配角" => "support",
        "npc" | "功能" => "npc",
        _ => "npc",
    }
    .to_string()
}

pub(super) fn normalize_scenes(draft: &mut Value) {
    let scenes = draft
        .get("scenes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut normalized = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        let Some(mut object) = scene.as_object().cloned() else {
            continue;
        };
        let cast = string_list(scene, "cast");
        let mode = match string_field(scene, "mode").as_str() {
            "group" => "group",
            "single" => "single",
            _ if cast.len() > 1 => "group",
            _ => "single",
        };
        let place = string_field(scene, "place");
        let time = string_field(scene, "time");
        let mut scene_text = string_field(scene, "scene");
        if scene_text.is_empty() {
            scene_text = [place.as_str(), time.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
        }
        let name = {
            let raw = string_field(scene, "name");
            if raw.is_empty() {
                format!("场景 {}", index + 1)
            } else {
                raw
            }
        };
        let speaker = {
            let raw = string_field(scene, "speaker");
            if !raw.is_empty() && cast.iter().any(|name| name == &raw) {
                raw
            } else {
                cast.first().cloned().unwrap_or_default()
            }
        };
        object.insert("name".into(), json!(name));
        object.insert("mode".into(), json!(mode));
        object.insert("cast".into(), json!(cast));
        object.insert("place".into(), json!(place));
        object.insert("time".into(), json!(time));
        object.insert("scene".into(), json!(scene_text));
        object.insert("speaker".into(), json!(speaker));
        object.insert("entry".into(), json!(string_field(scene, "entry")));
        object.insert("exit".into(), json!(string_field(scene, "exit")));
        object.insert(
            "starter".into(),
            json!(
                scene
                    .get("starter")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            ),
        );
        normalized.push(Value::Object(object));
    }
    let starter = normalized
        .iter()
        .position(|scene| {
            scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .or_else(|| {
            normalized
                .iter()
                .position(|scene| !string_field(scene, "opening").is_empty())
        })
        .or(if normalized.is_empty() { None } else { Some(0) });
    for (index, scene) in normalized.iter_mut().enumerate() {
        if let Some(object) = scene.as_object_mut() {
            object.insert("starter".into(), json!(Some(index) == starter));
        }
    }
    draft["scenes"] = Value::Array(normalized);
}

pub(super) fn worldbook_warnings(entries: &[Value]) -> Vec<String> {
    let mut warnings = Vec::new();
    let kinds = entries
        .iter()
        .map(|entry| string_field(entry, "kind"))
        .collect::<HashSet<_>>();
    if !kinds.contains("era") && !kinds.contains("place") {
        warnings.push("世界书缺少“时代/地点”底座".into());
    }
    if !kinds.contains("rule") {
        warnings.push("世界书缺少“规则”，文本世界容易没有边界".into());
    }
    if !kinds.contains("faction") && !kinds.contains("society") {
        warnings.push("世界书缺少“势力/社会”，人物缺少行动土壤".into());
    }
    if !kinds.contains("conflict") && !kinds.contains("hook") {
        warnings.push("世界书缺少“冲突/钩子”，玩家可能不知道要做什么".into());
    }
    let constants = entries
        .iter()
        .filter(|entry| {
            entry
                .get("constant")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .count();
    if constants > 3 {
        warnings.push(format!("常驻条目 {constants} 条，超过 3 条会挤占上下文"));
    }
    let mut seen = HashMap::<String, usize>::new();
    for (index, entry) in entries.iter().enumerate() {
        for key in entry_keys(entry) {
            let normalized = key.to_lowercase();
            if let Some(previous) = seen.insert(normalized, index) {
                warnings.push(format!(
                    "触发词「{key}」同时属于第 {} 和第 {} 条",
                    previous + 1,
                    index + 1
                ));
            }
        }
        let keys = entry_keys(entry);
        if keys.is_empty()
            && !entry
                .get("constant")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            warnings.push(format!("第 {} 条没有触发词，也非法定常驻", index + 1));
        }
        if !keys.is_empty() && keys.iter().all(|key| is_generic_world_key(key)) {
            warnings.push(format!("第 {} 条只有泛化触发词，容易误触发", index + 1));
        }
        let chars = string_field(entry, "content").chars().count();
        if chars > 300 {
            warnings.push(format!("第 {} 条正文 {chars} 字，建议拆成两条", index + 1));
        }
    }
    warnings
}

pub(super) fn is_generic_world_key(key: &str) -> bool {
    matches!(
        key.trim(),
        "世界"
            | "故事"
            | "剧情"
            | "人物"
            | "设定"
            | "这里"
            | "那里"
            | "他们"
            | "她们"
            | "大家"
            | "我"
            | "你"
            | "他"
            | "她"
    )
}

pub(super) fn enrich_draft(
    draft: &mut Value,
    source_chars: usize,
    read_chunks: usize,
    instruction: &str,
    issue_count: usize,
) {
    let entries = draft
        .get("world")
        .map(|world| array_field(world, "entries").to_vec())
        .unwrap_or_default();
    let outline_count = array_field(draft, "outline").len();
    let characters = array_field(draft, "characters").to_vec();
    let scenes = array_field(draft, "scenes").to_vec();
    let review_count = array_field(draft, "review").len();
    let start_scene = scenes
        .iter()
        .find(|scene| {
            scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .or_else(|| {
            scenes
                .iter()
                .find(|scene| !string_field(scene, "opening").is_empty())
        })
        .cloned()
        .unwrap_or_else(|| json!({}));
    let scene_name = string_field(&start_scene, "name");
    let opening = {
        let raw = string_field(&start_scene, "opening");
        if !raw.is_empty() {
            raw
        } else {
            characters
                .iter()
                .map(|character| string_field(character, "first_mes"))
                .find(|text| !text.is_empty())
                .unwrap_or_else(|| string_field(draft, "logline"))
        }
    };
    let cast = string_list(&start_scene, "cast");
    let goal = string_field(&start_scene, "goal");
    let mut suggested_actions = vec!["观察四周，确认时间和地点".to_string()];
    if let Some(name) = cast.first() {
        suggested_actions.push(format!("先和{name}搭话"));
    }
    if !goal.is_empty() {
        suggested_actions.push(format!("推进目标：{}", truncate_chars(&goal, 24)));
    } else {
        suggested_actions.push("先按自己的方式介入".to_string());
    }
    let mut player_knows = Vec::new();
    let logline = string_field(draft, "logline");
    if !logline.is_empty() {
        player_knows.push(logline);
    }
    let scene_text = string_field(&start_scene, "scene");
    if !scene_text.is_empty() {
        player_knows.push(format!("当前场景：{scene_text}"));
    }
    let default_role = if instruction.contains("穿越")
        || instruction.contains("外来")
        || instruction.contains("降临")
    {
        "outsider"
    } else if instruction.contains("旁观") {
        "observer"
    } else {
        "protagonist"
    };
    draft["start"] = json!({
        "player_roles": [
            {"id": "protagonist", "label": "原主角", "description": "按原著主角的身份进入"},
            {"id": "outsider", "label": "外来者", "description": "以原著之外的身份进入，不改原著人物关系"},
            {"id": "observer", "label": "旁观者", "description": "不替代任何角色，只观察和推动"},
            {"id": "custom", "label": "自定义", "description": "自己写身份和已知信息"}
        ],
        "default_role": default_role,
        "scene": scene_name,
        "opening": opening,
        "suggested_actions": suggested_actions,
        "player_knows": player_knows
    });
    draft["meta"] = json!({
        "source_chars": source_chars,
        "read_chunks": read_chunks,
        "coverage": "single_chapter",
        "unit_count": outline_count,
        "character_count": characters.len(),
        "scene_count": scenes.len(),
        "world_entry_count": entries.len(),
        "review_count": review_count,
        "issue_count": issue_count,
        "max_chapter_chars": MAX_CHAPTER_CHARS,
        "worldbook_warnings": worldbook_warnings(&entries)
    });
}

pub(super) fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub(super) fn i64_field(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
    })
}

pub(super) fn normalize_draft(draft: &mut Value, fallback_title: &str) {
    normalize_value_text(draft);
    normalize_world_entries(draft);
    normalize_characters(draft);
    normalize_scenes(draft);
    if !draft.is_object() {
        *draft = json!({});
    }
    let title = string_field(draft, "title");
    if title.trim().is_empty() {
        draft["title"] = json!(fallback_title);
    }
    if !draft.get("world").map(Value::is_object).unwrap_or(false) {
        draft["world"] = json!({});
    }
    let book_name = draft
        .get("world")
        .and_then(|world| world.get("book_name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if book_name.is_empty() {
        draft["world"]["book_name"] = json!(string_field(draft, "title"));
    }
    if draft.get("logline").is_none() {
        draft["logline"] = json!("");
    }
    if draft.get("genre").is_none() {
        draft["genre"] = json!([]);
    }
}

pub(super) fn contains_placeholder(text: &str) -> bool {
    ["未载", "未详", "不详", "未说明", "不详述"]
        .iter()
        .any(|word| text.contains(word))
}

pub(crate) fn novel_issues(draft: &Value) -> Vec<String> {
    novel_issues_with_min(draft, 2)
}

pub(super) fn min_scenes_for_chars(chars: usize) -> usize {
    chars.div_ceil(7_000).clamp(2, 5)
}

pub(super) fn novel_issues_with_min(draft: &Value, min_scenes: usize) -> Vec<String> {
    let mut issues = Vec::new();
    let title = string_field(draft, "title");
    if title.trim().is_empty() {
        issues.push("缺书名".into());
    }
    let empty_world = Value::Null;
    let world = draft.get("world").unwrap_or(&empty_world);
    if string_field(world, "book_name").trim().is_empty() {
        issues.push("世界观缺书名".into());
    }
    let entries = array_field(world, "entries");
    if entries.len() < 5 {
        issues.push("世界书少于 5 条，文本世界容易只剩大纲".into());
    }
    if entries.len() > 24 {
        issues.push("世界书超过 24 条，先合并重复设定".into());
    }
    let mut constant_count = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        let content_chars = string_field(entry, "content").chars().count();
        if content_chars < 50 {
            issues.push(format!(
                "世界书第 {} 条正文太短，至少要能独立读懂",
                index + 1
            ));
        }
        if content_chars > 320 {
            issues.push(format!(
                "世界书第 {} 条正文超过 320 字，建议拆条",
                index + 1
            ));
        }
        let keys = entry_keys(entry);
        let constant = entry
            .get("constant")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if constant {
            constant_count += 1;
        }
        if keys.is_empty() && !constant {
            issues.push(format!("世界书第 {} 条没有触发词，也不是常驻", index + 1));
        }
        if !keys.is_empty() && keys.iter().all(|key| is_generic_world_key(key)) {
            issues.push(format!(
                "世界书第 {} 条只用了泛化触发词，容易误触发",
                index + 1
            ));
        }
    }
    if constant_count > 3 {
        issues.push(format!(
            "世界书常驻条目 {constant_count} 条，超过 3 条会挤占上下文"
        ));
    }

    let outline = array_field(draft, "outline");
    if outline.len() < 2 {
        issues.push("大纲少于 2 幕，主线立不住".into());
    }
    for (index, act) in outline.iter().enumerate() {
        if string_field(act, "summary").trim().is_empty() {
            issues.push(format!("大纲第 {} 幕缺摘要", index + 1));
        }
        if string_list(act, "beats").is_empty() {
            issues.push(format!("大纲第 {} 幕缺节拍", index + 1));
        }
    }

    let characters = array_field(draft, "characters");
    if characters.is_empty() {
        issues.push("没有角色".into());
    }
    let mut names = Vec::new();
    for character in characters {
        let name = string_field(character, "name");
        let label = if name.trim().is_empty() {
            "某个角色".to_string()
        } else {
            names.push(name.clone());
            name
        };
        if matches!(
            label.as_str(),
            "众猴"
                | "群猴"
                | "众仙"
                | "百官"
                | "士兵"
                | "众人"
                | "村民"
                | "百姓"
                | "群妖"
                | "妖怪"
                | "群众"
                | "众将"
                | "将士"
                | "路人"
        ) {
            issues.push(format!("角色「{label}」是群体，不是可独立扮演的人物"));
        }
        for (field, label_text) in [
            ("tagline", "一句话身份"),
            ("description", "身份/处境"),
            ("personality", "性格"),
            ("scenario", "入场场景"),
            ("first_mes", "开场白"),
        ] {
            if string_field(character, field).trim().is_empty() {
                issues.push(format!("{label}缺{label_text}"));
            }
        }
        let description = string_field(character, "description");
        if contains_placeholder(&description) {
            issues.push(format!("角色「{label}」用资料缺失占位，改成已知事实"));
        }
    }
    let unique: HashSet<&str> = names.iter().map(String::as_str).collect();
    if unique.len() != names.len() {
        issues.push("角色名有重复".into());
    }

    let scenes = array_field(draft, "scenes");
    if scenes.is_empty() {
        issues.push("没有可玩场景".into());
    }
    if scenes.len() < min_scenes {
        issues.push(format!(
            "场景只有 {} 个，原文跨度至少需要 {} 个，补上被跳过或收束的场景",
            scenes.len(),
            min_scenes
        ));
    }
    let known: HashSet<&str> = names.iter().map(String::as_str).collect();
    for (index, scene) in scenes.iter().enumerate() {
        let label = string_field(scene, "name");
        let label = if label.trim().is_empty() {
            format!("场景 {}", index + 1)
        } else {
            label
        };
        if string_field(scene, "scene").trim().is_empty() {
            issues.push(format!("{label}缺时间地点"));
        }
        if string_field(scene, "opening").trim().is_empty() {
            issues.push(format!("{label}缺开场"));
        }
        for field in ["scene", "opening"] {
            if contains_placeholder(&string_field(scene, field)) {
                issues.push(format!("{label}用资料缺失占位，改成已知事实"));
            }
        }
        let cast = string_list(scene, "cast");
        if cast.is_empty() {
            issues.push(format!("{label}没有 cast"));
        }
        for name in cast.iter() {
            if !known.contains(name.as_str()) {
                issues.push(format!("{label}的 cast「{name}」不在角色表里"));
            }
        }
        let speaker = string_field(scene, "speaker");
        if !speaker.trim().is_empty() && !cast.iter().any(|name| name == &speaker) {
            issues.push(format!("{label}的 speaker 不在 cast 里"));
        }
    }
    issues
}
