//! 领域层：只放类型和纯规则，不做 IO。
//!
//! 这一层的字段名刻意沿用社区通用的磁盘格式（角色卡 v2、聊天消息、
//! 世界书条目），因为“能被旧数据导入”是复刻的第一优先级。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod chat;
pub use chat::*;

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

/// 地点别名：模型常把“大钟楼齿轮室”缩成“齿轮室”。只要一个是另一个的
/// 子串，就按同一地点处理，避免回到旧地点时被误判成新地点。
/// “门口/入口/里/外”这类方向后缀不构成新地点：玩家说“退到齿轮室门口”
/// 时仍在同一间屋子的视野里，不能因此把原本在场的人全部踢出主镜头。
pub fn same_place(left: &str, right: &str) -> bool {
    fn place_core(place: &str) -> &str {
        let mut core = place.trim();
        for suffix in [
            "门口", "门外", "门内", "入口", "出口", "里面", "外面", "外", "内", "里",
        ] {
            if let Some(stripped) = core.strip_suffix(suffix) {
                let stripped = stripped.trim();
                if stripped.chars().count() >= 2 {
                    core = stripped;
                    break;
                }
            }
        }
        core
    }

    let left = place_core(left);
    let right = place_core(right);
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left == right {
        return true;
    }
    let (shorter, longer) = if left.chars().count() <= right.chars().count() {
        (left, right)
    } else {
        (right, left)
    };
    shorter.chars().count() >= 2 && longer.contains(shorter)
}

/// 当前场景的可编辑快照。存在 chat header 里，跟着分支/导出一起走。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct SceneState {
    /// 故事内天数，可带小数；`None` 表示还没定。
    pub day: Option<f64>,
    pub time_of_day: String,
    /// 当前天气，短句（“细雨”“起了白雾”）。由导演或节拍改，代码只负责
    /// 保存和渲染，不做自动气象模拟——天气是叙事，不是随机数。
    pub weather: String,
    /// 按地点记住的天气。键是地点，值是那里的天气短句；换到某地时恢复
    /// 当地天气，让“山里下雪、城里晴”成立。`weather` 始终是当前地点的
    /// 镜像，渲染和提示词只读 `weather`。
    pub location_weather: BTreeMap<String, String>,
    pub location: String,
    /// 在场角色 id；群聊里用来对照导演 present。
    pub present: Vec<String>,
    /// 分头行动时每个角色自己的地点；键是 actor id。没有条目的角色
    /// 跟随 `location`。空表表示全员在同一场景，兼容旧数据。
    pub actor_locations: BTreeMap<String, String>,
    pub recent_events: Vec<String>,
    pub notes: String,
    /// 按地点拆开的记忆摘要。键是地点，值只包含该地点的人能看见/听见的事；
    /// 不能塞进全局 `memory_summary`，否则离场角色会从摘要里偷看到玩家那边。
    pub location_summaries: BTreeMap<String, String>,
    /// 每个地点已经压缩到第几条本地可见消息，用来避免重复摘要。
    pub location_summary_counts: BTreeMap<String, usize>,
    /// 与本场状态绑定的场景图；由服务端生成或后台写入，不参与提示词。
    pub image_url: Option<String>,
    /// 故事时钟：从第 1 天 00:00 起算的分钟数。`0` 表示还没建立，
    /// 首次推进时从 `day` + `time_of_day` 的文字推算一次。
    ///
    /// 单独存分钟而不是只靠 `day: f64`，是因为“第 3 天 傍晚”到“第 3 天 深夜”
    /// 用小数天表示会变成 3.6、3.9 这种读起来不像人话的数字；时钟以分钟为准，
    /// `day` 只保留整数天，时段仍写自然语言。
    pub clock_minutes: u64,
    pub updated_at_ms: u64,
}

/// 推进故事时钟的结果。只带可读标签和跨度，方便直接写进回响或前端提示。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockShift {
    pub from_minutes: u64,
    pub to_minutes: u64,
    /// 本次推进的分钟数。
    pub minutes: u32,
    /// 跨过了几个午夜。
    pub crossed_days: u64,
    pub from_label: String,
    pub to_label: String,
}

impl Default for ClockShift {
    fn default() -> Self {
        Self {
            from_minutes: 0,
            to_minutes: 0,
            minutes: 0,
            crossed_days: 0,
            from_label: String::new(),
            to_label: String::new(),
        }
    }
}

/// 把自然语言时段折成分钟偏移。认不出来时按上午 9 点算，
/// 因为“没写时间”通常是作者懒得写，而不是深夜。
fn period_minutes(text: &str) -> u64 {
    let text = text.trim();
    if text.is_empty() {
        return 9 * 60;
    }
    const TABLE: &[(&[&str], u64)] = &[
        (&["深夜", "午夜", "子夜", "凌晨三", "三更"], 23 * 60),
        (&["凌晨", "破晓前", "四更", "五更"], 4 * 60),
        (&["黎明", "清晨", "早晨", "早上", "日出", "拂晓"], 6 * 60),
        (&["上午", "辰时", "巳时"], 9 * 60),
        (&["正午", "中午", "午时", "晌午"], 12 * 60),
        (&["午后", "下午", "未时", "申时"], 14 * 60),
        (&["黄昏", "傍晚", "日落", "酉时", "薄暮"], 18 * 60),
        (&["夜晚", "夜里", "入夜", "晚上", "戌时", "亥时", "夜"], 20 * 60),
    ];
    for (words, minutes) in TABLE {
        if words.iter().any(|word| text.contains(word)) {
            return *minutes;
        }
    }
    9 * 60
}

/// 分钟偏移 → 自然语言时段。边界按叙事习惯切，不按钟表整点切。
fn period_label(minute_of_day: u64) -> &'static str {
    match minute_of_day % 1440 {
        0..=239 => "深夜",
        240..=359 => "凌晨",
        360..=539 => "清晨",
        540..=659 => "上午",
        660..=779 => "正午",
        780..=1019 => "午后",
        1020..=1139 => "黄昏",
        1140..=1319 => "夜晚",
        _ => "深夜",
    }
}

/// “第 3 天 傍晚 18:40”；整点不写分钟，读起来更像小说。
pub fn clock_label(minutes: u64) -> String {
    let day = minutes / 1440 + 1;
    let minute_of_day = minutes % 1440;
    let hour = minute_of_day / 60;
    let minute = minute_of_day % 60;
    let period = period_label(minute_of_day);
    if minute == 0 {
        format!("第 {day} 天 {period} {hour}:00")
    } else {
        format!("第 {day} 天 {period} {hour}:{minute:02}")
    }
}

/// “18:40”，只取钟点。
pub fn clock_hhmm(minutes: u64) -> String {
    let minute_of_day = minutes % 1440;
    format!("{:02}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

impl SceneState {
    /// 某个角色此刻的位置；没有单独记录时跟随全局地点。
    pub fn actor_location(&self, actor_id: &str) -> &str {
        self.actor_locations
            .get(actor_id)
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.location.trim())
    }

    /// 某个地点的本地摘要；地点别名按 `same_place` 归一。
    pub fn location_summary(&self, location: &str) -> Option<&str> {
        let location = location.trim();
        self.location_summaries
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, summary)| summary.trim())
            .filter(|summary| !summary.is_empty())
    }

    /// 写回某个地点的本地摘要，并记录该摘要覆盖到第几条本地消息。
    pub fn set_location_summary(&mut self, location: &str, summary: &str, covered: usize) {
        let location = location.trim();
        let summary = summary.trim();
        if location.is_empty() || summary.is_empty() {
            return;
        }
        let key = self
            .location_summaries
            .keys()
            .find(|known| same_place(known, location))
            .cloned()
            .unwrap_or_else(|| location.to_string());
        self.location_summaries
            .insert(key.clone(), summary.to_string());
        self.location_summary_counts.insert(key, covered);
    }

    pub fn location_summary_count(&self, location: &str) -> usize {
        self.location_summary_counts
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, count)| *count)
            .unwrap_or(0)
    }

    /// 某个地点记住的天气；地点别名按 `same_place` 归一。
    pub fn weather_at(&self, location: &str) -> Option<&str> {
        let location = location.trim();
        if location.is_empty() {
            return None;
        }
        self.location_weather
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, weather)| weather.trim())
            .filter(|weather| !weather.is_empty())
    }

    /// 把天气记到某个地点。地点为空时只改当前镜像，不进表。
    /// 地点就是当前场景时，`weather` 同步成同一个值。
    pub fn set_weather_at(&mut self, location: &str, weather: &str) {
        let weather = weather.trim();
        if weather.is_empty() {
            return;
        }
        let location = location.trim();
        if location.is_empty() {
            self.weather = weather.to_string();
            return;
        }
        let key = self
            .location_weather
            .keys()
            .find(|known| same_place(known, location))
            .cloned()
            .unwrap_or_else(|| location.to_string());
        self.location_weather
            .insert(key, weather.to_string());
        if self.location.trim().is_empty() || same_place(location, &self.location) {
            self.weather = weather.to_string();
        }
    }

    /// 清掉某个地点记住的天气；地点是当前场景时同时清空 `weather`。
    /// 不传地点（空串）只清当前镜像，历史地点保留。
    pub fn clear_weather_at(&mut self, location: &str) {
        let location = location.trim();
        if !location.is_empty() {
            self.location_weather
                .retain(|known, _| !same_place(known, location));
        }
        if location.is_empty()
            || self.location.trim().is_empty()
            || same_place(location, &self.location)
        {
            self.weather.clear();
        }
    }

    /// 换地点后把当前天气切换成新地点记住的那一份；新地点没有记录时，
    /// 把现在的天气记到新地点，表示同一片天继续罩着这里。
    pub fn adopt_location_weather(&mut self) {
        let location = self.location.trim().to_string();
        if location.is_empty() {
            return;
        }
        match self.weather_at(&location).map(str::to_string) {
            Some(weather) if !weather.is_empty() => self.weather = weather,
            _ => {
                let current = self.weather.trim().to_string();
                if !current.is_empty() {
                    self.set_weather_at(&location, &current);
                }
            }
        }
    }

    /// 把某个角色钉在指定地点；空地点不写，避免把“不知道”写成场景。
    pub fn pin_actor(&mut self, actor_id: &str, location: &str) {
        let actor_id = actor_id.trim();
        let location = location.trim();
        if actor_id.is_empty() || location.is_empty() {
            return;
        }
        self.actor_locations
            .insert(actor_id.to_string(), location.to_string());
        // `present` 是玩家当前镜头里的名单，不是“全群成员”。角色被钉到
        // 别处时必须同步移出，否则玩家这一拍的消息会带上所有离场角色，
        // 分线角色也会被误判成“在场”。主地点为空时保留旧行为。
        if self.location.trim().is_empty() || same_place(location, &self.location) {
            if !self.present.iter().any(|id| id == actor_id) {
                self.present.push(actor_id.to_string());
            }
        } else {
            self.present.retain(|id| id != actor_id);
        }
    }

    /// 校正旧数据或分线后的 `present`：只保留仍和玩家在同一地点的人。
    /// 没有 `actor_locations` 的旧会话不做处理，避免把全员误删。
    pub fn normalize_present(&mut self) {
        if self.location.trim().is_empty() || self.actor_locations.is_empty() {
            return;
        }
        let main = self.location.trim().to_string();
        self.present.retain(|id| {
            self.actor_locations
                .get(id)
                .map(|location| location.trim().is_empty() || same_place(location, &main))
                .unwrap_or(true)
        });
    }

    pub fn is_empty(&self) -> bool {
        self.day.is_none()
            && self.time_of_day.trim().is_empty()
            && self.weather.trim().is_empty()
            && self.location_weather.is_empty()
            && self.location.trim().is_empty()
            && self.present.is_empty()
            && self.actor_locations.is_empty()
            && self.location_summaries.is_empty()
            && self.location_summary_counts.is_empty()
            && self
                .recent_events
                .iter()
                .all(|event| event.trim().is_empty())
            && self.notes.trim().is_empty()
    }

    /// 故事时钟的当前分钟数；旧数据按 `day` + 时段文字推算，不改状态。
    pub fn story_clock(&self) -> u64 {
        if self.clock_minutes > 0 {
            return self.clock_minutes;
        }
        let day = self.day.filter(|day| *day >= 1.0).unwrap_or(1.0);
        let day_offset = ((day - 1.0) * 1440.0).round().max(0.0) as u64;
        let minutes = day_offset + period_minutes(&self.time_of_day);
        // 完全没有时间线索时给一个像样的开场时刻，而不是午夜零点。
        if minutes == 0 { 8 * 60 } else { minutes }
    }

    /// 直接设定故事时钟，并把 `day` / `time_of_day` 同步成可读形式。
    pub fn set_story_clock(&mut self, minutes: u64) {
        let minutes = if minutes == 0 { 8 * 60 } else { minutes };
        self.clock_minutes = minutes;
        let day = minutes / 1440 + 1;
        self.day = Some(day as f64);
        self.time_of_day = period_label(minutes % 1440).to_string();
    }

    /// 推进故事时钟，返回推进前后的可读标签。跨天时 `day` 跟着涨。
    pub fn advance_story_clock(&mut self, minutes: u32) -> ClockShift {
        let from = self.story_clock();
        let to = from.saturating_add(minutes as u64);
        self.set_story_clock(to);
        ClockShift {
            from_minutes: from,
            to_minutes: to,
            minutes,
            crossed_days: (to / 1440).saturating_sub(from / 1440),
            from_label: clock_label(from),
            to_label: clock_label(to),
        }
    }

    /// “第 3 天 傍晚 18:40”这种给人和模型看的时间标签。
    pub fn story_time_label(&self) -> String {
        clock_label(self.story_clock())
    }

    /// 生成时注入系统提示词的紧凑文本。空状态返回空串。
    pub fn render(&self) -> String {
        self.render_with_time(true)
    }

    /// 关闭故事时间时只渲染地点、天气、在场和事件，不给模型任何时刻。
    pub fn render_with_time(&self, with_time: bool) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        if with_time {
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
                // 有时钟的场景补上具体时刻，模型才知道赶路花了多久。
                if self.clock_minutes > 0 && self.clock_minutes % 1440 != 0 {
                    lines.push(format!("时间：{when}（{}）", clock_hhmm(self.clock_minutes)));
                } else {
                    lines.push(format!("时间：{when}"));
                }
            } else if self.clock_minutes > 0 {
                lines.push(format!("时间：{}", clock_label(self.clock_minutes)));
            }
        }
        if !self.weather.trim().is_empty() {
            lines.push(format!("天气：{}", self.weather.trim()));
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

/// 单个 actor 的记忆开关。默认只允许角色记忆和群私有记忆；
/// 全局记忆与群共享记忆只属于导演/舞台层，演员不能开。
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
            allow_global: false,
            allow_character: true,
            allow_group_shared: false,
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
    /// 该角色单独的模型 id；为空时使用全局演员模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 该角色单独的思路强度（none/low/medium/high/max）；为空时不发送，
    /// 跟随会话预设或模型/网关默认。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// 群聊自动选人时是否允许选中它；手动点名始终可以覆盖。
    pub auto_speak: bool,
    /// 这个角色自己的长期目标。导演会用它安排暗线推进；为空时由导演
    /// 从角色描述里推断一个短期意图，不写回角色卡。
    #[serde(default)]
    pub goal: String,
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
            model: None,
            reasoning_effort: None,
            auto_speak: true,
            goal: String::new(),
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
    false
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

    /// 最近一条 NPC 台词里直接点到的成员，取正文里最靠前的一个。
    ///
    /// 只按显示名匹配，且至少两个字；该条的发言者本人不算被点名。
    fn addressed_in_last_line(
        &self,
        chat: &ChatFile,
        profiles: &[GroupMemberProfile],
        eligible: &[&String],
    ) -> Option<String> {
        let last = chat.messages.iter().rev().find(|message| {
            !message.is_user && !message.is_system && !message.active_text().trim().is_empty()
        })?;
        let text = last.active_text();
        let speaker = last.speaker_id().map(str::to_string).or_else(|| {
            let name = last.name.trim().to_lowercase();
            if name.is_empty() {
                return None;
            }
            profiles
                .iter()
                .find(|profile| {
                    profile.id.to_lowercase() == name || profile.name.trim().to_lowercase() == name
                })
                .map(|profile| profile.id.clone())
        });
        let mut best: Option<(usize, String)> = None;
        for member in eligible {
            if speaker.as_deref() == Some(member.as_str()) {
                continue;
            }
            let name = profiles
                .iter()
                .find(|profile| profile.id == **member)
                .map(|profile| profile.name.trim().to_string())
                .filter(|name| name.chars().count() >= 2)
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            if let Some(position) = text.find(&name)
                && best
                    .as_ref()
                    .map(|(best_position, _)| position < *best_position)
                    .unwrap_or(true)
            {
                best = Some((position, (*member).clone()));
            }
        }
        best.map(|(_, member)| member)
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
        // 上一句台词里被直接点到的人先接话：何守拙说“赵怀灯，牌背立刻报”，
        // 下一句就该是赵怀灯，而不是重新随机。
        if let Some(addressed) = self.addressed_in_last_line(chat, profiles, &eligible) {
            return addressed;
        }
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
    /// Persona 注入位置，沿用酒馆枚举：
    /// 0=Prompt 内 1=角色描述后 2=作者注上 3=作者注下 4=指定深度 9=不注入。
    pub persona_position: i64,
    /// `persona_position=4` 时从历史末尾往前数的深度。
    pub persona_depth: usize,
    /// `persona_position=4` 时的角色：0=system 1=user 2=assistant。
    pub persona_role: i64,
    /// 性格字段模板；`{{personality}}` 会被替换成角色性格，空表示原文。
    pub personality_format: String,
    /// 场景字段模板；`{{scenario}}` 会被替换成角色场景，空表示原文。
    pub scenario_format: String,
    /// 新聊天开场标记；空表示不插。
    pub new_chat_prompt: String,
    /// 示例对话每段的系统标记；空表示用 `[Example Chat]`。
    pub new_example_chat_prompt: String,
    /// 续写时追加给模型的提示；空表示只依赖最后一条 assistant 继续。
    pub continue_nudge_prompt: String,
    /// 群聊单发言者提醒；空表示沿用内置地板控制文案。
    pub group_nudge_prompt: String,
    /// 代写用户时使用的系统提示；当前只保存，供后续 impersonate 入口读取。
    pub impersonation_prompt: String,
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
            // 320K 稳定长窗口；自动摘要在接近上限时才压缩，平时保留完整原文。
            max_context: 327_680,
            // 默认提示词用中文写，且是“怎么写”的约束而不是一句英文开工令：
            // 卡里没有 system_prompt 的角色会直接吃这一段，英文指令容易把正文带成英文。
            system_prompt:
                "你是 {{char}}，正在和 {{user}} 对话。用第一人称写这一轮的动作与台词。\n\
                 - 具体：至少一个能看见或听见的变化（动作、物件、身体反应），不要只写情绪和判断。\n\
                 - 短：台词以短句为主；可以停顿、答非所问、沉默，用括号里的动作代替说话。\n\
                 - 克制：不解释动机，不总结情绪，不把潜台词说破，不替 {{user}} 决定他没说出口的事。\n\
                 - 不写套话：仿佛、宛如、一丝、不易察觉、空气凝固、五味杂陈、不由自主。"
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
            // 不设全局默认：request 里没有 reasoning_effort 就不发送，
            // 由模型/网关决定。需要角色思考时由 ActorProfile 显式指定，
            // 不再让所有角色静默继承 high。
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
            // 酒馆默认是 Persona 作为普通 prompt 项；深度 4、system。
            persona_position: 0,
            persona_depth: 4,
            persona_role: 0,
            personality_format: "{{personality}}".into(),
            scenario_format: "{{scenario}}".into(),
            new_chat_prompt: "[Start a new Chat]".into(),
            new_example_chat_prompt: "[Example Chat]".into(),
            // 这两个默认留空：CYSJ 现有的续写/群聊地板控制已经有一套更细的
            // 运行时文案，不能在升级时被酒馆默认句覆盖。
            continue_nudge_prompt: String::new(),
            group_nudge_prompt: String::new(),
            impersonation_prompt: String::new(),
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
mod tests;
