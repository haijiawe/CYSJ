//! 领域层：只放类型和纯规则，不做 IO。
//!
//! 这一层的字段名刻意沿用社区通用的磁盘格式（角色卡 v2、聊天消息、
//! 世界书条目），因为“能被旧数据导入”是复刻的第一优先级。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
                            "promptOnly": false,
                            "runOnEdit": false,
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

/// 一条聊天消息。字段与聊天 `.jsonl` 的行一一对应。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChatMessage {
    pub name: String,
    pub is_user: bool,
    pub is_system: bool,
    pub send_date: Value,
    pub mes: String,
    pub extra: Value,
    pub swipes: Vec<String>,
    pub swipe_id: usize,
    pub swipe_info: Vec<Value>,
}

impl ChatMessage {
    pub fn user(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            is_user: true,
            mes: text.into(),
            ..Default::default()
        }
    }

    pub fn assistant(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            mes: text.into(),
            ..Default::default()
        }
    }

    /// `/sys` 或旁白：显示在聊天里，并以 system 角色进入后续上下文。
    pub fn system(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            is_system: true,
            mes: text.into(),
            ..Default::default()
        }
    }

    /// 隐藏消息：仍保留在聊天文件里，但不再进入 prompt，也不显示正文。
    pub fn is_hidden(&self) -> bool {
        self.extra
            .get("dimworld_hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            if hidden {
                obj.insert("dimworld_hidden".into(), Value::Bool(true));
            } else {
                obj.remove("dimworld_hidden");
            }
        }
    }

    /// 模型返回的推理文本；为空时不显示。
    pub fn reasoning(&self) -> Option<&str> {
        self.extra
            .get("dimworld_reasoning")
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
    }

    pub fn set_reasoning(&mut self, reasoning: impl Into<String>) {
        let reasoning = reasoning.into();
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            if reasoning.trim().is_empty() {
                obj.remove("dimworld_reasoning");
            } else {
                obj.insert("dimworld_reasoning".into(), Value::String(reasoning));
            }
        }
    }

    /// 当前选中 swipe 的文本；没有 swipe 时退回 `mes`。
    pub fn active_text(&self) -> &str {
        self.swipes
            .get(self.swipe_id)
            .map(String::as_str)
            .unwrap_or(&self.mes)
    }

    /// 服务端把本轮表情写进消息，前端优先读这个字段，读不到才走关键词推断。
    pub fn set_emotion(&mut self, emotion: &str) {
        if !EXPRESSION_EMOTIONS.contains(&emotion) {
            return;
        }
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert(
                "dimworld_emotion".into(),
                Value::String(emotion.to_string()),
            );
        }
    }

    pub fn emotion(&self) -> Option<&str> {
        self.extra
            .get("dimworld_emotion")
            .and_then(Value::as_str)
            .filter(|emotion| EXPRESSION_EMOTIONS.contains(emotion))
    }

    pub fn set_emotion_from_text(&mut self) {
        let emotion = infer_emotion(self.active_text());
        self.set_emotion(emotion);
    }

    /// 群聊里记录稳定的角色 id，避免角色改名后记忆归错人。
    pub fn set_speaker_id(&mut self, speaker_id: &str) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert("speaker_id".into(), Value::String(speaker_id.to_string()));
        }
    }

    pub fn speaker_id(&self) -> Option<&str> {
        self.extra.get("speaker_id").and_then(Value::as_str)
    }

    /// 群聊消息可见性。`public` 对所有成员可见；`private` 只对 `visible_to` 里的角色可见。
    pub fn set_visibility(&mut self, private: bool, visible_to: &[String]) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert(
                "visibility".into(),
                Value::String(if private { "private" } else { "public" }.into()),
            );
            if private {
                obj.insert(
                    "visible_to".into(),
                    Value::Array(
                        visible_to
                            .iter()
                            .map(|id| Value::String(id.clone()))
                            .collect(),
                    ),
                );
            } else {
                obj.remove("visible_to");
            }
        }
    }

    /// 当前群成员能不能看到这条消息。旧消息没有可见性字段，按公开处理。
    pub fn is_visible_to(&self, actor_id: &str) -> bool {
        if self
            .extra
            .get("visibility")
            .and_then(Value::as_str)
            .is_none_or(|v| v == "public")
        {
            return true;
        }
        self.extra
            .get("visible_to")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(actor_id)))
    }
}

/// 一轮群聊的发言记录：谁开口、谁让话。存在 header 里，不混进聊天正文。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct FloorEvent {
    pub turn: usize,
    pub baton: String,
    pub spoke: Vec<String>,
    pub passed: Vec<String>,
}

/// 当前场景的可编辑快照。存在 chat header 里，跟着分支/导出一起走。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct SceneState {
    /// 故事内天数，可带小数；`None` 表示还没定。
    pub day: Option<f64>,
    pub time_of_day: String,
    pub location: String,
    /// 在场角色 id；群聊里用来对照导演 present。
    pub present: Vec<String>,
    pub recent_events: Vec<String>,
    pub notes: String,
    /// 与本场状态绑定的场景图；由服务端生成或后台写入，不参与提示词。
    pub image_url: Option<String>,
    pub updated_at_ms: u64,
}

impl SceneState {
    pub fn is_empty(&self) -> bool {
        self.day.is_none()
            && self.time_of_day.trim().is_empty()
            && self.location.trim().is_empty()
            && self.present.is_empty()
            && self
                .recent_events
                .iter()
                .all(|event| event.trim().is_empty())
            && self.notes.trim().is_empty()
    }

    /// 生成时注入系统提示词的紧凑文本。空状态返回空串。
    pub fn render(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        let day = self
            .day
            .map(|day| {
                if (day.fract()).abs() < f64::EPSILON {
                    format!("第 {} 天", day as i64)
                } else {
                    format!("第 {day} 天")
                }
            })
            .unwrap_or_default();
        let when = [day, self.time_of_day.trim().to_string()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !when.is_empty() {
            lines.push(format!("时间：{when}"));
        }
        if !self.location.trim().is_empty() {
            lines.push(format!("地点：{}", self.location.trim()));
        }
        if !self.present.is_empty() {
            lines.push(format!("在场：{}", self.present.join("、")));
        }
        let events = self
            .recent_events
            .iter()
            .map(|event| event.trim())
            .filter(|event| !event.is_empty())
            .collect::<Vec<_>>();
        if !events.is_empty() {
            lines.push("最近发生：".into());
            lines.extend(events.into_iter().map(|event| format!("- {event}")));
        }
        if !self.notes.trim().is_empty() {
            lines.push(format!("补充：{}", self.notes.trim()));
        }
        lines.join("\n")
    }
}

/// 角色对另一个角色的认知。`actor_id` 是持有认知的人，`target_id` 是被认知的人。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ActorBelief {
    pub actor_id: String,
    pub target_id: String,
    /// 自由文本，例如“戒备但愿意合作”。
    pub attitude: String,
    /// -100（敌意）到 100（完全信任）。
    pub trust: i32,
    /// 这个角色认为对方知道的事实。
    pub knows: Vec<String>,
    pub notes: String,
}

impl ActorBelief {
    pub fn is_empty(&self) -> bool {
        self.actor_id.trim().is_empty() && self.target_id.trim().is_empty()
    }

    pub fn render(&self) -> String {
        let mut parts = Vec::new();
        if !self.attitude.trim().is_empty() {
            parts.push(format!("态度：{}", self.attitude.trim()));
        }
        parts.push(format!("信任：{}/100", self.trust.clamp(-100, 100)));
        let knows = self
            .knows
            .iter()
            .map(|fact| fact.trim())
            .filter(|fact| !fact.is_empty())
            .collect::<Vec<_>>();
        if !knows.is_empty() {
            parts.push(format!("你认为对方知道：{}", knows.join("；")));
        }
        if !self.notes.trim().is_empty() {
            parts.push(format!("备注：{}", self.notes.trim()));
        }
        format!("对 {}：{}", self.target_id.trim(), parts.join("；"))
    }
}

/// 聊天文件：首行 header（chat_metadata 等），后续每行一条消息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatFile {
    pub header: Value,
    pub messages: Vec<ChatMessage>,
    /// 只在编译时使用：调用方把历史截断做 regenerate 时，仍按原聊天长度
    /// 评估世界书计时。不会写入 JSONL，也不参与 API 序列化。
    #[serde(skip)]
    pub timing_len_hint: Option<usize>,
}

// ---------------------------------------------------------------------------
// 记忆：作用域、记录、命中结果
// ---------------------------------------------------------------------------

/// 记忆库的归属范围。一个角色/群可以有多层记忆，但每条记录只属于一个 scope。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MemoryScope {
    #[default]
    Global,
    Character {
        character_id: String,
    },
    Chat {
        character_id: String,
        chat_id: String,
    },
    Group {
        group_id: String,
    },
    GroupMember {
        group_id: String,
        character_id: String,
    },
    World {
        world_id: String,
    },
}

impl MemoryScope {
    /// 稳定、可读的 owner key，用于 API 过滤和 UI 展示。
    pub fn owner_key(&self) -> String {
        match self {
            Self::Global => "global".into(),
            Self::Character { character_id } => format!("character:{character_id}"),
            Self::Chat {
                character_id,
                chat_id,
            } => format!("chat:{character_id}/{chat_id}"),
            Self::Group { group_id } => format!("group:{group_id}"),
            Self::GroupMember {
                group_id,
                character_id,
            } => format!("group_member:{group_id}/{character_id}"),
            Self::World { world_id } => format!("world:{world_id}"),
        }
    }

    pub fn is_private(&self) -> bool {
        matches!(self, Self::GroupMember { .. })
    }

    pub fn character_id(&self) -> Option<&str> {
        match self {
            Self::Character { character_id }
            | Self::Chat { character_id, .. }
            | Self::GroupMember { character_id, .. } => Some(character_id),
            _ => None,
        }
    }

    pub fn group_id(&self) -> Option<&str> {
        match self {
            Self::Group { group_id } | Self::GroupMember { group_id, .. } => Some(group_id),
            _ => None,
        }
    }
}

/// 记忆的语义类型。类型不参与检索硬过滤，主要给 UI 分组和抽取提示词使用。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    #[default]
    Fact,
    Event,
    Relationship,
    Promise,
    Preference,
    Secret,
    WorldState,
    Summary,
}

impl MemoryKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Fact => "事实",
            Self::Event => "事件",
            Self::Relationship => "关系",
            Self::Promise => "承诺",
            Self::Preference => "偏好",
            Self::Secret => "秘密",
            Self::WorldState => "世界",
            Self::Summary => "摘要",
        }
    }
}

/// 记忆的访问边界。
///
/// `shared` 在所属 scope 内可见；`private` / `character_only` 只对
/// `visible_to` 里的角色开放（列表为空时退回 scope 的所属角色）；
/// `faction` 对 `visible_to` 里的阵营或角色开放。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryVisibility {
    #[default]
    Shared,
    Private,
    Faction,
    CharacterOnly,
}

impl MemoryVisibility {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Private => "private",
            Self::Faction => "faction",
            Self::CharacterOnly => "character_only",
        }
    }

    pub fn is_restricted(self) -> bool {
        !matches!(self, Self::Shared)
    }
}

/// 记忆来源，方便 UI 跳回原消息，也方便删除聊天时做清理。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MemorySource {
    /// `chat` 或 `group`。
    pub chat_kind: String,
    pub character_id: Option<String>,
    pub group_id: Option<String>,
    pub chat_id: String,
    pub speaker_id: Option<String>,
    pub message_from: Option<usize>,
    pub message_to: Option<usize>,
}

/// 一条长期记忆。`scope` 决定它属于谁，`subject` 决定它“关于谁”。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: MemoryScope,
    /// `user`、`character:<id>`、`group:<id>`、`world:<id>` 或自由标签。
    pub subject: Option<String>,
    pub kind: MemoryKind,
    pub text: String,
    /// 0..100；越高越优先保留。
    pub importance: u8,
    /// 0..1；模型抽取/人工确认的可信度。
    pub confidence: f32,
    pub visibility: MemoryVisibility,
    /// 允许读取这条记忆的角色 id 或阵营名。`shared` 忽略该字段；
    /// 受限可见性留空时退回 scope 的所属角色，避免旧 private 记录泄漏。
    pub visible_to: Vec<String>,
    pub tags: Vec<String>,
    pub source: MemorySource,
    /// 故事内时间，原样保留（`第 3 天傍晚`、`冬月初七`）。
    /// 与 `created_at_ms`（现实时钟）分开存：玩家一个晚上可以推进三个月的剧情，
    /// 拿现实时间去解析“昨天”会切到完全无关的窗口。
    pub in_world_time: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    /// 新记录合并旧记录时，旧 id 记在这里，检索时跳过被覆盖记录。
    pub supersedes: Vec<String>,
    /// 现实时间有效期；`None` 表示不设边界。召回时按当前时间过滤。
    pub valid_from_ms: Option<u64>,
    pub valid_to_ms: Option<u64>,
    pub status: MemoryStatus,
    /// 创建、确认、归档等人工/自动变更记录，旧数据为空。
    pub audit: Vec<MemoryAuditEntry>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    #[default]
    Active,
    Superseded,
    Archived,
}

impl MemoryStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MemoryAuditEntry {
    /// `create` / `update` / `confirm` / `archive` / `supersede`。
    pub action: String,
    pub at_ms: u64,
    pub actor: Option<String>,
    pub note: Option<String>,
}

impl MemoryRecord {
    pub fn owner_key(&self) -> String {
        self.scope.owner_key()
    }

    pub fn normalized_importance(&self) -> u8 {
        self.importance.min(100)
    }

    pub fn normalized_confidence(&self) -> f32 {
        self.confidence.clamp(0.0, 1.0)
    }

    /// 受限记忆在 `visible_to` 为空时，退回 scope 自己的角色 owner。
    fn scope_owner_character(&self) -> Option<&str> {
        match &self.scope {
            MemoryScope::Character { character_id }
            | MemoryScope::Chat { character_id, .. }
            | MemoryScope::GroupMember { character_id, .. } => Some(character_id),
            MemoryScope::Global | MemoryScope::Group { .. } | MemoryScope::World { .. } => None,
        }
    }

    /// 当前说话者能否召回这条记忆。`faction` 是 Actor 的阵营字段。
    pub fn is_visible_to(&self, actor_id: &str, faction: Option<&str>) -> bool {
        match self.visibility {
            MemoryVisibility::Shared => true,
            MemoryVisibility::Private | MemoryVisibility::CharacterOnly => {
                if self.visible_to.iter().any(|id| id == actor_id) {
                    return true;
                }
                self.visible_to.is_empty()
                    && self
                        .scope_owner_character()
                        .is_some_and(|owner| owner == actor_id)
            }
            MemoryVisibility::Faction => {
                if self.visible_to.iter().any(|id| id == actor_id) {
                    return true;
                }
                if let Some(faction) = faction
                    && self.visible_to.iter().any(|id| id == faction)
                {
                    return true;
                }
                self.visible_to.is_empty()
                    && self
                        .scope_owner_character()
                        .is_some_and(|owner| owner == actor_id)
            }
        }
    }

    /// 当前时间是否可用于召回：状态必须是 active，且落在有效期内。
    /// 有效期按半开区间处理：`valid_from_ms <= now < valid_to_ms`。
    pub fn is_effective_at(&self, now_ms: u64) -> bool {
        self.status.is_active()
            && self.valid_from_ms.is_none_or(|from| now_ms >= from)
            && self.valid_to_ms.is_none_or(|to| now_ms < to)
    }

    pub fn audit(
        &mut self,
        action: impl Into<String>,
        actor: Option<String>,
        note: Option<String>,
    ) {
        let at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or_default();
        self.audit.push(MemoryAuditEntry {
            action: action.into(),
            at_ms,
            actor,
            note,
        });
    }
}

/// 召回结果：记录 + 分数 + 为什么被选中。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryHit {
    pub record: MemoryRecord,
    pub score: f32,
    pub reason: String,
}

/// 一次生成使用的记忆包。API 负责召回，core 只负责按作用域拼 prompt。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MemoryBundle {
    pub global: Vec<MemoryHit>,
    pub character: Vec<MemoryHit>,
    pub chat: Vec<MemoryHit>,
    pub group: Vec<MemoryHit>,
    pub group_member: Vec<MemoryHit>,
    pub world: Vec<MemoryHit>,
}

impl MemoryBundle {
    pub fn is_empty(&self) -> bool {
        self.global.is_empty()
            && self.character.is_empty()
            && self.chat.is_empty()
            && self.group.is_empty()
            && self.group_member.is_empty()
            && self.world.is_empty()
    }

    pub fn all_hits(&self) -> Vec<&MemoryHit> {
        self.global
            .iter()
            .chain(self.character.iter())
            .chain(self.chat.iter())
            .chain(self.group.iter())
            .chain(self.group_member.iter())
            .chain(self.world.iter())
            .collect()
    }
}

// ---------------------------------------------------------------------------
// 角色/NPC/bot 的侧车资料
// ---------------------------------------------------------------------------

/// 一个实体在角色扮演里的用途。角色卡格式不变，这个类型存在 sidecar 里。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Player,
    #[default]
    Character,
    Npc,
    Bot,
}

impl ActorKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Player => "玩家",
            Self::Character => "角色",
            Self::Npc => "NPC",
            Self::Bot => "Bot",
        }
    }
}

/// 单个 actor 的记忆开关。默认全开，群成员私有记忆仍然只进自己。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActorMemoryPolicy {
    pub allow_global: bool,
    pub allow_character: bool,
    pub allow_group_shared: bool,
    pub allow_group_private: bool,
    /// 自动事实抽取默认关闭，避免静默产生模型费用。
    pub auto_extract: bool,
    /// 生成后自动推断场景/角色认知。和事实抽取分开，用户可以只开其中一个。
    #[serde(default)]
    pub auto_scene: bool,
}

impl Default for ActorMemoryPolicy {
    fn default() -> Self {
        Self {
            allow_global: true,
            allow_character: true,
            allow_group_shared: true,
            allow_group_private: true,
            auto_extract: false,
            auto_scene: false,
        }
    }
}

/// `data/actors/<id>.json` 的内容。`id` 与角色卡 id 一致。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActorProfile {
    pub id: String,
    pub kind: ActorKind,
    pub display_name: String,
    pub world_id: Option<String>,
    pub faction: Option<String>,
    /// 群聊自动选人时是否允许选中它；手动点名始终可以覆盖。
    pub auto_speak: bool,
    pub memory_policy: ActorMemoryPolicy,
}

impl Default for ActorProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: ActorKind::Character,
            display_name: String::new(),
            world_id: None,
            faction: None,
            auto_speak: true,
            memory_policy: ActorMemoryPolicy::default(),
        }
    }
}

/// 群成员的发言参数。权重和冷却只影响自动选人；显式指定发言者始终可以覆盖。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GroupMemberConfig {
    /// 无明确语义命中时的相对权重，1 是最低值；0 也按 1 处理。
    pub weight: u32,
    /// 发言后至少隔多少条 assistant 消息才再次自动候选；0 表示不冷却。
    pub cooldown: u32,
}

impl Default for GroupMemberConfig {
    fn default() -> Self {
        Self {
            weight: 1,
            cooldown: 0,
        }
    }
}

impl GroupMemberConfig {
    pub fn normalized_weight(&self) -> u32 {
        self.weight.clamp(1, 100)
    }
}

/// 群聊自动选人时用到的角色资料。只取语义判断需要的字段，不把整张角色卡
/// 拖进 domain 层，避免 domain 反向依赖 store。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupMemberProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub tags: Vec<String>,
}

impl GroupMemberProfile {
    fn searchable_text(&self) -> String {
        let mut text = format!(
            "{} {} {} {}",
            self.name, self.description, self.personality, self.scenario
        );
        if !self.tags.is_empty() {
            text.push(' ');
            text.push_str(&self.tags.join(" "));
        }
        text.to_lowercase()
    }
}

/// 群聊下一发言者的选择策略。旧群 JSON 没有这个字段，默认手动，不影响兼容。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroupSpeakerStrategy {
    #[default]
    Manual,
    RoundRobin,
    Mention,
    Random,
    /// 先看点名，再按角色资料与用户输入的语义重合度、成员权重和冷却选人。
    Smart,
}

/// `group_generation_mode`：Swap=只换发言者角色卡，Append=合并所有成员卡，
/// AppendDisabled=合并所有成员卡且包含被静音成员。旧群没有这个字段时按 Swap。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroupGenerationMode {
    #[default]
    Swap,
    Append,
    AppendDisabled,
}

impl GroupGenerationMode {
    pub fn merges_cards(self) -> bool {
        !matches!(self, Self::Swap)
    }

    pub fn includes_disabled_cards(self) -> bool {
        matches!(self, Self::AppendDisabled)
    }
}

/// 多角色群聊。成员按角色卡 id 引用，避免复制角色内容后在两处漂移。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    /// 可选的群头像 URL；为空时前端用成员首字拼一个。
    pub avatar: Option<String>,
    /// 手动 / 轮转 / 点名 / 随机 / 语义。
    pub speaker_strategy: GroupSpeakerStrategy,
    /// 每个成员的权重与冷却；没有配置的成员按默认权重 1、无冷却。
    pub member_config: BTreeMap<String, GroupMemberConfig>,
    /// 不参与任何发言（包括自动和手动点名）的成员；用于暂时静音。
    pub disabled_members: Vec<String>,
    /// 是否允许同一个角色连续发言。关闭时自动选人会跳过上一位发言者；
    /// 只剩一个可用成员时仍然让它说话，避免群聊卡死。
    pub allow_self_responses: bool,
    /// 自动连发时前端建议的间隔毫秒数；0 表示不等待。
    pub auto_mode_delay_ms: u32,
    /// `generation_mode`：见 [`GroupGenerationMode`]。
    pub generation_mode: GroupGenerationMode,
    /// `generation_mode_join_prefix`：合并角色卡字段时加在每个成员文本前。
    pub generation_mode_join_prefix: String,
    /// `generation_mode_join_suffix`：合并角色卡字段时加在每个成员文本后。
    pub generation_mode_join_suffix: String,
    /// 群收藏标记；只用于列表排序/展示。
    pub fav: bool,
    /// `hide_muted_sprites`；只影响前端是否显示被静音成员。
    pub hide_muted_sprites: bool,
    /// `chat_id` / `chats`：保留群最近会话引用，方便原样往返。
    pub chat_id: Option<String>,
    pub chats: Vec<String>,
    /// 群所属世界；为空表示独立群。
    pub world_id: Option<String>,
    /// 场景名，例如“北境旅店·第二夜”；用于 UI、世界书和场景提示。
    pub scene_name: Option<String>,
    /// 群场景覆盖文本；会进入每位发言者的 system prompt。
    pub scenario: Option<String>,
    /// 预留的扩展元数据，不参与生成。
    pub metadata: Value,
}

fn default_allow_self_responses() -> bool {
    true
}

impl Default for Group {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            members: Vec::new(),
            avatar: None,
            speaker_strategy: GroupSpeakerStrategy::default(),
            member_config: BTreeMap::new(),
            disabled_members: Vec::new(),
            allow_self_responses: default_allow_self_responses(),
            auto_mode_delay_ms: 0,
            generation_mode: GroupGenerationMode::default(),
            generation_mode_join_prefix: String::new(),
            generation_mode_join_suffix: String::new(),
            fav: false,
            hide_muted_sprites: false,
            chat_id: None,
            chats: Vec::new(),
            world_id: None,
            scene_name: None,
            scenario: None,
            metadata: Value::Null,
        }
    }
}

impl Group {
    /// 解析本项目的群 JSON。
    pub fn from_json_value(value: &Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }

    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    /// 群聊里允许的下一发言者：成员存在且角色卡还能读到。
    pub fn contains_member(&self, character_id: &str) -> bool {
        self.members.iter().any(|id| id == character_id)
    }

    pub fn is_member_disabled(&self, character_id: &str) -> bool {
        self.disabled_members.iter().any(|id| id == character_id)
    }

    /// 只保留未静音的群成员；自动选人和手动点名都以这个集合为准。
    pub fn enabled_members(&self) -> Vec<&String> {
        self.members
            .iter()
            .filter(|id| !self.is_member_disabled(id))
            .collect()
    }

    /// 按群策略挑下一发言者。`Manual` 不自动挑，返回 `None` 让 API 报错；
    /// `Mention` 从用户输入里找 `@角色`，找不到就退回轮转。
    pub fn pick_speaker(&self, chat: &ChatFile, user_input: &str) -> Option<String> {
        self.pick_speaker_profiled(chat, user_input, &[])
    }

    /// 带角色资料的选人版本。`Smart` 会先看点名，再按语义重合度、权重和冷却
    /// 选人；其余策略保持原有行为，只多支持用显示名点名。
    pub fn pick_speaker_profiled(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<String> {
        if self.enabled_members().is_empty() {
            return None;
        }
        match self.speaker_strategy {
            GroupSpeakerStrategy::Manual => None,
            GroupSpeakerStrategy::Mention => {
                self.mentioned_member(user_input, profiles).or_else(|| {
                    Some(self.avoid_repeating_speaker(self.round_robin(chat), chat, profiles))
                })
            }
            GroupSpeakerStrategy::RoundRobin => {
                Some(self.avoid_repeating_speaker(self.round_robin(chat), chat, profiles))
            }
            GroupSpeakerStrategy::Random => {
                Some(self.avoid_repeating_speaker(self.random_speaker(chat), chat, profiles))
            }
            GroupSpeakerStrategy::Smart => {
                if let Some(member) = self.mentioned_member(user_input, profiles) {
                    return Some(member);
                }
                Some(self.avoid_repeating_speaker(
                    self.smart_speaker(chat, user_input, profiles),
                    chat,
                    profiles,
                ))
            }
        }
    }

    /// 关闭“允许同一角色连续发言”后，所有自动策略都跳过上一位发言者。
    /// 只剩一个可用成员时保留它，避免群聊卡死；显式点名不经过这里。
    fn avoid_repeating_speaker(
        &self,
        picked: String,
        chat: &ChatFile,
        profiles: &[GroupMemberProfile],
    ) -> String {
        if self.allow_self_responses || picked.is_empty() {
            return picked;
        }
        let members = self.enabled_members();
        if members.len() <= 1 {
            return picked;
        }
        if self.last_speaker_id(chat, profiles).as_deref() != Some(picked.as_str()) {
            return picked;
        }
        members
            .iter()
            .position(|member| **member == picked)
            .map(|index| members[(index + 1) % members.len()].clone())
            .unwrap_or(picked)
    }

    fn round_robin(&self, chat: &ChatFile) -> String {
        let members = self.enabled_members();
        if members.is_empty() {
            return String::new();
        }
        let spoken = chat
            .messages
            .iter()
            .filter(|m| !m.is_user && !m.is_system)
            .count();
        members[spoken % members.len()].clone()
    }

    /// 不引入随机数依赖：用消息量 + 成员列表做确定性混合，至少不会永远同一个人。
    fn random_speaker(&self, chat: &ChatFile) -> String {
        let members = self.enabled_members();
        if members.is_empty() {
            return String::new();
        }
        let mut seed = chat.messages.len() as u64;
        for (i, member) in members.iter().enumerate() {
            seed ^= (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            seed ^= member.len() as u64;
        }
        let index = (seed % members.len() as u64) as usize;
        members[index].clone()
    }

    fn member_label(&self, member: &str, profiles: &[GroupMemberProfile]) -> String {
        profiles
            .iter()
            .find(|profile| profile.id == member)
            .map(|profile| profile.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| member.to_string())
    }

    fn mentioned_member(
        &self,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<String> {
        let lower = user_input.to_lowercase();
        for member in self.enabled_members() {
            let mut names = vec![member.as_str()];
            if let Some(profile) = profiles.iter().find(|profile| profile.id == *member) {
                names.push(profile.name.as_str());
            }
            for name in names {
                let name = name.trim();
                if !name.is_empty() && lower.contains(&format!("@{}", name.to_lowercase())) {
                    return Some(member.clone());
                }
            }
        }
        None
    }

    fn turns_since_spoken(
        &self,
        chat: &ChatFile,
        member: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<usize> {
        let display = self.member_label(member, profiles).to_lowercase();
        let id = member.to_lowercase();
        let mut turns = 0;
        for message in chat.messages.iter().rev() {
            if message.is_user || message.is_system {
                continue;
            }
            let name = message.name.trim().to_lowercase();
            if name == display || name == id {
                return Some(turns);
            }
            turns += 1;
        }
        None
    }

    fn last_speaker_id(&self, chat: &ChatFile, profiles: &[GroupMemberProfile]) -> Option<String> {
        for message in chat.messages.iter().rev() {
            if message.is_user || message.is_system || message.active_text().trim().is_empty() {
                continue;
            }
            if let Some(id) = message.speaker_id()
                && self.contains_member(id)
            {
                return Some(id.to_string());
            }
            let name = message.name.trim().to_lowercase();
            if let Some(profile) = profiles.iter().find(|profile| {
                profile.id.to_lowercase() == name || profile.name.trim().to_lowercase() == name
            }) {
                return Some(profile.id.clone());
            }
        }
        None
    }

    fn eligible_members<'a>(
        &'a self,
        chat: &ChatFile,
        profiles: &'a [GroupMemberProfile],
    ) -> Vec<&'a String> {
        let enabled = self.enabled_members();
        if enabled.is_empty() {
            return enabled;
        }
        let mut eligible: Vec<_> = enabled
            .into_iter()
            .filter(|member| {
                let cooldown = self
                    .member_config
                    .get((*member).as_str())
                    .map(|config| config.cooldown)
                    .unwrap_or(0);
                self.turns_since_spoken(chat, member, profiles)
                    .map(|turns| turns >= cooldown as usize)
                    .unwrap_or(true)
            })
            .collect();
        // 全员都在冷却时仍然要能开口，否则聊天会卡死。
        if eligible.is_empty() {
            eligible = self.enabled_members();
        }
        if !self.allow_self_responses
            && eligible.len() > 1
            && let Some(last) = self.last_speaker_id(chat, profiles)
        {
            eligible.retain(|member| **member != last);
        }
        eligible
    }

    fn smart_speaker(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> String {
        let eligible = self.eligible_members(chat, profiles);
        let tokens = semantic_tokens(user_input);
        let mut best_score = 0;
        let mut scored = Vec::with_capacity(eligible.len());
        for member in eligible {
            let profile = profiles.iter().find(|profile| profile.id == *member);
            let score = profile
                .map(|profile| semantic_score(profile, &tokens))
                .unwrap_or(0);
            best_score = best_score.max(score);
            scored.push((member, score));
        }
        let candidates: Vec<_> = scored
            .into_iter()
            .filter(|(_, score)| best_score == 0 || *score == best_score)
            .map(|(member, _)| member)
            .collect();
        let seed = event_seed(chat, user_input, &self.members);
        self.weighted_pick(&candidates, seed)
    }

    fn weighted_pick(&self, candidates: &[&String], seed: u64) -> String {
        if candidates.is_empty() {
            return String::new();
        }
        let total: u64 = candidates
            .iter()
            .map(|member| {
                self.member_config
                    .get((*member).as_str())
                    .map(GroupMemberConfig::normalized_weight)
                    .unwrap_or(1) as u64
            })
            .sum();
        if total == 0 {
            return (*candidates[0]).clone();
        }
        let mut point = seed % total;
        for member in candidates {
            let weight = self
                .member_config
                .get((*member).as_str())
                .map(GroupMemberConfig::normalized_weight)
                .unwrap_or(1) as u64;
            if point < weight {
                return (*member).clone();
            }
            point -= weight;
        }
        (*candidates.last().expect("non-empty candidates")).clone()
    }
}

fn event_seed(chat: &ChatFile, user_input: &str, members: &[String]) -> u64 {
    let mut seed = chat.messages.len() as u64;
    for byte in user_input.bytes() {
        seed = seed.wrapping_mul(131).wrapping_add(byte as u64);
    }
    for (index, member) in members.iter().enumerate() {
        seed ^= (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        seed ^= member.len() as u64;
    }
    seed
}

fn semantic_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii = String::new();
    let mut cjk = String::new();
    let flush_ascii = |ascii: &mut String, tokens: &mut Vec<String>| {
        let token = ascii.trim().to_lowercase();
        if token.len() >= 2 && !tokens.contains(&token) {
            tokens.push(token);
        }
        ascii.clear();
    };
    let flush_cjk = |cjk: &mut String, tokens: &mut Vec<String>| {
        let chars: Vec<char> = cjk.chars().collect();
        if chars.is_empty() {
            return;
        }
        for ch in &chars {
            let token = ch.to_string();
            if !SEMANTIC_STOPWORDS.contains(&token.as_str()) && !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        for window in chars.windows(2) {
            let token = window.iter().collect::<String>();
            if !SEMANTIC_STOPWORDS.contains(&token.as_str()) && !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        cjk.clear();
    };
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk, &mut tokens);
            ascii.push(ch);
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii, &mut tokens);
            cjk.push(ch);
        } else {
            flush_ascii(&mut ascii, &mut tokens);
            flush_cjk(&mut cjk, &mut tokens);
        }
    }
    flush_ascii(&mut ascii, &mut tokens);
    flush_cjk(&mut cjk, &mut tokens);
    tokens
}

const SEMANTIC_STOPWORDS: &[&str] = &[
    "继续", "怎么", "什么", "一下", "我们", "你们", "现在", "这里", "可以", "真的", "然后", "还是",
    "就是", "这个", "那个", "的", "了", "在", "有", "是", "我", "你", "他", "她",
];

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}

fn semantic_score(profile: &GroupMemberProfile, tokens: &[String]) -> u32 {
    if tokens.is_empty() {
        return 0;
    }
    let searchable = profile.searchable_text();
    let mut score: u32 = tokens
        .iter()
        .filter(|token| searchable.contains(token.as_str()))
        .count() as u32;
    let name = profile.name.to_lowercase();
    if !name.is_empty() && tokens.iter().any(|token| name.contains(token)) {
        score += 4;
    }
    score
}

/// 聊天页快捷回复。点击后填入输入框，不直接发送。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuickReply {
    pub id: String,
    pub label: String,
    pub message: String,
}

/// 正则规则作用位置。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RegexTarget {
    UserInput,
    Assistant,
    #[default]
    Both,
}

/// 角色卡自带的 regex script。`placement` 1=用户输入，2=AI 输出。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CharacterRegexScript {
    pub id: String,
    pub name: String,
    pub find: String,
    pub replace: String,
    pub placement: Vec<i64>,
    pub enabled: bool,
}

/// 用户可编辑的文本替换规则；后端在生成前后套用。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RegexRule {
    pub id: String,
    pub name: String,
    pub pattern: String,
    pub replacement: String,
    pub enabled: bool,
    pub target: RegexTarget,
}

/// 自定义提示词相对内置区块的位置。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PromptPosition {
    Before,
    #[default]
    After,
}

/// Prompt Manager 的用户条目：内容、角色、插在哪个区块、前后或深度。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomPrompt {
    pub id: String,
    pub name: String,
    pub content: String,
    /// system / user / assistant；非法值按 system 处理。
    pub role: String,
    pub section: PromptSection,
    pub position: PromptPosition,
    /// 排序值小的先插入同一区块。
    pub order: i64,
    /// 指定时注入聊天历史深度；不指定时按 section/position 插入。
    pub depth: Option<usize>,
    pub enabled: bool,
}

impl Default for CustomPrompt {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            content: String::new(),
            role: "system".into(),
            section: PromptSection::System,
            position: PromptPosition::After,
            order: 0,
            depth: None,
            enabled: true,
        }
    }
}

/// 可排序的提示词区块。顺序由会话设置 `prompt_order` 决定。
///
/// 用户输入与 `[Start a new Chat]` 标记不在这里：前者始终是最后一条；
/// 后者跟随聊天历史一起移动。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PromptSection {
    System,
    WorldBefore,
    Persona,
    CharacterDescription,
    CharacterPersonality,
    Scenario,
    WorldAfter,
    /// 世界书 ANTop：作者注之前；与作者注一起决定注入顺序。
    WorldAnTop,
    /// 作者注正文（note_prompt）；只在 interval 命中时出现。
    AuthorNote,
    /// 世界书 ANBottom：作者注之后。
    WorldAnBottom,
    /// 世界书 EMTop：示例对话之前。
    ExamplesBefore,
    Examples,
    /// 世界书 EMBottom / outlet 兜底：示例对话之后。
    ExamplesAfter,
    Memory,
    ChatHistory,
    PostHistory,
}

impl PromptSection {
    pub const ALL: [Self; 16] = [
        Self::System,
        Self::WorldBefore,
        Self::Persona,
        Self::CharacterDescription,
        Self::CharacterPersonality,
        Self::Scenario,
        Self::WorldAfter,
        Self::WorldAnTop,
        Self::AuthorNote,
        Self::WorldAnBottom,
        Self::ExamplesBefore,
        Self::Examples,
        Self::ExamplesAfter,
        Self::Memory,
        Self::ChatHistory,
        Self::PostHistory,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::WorldBefore => "world_before",
            Self::Persona => "persona",
            Self::CharacterDescription => "character_description",
            Self::CharacterPersonality => "character_personality",
            Self::Scenario => "scenario",
            Self::WorldAfter => "world_after",
            Self::WorldAnTop => "world_an_top",
            Self::AuthorNote => "author_note",
            Self::WorldAnBottom => "world_an_bottom",
            Self::ExamplesBefore => "examples_before",
            Self::Examples => "examples",
            Self::ExamplesAfter => "examples_after",
            Self::Memory => "memory",
            Self::ChatHistory => "chat_history",
            Self::PostHistory => "post_history",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "主指令",
            Self::WorldBefore => "世界书 before",
            Self::Persona => "Persona",
            Self::CharacterDescription => "角色描述",
            Self::CharacterPersonality => "角色人格",
            Self::Scenario => "场景",
            Self::WorldAfter => "世界书 after",
            Self::WorldAnTop => "世界书 AN 前",
            Self::AuthorNote => "作者注释",
            Self::WorldAnBottom => "世界书 AN 后",
            Self::ExamplesBefore => "示例前",
            Self::Examples => "对话示例",
            Self::ExamplesAfter => "示例后",
            Self::Memory => "记忆摘要",
            Self::ChatHistory => "聊天历史",
            Self::PostHistory => "后置指令",
        }
    }
}

/// 与旧版固定主链一致；会话可以通过 `prompt_order` 覆盖。
pub const LEGACY_DEFAULT_PROMPT_ORDER: [PromptSection; 11] = [
    PromptSection::System,
    PromptSection::WorldBefore,
    PromptSection::Persona,
    PromptSection::CharacterDescription,
    PromptSection::CharacterPersonality,
    PromptSection::Scenario,
    PromptSection::WorldAfter,
    PromptSection::Examples,
    PromptSection::Memory,
    PromptSection::ChatHistory,
    PromptSection::PostHistory,
];

/// 新版默认主链：在旧链中插入 AN/EM 位置和作者注区块。
pub const DEFAULT_PROMPT_ORDER: [PromptSection; 16] = [
    PromptSection::System,
    PromptSection::WorldBefore,
    PromptSection::Persona,
    PromptSection::CharacterDescription,
    PromptSection::CharacterPersonality,
    PromptSection::Scenario,
    PromptSection::WorldAfter,
    PromptSection::WorldAnTop,
    PromptSection::AuthorNote,
    PromptSection::WorldAnBottom,
    PromptSection::ExamplesBefore,
    PromptSection::Examples,
    PromptSection::ExamplesAfter,
    PromptSection::Memory,
    PromptSection::ChatHistory,
    PromptSection::PostHistory,
];

/// Instruct 包装。它不改变消息角色，只给每个角色的正文加前后缀，
/// 适合兼容 `### Instruction:` / `### Response:` 一类纯文本模板。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct InstructSettings {
    pub enabled: bool,
    pub system_prefix: String,
    pub system_suffix: String,
    pub user_prefix: String,
    pub user_suffix: String,
    pub assistant_prefix: String,
    pub assistant_suffix: String,
    /// `wrap`：前缀/后缀为空时自动补换行分隔。
    pub wrap: bool,
    /// `macro`：序列里的宏是否参与替换。
    pub macro_enabled: bool,
    /// `none` / `force` / `always`；chat completion 不直接使用，仅保留语义。
    pub names_behavior: String,
    /// 包在 story string 外面的 system 序列。
    pub story_string_prefix: String,
    pub story_string_suffix: String,
    /// `skip_examples`：启用 Instruct 时跳过示例对话。
    pub skip_examples: bool,
    /// `sequences_as_stop_strings`：把 stop_sequence 加入请求 stop。
    pub sequences_as_stop_strings: bool,
    /// `system_same_as_user`：system 消息套用 user 序列。
    pub system_same_as_user: bool,
    /// `stop_sequence`：单条停止串。
    pub stop_sequence: String,
}

impl Default for InstructSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            system_prefix: String::new(),
            system_suffix: String::new(),
            user_prefix: String::new(),
            user_suffix: String::new(),
            assistant_prefix: String::new(),
            assistant_suffix: String::new(),
            wrap: false,
            macro_enabled: true,
            names_behavior: "force".into(),
            story_string_prefix: String::new(),
            story_string_suffix: String::new(),
            skip_examples: false,
            sequences_as_stop_strings: true,
            system_same_as_user: false,
            stop_sequence: String::new(),
        }
    }
}

/// 可复用的用户 persona。一个会话可以绑定其中一个；换 persona 不用
/// 重写会话设置，也不会把别的 persona 带进当前上下文。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Persona {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// 变量宏的运行时容器。`chat` 对应 `chat_metadata.variables`，`global`
/// 对应 `data/variables.json`；两边都保留 JSON 类型，读取时再转成宏文本。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct VariableStore {
    pub chat: BTreeMap<String, Value>,
    pub global: BTreeMap<String, Value>,
}

impl VariableStore {
    pub fn local(&self, name: &str) -> Option<&Value> {
        self.chat.get(name)
    }

    pub fn global(&self, name: &str) -> Option<&Value> {
        self.global.get(name)
    }

    pub fn set_local(&mut self, name: &str, value: Value) {
        self.chat.insert(name.to_string(), value);
    }

    pub fn set_global(&mut self, name: &str, value: Value) {
        self.global.insert(name.to_string(), value);
    }

    pub fn delete_local(&mut self, name: &str) -> bool {
        self.chat.remove(name).is_some()
    }

    pub fn delete_global(&mut self, name: &str) -> bool {
        self.global.remove(name).is_some()
    }

    /// `addvar`：数组追加、数字相加，其余按字符串拼接。
    pub fn add_local(&mut self, name: &str, value: &str) -> String {
        let current = self.chat.get(name).cloned().unwrap_or(Value::Null);
        let next = add_value(current, value);
        let text = variable_text(&next);
        self.set_local(name, next);
        text
    }

    pub fn add_global(&mut self, name: &str, value: &str) -> String {
        let current = self.global.get(name).cloned().unwrap_or(Value::Null);
        let next = add_value(current, value);
        let text = variable_text(&next);
        self.set_global(name, next);
        text
    }

    pub fn inc_local(&mut self, name: &str, delta: i64) -> String {
        self.add_local(name, &delta.to_string())
    }

    pub fn inc_global(&mut self, name: &str, delta: i64) -> String {
        self.add_global(name, &delta.to_string())
    }

    /// `getvarkey` / `getglobalvarkey`：变量是 JSON 对象/数组时按 key 取。
    pub fn local_key(&self, name: &str, key: &str) -> Option<String> {
        json_key(self.chat.get(name), key)
    }

    pub fn global_key(&self, name: &str, key: &str) -> Option<String> {
        json_key(self.global.get(name), key)
    }

    pub fn set_local_key(&mut self, name: &str, key: &str, value: &str) {
        let current = self.chat.get(name).cloned().unwrap_or(Value::Null);
        self.set_local(name, set_json_key(current, key, value));
    }

    pub fn set_global_key(&mut self, name: &str, key: &str, value: &str) {
        let current = self.global.get(name).cloned().unwrap_or(Value::Null);
        self.set_global(name, set_json_key(current, key, value));
    }
}

fn variable_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

fn add_value(current: Value, value: &str) -> Value {
    if let Value::Array(mut items) = current {
        items.push(Value::String(value.to_string()));
        return Value::Array(items);
    }
    let text = variable_text(&current);
    let current_number = text.trim().parse::<f64>().ok();
    let increment = value.trim().parse::<f64>().ok();
    match (current_number, increment) {
        (Some(a), Some(b)) => {
            let sum = a + b;
            if sum.fract() == 0.0 && sum >= i64::MIN as f64 && sum <= i64::MAX as f64 {
                serde_json::json!(sum as i64)
            } else {
                serde_json::json!(sum)
            }
        }
        _ => Value::String(format!("{text}{value}")),
    }
}

fn json_key(value: Option<&Value>, key: &str) -> Option<String> {
    let value = value?;
    let item = match value {
        Value::Array(items) => key.parse::<usize>().ok().and_then(|index| items.get(index)),
        Value::Object(object) => object.get(key),
        _ => None,
    }?;
    Some(variable_text(item))
}

fn set_json_key(current: Value, key: &str, value: &str) -> Value {
    let mut root = match current {
        Value::Array(items) => Value::Array(items),
        Value::Object(object) => Value::Object(object),
        _ => {
            if let Ok(index) = key.parse::<usize>() {
                let mut items = Vec::new();
                items.resize(index + 1, Value::Null);
                Value::Array(items)
            } else {
                Value::Object(serde_json::Map::new())
            }
        }
    };
    let parsed = serde_json::from_str::<Value>(value)
        .ok()
        .filter(|value| !matches!(value, Value::Null))
        .unwrap_or_else(|| Value::String(value.to_string()));
    match &mut root {
        Value::Array(items) => {
            if let Ok(index) = key.parse::<usize>() {
                if items.len() <= index {
                    items.resize(index + 1, Value::Null);
                }
                items[index] = parsed;
            }
        }
        Value::Object(object) => {
            object.insert(key.to_string(), parsed);
        }
        _ => {}
    }
    root
}

/// 按聊天保存的界面/生成设置。字段全部可选：没有值时回落到 EngineConfig。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ChatSettings {
    pub user_name: Option<String>,
    pub persona_description: Option<String>,
    /// 绑定的 persona id；存在时覆盖 user_name/persona_description。
    pub persona_id: Option<String>,
    /// 绑定的预设名；None 使用服务启动预设。预设会提供采样默认值、
    /// story string、context template 和提示词条目。
    pub preset_name: Option<String>,
    /// 从会话列表/最近会话中隐藏；仍可通过 id 直接打开。
    pub hidden: bool,
    /// 手动压缩的剧情摘要；作为 system 消息注入，不删除原始聊天记录。
    pub memory_summary: Option<String>,
    pub author_note: Option<String>,
    pub author_note_depth: Option<usize>,
    /// 作者注每隔多少条消息注入一次；1 表示每轮都注入，0 关闭。
    /// 对应 `chat_metadata.note_interval`。
    pub author_note_interval: Option<usize>,
    /// 0=剧情内（场景后） 1=聊天深度 2=主提示词前；对应 `note_position`。
    pub author_note_position: Option<i64>,
    /// 0=system 1=user 2=assistant；对应 `note_role`。
    pub author_note_role: Option<i64>,
    /// `chat_metadata.scenario`：只覆盖本会话的场景，不写回角色卡。
    pub scenario_override: Option<String>,
    /// `chat_metadata.system_prompt`：只覆盖本会话的主提示词。
    pub system_prompt_override: Option<String>,
    /// `chat_metadata.world_info`：本会话绑定的世界书名（单本兼容）。
    pub world_id: Option<String>,
    /// `chat_metadata.variables` 的本地变量表；变量宏会在生成时读写它。
    pub variables: Option<BTreeMap<String, Value>>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub max_tokens: Option<u32>,
    pub frequency_penalty: Option<f32>,
    pub presence_penalty: Option<f32>,
    pub top_k: Option<i64>,
    pub min_p: Option<f32>,
    pub repetition_penalty: Option<f32>,
    pub dynatemp_range: Option<f32>,
    pub dynatemp_exponent: Option<f32>,
    /// 以 token id 字符串为键的偏置；None 表示使用预设。
    pub logit_bias: Option<BTreeMap<String, f32>>,
    pub reasoning_effort: Option<String>,
    /// 本会话禁用的世界书条目 uid，只影响生成，不改角色卡/世界书文件。
    pub disabled_world_info: Vec<u64>,
    /// 本会话提示词区块顺序；None 表示使用默认主链。
    pub prompt_order: Option<Vec<PromptSection>>,
    /// 自定义提示词；按 section/position/order 插入，或按 depth 注入历史。
    #[serde(default)]
    pub custom_prompts: Vec<CustomPrompt>,
    /// 本会话 Instruct 包装；None 表示关闭。
    pub instruct: Option<InstructSettings>,
    /// 是否在生成前检索本会话的向量记忆。None 视为开启；没有索引时静默跳过。
    pub vector_memory_enabled: Option<bool>,
    /// 每累计多少条消息自动压缩一次摘要；0/None 关闭。
    pub auto_summarize_after: Option<usize>,
    /// 每轮生成完成后自动增量重建聊天向量索引。None 视为开启（需要嵌入服务）。
    pub auto_vector_index: Option<bool>,
}

impl ChatFile {
    /// 设置存在 header.chat_metadata.dimworld_rust_settings 里，保持 header 原样往返。
    /// 同时读取 `note_prompt` / `note_interval` / `note_position` /
    /// `note_role` / `scenario` / `system_prompt` / `world_info` / `variables`，
    /// 让直接导入的旧聊天也能按原有语义工作。自定义设置优先，原生字段只补空缺。
    pub fn settings(&self) -> ChatSettings {
        let mut settings = self
            .header
            .get("chat_metadata")
            .and_then(|v| v.get("dimworld_rust_settings"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let Some(metadata) = self
            .header
            .get("chat_metadata")
            .filter(|value| value.is_object())
        else {
            return settings;
        };
        if settings.author_note.is_none() {
            settings.author_note = meta_string(metadata, "note_prompt");
        }
        if settings.author_note_depth.is_none() {
            settings.author_note_depth = meta_usize(metadata, "note_depth");
        }
        if settings.author_note_interval.is_none() {
            settings.author_note_interval = meta_usize(metadata, "note_interval");
        }
        if settings.author_note_position.is_none() {
            settings.author_note_position = meta_i64(metadata, "note_position");
        }
        if settings.author_note_role.is_none() {
            settings.author_note_role = meta_i64(metadata, "note_role");
        }
        if settings.scenario_override.is_none() {
            settings.scenario_override = meta_string(metadata, "scenario");
        }
        if settings.system_prompt_override.is_none() {
            settings.system_prompt_override = meta_string(metadata, "system_prompt");
        }
        if settings.world_id.is_none() {
            settings.world_id = metadata.get("world_info").and_then(|value| match value {
                Value::String(world) if !world.trim().is_empty() => Some(world.trim().to_string()),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|world| !world.trim().is_empty())
                    .map(|world| world.trim().to_string()),
                _ => None,
            });
        }
        if settings.persona_id.is_none() {
            settings.persona_id = meta_string(metadata, "persona");
        }
        if settings.preset_name.is_none() {
            settings.preset_name = meta_string(metadata, "preset");
        }
        if settings.variables.is_none() {
            settings.variables =
                metadata
                    .get("variables")
                    .and_then(Value::as_object)
                    .map(|object| {
                        object
                            .iter()
                            .map(|(key, value)| (key.clone(), value.clone()))
                            .collect::<BTreeMap<_, _>>()
                    });
        }
        if let Some(order) = settings.prompt_order.as_mut()
            && order.as_slice() == LEGACY_DEFAULT_PROMPT_ORDER
        {
            *order = DEFAULT_PROMPT_ORDER.to_vec();
        }
        settings
    }

    pub fn set_settings(&mut self, settings: &ChatSettings) {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        let metadata = metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象");
        metadata.insert(
            "dimworld_rust_settings".into(),
            serde_json::to_value(settings).unwrap_or(serde_json::json!({})),
        );
        // 把可映射字段同步回原生键，导出的聊天仍能读到作者注/场景。
        // 只在 Some 时写：避免只改采样参数时把用户原来的原生字段清空。
        set_meta_string(metadata, "note_prompt", settings.author_note.as_deref());
        set_meta_usize(metadata, "note_depth", settings.author_note_depth);
        set_meta_usize(metadata, "note_interval", settings.author_note_interval);
        set_meta_i64(metadata, "note_position", settings.author_note_position);
        set_meta_i64(metadata, "note_role", settings.author_note_role);
        set_meta_string(metadata, "scenario", settings.scenario_override.as_deref());
        set_meta_string(
            metadata,
            "system_prompt",
            settings.system_prompt_override.as_deref(),
        );
        set_meta_string(metadata, "world_info", settings.world_id.as_deref());
        set_meta_string(metadata, "persona", settings.persona_id.as_deref());
        set_meta_string(metadata, "preset", settings.preset_name.as_deref());
        if let Some(variables) = &settings.variables {
            metadata.insert(
                "variables".into(),
                serde_json::to_value(variables).unwrap_or(serde_json::json!({})),
            );
        } else {
            metadata.remove("variables");
        }
    }

    /// 读取 `chat_metadata.dimworld_scene_state`。坏数据按“没有状态”处理，
    /// 不阻塞生成；写入端会先校验。
    pub fn scene_state(&self) -> Option<SceneState> {
        self.header
            .get("chat_metadata")
            .and_then(|metadata| metadata.get("dimworld_scene_state"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .filter(|state: &SceneState| !state.is_empty())
    }

    pub fn set_scene_state(&mut self, state: &SceneState) {
        let metadata = self.metadata_object();
        if state.is_empty() {
            metadata.remove("dimworld_scene_state");
        } else {
            metadata.insert(
                "dimworld_scene_state".into(),
                serde_json::to_value(state).unwrap_or(serde_json::json!({})),
            );
        }
    }

    pub fn actor_beliefs(&self) -> Vec<ActorBelief> {
        self.header
            .get("chat_metadata")
            .and_then(|metadata| metadata.get("dimworld_actor_beliefs"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_actor_beliefs(&mut self, beliefs: &[ActorBelief]) {
        let metadata = self.metadata_object();
        if beliefs.is_empty() {
            metadata.remove("dimworld_actor_beliefs");
        } else {
            metadata.insert(
                "dimworld_actor_beliefs".into(),
                serde_json::to_value(beliefs).unwrap_or(serde_json::json!([])),
            );
        }
    }

    /// 当前发言角色持有的认知；其他角色的私有认知不进入提示词。
    pub fn beliefs_for(&self, actor_id: &str) -> Vec<ActorBelief> {
        self.actor_beliefs()
            .into_iter()
            .filter(|belief| belief.actor_id == actor_id && !belief.is_empty())
            .collect()
    }

    fn metadata_object(&mut self) -> &mut serde_json::Map<String, Value> {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象")
    }

    /// 当前聊天的本地变量。对应 `chat_metadata.variables` 的扁平对象。
    pub fn variables(&self) -> BTreeMap<String, Value> {
        self.header
            .get("chat_metadata")
            .and_then(|metadata| metadata.get("variables"))
            .and_then(Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 变量宏执行后的本地变量写回 `chat_metadata.variables`，不碰其他 header 字段。
    pub fn set_variables(&mut self, variables: &BTreeMap<String, Value>) {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象")
            .insert(
                "variables".into(),
                serde_json::to_value(variables).unwrap_or(serde_json::json!({})),
            );
    }

    /// 读 `chat_metadata.timedWorldInfo`；旧聊天没有这个字段时返回空。
    pub fn timed_world_info(&self) -> TimedWorldInfo {
        self.header
            .get("chat_metadata")
            .and_then(|v| v.get("timedWorldInfo"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    /// 自动摘要已经覆盖到的消息数。用于避免每轮都重复压缩同一段历史。
    pub fn auto_summary_count(&self) -> usize {
        self.header
            .get("chat_metadata")
            .and_then(|v| v.get("dimworld_auto_summary_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize
    }

    pub fn set_auto_summary_count(&mut self, count: usize) {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象")
            .insert(
                "dimworld_auto_summary_count".into(),
                serde_json::json!(count),
            );
    }

    /// 写回 `chat_metadata.timedWorldInfo`，其他 header 字段保持不动。
    pub fn set_timed_world_info(&mut self, info: &TimedWorldInfo) {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象")
            .insert(
                "timedWorldInfo".into(),
                serde_json::to_value(info).unwrap_or(serde_json::json!({})),
            );
    }

    /// 读群聊的发言记录；旧聊天没有这个字段时返回空。
    pub fn floor_log(&self) -> Vec<FloorEvent> {
        self.header
            .get("chat_metadata")
            .and_then(|metadata| metadata.get("dimworld_floor_log"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default()
    }

    /// 记录一轮谁开口、谁让话。同 turn 重试时覆盖最后一条，避免重复堆叠。
    pub fn record_floor_event(&mut self, event: FloorEvent, keep: usize) {
        let mut log = self.floor_log();
        if log.last().is_some_and(|last| last.turn == event.turn) {
            log.pop();
        }
        log.push(event);
        if keep > 0 && log.len() > keep {
            let excess = log.len() - keep;
            log.drain(0..excess);
        }

        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = self.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象")
            .insert(
                "dimworld_floor_log".into(),
                serde_json::to_value(log).unwrap_or_else(|_| serde_json::json!([])),
            );
    }

    /// 压缩成给演员看的最近发言记录。除了最近几轮，额外保留更早的
    /// “有人让话”样本；否则一旦连续全员开口，pass 会被最近历史淹没。
    pub fn floor_summary(&self, recent_turns: usize, recent_passes: usize) -> Option<String> {
        let log = self.floor_log();
        if log.is_empty() {
            return None;
        }
        let recent_start = log.len().saturating_sub(recent_turns.max(1));
        let recent = &log[recent_start..];
        let mut lines = vec!["[最近发言记录]".to_string()];
        lines.extend(recent.iter().map(floor_event_line));

        let first_recent_turn = recent.first().map(|event| event.turn).unwrap_or(0);
        let mut older_passes: Vec<&FloorEvent> = log[..recent_start]
            .iter()
            .filter(|event| !event.passed.is_empty() && event.turn < first_recent_turn)
            .rev()
            .take(recent_passes)
            .collect();
        if !older_passes.is_empty() {
            older_passes.reverse();
            lines.push("[更早的让话记录]".to_string());
            lines.extend(older_passes.iter().map(|event| floor_event_line(event)));
        }
        Some(lines.join("\n"))
    }
}

fn floor_event_line(event: &FloorEvent) -> String {
    let mut parts = Vec::new();
    if !event.spoke.is_empty() {
        parts.push(format!("{}开口", event.spoke.join("、")));
    }
    if !event.passed.is_empty() {
        parts.push(format!("{}没有开口", event.passed.join("、")));
    }
    if parts.is_empty() {
        parts.push("无人开口".into());
    }
    format!("第{}轮：{}。", event.turn, parts.join("；"))
}

impl Default for ChatFile {
    fn default() -> Self {
        Self {
            header: serde_json::json!({
                "chat_metadata": {},
                "user_name": "unused",
                "character_name": "unused"
            }),
            messages: Vec::new(),
            timing_len_hint: None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_probability() -> i64 {
    100
}

fn default_group_weight() -> i64 {
    100
}

fn meta_string(metadata: &Value, key: &str) -> Option<String> {
    metadata
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn meta_usize(metadata: &Value, key: &str) -> Option<usize> {
    metadata.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_u64().map(|value| value as usize),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    })
}

fn meta_i64(metadata: &Value, key: &str) -> Option<i64> {
    metadata.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    })
}

fn set_meta_string(metadata: &mut serde_json::Map<String, Value>, key: &str, value: Option<&str>) {
    match value {
        Some(value) => {
            metadata.insert(key.into(), Value::String(value.to_string()));
        }
        None => {
            metadata.remove(key);
        }
    }
}

fn set_meta_usize(metadata: &mut serde_json::Map<String, Value>, key: &str, value: Option<usize>) {
    match value {
        Some(value) => {
            metadata.insert(key.into(), serde_json::json!(value));
        }
        None => {
            metadata.remove(key);
        }
    }
}

fn set_meta_i64(metadata: &mut serde_json::Map<String, Value>, key: &str, value: Option<i64>) {
    match value {
        Some(value) => {
            metadata.insert(key.into(), serde_json::json!(value));
        }
        None => {
            metadata.remove(key);
        }
    }
}

/// 世界书条目。`#[serde(default)]` + 原字段名，旧世界书 JSON 可直接反序列化。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorldInfoEntry {
    pub uid: u64,
    pub key: Vec<String>,
    pub keysecondary: Vec<String>,
    pub comment: String,
    pub content: String,
    pub constant: bool,
    pub vectorized: bool,
    #[serde(default = "default_true")]
    pub selective: bool,
    #[serde(rename = "selectiveLogic")]
    pub selective_logic: i64,
    #[serde(rename = "addMemo")]
    pub add_memo: bool,
    pub order: i64,
    /// 0=角色定义前 1=角色定义后 2=作者注释前 3=作者注释后 4=指定深度
    pub position: Value,
    pub disable: bool,
    #[serde(rename = "excludeRecursion")]
    pub exclude_recursion: bool,
    #[serde(rename = "preventRecursion")]
    pub prevent_recursion: bool,
    /// 允许布尔或数字：`true` 等价于层级 1，数字表示首次参与递归的层级。
    #[serde(rename = "delayUntilRecursion")]
    pub delay_until_recursion: Value,
    /// 以下六个开关控制按哪些文本触发：条目可以只按 persona、角色描述、人格、
    /// 深度提示、场景或作者注触发，而不是只能扫聊天记录。
    #[serde(rename = "matchPersonaDescription")]
    pub match_persona_description: bool,
    #[serde(rename = "matchCharacterDescription")]
    pub match_character_description: bool,
    #[serde(rename = "matchCharacterPersonality")]
    pub match_character_personality: bool,
    #[serde(rename = "matchCharacterDepthPrompt")]
    pub match_character_depth_prompt: bool,
    #[serde(rename = "matchScenario")]
    pub match_scenario: bool,
    #[serde(rename = "matchCreatorNotes")]
    pub match_creator_notes: bool,
    #[serde(default = "default_probability")]
    pub probability: i64,
    #[serde(rename = "useProbability", default = "default_true")]
    pub use_probability: bool,
    pub depth: i64,
    pub group: String,
    #[serde(rename = "groupOverride")]
    pub group_override: bool,
    #[serde(rename = "groupWeight", default = "default_group_weight")]
    pub group_weight: i64,
    #[serde(rename = "scanDepth")]
    pub scan_depth: Option<Value>,
    /// 该条目不计入世界书预算，但仍会正常计数、注入。
    #[serde(rename = "ignoreBudget")]
    pub ignore_budget: bool,
    #[serde(rename = "caseSensitive")]
    pub case_sensitive: Option<Value>,
    #[serde(rename = "matchWholeWords")]
    pub match_whole_words: Option<Value>,
    #[serde(rename = "useGroupScoring")]
    pub use_group_scoring: Option<Value>,
    #[serde(rename = "automationId")]
    pub automation_id: String,
    pub role: i64,
    pub sticky: i64,
    pub cooldown: i64,
    pub delay: i64,
    /// `outletName`：position=7 时把内容送到命名 outlet。
    #[serde(rename = "outletName")]
    pub outlet_name: String,
    /// 条目的 `extensions` 容器；保存时原样写回，避免丢三方扩展字段。
    #[serde(default = "default_world_extensions")]
    pub extensions: Value,
    /// `characterFilter`：按角色名/标签包含或排除本条目。
    #[serde(rename = "characterFilter")]
    pub character_filter: Option<Value>,
    /// `triggers`：自动化扩展使用的触发描述，当前原样保留。
    #[serde(default)]
    pub triggers: Vec<Value>,
}

fn default_world_extensions() -> Value {
    serde_json::json!({})
}

impl WorldInfoEntry {
    pub fn position_number(&self) -> i64 {
        let direct = match &self.position {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.parse().ok(),
            _ => None,
        };
        direct
            .or_else(|| self.extensions.get("position").and_then(Value::as_i64))
            .unwrap_or(0)
    }

    /// 世界书角色：0=system 1=user 2=assistant。只对 `atDepth` 有意义。
    pub fn role_name(&self) -> &'static str {
        match self.role {
            1 => "user",
            2 => "assistant",
            _ => "system",
        }
    }

    /// `characterFilter` 语义：names/tags 命中才包含；`isExclude=true` 时命中就排除。
    /// 没有过滤器或过滤器为空表示对所有角色生效。
    pub fn applies_to_character(&self, id: &str, name: &str, tags: &[String]) -> bool {
        let Some(filter) = self.character_filter.as_ref().and_then(Value::as_object) else {
            return true;
        };
        let names: Vec<&str> = filter
            .get("names")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let filter_tags: Vec<&str> = filter
            .get("tags")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if names.is_empty() && filter_tags.is_empty() {
            return true;
        }
        let name_hit = names
            .iter()
            .any(|item| item.eq_ignore_ascii_case(id) || item.eq_ignore_ascii_case(name));
        let tag_hit = tags.iter().any(|tag| {
            filter_tags
                .iter()
                .any(|item| item.eq_ignore_ascii_case(tag))
        });
        let hit = name_hit || tag_hit;
        let exclude = filter
            .get("isExclude")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if exclude { !hit } else { hit }
    }

    pub fn is_enabled(&self) -> bool {
        !self.disable
    }

    /// `delayUntilRecursion` 兼容旧布尔值和数字层级；0 / false 表示关闭。
    pub fn delay_until_recursion_level(&self) -> usize {
        match &self.delay_until_recursion {
            Value::Bool(true) => 1,
            Value::Number(n) => n.as_u64().unwrap_or(0) as usize,
            Value::String(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
}

/// 世界书文件：`{ "entries": { "0": {...}, ... } }`。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorldInfoBook {
    pub entries: BTreeMap<String, WorldInfoEntry>,
}

/// 聊天内的世界书计时状态。`start/end` 都是“聊天气泡条数”的快照；
/// `end > 当前条数` 表示仍然生效。只存 uid，旧聊天没有这个字段时视为空。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct TimedWorldEffect {
    pub start: usize,
    pub end: usize,
}

/// `chat_metadata.timedWorldInfo` 的 Rust 形态。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TimedWorldInfo {
    pub sticky: BTreeMap<u64, TimedWorldEffect>,
    pub cooldown: BTreeMap<u64, TimedWorldEffect>,
}

impl TimedWorldInfo {
    /// 清掉已经到期的效果，避免聊天越久 metadata 越大。
    pub fn prune(&mut self, chat_len: usize) {
        self.sticky.retain(|_, effect| effect.end > chat_len);
        self.cooldown.retain(|_, effect| effect.end > chat_len);
    }

    pub fn is_sticky(&self, uid: u64, chat_len: usize) -> bool {
        self.sticky
            .get(&uid)
            .is_some_and(|effect| effect.end > chat_len)
    }

    pub fn is_cooling(&self, uid: u64, chat_len: usize) -> bool {
        self.cooldown
            .get(&uid)
            .is_some_and(|effect| effect.end > chat_len)
    }

    /// 生成成功后推进计时。`start_len` 是回复落盘后的消息条数；
    /// 已经在计时中的条目不会因为再次触发被无限续期。
    pub fn record(&mut self, entries: &[WorldInfoEntry], activated: &[u64], start_len: usize) {
        for uid in activated {
            let Some(entry) = entries.iter().find(|entry| entry.uid == *uid) else {
                continue;
            };
            if entry.sticky > 0 && !self.sticky.contains_key(uid) {
                self.sticky.insert(
                    *uid,
                    TimedWorldEffect {
                        start: start_len,
                        end: start_len.saturating_add(entry.sticky as usize),
                    },
                );
            }
            if entry.cooldown > 0 && !self.cooldown.contains_key(uid) {
                self.cooldown.insert(
                    *uid,
                    TimedWorldEffect {
                        start: start_len,
                        end: start_len.saturating_add(entry.cooldown as usize),
                    },
                );
            }
        }
    }
}

/// Prompt Manager 的一条内置/自定义提示词。`marker=true` 表示占位标记，
/// 内容由编译器对应区块生成；其余条目可作为自定义提示词导入。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StPromptItem {
    pub identifier: String,
    pub name: String,
    pub system_prompt: bool,
    pub role: String,
    pub content: String,
    pub marker: bool,
}

/// `prompt_order[].order[]` 的一项。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct StPromptOrderEntry {
    pub identifier: String,
    pub enabled: bool,
}

/// `prompt_order` 按角色（数字索引）保存的一组顺序；本项目保留原始结构。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StPromptOrderGroup {
    pub character_id: Value,
    pub order: Vec<StPromptOrderEntry>,
}

impl StPromptOrderGroup {
    pub fn character_key(&self) -> String {
        match &self.character_id {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        }
    }
}

/// 生成参数预设（sampler + 上下文预算）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationPreset {
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: i64,
    pub max_tokens: i64,
    pub max_context: usize,
    pub system_prompt: String,
    pub post_history_instructions: String,
    pub stop: Vec<String>,
    pub frequency_penalty: f32,
    pub presence_penalty: f32,
    /// 采样器扩展；0 / 1 / 空对象表示不发送。
    pub min_p: f32,
    pub repetition_penalty: f32,
    pub dynatemp_range: f32,
    pub dynatemp_exponent: f32,
    pub logit_bias: BTreeMap<String, f32>,
    /// OpenAI 兼容网关的 reasoning effort；None 表示不显式发送。
    pub reasoning_effort: Option<String>,
    /// 预设级 Prompt Manager 条目；与会话级条目合并，按同区块 order 排序。
    pub custom_prompts: Vec<CustomPrompt>,
    /// 非空时替代角色描述/人格/场景/Persona 四个独立区块，作为一个整体故事模板。
    pub story_string: String,
    /// Context 预设：示例对话与聊天历史之间插入的系统串。
    pub chat_start: String,
    /// Context 预设：示例对话之间的分隔串；空表示不加分隔。
    pub example_separator: String,
    /// 0=剧情内（场景后） 1=聊天深度 2=主提示词前。
    pub story_string_position: i64,
    /// 0=system 1=user 2=assistant；与 `story_string_position=1` 配合。
    pub story_string_role: i64,
    /// `story_string_position=1` 时从历史末尾往前数的深度。
    pub story_string_depth: usize,
    /// `trim_sentences` / `single_line`：只影响空白整理，不改变内容。
    pub trim_sentences: bool,
    pub single_line: bool,
    /// Instruct 预设字段；None 表示只使用会话级 Instruct 设置。
    pub instruct: Option<InstructSettings>,
    /// `prompts` 原始条目；导入后可完整导出。
    pub prompts: Vec<StPromptItem>,
    /// `prompt_order` 原始分组；会话没有显式顺序时按角色取用。
    pub prompt_order_groups: Vec<StPromptOrderGroup>,
    /// 非空时包裹每条聊天历史与用户输入；支持 {{name}} / {{message}} / {{role}}。
    pub context_template: String,
}

impl Default for GenerationPreset {
    fn default() -> Self {
        Self {
            temperature: 1.0,
            top_p: 1.0,
            top_k: 0,
            // 推理模型会把隐藏推理也算进 max_tokens；300 的旧默认常被推理吃光，
            // 正文还没开始就 finish。1024 留出正文空间，同时仍限制单轮长度。
            max_tokens: 1024,
            max_context: 8192,
            system_prompt:
                "Write {{char}}'s next reply in a fictional chat between {{char}} and {{user}}."
                    .into(),
            post_history_instructions: String::new(),
            stop: Vec::new(),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: BTreeMap::new(),
            reasoning_effort: None,
            custom_prompts: Vec::new(),
            story_string: String::new(),
            chat_start: String::new(),
            example_separator: String::new(),
            story_string_position: 0,
            story_string_role: 0,
            story_string_depth: 1,
            trim_sentences: false,
            single_line: false,
            instruct: None,
            prompts: Vec::new(),
            prompt_order_groups: Vec::new(),
            context_template: String::new(),
        }
    }
}

impl GenerationPreset {
    /// 会话没有显式 prompt_order 时，按预设的角色分组取顺序。
    pub fn prompt_order_for_character(&self, character_id: &str) -> Option<Vec<PromptSection>> {
        if self.prompt_order_groups.is_empty() {
            return None;
        }
        let order = self
            .prompt_order_groups
            .iter()
            .find(|group| group.character_key() == character_id)
            .or_else(|| self.prompt_order_groups.first())
            .map(|group| group.order.as_slice())
            .unwrap_or(&[]);
        let mut sections = Vec::new();
        for entry in order.iter().filter(|entry| entry.enabled) {
            if let Some(section) = prompt_section_for_identifier(&entry.identifier)
                && !sections.contains(&section)
            {
                sections.push(section);
            }
        }
        (!sections.is_empty()).then_some(sections)
    }
}

fn prompt_section_for_identifier(identifier: &str) -> Option<PromptSection> {
    match identifier.trim().to_ascii_lowercase().as_str() {
        "main" => Some(PromptSection::System),
        "worldinfobefore" => Some(PromptSection::WorldBefore),
        "personadescription" => Some(PromptSection::Persona),
        "chardescription" => Some(PromptSection::CharacterDescription),
        "charpersonality" => Some(PromptSection::CharacterPersonality),
        "scenario" => Some(PromptSection::Scenario),
        "worldinfoafter" => Some(PromptSection::WorldAfter),
        "dialogueexamples" => Some(PromptSection::Examples),
        "chathistory" => Some(PromptSection::ChatHistory),
        "jailbreak" => Some(PromptSection::PostHistory),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_record_effectiveness_respects_status_and_window() {
        let mut record = MemoryRecord {
            text: "北边的路被雪封了".into(),
            ..Default::default()
        };
        assert!(record.is_effective_at(1_000));
        record.valid_from_ms = Some(2_000);
        assert!(!record.is_effective_at(1_000));
        assert!(record.is_effective_at(2_000));
        record.valid_to_ms = Some(3_000);
        assert!(!record.is_effective_at(3_000));
        record.status = MemoryStatus::Archived;
        assert!(!record.is_effective_at(2_500));
        record.status = MemoryStatus::Active;
        assert!(record.is_effective_at(2_500));
    }

    #[test]
    fn memory_audit_appends_actor_and_note() {
        let mut record = MemoryRecord::default();
        record.audit("create", Some("api".into()), Some("测试".into()));
        assert_eq!(record.audit.len(), 1);
        assert_eq!(record.audit[0].action, "create");
        assert_eq!(record.audit[0].actor.as_deref(), Some("api"));
        assert!(record.audit[0].at_ms > 0);
    }

    #[test]
    fn memory_visibility_honors_actor_faction_and_owner_fallback() {
        let mut record = MemoryRecord {
            scope: MemoryScope::Group {
                group_id: "night".into(),
            },
            text: "北边的路被雪封了".into(),
            ..Default::default()
        };
        assert!(record.is_visible_to("lyra", None));
        record.visibility = MemoryVisibility::Private;
        assert!(!record.is_visible_to("lyra", None));
        record.visible_to = vec!["lyra".into()];
        assert!(record.is_visible_to("lyra", None));
        assert!(!record.is_visible_to("rowan", None));
        record.visibility = MemoryVisibility::Faction;
        record.visible_to = vec!["night-watch".into()];
        assert!(record.is_visible_to("rowan", Some("night-watch")));
        assert!(!record.is_visible_to("rowan", Some("thieves")));
        record.visibility = MemoryVisibility::CharacterOnly;
        record.visible_to.clear();
        record.scope = MemoryScope::GroupMember {
            group_id: "night".into(),
            character_id: "lyra".into(),
        };
        assert!(record.is_visible_to("lyra", None));
        assert!(!record.is_visible_to("rowan", None));
    }

    #[test]
    fn chat_settings_roundtrip_keeps_custom_header_fields() {
        let mut chat = ChatFile::default();
        chat.header["custom"] = serde_json::json!("keep-me");
        let settings = ChatSettings {
            user_name: Some("旅人".into()),
            persona_description: Some("A traveler.".into()),
            memory_summary: Some("They met at the forest inn.".into()),
            author_note: Some("Stay in character.".into()),
            author_note_depth: Some(3),
            temperature: Some(1.1),
            top_p: Some(0.95),
            max_tokens: Some(320),
            frequency_penalty: Some(0.2),
            presence_penalty: Some(0.1),
            persona_id: Some("traveler".into()),
            hidden: true,
            disabled_world_info: vec![2, 7],
            prompt_order: Some(vec![
                PromptSection::Persona,
                PromptSection::ChatHistory,
                PromptSection::System,
            ]),
            instruct: Some(InstructSettings {
                enabled: true,
                user_prefix: "### Instruction:\n".into(),
                user_suffix: "\n\n".into(),
                ..Default::default()
            }),
            vector_memory_enabled: Some(true),
            ..Default::default()
        };
        chat.set_settings(&settings);
        assert_eq!(chat.settings(), settings);
        assert_eq!(chat.header["custom"], "keep-me");
        let temperature = chat.header["chat_metadata"]["dimworld_rust_settings"]["temperature"]
            .as_f64()
            .unwrap();
        assert!((temperature - 1.1).abs() < 0.0001);
    }

    #[test]
    fn parses_embedded_character_book() {
        let value = serde_json::json!({
            "data": {
                "name": "Seraphina",
                "character_book": {
                    "name": "Eldoria",
                    "entries": [{
                        "id": 0,
                        "keys": ["dragon", "forest"],
                        "secondary_keys": [],
                        "content": "Dragons live in the forest.",
                        "comment": "lore",
                        "insertion_order": 100,
                        "enabled": true,
                        "position": "before_char",
                        "constant": false,
                        "selective": true
                    }]
                }
            }
        });
        let card = CharacterCard::from_card_json(&value);
        let entries = card.character_book_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, vec!["dragon", "forest"]);
        assert_eq!(entries[0].order, 100);
        assert!(!entries[0].disable);
        assert_eq!(entries[0].position_number(), 0);
        assert!(card.character_book.is_some());
    }

    #[test]
    fn parses_character_depth_prompt() {
        let value = serde_json::json!({
            "data": {
                "name": "Seraphina",
                "extensions": {
                    "depth_prompt": {
                        "prompt": "Stay in character.",
                        "depth": 3,
                        "role": "assistant"
                    }
                }
            }
        });
        let card = CharacterCard::from_card_json(&value);
        let depth = card.depth_prompt.as_ref().unwrap();
        assert_eq!(depth.prompt, "Stay in character.");
        assert_eq!(depth.normalized_depth(), 3);
        assert_eq!(depth.normalized_role(), "assistant");
    }

    #[test]
    fn group_strategy_round_robin_and_mention() {
        let mut group = Group::new("inn", "北境旅店");
        group.members = vec!["Lyra".into(), "Rowan".into()];
        group.speaker_strategy = GroupSpeakerStrategy::RoundRobin;
        let empty = ChatFile::default();
        assert_eq!(group.pick_speaker(&empty, "").as_deref(), Some("Lyra"));

        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage {
            is_user: true,
            mes: "hello".into(),
            ..Default::default()
        });
        chat.messages.push(ChatMessage {
            mes: "first reply".into(),
            ..Default::default()
        });
        assert_eq!(group.pick_speaker(&chat, "").as_deref(), Some("Rowan"));

        group.speaker_strategy = GroupSpeakerStrategy::Mention;
        assert_eq!(
            group.pick_speaker(&empty, "@Rowan 你怎么看？").as_deref(),
            Some("Rowan")
        );
        // 没有点名时退回轮转，不把群聊卡死。
        assert_eq!(group.pick_speaker(&empty, "继续").as_deref(), Some("Lyra"));
    }

    #[test]
    fn group_round_robin_skips_last_speaker_only_when_self_responses_disabled() {
        let mut group = Group::new("inn", "北境旅店");
        group.members = vec!["Lyra".into(), "Rowan".into()];
        group.speaker_strategy = GroupSpeakerStrategy::RoundRobin;
        let profiles = vec![
            member("Lyra", "莱拉", "旅店老板娘"),
            member("Rowan", "罗文", "雪原猎手"),
        ];
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage {
            name: "Rowan".into(),
            mes: "北门封了。".into(),
            ..Default::default()
        });
        chat.messages.push(ChatMessage {
            name: "Lyra".into(),
            mes: "那就先住下。".into(),
            ..Default::default()
        });
        // spoken=2，轮转本会再选 Lyra；关闭连续发言后跳到 Rowan。
        assert_eq!(
            group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
            Some("Lyra")
        );
        group.allow_self_responses = false;
        assert_eq!(
            group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
            Some("Rowan")
        );
        // 只剩一个可用成员时不能卡死。
        group.disabled_members = vec!["Rowan".into()];
        assert_eq!(
            group.pick_speaker_profiled(&chat, "", &profiles).as_deref(),
            Some("Lyra")
        );
    }

    #[test]
    fn group_manual_does_not_guess_speaker_and_old_json_defaults_to_manual() {
        let group: Group = serde_json::from_value(serde_json::json!({
            "id": "inn",
            "name": "北境旅店",
            "members": ["Lyra"]
        }))
        .unwrap();
        assert_eq!(group.speaker_strategy, GroupSpeakerStrategy::Manual);
        assert!(group.member_config.is_empty());
        assert!(group.pick_speaker(&ChatFile::default(), "").is_none());
    }

    fn member(id: &str, name: &str, description: &str) -> GroupMemberProfile {
        GroupMemberProfile {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            ..Default::default()
        }
    }

    #[test]
    fn group_smart_prefers_semantic_match_and_display_name_mention() {
        let mut group = Group::new("inn", "北境旅店");
        group.members = vec!["Lyra".into(), "Rowan".into()];
        group.speaker_strategy = GroupSpeakerStrategy::Smart;
        let profiles = vec![
            member("Lyra", "莱拉", "城里的吟游诗人，擅长音乐与传闻"),
            member("Rowan", "罗文", "雪原猎手，擅长弓与追踪"),
        ];
        assert_eq!(
            group
                .pick_speaker_profiled(&ChatFile::default(), "雪原上有什么动静？", &profiles)
                .as_deref(),
            Some("Rowan")
        );
        assert_eq!(
            group
                .pick_speaker_profiled(&ChatFile::default(), "@罗文 你来带路", &profiles)
                .as_deref(),
            Some("Rowan")
        );
    }

    #[test]
    fn group_smart_respects_cooldown_but_never_blocks_everyone() {
        let mut group = Group::new("inn", "北境旅店");
        group.members = vec!["Lyra".into(), "Rowan".into()];
        group.speaker_strategy = GroupSpeakerStrategy::Smart;
        group.member_config.insert(
            "Lyra".into(),
            GroupMemberConfig {
                weight: 10,
                cooldown: 2,
            },
        );
        let profiles = vec![
            member("Lyra", "莱拉", "城里的吟游诗人，擅长音乐与传闻"),
            member("Rowan", "罗文", "雪原猎手，擅长弓与追踪"),
        ];
        let mut chat = ChatFile::default();
        chat.messages.push(ChatMessage {
            is_user: true,
            mes: "莱拉，唱首歌".into(),
            ..Default::default()
        });
        chat.messages.push(ChatMessage {
            name: "Lyra".into(),
            mes: "……".into(),
            ..Default::default()
        });
        // 莱拉刚说话，且语义虽然命中也要先冷却；只剩罗文可选。
        assert_eq!(
            group
                .pick_speaker_profiled(&chat, "莱拉，唱首歌", &profiles)
                .as_deref(),
            Some("Rowan")
        );
        group.member_config.insert(
            "Rowan".into(),
            GroupMemberConfig {
                weight: 1,
                cooldown: 2,
            },
        );
        chat.messages.push(ChatMessage {
            name: "Rowan".into(),
            mes: "……".into(),
            ..Default::default()
        });
        // 两人都在冷却时仍必须有人开口，不能返回空。
        assert!(
            group
                .pick_speaker_profiled(&chat, "谁来说说", &profiles)
                .is_some()
        );
    }

    #[test]
    fn group_member_config_round_trips_and_weights_are_clamped() {
        let mut group = Group::new("inn", "北境旅店");
        group.members = vec!["Lyra".into()];
        group.speaker_strategy = GroupSpeakerStrategy::Smart;
        group.member_config.insert(
            "Lyra".into(),
            GroupMemberConfig {
                weight: 0,
                cooldown: 3,
            },
        );
        let json = serde_json::to_value(&group).unwrap();
        assert_eq!(json["speaker_strategy"], "smart");
        assert_eq!(json["member_config"]["Lyra"]["cooldown"], 3);
        assert_eq!(group.member_config["Lyra"].normalized_weight(), 1);
    }

    #[test]
    fn timed_world_info_round_trips_through_chat_header() {
        let mut chat = ChatFile::default();
        let mut info = TimedWorldInfo::default();
        info.sticky.insert(7, TimedWorldEffect { start: 2, end: 5 });
        info.cooldown
            .insert(8, TimedWorldEffect { start: 2, end: 9 });
        chat.set_timed_world_info(&info);
        assert_eq!(chat.timed_world_info(), info);
        assert!(chat.header["chat_metadata"]["timedWorldInfo"].is_object());
    }

    #[test]
    fn floor_log_keeps_recent_turns_and_older_passes() {
        let mut chat = ChatFile::default();
        for turn in 1..=10 {
            chat.record_floor_event(
                FloorEvent {
                    turn,
                    baton: "艾琳".into(),
                    spoke: vec!["艾琳".into(), "巴伦".into()],
                    passed: if turn == 2 {
                        vec!["米拉".into()]
                    } else {
                        Vec::new()
                    },
                },
                24,
            );
        }
        let summary = chat.floor_summary(3, 2).expect("floor summary");
        assert!(summary.contains("第8轮：艾琳、巴伦开口。"));
        assert!(summary.contains("第10轮：艾琳、巴伦开口。"));
        assert!(summary.contains("[更早的让话记录]"));
        assert!(summary.contains("第2轮：艾琳、巴伦开口；米拉没有开口。"));

        // 同一 turn 重试时覆盖，不重复追加。
        chat.record_floor_event(
            FloorEvent {
                turn: 10,
                baton: "米拉".into(),
                spoke: vec!["艾琳".into()],
                passed: vec!["巴伦".into(), "米拉".into()],
            },
            24,
        );
        assert_eq!(chat.floor_log().len(), 10);
        let summary = chat.floor_summary(1, 0).expect("floor summary");
        assert!(summary.contains("第10轮：艾琳开口；巴伦、米拉没有开口。"));
    }

    #[test]
    fn floor_log_caps_entries_without_touching_other_header_fields() {
        let mut chat = ChatFile::default();
        chat.header["custom"] = serde_json::json!("keep-me");
        for turn in 1..=30 {
            chat.record_floor_event(
                FloorEvent {
                    turn,
                    baton: "艾琳".into(),
                    spoke: vec!["艾琳".into()],
                    passed: Vec::new(),
                },
                5,
            );
        }
        assert_eq!(chat.floor_log().len(), 5);
        assert_eq!(chat.floor_log()[0].turn, 26);
        assert_eq!(chat.header["custom"], "keep-me");
    }

    #[test]
    fn world_info_delay_until_recursion_accepts_bool_and_number() {
        let book: WorldInfoBook = serde_json::from_value(serde_json::json!({
            "entries": {
                "0": {"delayUntilRecursion": true},
                "1": {"delayUntilRecursion": 3},
                "2": {},
                "3": {"delayUntilRecursion": false}
            }
        }))
        .unwrap();
        assert_eq!(book.entries["0"].delay_until_recursion_level(), 1);
        assert_eq!(book.entries["1"].delay_until_recursion_level(), 3);
        assert_eq!(book.entries["2"].delay_until_recursion_level(), 0);
        assert_eq!(book.entries["3"].delay_until_recursion_level(), 0);
    }

    #[test]
    fn group_only_greetings_and_card_regex_roundtrip() {
        let card = CharacterCard::from_card_json(&serde_json::json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Lyra",
                "first_mes": "单聊开场",
                "group_only_greetings": ["群开场一", "群开场二"],
                "extensions": {
                    "regex_scripts": [{
                        "scriptName": "替换名字",
                        "findRegex": "/Lyra/g",
                        "replaceString": "莱拉",
                        "placement": [2],
                        "disabled": false,
                        "trimStrings": [],
                        "runOnEdit": true
                    }]
                }
            }
        }));
        assert_eq!(card.group_only_greetings.len(), 2);
        assert_eq!(card.regex_scripts.len(), 1);
        assert_eq!(card.regex_scripts[0].find, "/Lyra/g");
        assert_eq!(card.regex_scripts[0].placement, vec![2]);

        let exported = card.to_card_json();
        assert_eq!(exported["data"]["group_only_greetings"][1], "群开场二");
        assert_eq!(
            exported["data"]["extensions"]["regex_scripts"][0]["scriptName"],
            "替换名字"
        );
        assert_eq!(
            exported["data"]["extensions"]["regex_scripts"][0]["runOnEdit"],
            false
        );
    }

    #[test]
    fn group_json_reads_native_fields() {
        let group = Group::from_json_value(&serde_json::json!({
            "id": "inn",
            "name": "北境旅店",
            "members": ["Lyra", "Rowan"],
            "avatar": "/img/inn.png",
            "speaker_strategy": "smart",
            "generation_mode": "append_disabled",
            "auto_mode_delay_ms": 5000,
            "generation_mode_join_prefix": "{{char}}：",
            "generation_mode_join_suffix": "（{{char}}）",
            "fav": true,
            "hide_muted_sprites": true,
            "chat_id": "night-1",
            "chats": ["night-1", "night-2"]
        }))
        .unwrap();
        assert_eq!(group.speaker_strategy, GroupSpeakerStrategy::Smart);
        assert_eq!(group.generation_mode, GroupGenerationMode::AppendDisabled);
        assert_eq!(group.auto_mode_delay_ms, 5000);
        assert_eq!(group.avatar.as_deref(), Some("/img/inn.png"));
        assert!(group.fav);
        assert!(group.hide_muted_sprites);
        assert_eq!(group.chat_id.as_deref(), Some("night-1"));
        assert_eq!(group.chats, vec!["night-1", "night-2"]);
    }

    #[test]
    fn group_json_rejects_legacy_numeric_generation_mode() {
        let error = Group::from_json_value(&serde_json::json!({
            "id": "inn",
            "name": "北境旅店",
            "generation_mode": 2
        }));
        assert!(error.is_err());
    }

    #[test]
    fn chat_metadata_maps_native_author_note_and_clears_removed_values() {
        let mut chat = ChatFile {
            header: serde_json::json!({
                "chat_metadata": {
                    "note_prompt": "保持克制。",
                    "note_interval": 3,
                    "note_depth": 2,
                    "note_position": 1,
                    "note_role": 2,
                    "scenario": "暴风雪封山。",
                    "system_prompt": "Stay in character.",
                    "world_info": ["frost"],
                    "persona": "traveler",
                    "preset": "导入 预设",
                    "variables": { "weather": "snow", "trust": 3 }
                }
            }),
            ..Default::default()
        };
        let settings = chat.settings();
        assert_eq!(settings.author_note.as_deref(), Some("保持克制。"));
        assert_eq!(settings.author_note_interval, Some(3));
        assert_eq!(settings.author_note_depth, Some(2));
        assert_eq!(settings.author_note_position, Some(1));
        assert_eq!(settings.author_note_role, Some(2));
        assert_eq!(settings.scenario_override.as_deref(), Some("暴风雪封山。"));
        assert_eq!(
            settings.system_prompt_override.as_deref(),
            Some("Stay in character.")
        );
        assert_eq!(settings.world_id.as_deref(), Some("frost"));
        assert_eq!(settings.variables.as_ref().unwrap()["weather"], "snow");

        chat.set_settings(&ChatSettings {
            author_note_interval: Some(0),
            author_note_position: Some(2),
            author_note_role: Some(1),
            scenario_override: None,
            system_prompt_override: Some("New system".into()),
            world_id: None,
            ..settings
        });
        let metadata = chat.header["chat_metadata"].as_object().unwrap();
        assert_eq!(metadata["note_interval"], 0);
        assert_eq!(metadata["note_position"], 2);
        assert_eq!(metadata["note_role"], 1);
        assert!(metadata.get("scenario").is_none());
        assert!(metadata.get("world_info").is_none());
        assert_eq!(metadata["system_prompt"], "New system");
    }

    #[test]
    fn legacy_default_prompt_order_upgrades_to_named_blocks() {
        let mut chat = ChatFile::default();
        let stored = serde_json::to_value(ChatSettings {
            prompt_order: Some(LEGACY_DEFAULT_PROMPT_ORDER.to_vec()),
            ..Default::default()
        })
        .unwrap();
        chat.header = serde_json::json!({
            "chat_metadata": { "dimworld_rust_settings": stored }
        });
        assert_eq!(
            chat.settings().prompt_order.unwrap(),
            DEFAULT_PROMPT_ORDER.to_vec()
        );

        chat.header = serde_json::json!({
            "chat_metadata": {
                "dimworld_rust_settings": {
                    "prompt_order": ["persona", "chat_history", "system"]
                }
            }
        });
        assert_eq!(
            chat.settings().prompt_order.unwrap(),
            vec![
                PromptSection::Persona,
                PromptSection::ChatHistory,
                PromptSection::System
            ]
        );
    }

    #[test]
    fn world_entry_position_role_and_character_filter() {
        let entry: WorldInfoEntry = serde_json::from_value(serde_json::json!({
            "uid": 7,
            "key": ["snow"],
            "content": "雪线以北没有回程。",
            "position": 4,
            "role": 2,
            "depth": 3,
            "outletName": "lore",
            "characterFilter": {
                "isExclude": false,
                "names": ["Lyra", "Rowan"],
                "tags": ["north"]
            },
            "extensions": { "position": 4 }
        }))
        .unwrap();
        assert_eq!(entry.position_number(), 4);
        assert_eq!(entry.role_name(), "assistant");
        assert!(entry.applies_to_character("Lyra", "莱拉", &[]));
        assert!(!entry.applies_to_character("Mira", "米拉", &[]));
        assert!(entry.applies_to_character("Mira", "米拉", &["north".into()]));
    }

    #[test]
    fn hidden_message_stays_out_of_active_text_semantics() {
        let mut message = ChatMessage::assistant("Lyra", "原始回复");
        assert!(!message.is_hidden());
        message.set_hidden(true);
        assert!(message.is_hidden());
        assert_eq!(message.active_text(), "原始回复");
        message.set_hidden(false);
        assert!(!message.is_hidden());

        assert_eq!(message.reasoning(), None);
        message.set_reasoning("先算 3×4×2。");
        assert_eq!(message.reasoning(), Some("先算 3×4×2。"));
        message.set_reasoning("  ");
        assert_eq!(message.reasoning(), None);
    }

    #[test]
    fn character_voice_round_trips_through_extensions() {
        let value = serde_json::json!({
            "spec": "chara_card_v2",
            "data": {
                "name": "Lyra",
                "extensions": { "dimworld_voice": "nova" }
            }
        });
        let card = CharacterCard::from_card_json(&value);
        assert_eq!(card.voice.as_deref(), Some("nova"));
        let exported = card.to_card_json();
        assert_eq!(
            exported["data"]["extensions"]["dimworld_voice"],
            serde_json::json!("nova")
        );
    }

    #[test]
    fn emotion_inference_is_stable_and_writes_message_extra() {
        assert_eq!(infer_emotion("哈哈哈，笑死我了"), "laugh");
        assert_eq!(infer_emotion("我有点困，先睡了"), "sleepy");
        assert_eq!(infer_emotion("嗯。"), "neutral");

        let mut message = ChatMessage::assistant("Lyra", "她脸红了，别过脸去。");
        assert_eq!(message.emotion(), None);
        message.set_emotion_from_text();
        assert_eq!(message.emotion(), Some("shy"));
    }
}
