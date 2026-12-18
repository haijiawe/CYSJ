// 从 lib.rs 拆出：提示词顺序与默认生成配置。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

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
pub struct GenerationConfig {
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
    /// Persona 注入位置，沿用既有枚举：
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
    /// 代写玩家发言（impersonate）时的系统提示；空表示用既有默认文案。
    pub impersonation_prompt: String,
    /// 代写玩家发言时追加在末尾的 assistant 预填文本（沿用既有约定 `assistant_impersonation`
    /// / Claude assistant_prefill）；空表示不预填。
    pub assistant_impersonation: String,
}

impl Default for GenerationConfig {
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
            // 既有默认是 Persona 作为普通 prompt 项；深度 4、system。
            persona_position: 0,
            persona_depth: 4,
            persona_role: 0,
            personality_format: "{{personality}}".into(),
            scenario_format: "{{scenario}}".into(),
            new_chat_prompt: "[Start a new Chat]".into(),
            new_example_chat_prompt: "[Example Chat]".into(),
            // 这两个默认留空：CYSJ 现有的续写/群聊地板控制已经有一套更细的
            // 运行时文案，不能在升级时被既有默认句覆盖。
            continue_nudge_prompt: String::new(),
            group_nudge_prompt: String::new(),
            impersonation_prompt: String::new(),
            assistant_impersonation: String::new(),
        }
    }
}

impl GenerationConfig {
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
