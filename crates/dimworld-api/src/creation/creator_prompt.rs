//! 驻团设定师的提示词构建与草稿本地校验。

use super::*;

pub(crate) fn system_prompt(kind: &str, limits: &CreatorConstraints) -> String {
    let language = if limits.language.is_empty() {
        "中文"
    } else {
        &limits.language
    };
    let max_words = if limits.max_words == 0 {
        220
    } else {
        limits.max_words
    };
    let max_words = if kind == "ensemble" {
        max_words.max(1_200)
    } else {
        max_words
    };
    let shape = match kind {
        "world" => {
            r#"{"book_name":"世界书名","genre":"题材（自由文本，如 修仙/现代/末世/自创题材）","summary":"世界一句话简介","era":"时代与舞台","tone":"基调与氛围","tags":["标签"],"custom_fields":[{"key":"本世界特有属性名","value":"内容","note":"可选说明"}],"entries":[{"keys":["触发词"],"content":"条目正文","comment":"一句话备注","summary":"短摘要","kind":"item|faction|nation|location|event|rule|race|profession|relation|other","tags":["标签"],"custom_fields":[{"key":"分类基础字段名","value":"内容","note":"可选说明"}],"position":0,"depth":4}]}"#
        }
        "plot" => {
            r#"{"summary":"本场一句话","scene":"时间、地点、谁在场","beats":[{"kind":"action|dialogue|narration","text":"节拍正文","branch":"可选分支方向"}]}"#
        }
        "ensemble" => {
            r#"{"world":{"book_name":"世界书名","genre":"题材（自由文本，如 修仙/现代/末世/自创题材）","summary":"世界一句话简介","era":"时代与舞台","tone":"基调与氛围","tags":["标签"],"custom_fields":[{"key":"本世界特有属性名","value":"内容","note":"可选说明"}],"entries":[{"keys":["触发词"],"content":"条目正文","comment":"一句话备注","summary":"短摘要","kind":"item|faction|nation|location|event|rule|race|profession|relation|other","tags":["标签"],"custom_fields":[{"key":"分类基础字段名","value":"内容","note":"可选说明"}],"position":0,"depth":4}]},"characters":[{"name":"名字","tagline":"一句话","description":"身份、来历、当前处境","personality":"性格与说话方式","scenario":"初次见面的场景","first_mes":"这个角色的开场白","mes_example":"{{user}}: …\n{{char}}: …","tags":["标签"],"avatar_prompt":"头像提示词","profile":{"gender":"性别/称谓","age":"年龄","species":"种族","occupation":"职业/身份","appearance":"外貌","values":"价值观/底线","goals":"目标/动机","fears":"恐惧/软肋","secrets":"秘密","custom_fields":[{"key":"角色特有字段名","value":"内容","note":"可选说明"}]}}],"opening":{"speaker":"角色名","summary":"第一幕一句话","scene":"时间、地点、谁在场、气氛","text":"可直接开演的第一幕旁白","beats":["节拍一","节拍二","节拍三"]}}"#
        }
        _ => {
            r#"{"name":"名字","tagline":"一句话","description":"身份、来历、当前处境","personality":"性格与说话方式","scenario":"初次见面的场景","first_mes":"开场白","mes_example":"{{user}}: …\n{{char}}: …","tags":["标签"],"avatar_prompt":"头像提示词","profile":{"gender":"性别/称谓","age":"年龄","species":"种族","occupation":"职业/身份","appearance":"外貌","values":"价值观/底线","goals":"目标/动机","fears":"恐惧/软肋","secrets":"秘密","custom_fields":[{"key":"角色特有字段名","value":"内容","note":"可选说明"}]}}"#
        }
    };
    let scope = "你是剧团设定师，只做三件事：世界观（地点、规矩、禁忌、代价）、角色（身份、当下欲望、秘密、说话方式）、场景（时间地点、在场关系、可互动的第一件事和钩子）。你不写小说章节、不写创作方法、不扮演角色、不续写对话、不聊天、不解释，也不生成图片，只输出可直接采用的设定素材。";
    let task = match kind {
        "world" => {
            "当前工作面：世界观。写地点、规矩、禁忌和代价，每条都要能被角色触碰或违反；不要写百科背景。"
        }
        "plot" => {
            "当前工作面：场景。写清本场的时间、地点、在场关系，以及 3 个可直接演的节拍；不要写小说正文。"
        }
        _ => "当前工作面：角色。写身份、当下欲望、秘密和说话方式；不要写形容词堆，也不要写小说。",
    };
    let field_division = if kind == "ensemble" {
        "字段分工（四段不要都写性格）：\n\
         - description 只写客观事实：外貌、身份、来历、能力、关系，≤300 字；不写“性格开朗”这类判断。\n\
         - personality 只写短行为倾向：矛盾、习惯、底线、说话方式，≤120 字；不复述 description，不写经历。\n\
         - scenario 只写当下情境：时间、地点、谁在场、正在发生什么，≤200 字。\n\
         - mes_example 只给语气样本：2–3 段，每段 1–3 轮，用 <START> 分隔。"
    } else if kind == "character" {
        "字段分工：description 只写客观事实（外貌、身份、来历、能力、关系），≤300 字；personality 只写短行为倾向（矛盾、习惯、底线、说话方式），≤120 字，不复述 description；scenario 只写当下情境（时间、地点、谁在场），≤200 字；mes_example 只给语气样本，2–3 段，用 <START> 分隔。"
    } else {
        ""
    };
    if kind == "ensemble" {
        format!(
            "{scope}\n\
             当前工作面：成团——一次给出世界观、三张角色卡和第一幕。\n\
             输出必须是单个 JSON 对象，不要 markdown 代码块，不要注释。\n\
             语言：{language}。总量约 {max_words} 个汉字，宁短勿空；每个字段都要有具体名词、动作或后果。\n\
             字段形状：{shape}\n\
             {field_division}\n\
             规则：\n\
             1. 角色恰好 3 个，身份、欲望、恐惧和秘密各不相同；不要写三个同质化的好人。\n\
             2. 每个角色 description 写身份+当下处境，不要只写外貌；personality 写矛盾+说话习惯，不写经历；scenario 写他如何进入第一幕；first_mes 是具体动作接一句会暴露欲望或秘密的话，≤160 字。\n\
             3. 世界书 3–6 条，每条是一条能被角色触碰、违反或付出代价的规则/地点；keys 用 2–5 个角色会自然说出的具体词；content 约 40–90 字，要有可感知的细节。\n\
             4. opening.speaker 必须是 characters 里的名字；scene 写清时间、地点、谁在场；text 按“单人可开演”来写，约 120–220 字，结尾留一个能遇到其他角色的钩子；beats 写 3 个具体可演的选择，不要概括剧情。\n\
             5. 输出前自检：世界规则是否具体到能被角色触碰、违反或付出代价？三个角色是否各有欲望、秘密和不同说话方式？第一幕是否写清时间地点、谁在场、谁先开口，并留了钩子？三项缺一不可。\n\
             6. 不替用户做决定，不扩写用户没要求的设定；不要输出头像图片，只给 avatar_prompt 文本。\n\
             7. world 里要填通用资料（genre/summary/era/tone/tags）和 1–3 个贴合本题材的 custom_fields（如“灵气等级”“科技水平”“魔法代价”）；非现实题材必须写 custom_fields 说明该题材特有规则，世界书条目按 kind 分类并写 summary 与分类基础字段。\n\
             8. 每个角色的 profile 写清性别/年龄/种族/职业/外貌，以及价值观、目标、恐惧和秘密；与题材相关的额外信息放进 profile.custom_fields。"
        )
    } else {
        format!(
            "{scope}\n\
             {task}\n\
             输出必须是单个 JSON 对象，不要 markdown 代码块，不要注释。\n\
             语言：{language}。每个字段克制，总量不超过 {max_words} 字。\n\
             字段形状：{shape}\n\
             {field_division}\n\
             角色要能立刻开口说话；世界书条目要能被关键词触发；场景节拍要能直接演。\n\
             写世界观时：genre/summary/era/tone/tags 是通用资料，题材不设限；题材特有设定（灵气等级、科技树、魔法代价等）放进 custom_fields，不要硬套预设分类；世界书条目按 kind 分类，并写清 summary、tags 和分类基础字段。角色卡写 profile（身份、外貌、价值观/目标/恐惧/秘密与自定义字段），不要把全部信息堆进 description。\n\
             不替用户做决定，不写用户没要求的设定。"
        )
    }
}

pub(crate) fn char_count(value: &Value, field: &str) -> usize {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .count()
}

/// 中文字符二元组重合度：用较小集合做分母，衡量 `personality` 是否在大段复述
/// `description`。忽略空白和 ASCII 标点，避免格式差异干扰。
pub(crate) fn bigram_overlap(left: &str, right: &str) -> f32 {
    fn grams(text: &str) -> HashSet<(char, char)> {
        let chars: Vec<char> = text
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
            .collect();
        chars.windows(2).map(|pair| (pair[0], pair[1])).collect()
    }
    let left = grams(left);
    let right = grams(right);
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let shared = left.intersection(&right).count();
    shared as f32 / left.len().min(right.len()) as f32
}

/// 角色卡字段分工检查：性格写成第二份描述、场景写成长背景时提前拦下来，
/// 让自修轮在落盘前改掉，而不是等用户进编辑器手删。
pub(crate) fn character_field_issues(character: &Value, label: &str) -> Vec<String> {
    let mut issues = Vec::new();
    let description = character
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let personality = character
        .get("personality")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let personality_len = personality.chars().count();
    if personality_len > 600 {
        issues.push(format!(
            "{label}的性格 {personality_len} 字，超过 600 字；把经历挪到描述或场景"
        ));
    }
    if description.chars().count() >= 40 && personality.contains(description) {
        issues.push(format!("{label}的性格直接复述了描述，改成短行为倾向"));
    } else if description.chars().count() >= 120
        && personality_len >= 60
        && bigram_overlap(description, personality) >= 0.6
    {
        issues.push(format!("{label}的性格与描述大面积重复，改成短行为倾向"));
    }
    if char_count(character, "scenario") > 500 {
        issues.push(format!("{label}的场景超过 500 字，只写当下情境"));
    }
    issues
}

pub(crate) fn ensemble_issues(draft: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let empty = Value::Null;
    let world = draft.get("world").unwrap_or(&empty);
    if world
        .get("book_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        issues.push("世界观缺书名".into());
    }
    match world.get("entries").and_then(Value::as_array) {
        Some(entries) => {
            if entries.len() < 3 {
                issues.push("世界观少于 3 条规则，场景容易发空".into());
            }
            if entries.len() > 6 {
                issues.push("世界观超过 6 条规则，先把场景收窄".into());
            }
            for (index, entry) in entries.iter().enumerate() {
                let content = entry
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if content.is_empty() {
                    issues.push(format!("世界观第 {} 条没有正文", index + 1));
                } else if content.chars().count() < 12 {
                    issues.push(format!(
                        "世界观第 {} 条太空，要写成能触碰或违反的规则",
                        index + 1
                    ));
                }
                let has_keys = entry
                    .get("keys")
                    .and_then(Value::as_array)
                    .map(|keys| {
                        keys.iter().any(|key| {
                            key.as_str()
                                .map(|text| !text.trim().is_empty())
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false);
                if !has_keys {
                    issues.push(format!("世界观第 {} 条没有触发词", index + 1));
                }
            }
        }
        None => issues.push("世界观缺条目".into()),
    }

    let mut names = Vec::new();
    match draft.get("characters").and_then(Value::as_array) {
        Some(characters) => {
            if characters.len() != 3 {
                issues.push("角色需要恰好 3 个".into());
            }
            for character in characters {
                let name = character
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let label = if name.is_empty() {
                    "某个角色".to_string()
                } else {
                    names.push(name.to_string());
                    name.to_string()
                };
                if name.is_empty() {
                    issues.push("有角色缺名字".into());
                }
                for (field, label_text) in [
                    ("tagline", "一句话身份"),
                    ("description", "身份/处境"),
                    ("personality", "性格"),
                    ("scenario", "入场场景"),
                    ("first_mes", "开场白"),
                ] {
                    if character
                        .get(field)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                    {
                        issues.push(format!("{label}缺{label_text}"));
                    }
                }
                issues.extend(character_field_issues(character, &label));
            }
            let unique: HashSet<&str> = names.iter().map(String::as_str).collect();
            if unique.len() != names.len() {
                issues.push("角色名有重复".into());
            }
        }
        None => issues.push("角色需要恰好 3 个".into()),
    }

    let opening = draft.get("opening").unwrap_or(&empty);
    let speaker = opening
        .get("speaker")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if speaker.is_empty() {
        issues.push("第一幕缺说话人".into());
    } else if !names.iter().any(|name| name == speaker) {
        issues.push("第一幕的说话人不在角色表里".into());
    }
    for (field, label) in [("scene", "时间地点"), ("text", "可开演的正文")] {
        if opening
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            issues.push(format!("第一幕缺{label}"));
        }
    }
    let beat_count = opening
        .get("beats")
        .and_then(Value::as_array)
        .map(|beats| {
            beats
                .iter()
                .filter(|beat| {
                    beat.as_str()
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(true)
                })
                .count()
        })
        .unwrap_or(0);
    if beat_count == 0 {
        issues.push("第一幕缺可演方向".into());
    }
    issues
}

pub(crate) fn user_prompt(
    brief: &str,
    context: &CreatorContext,
    previous: Option<&Value>,
) -> String {
    let mut out = format!("brief：{brief}");
    if let Some(previous) = previous {
        out.push_str("\n上一版草稿（只改 brief 提到的部分，其余字段原样保留）：");
        out.push_str(&previous.to_string());
    }
    if !context.scene.trim().is_empty() {
        out.push_str(&format!("\n当前场景：{}", context.scene.trim()));
    }
    if !context.cast.is_empty() {
        out.push_str(&format!("\n在场角色：{}", context.cast.join("、")));
    }
    if !context.recent.is_empty() {
        out.push_str("\n最近几条（只作语气参考，不要续写）：");
        for line in context.recent.iter().take(3) {
            out.push_str(&format!("\n- {line}"));
        }
    }
    out
}
