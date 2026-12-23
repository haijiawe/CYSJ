// 从 lib.rs 拆出：深度提示、情绪标签与角色卡解析。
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

/// 消息情绪集合。id 用于消息 `extra.dimworld_emotion`、情绪卡片和前端文字表情映射；
/// 只允许 ASCII 小写；新增只能往后加，不能改旧 id。
pub const EXPRESSION_EMOTIONS: [&str; 24] = [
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
    "confused",
    "nervous",
    "scared",
    "embarrassed",
    "excited",
    "affectionate",
    "pout",
    "cold",
    "worried",
    "relieved",
    "bored",
    "playful",
    "touched",
    "determined",
];

/// 表情展示风格：默认颜文字，用户可在开局配置或设置里切成小黄脸 Emoji。
pub const EXPRESSION_STYLES: [&str; 2] = ["kaomoji", "emoji"];
pub const DEFAULT_EXPRESSION_STYLE: &str = "kaomoji";

pub fn is_expression_style(style: &str) -> bool {
    EXPRESSION_STYLES.contains(&style)
}

pub fn expression_style_label(style: &str) -> &'static str {
    match style {
        "emoji" => "小黄脸 Emoji",
        "kaomoji" => "颜文字",
        _ => "未知",
    }
}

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
        "confused" => "困惑",
        "nervous" => "紧张",
        "scared" => "害怕",
        "embarrassed" => "尴尬",
        "excited" => "兴奋",
        "affectionate" => "温柔",
        "pout" => "赌气",
        "cold" => "冷淡",
        "worried" => "担心",
        "relieved" => "安心",
        "bored" => "无聊",
        "playful" => "调皮",
        "touched" => "感动",
        "determined" => "坚定",
        _ => "未知",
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
    /// 结构化基础资料：身份、外貌、价值观/目标/恐惧/秘密与自定义字段。
    #[serde(default, skip_serializing_if = "CharacterProfile::is_empty")]
    pub profile: CharacterProfile,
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

fn parse_character_profile(data: &Value) -> CharacterProfile {
    let source = data.get("profile").or_else(|| {
        data.get("extensions")
            .and_then(|extensions| extensions.get("dimworld_profile"))
    });
    source
        .cloned()
        .and_then(|value| serde_json::from_value::<CharacterProfile>(value).ok())
        .unwrap_or_default()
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

#[path = "expression_emotion.rs"]
mod emotion;
pub use emotion::*;

#[path = "expression_card.rs"]
mod card;
