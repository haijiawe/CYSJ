// 从 lib.rs 拆出：深度提示、表情差分与角色卡解析。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

/// 角色卡自带的深度提示（character depth prompt / character note）。
/// 默认 depth 4、role system；在聊天历史末尾往前数 depth 条的位置插入。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DepthPrompt {
    pub prompt: String,
    pub depth: i64,
    pub role: String,
}

impl Default for DepthPrompt {
    fn default() -> Self {
        Self {
            prompt: String::new(),
            depth: 4,
            role: "system".into(),
        }
    }
}

impl DepthPrompt {
    pub fn normalized_depth(&self) -> usize {
        self.depth.max(0) as usize
    }

    pub fn normalized_role(&self) -> &str {
        match self.role.as_str() {
            "system" | "user" | "assistant" => self.role.as_str(),
            _ => "system",
        }
    }
}

/// 表情差分的固定情绪集合。id 会进文件名、API 和前端 `data-emotion`，
/// 因此只允许 ASCII 小写；新增只能往后加，不能改旧 id。
pub const EXPRESSION_EMOTIONS: [&str; 10] = [
    "neutral",
    "smile",
    "laugh",
    "shy",
    "sad",
    "angry",
    "surprised",
    "thinking",
    "sleepy",
    "smug",
];

pub fn expression_label(emotion: &str) -> &'static str {
    match emotion {
        "neutral" => "平静",
        "smile" => "微笑",
        "laugh" => "大笑",
        "shy" => "害羞",
        "sad" => "难过",
        "angry" => "生气",
        "surprised" => "惊讶",
        "thinking" => "思考",
        "sleepy" => "困倦",
        "smug" => "得意",
        _ => "未知",
    }
}

/// 给生图模型的英文表情描述；SVG 分支不依赖这段文本。
pub fn expression_prompt(emotion: &str) -> &'static str {
    match emotion {
        "neutral" => "calm neutral expression, relaxed eyes, small closed mouth",
        "smile" => "gentle warm smile, soft eyes, friendly",
        "laugh" => "laughing happily, closed happy eyes, open mouth",
        "shy" => "shy expression, blushing cheeks, averted gaze",
        "sad" => "sad expression, downturned brows, teary eyes",
        "angry" => "angry expression, furrowed brows, pouting frown",
        "surprised" => "surprised expression, wide eyes, small open mouth",
        "thinking" => "thinking expression, one eyebrow raised, looking aside",
        "sleepy" => "sleepy expression, half-closed eyes, small yawn",
        "smug" => "smug confident expression, half-lidded eyes, slight smirk",
        _ => "calm neutral expression",
    }
}

/// 一张已生成或上传的表情图标。`url` 为空表示这个情绪还没有图，
/// 前端仍然渲染占位卡，方便补生成。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ExpressionAsset {
    pub emotion: String,
    pub label: String,
    pub url: Option<String>,
    /// `svg` = 代码绘制，`image` = 本地/兼容生图模型，`upload` = 手动上传。
    pub source: String,
    pub updated_at_ms: u64,
}

/// 代码绘制 SVG 的配色。角色之间默认不同，但同一个角色重绘保持一致。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ExpressionPalette {
    pub hair: String,
    pub eye: String,
    pub skin: String,
    pub outfit: String,
    pub accent: String,
}

impl Default for ExpressionPalette {
    fn default() -> Self {
        Self {
            hair: "#f2a7c3".into(),
            eye: "#6ec8ff".into(),
            skin: "#ffe6d8".into(),
            outfit: "#3a3f5c".into(),
            accent: "#ff7aa2".into(),
        }
    }
}

fn expression_seed(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl ExpressionPalette {
    /// 根据角色 id 稳定挑一套二次元配色；同一个角色每次启动都一样。
    pub fn for_seed(seed: &str) -> Self {
        const HAIR: [&str; 8] = [
            "#f2a7c3", "#d9dee8", "#3a3a4a", "#f2d08a", "#8fb8e8", "#b79be8", "#b08062", "#9fe0c0",
        ];
        const EYE: [&str; 7] = [
            "#6ec8ff", "#ff9ab0", "#b78cff", "#f5c46b", "#6fe0b0", "#e85d75", "#8fa8ff",
        ];
        const OUTFIT: [&str; 6] = [
            "#3a3f5c", "#5a3f3a", "#2f5a52", "#5c4a68", "#6b2f3a", "#39465a",
        ];
        const ACCENT: [&str; 5] = ["#ff7aa2", "#7ad6ff", "#c39bff", "#ffc46b", "#7affc4"];
        let hash = expression_seed(seed) as usize;
        Self {
            hair: HAIR[hash % HAIR.len()].into(),
            eye: EYE[(hash / 7) % EYE.len()].into(),
            skin: "#ffe6d8".into(),
            outfit: OUTFIT[(hash / 13) % OUTFIT.len()].into(),
            accent: ACCENT[(hash / 29) % ACCENT.len()].into(),
        }
    }
}

/// 一个角色的整套表情。存 `characters/{id}.expressions.json`，与角色卡分开，
/// 避免频繁重绘把角色卡 JSON 写花。`items` 始终补齐 10 个情绪。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CharacterExpressions {
    pub character_id: String,
    pub style: String,
    /// `bob` / `long` / `twin`；只影响代码绘制 SVG 的发型轮廓。
    pub hair_style: String,
    pub palette: ExpressionPalette,
    pub items: Vec<ExpressionAsset>,
    pub updated_at_ms: u64,
}

impl Default for CharacterExpressions {
    fn default() -> Self {
        Self {
            character_id: String::new(),
            style: "anime-chibi".into(),
            hair_style: "bob".into(),
            palette: ExpressionPalette::default(),
            items: Vec::new(),
            updated_at_ms: 0,
        }
    }
}

impl CharacterExpressions {
    pub fn empty(character_id: &str) -> Self {
        let hash = expression_seed(character_id) as usize;
        let hair_styles = ["bob", "long", "twin"];
        Self {
            character_id: character_id.to_string(),
            style: "anime-chibi".into(),
            hair_style: hair_styles[hash % hair_styles.len()].into(),
            palette: ExpressionPalette::for_seed(character_id),
            items: Self::placeholder_items(),
            updated_at_ms: 0,
        }
    }

    fn placeholder_items() -> Vec<ExpressionAsset> {
        EXPRESSION_EMOTIONS
            .iter()
            .map(|emotion| ExpressionAsset {
                emotion: (*emotion).into(),
                label: expression_label(emotion).into(),
                url: None,
                source: String::new(),
                updated_at_ms: 0,
            })
            .collect()
    }

    /// 补齐缺的情绪、丢掉不认识的点、去掉重复项；旧文件升级后也能直接用。
    pub fn merged(&self) -> Self {
        let mut out = self.clone();
        out.style = if out.style.trim().is_empty() {
            "anime-chibi".into()
        } else {
            out.style.trim().to_string()
        };
        if !matches!(out.hair_style.as_str(), "bob" | "long" | "twin") {
            out.hair_style = "bob".into();
        }
        let mut merged = Vec::with_capacity(EXPRESSION_EMOTIONS.len());
        for emotion in EXPRESSION_EMOTIONS {
            let existing = out
                .items
                .iter()
                .find(|item| item.emotion == emotion && item.url.is_some());
            let item = existing.cloned().unwrap_or(ExpressionAsset {
                emotion: emotion.into(),
                label: expression_label(emotion).into(),
                url: None,
                source: String::new(),
                updated_at_ms: 0,
            });
            merged.push(ExpressionAsset {
                emotion: emotion.into(),
                label: expression_label(emotion).into(),
                ..item
            });
        }
        out.items = merged;
        out
    }

    pub fn asset(&self, emotion: &str) -> Option<&ExpressionAsset> {
        self.items
            .iter()
            .find(|item| item.emotion == emotion && item.url.is_some())
    }

    pub fn set_asset(&mut self, asset: ExpressionAsset) {
        if !EXPRESSION_EMOTIONS.contains(&asset.emotion.as_str()) {
            return;
        }
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| item.emotion == asset.emotion)
        {
            *existing = asset;
        } else {
            self.items.push(asset);
        }
        self.items = self.merged().items;
    }
}

/// 角色卡。`id` 是本地文件标识（角色图片文件名去掉扩展名），不写进卡片 JSON。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CharacterCard {
    pub id: String,
    pub name: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub first_mes: String,
    pub mes_example: String,
    pub creator_notes: String,
    pub system_prompt: String,
    pub post_history_instructions: String,
    /// 角色卡 v2 `data.extensions.depth_prompt`：角色自己的深度提示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_prompt: Option<DepthPrompt>,
    pub alternate_greetings: Vec<String>,
    /// 只用于群聊开场白；单聊不会使用。
    pub group_only_greetings: Vec<String>,
    /// 角色卡 `extensions.regex_scripts`：只在该角色参与生成时执行。
    pub regex_scripts: Vec<CharacterRegexScript>,
    pub tags: Vec<String>,
    pub creator: String,
    pub character_version: String,
    /// 角色卡 v2 内嵌世界书（`data.character_book`）。原样保留，导入时转成
    /// [`WorldInfoEntry`] 参与提示词编译。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_book: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// OpenAI 兼容 TTS 的音色名；为空时使用服务端全局音色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// 原样保留未识别字段，导出时不丢作者信息。
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub raw: Value,
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn arr(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_depth_prompt(data: &Value) -> Option<DepthPrompt> {
    let raw = data
        .get("extensions")
        .and_then(|extensions| extensions.get("depth_prompt"))?;
    let prompt = raw
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if prompt.is_empty() {
        return None;
    }
    let mut parsed = DepthPrompt {
        prompt,
        depth: raw.get("depth").and_then(Value::as_i64).unwrap_or(4),
        role: raw
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("system")
            .to_string(),
    };
    if !matches!(parsed.role.as_str(), "system" | "user" | "assistant") {
        parsed.role = "system".into();
    }
    Some(parsed)
}

fn parse_group_only_greetings(data: &Value) -> Vec<String> {
    arr(data, "group_only_greetings")
}

fn parse_regex_scripts(data: &Value) -> Vec<CharacterRegexScript> {
    data.get("extensions")
        .and_then(|extensions| extensions.get("regex_scripts"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let find = item
                        .get("findRegex")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    if find.is_empty() {
                        return None;
                    }
                    let placement = item
                        .get("placement")
                        .and_then(Value::as_array)
                        .map(|values| values.iter().filter_map(Value::as_i64).collect())
                        .unwrap_or_default();
                    let depth_of = |key: &str| {
                        item.get(key).and_then(|value| {
                            value.as_i64().or_else(|| {
                                value.as_str().and_then(|text| text.trim().parse().ok())
                            })
                        })
                    };
                    Some(CharacterRegexScript {
                        id: item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        name: item
                            .get("scriptName")
                            .and_then(Value::as_str)
                            .unwrap_or("regex")
                            .to_string(),
                        find,
                        replace: item
                            .get("replaceString")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        placement,
                        enabled: !item
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        prompt_only: item
                            .get("promptOnly")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        min_depth: depth_of("minDepth"),
                        max_depth: depth_of("maxDepth"),
                        run_on_edit: item
                            .get("runOnEdit")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 离线情绪推断：强特征优先，同一句里命中次数越多分数越高。
/// 这不是语义理解，但能把服务端看到的结果稳定写进消息 `extra`，
/// 避免同一句话在不同客户端得到不同表情。
pub fn infer_emotion(text: &str) -> &'static str {
    const RULES: &[(&str, i32, &[&str])] = &[
        (
            "laugh",
            5,
            &[
                "哈哈",
                "笑死",
                "捧腹",
                "大笑",
                "笑出声",
                "前仰后合",
                "lol",
                "lmao",
                "www",
            ],
        ),
        (
            "smile",
            3,
            &[
                "微笑",
                "笑意",
                "轻笑",
                "嘴角",
                "笑了笑",
                "莞尔",
                "smile",
                "grin",
            ],
        ),
        (
            "shy",
            4,
            &[
                "脸红",
                "害羞",
                "羞红",
                "别过脸",
                "耳根",
                "不好意思",
                "blush",
                "shy",
            ],
        ),
        (
            "sad",
            4,
            &[
                "哭",
                "泪",
                "难过",
                "悲伤",
                "失落",
                "叹",
                "垂下眼",
                "哽咽",
                "抽泣",
                "sad",
                "tear",
                "cry",
            ],
        ),
        (
            "angry",
            4,
            &[
                "怒", "生气", "咬牙", "皱眉", "混蛋", "滚开", "恼火", "气愤", "angry", "mad",
                "furious",
            ],
        ),
        (
            "surprised",
            4,
            &[
                "惊",
                "愣",
                "瞪大",
                "竟然",
                "居然",
                "诧异",
                "震惊",
                "意想不到",
                "surprise",
                "shock",
                "what",
            ],
        ),
        (
            "sleepy",
            4,
            &[
                "困",
                "睡意",
                "打哈欠",
                "哈欠",
                "慵懒",
                "迷迷糊糊",
                "sleepy",
                "yawn",
                "drowsy",
            ],
        ),
        (
            "smug",
            4,
            &[
                "哼", "得意", "挑眉", "玩味", "勾唇", "坏笑", "嗤笑", "smirk", "smug",
            ],
        ),
        (
            "thinking",
            3,
            &[
                "沉吟",
                "沉思",
                "思索",
                "思考",
                "疑惑",
                "歪头",
                "托腮",
                "想了想",
                "大概",
                "也许",
                "hmm",
                "think",
            ],
        ),
        ("angry", 2, &["闭嘴", "少来", "别碰", "可恶"]),
        ("sad", 2, &["对不起", "抱歉", "遗憾"]),
        ("smile", 1, &["谢谢", "欢迎", "很高兴", "喜欢"]),
    ];
    let value = text.to_lowercase();
    if value.trim().is_empty() {
        return "neutral";
    }
    let mut best = "neutral";
    let mut best_score = 0.0;
    for (emotion, weight, needles) in RULES {
        let hits: usize = needles
            .iter()
            .map(|needle| value.matches(needle).count())
            .sum();
        if hits == 0 {
            continue;
        }
        let score = f64::from(*weight) + (hits.saturating_sub(1).min(2) as f64) * 0.5;
        if score > best_score {
            best = emotion;
            best_score = score;
        }
    }
    best
}

impl CharacterCard {
    /// 兼容两种格式：v2 的 `{spec, data}`，以及旧版平铺字段。
    pub fn from_card_json(value: &Value) -> Self {
        let data = value.get("data").filter(|d| d.is_object()).unwrap_or(value);
        let mut card = Self {
            name: s(data, "name"),
            description: s(data, "description"),
            personality: s(data, "personality"),
            scenario: s(data, "scenario"),
            first_mes: s(data, "first_mes"),
            mes_example: s(data, "mes_example"),
            creator_notes: s(data, "creator_notes"),
            system_prompt: s(data, "system_prompt"),
            post_history_instructions: s(data, "post_history_instructions"),
            depth_prompt: parse_depth_prompt(data),
            alternate_greetings: arr(data, "alternate_greetings"),
            group_only_greetings: parse_group_only_greetings(data),
            regex_scripts: parse_regex_scripts(data),
            tags: arr(data, "tags"),
            creator: s(data, "creator"),
            character_version: s(data, "character_version"),
            character_book: data
                .get("character_book")
                .filter(|v| v.is_object())
                .cloned(),
            voice: data
                .get("extensions")
                .and_then(|extensions| extensions.get("dimworld_voice"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|voice| !voice.is_empty())
                .map(ToString::to_string),
            raw: value.clone(),
            ..Default::default()
        };
        card.normalize();
        card
    }

    fn normalize(&mut self) {
        if self.name.trim().is_empty() {
            self.name = "Unnamed".to_string();
        }
    }

    /// 导出为角色卡 v2（通用格式）。
    pub fn to_card_json(&self) -> Value {
        let mut extensions = self
            .raw
            .get("data")
            .and_then(|data| data.get("extensions"))
            .filter(|extensions| extensions.is_object())
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(depth) = &self.depth_prompt {
            extensions["depth_prompt"] = serde_json::json!({
                "prompt": depth.prompt,
                "depth": depth.depth,
                "role": depth.role,
            });
        }
        if let Some(voice) = &self.voice {
            extensions["dimworld_voice"] = Value::String(voice.clone());
        }
        if !self.regex_scripts.is_empty() {
            extensions["regex_scripts"] = Value::Array(
                self.regex_scripts
                    .iter()
                    .map(|script| {
                        serde_json::json!({
                            "id": script.id,
                            "scriptName": script.name,
                            "findRegex": script.find,
                            "replaceString": script.replace,
                            "trimStrings": [],
                            "placement": script.placement,
                            "disabled": !script.enabled,
                            "markdownOnly": false,
                            "promptOnly": script.prompt_only,
                            "runOnEdit": script.run_on_edit,
                            "minDepth": script.min_depth,
                            "maxDepth": script.max_depth,
                            "substituteRegex": 0
                        })
                    })
                    .collect(),
            );
        }

        let mut data = serde_json::json!({
            "name": self.name,
            "description": self.description,
            "personality": self.personality,
            "scenario": self.scenario,
            "first_mes": self.first_mes,
            "mes_example": self.mes_example,
            "creator_notes": self.creator_notes,
            "system_prompt": self.system_prompt,
            "post_history_instructions": self.post_history_instructions,
            "alternate_greetings": self.alternate_greetings,
            "group_only_greetings": self.group_only_greetings,
            "tags": self.tags,
            "creator": self.creator,
            "character_version": self.character_version,
            "extensions": extensions
        });
        if let Some(book) = &self.character_book {
            data["character_book"] = book.clone();
        }
        serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": data
        })
    }

    /// 把角色卡内嵌的 `data.character_book` 转成统一的世界书条目。
    ///
    /// 角色卡 v2 的字段名与独立世界书不同（`keys` / `insertion_order` /
    /// `enabled` / `position` 字符串），这里做一次归一化，后续扫描和注入
    /// 就与 `worlds/*.json` 走同一条路径。
    pub fn character_book_entries(&self) -> Vec<WorldInfoEntry> {
        let Some(book) = self.character_book.as_ref() else {
            return Vec::new();
        };
        let Some(entries) = book.get("entries").and_then(Value::as_array) else {
            return Vec::new();
        };

        entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let mut key = arr(entry, "keys");
                if key.is_empty() {
                    key = arr(entry, "key");
                }
                let content = s(entry, "content");
                if key.is_empty() || content.trim().is_empty() {
                    return None;
                }
                let position = match entry.get("position") {
                    Some(Value::String(p)) if p == "after_char" => serde_json::json!(1),
                    Some(Value::String(_)) => serde_json::json!(0),
                    Some(Value::Number(n)) => Value::Number(n.clone()),
                    _ => serde_json::json!(0),
                };
                Some(WorldInfoEntry {
                    uid: entry
                        .get("id")
                        .and_then(Value::as_u64)
                        .unwrap_or(index as u64),
                    key,
                    keysecondary: arr(entry, "secondary_keys"),
                    comment: s(entry, "comment"),
                    content,
                    constant: entry
                        .get("constant")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    selective: entry
                        .get("selective")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    order: entry
                        .get("insertion_order")
                        .and_then(Value::as_i64)
                        .unwrap_or(100),
                    position,
                    disable: !entry
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    ignore_budget: entry
                        .get("ignoreBudget")
                        .and_then(Value::as_bool)
                        .or_else(|| {
                            entry
                                .get("extensions")
                                .and_then(|v| v.get("ignore_budget"))
                                .and_then(Value::as_bool)
                        })
                        .unwrap_or(false),
                    ..Default::default()
                })
            })
            .collect()
    }

    /// 系统提示：角色卡自带优先，否则用预设。
    pub fn effective_system_prompt(&self, preset_prompt: &str) -> String {
        if self.system_prompt.trim().is_empty() {
            preset_prompt.to_string()
        } else {
            self.system_prompt.clone()
        }
    }

    /// Post-History Instructions：角色卡非空时优先，否则用预设。
    pub fn effective_post_history_instructions(&self, preset_prompt: &str) -> String {
        if self.post_history_instructions.trim().is_empty() {
            preset_prompt.to_string()
        } else {
            self.post_history_instructions.clone()
        }
    }
}
