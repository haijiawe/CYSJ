use super::*;

/// 聊天 header 里保留的关系变化条数上限，避免长会话无限膨胀。
pub const RELATIONSHIP_LOG_LIMIT: usize = 80;

/// 聊天页快捷回复。`command` 非空时按命令执行；否则点击后填入输入框。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuickReply {
    pub id: String,
    pub label: String,
    pub message: String,
    /// 多行命令；支持 send / insert / regenerate / continue / swipe / toast / delay。
    /// 为空时保持旧行为：只把 `message` 填进输入框。
    pub command: String,
    /// 世界书条目激活时自动执行本组快捷回复；对应 WorldInfoEntry.automation_id。
    pub automation_id: String,
}

/// 正则规则作用位置。沿用既有约定 regex_placement：
/// `user_input`=1、`assistant`=2、`slash_command`=3、`world_info`=5、`reasoning`=6；
/// `both` 是旧口径的用户输入 + AI 输出，不包含旁白、世界书和推理。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RegexTarget {
    UserInput,
    Assistant,
    /// 旁白 / 斜杠命令生成的消息（CYSJ 里对应旁白消息）。
    SlashCommand,
    /// 世界书条目正文：只在拼提示词时替换，不改写条目本身。
    WorldInfo,
    /// 模型推理文本：生成结束后在落盘/展示前替换，不改正文。
    Reasoning,
    #[default]
    Both,
}

/// 一条会话在分支谱系里的位置。主会话 `parent` 为空，分支记录父会话与其分叉点。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ChatLineageNode {
    pub chat_id: String,
    /// 分支名；主会话为空串。
    pub branch_name: String,
    /// 父会话 id；主会话为 `None`。
    pub parent: Option<String>,
    /// 从父会话第几条消息分出（0 起算）。老分支没记过这个字段时为 `None`。
    pub branch_at: Option<usize>,
    /// 当前消息条数。
    pub messages: usize,
    /// 直接从这个会话分出去的子会话数。
    pub children: usize,
}

/// 角色卡自带的 regex script。`placement` 1=用户输入，2=AI 输出，3=旁白/斜杠命令，
/// 5=世界书，6=推理。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CharacterRegexScript {
    pub id: String,
    pub name: String,
    pub find: String,
    pub replace: String,
    pub placement: Vec<i64>,
    pub enabled: bool,
    /// 既有 regex 的 `promptOnly`：只在拼提示词时生效，不改落盘/回显正文。
    pub prompt_only: bool,
    /// 既有 regex 的 `minDepth`：最小历史深度（0 = 最后一条历史消息）；None/负数不设下限。
    pub min_depth: Option<i64>,
    /// 既有 regex 的 `maxDepth`：最大历史深度；None/负数不设上限。
    pub max_depth: Option<i64>,
    /// 既有 regex 的 `runOnEdit`：编辑已保存消息时是否重新套用；默认 false。
    pub run_on_edit: bool,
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
    /// 起作用的最近深度，1 = 倒数第一条历史消息。0 与 `max_depth` 同为 0 时只作用于当前这条消息。
    pub min_depth: usize,
    /// 起作用的最远深度。0 = 不碰历史消息，保持旧行为；>0 时同时改写送入 prompt 的历史副本。
    pub max_depth: usize,
    /// 只影响前端显示：后端既不改写落盘正文，也不把它套进 prompt，由界面渲染时执行。
    pub display_only: bool,
    /// 既有 regex 的 `promptOnly`：只在拼提示词（世界书/历史/当前输入副本）时生效，
    /// 不改落盘正文、回显与代写草稿。与 `display_only` 互斥，`display_only` 优先。
    pub prompt_only: bool,
    /// 既有 regex 的 `runOnEdit`：编辑已保存消息时是否重新套用；默认 false。
    pub run_on_edit: bool,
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
    /// 是否把当前发言角色最近的 `relationship_log` 变化带进提示词。None/Some(false) 关闭。
    pub relationship_log_in_prompt: Option<bool>,
}

/// 会话 header 当前的结构版本，存于 `chat_metadata.dimworld_schema_version`。
/// 新增/调整 header 内持久化字段时：常量 +1，并在 `migrate_schema` 里补一段
/// `当前旧版本号 => { ... }` 的迁移。
pub const CHAT_SCHEMA_VERSION: u32 = 1;
const CHAT_SCHEMA_VERSION_KEY: &str = "dimworld_schema_version";

impl ChatFile {
    /// header 里记录的 schema 版本；老会话没有这个键时返回 0。
    pub fn schema_version(&self) -> u32 {
        self.header
            .get("chat_metadata")
            .and_then(|meta| meta.get(CHAT_SCHEMA_VERSION_KEY))
            .and_then(Value::as_u64)
            .map(|value| value.min(u32::MAX as u64) as u32)
            .unwrap_or(0)
    }

    /// 把 header 就地升级到 [`CHAT_SCHEMA_VERSION`]，幂等；返回是否做了修改。
    pub fn migrate_schema(&mut self) -> bool {
        if !self.header.is_object() {
            self.header = serde_json::json!({ "chat_metadata": {} });
        }
        let current = self.schema_version();
        if current >= CHAT_SCHEMA_VERSION {
            return false;
        }
        // v0：没有版本号的老会话。当前只补上版本号；以后调整 header 结构的
        // 迁移按 `match current { 0 => ..., 1 => ... }` 追加，始终保持幂等，
        // 且不改变原有字段语义（设置仍由 `settings()` 按缺省规则读取）。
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
            CHAT_SCHEMA_VERSION_KEY.into(),
            serde_json::json!(CHAT_SCHEMA_VERSION),
        );
        true
    }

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

    /// 最近的角色关系变化（旧 → 新），最多保留 [`RELATIONSHIP_LOG_LIMIT`] 条。
    pub fn relationship_log(&self) -> Vec<RelationshipChange> {
        self.header
            .get("chat_metadata")
            .and_then(|metadata| metadata.get("dimworld_relationship_log"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_relationship_log(&mut self, changes: &[RelationshipChange]) {
        let metadata = self.metadata_object();
        let kept: Vec<&RelationshipChange> = changes
            .iter()
            .rev()
            .take(RELATIONSHIP_LOG_LIMIT)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if kept.is_empty() {
            metadata.remove("dimworld_relationship_log");
        } else {
            metadata.insert(
                "dimworld_relationship_log".into(),
                serde_json::to_value(kept).unwrap_or(serde_json::json!([])),
            );
        }
    }

    /// 追加关系变化并裁掉过旧记录；返回保留后的总条数。
    pub fn append_relationship_changes(&mut self, changes: &[RelationshipChange]) -> usize {
        if changes.is_empty() {
            return self.relationship_log().len();
        }
        let mut log = self.relationship_log();
        log.extend(changes.iter().cloned());
        self.set_relationship_log(&log);
        log.len().min(RELATIONSHIP_LOG_LIMIT)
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

pub fn default_true() -> bool {
    true
}

pub fn default_probability() -> i64 {
    100
}

pub fn default_group_weight() -> i64 {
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
