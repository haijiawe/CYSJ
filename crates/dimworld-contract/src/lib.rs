//! 契约层：HTTP/SSE 的请求与响应形状。
//!
//! 单独成 crate 的原因：前端和别的 Rust 项目都能只依赖这一层，不用把
//! store / llm 的实现拖进去。前端目前是原生 JS（`web/assets`，无构建步骤），
//! 不是 React；后续打开 `ts-rs` feature 可生成 `web/assets/contracts.d.ts`。
//!
//! 边界：这里放的是**跨端稳定、值得在编译期钉死**的形状——请求体、SSE 事件、
//! 各种写入类响应、设置与实际能力清单。`dimworld-api` 里原本 54 个 handler 直接
//! 返回 `serde_json::Value`，现在只剩两个上下文预览（调试接口，`stats` 跟着
//! 提示词分段策略走）。
//!
//! 仍然透传 `Value` 的只有两类：聊天 `header`、书签这类原样数据和插件侧
//! schema（`dimworld-ext` 的扩展摘要、token 账本的按模型分组）。硬包一层只会把
//! 兼容性搞坏。

use dimworld_domain::{
    ActorBelief, CharacterCard, ChatSettings, InstructSettings, MemoryHit, MemoryRecord,
    MemoryScope, PromptSection, RelationshipChange, SceneState,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterSummary {
    pub id: String,
    pub name: String,
    pub avatar_url: String,
    pub tags: Vec<String>,
    pub creator: String,
    /// 是否真的有 PNG 头像；JSON 卡没有头像时前端回退到首字圆牌。
    #[serde(default)]
    pub has_avatar: bool,
    /// 是否有用户上传的侧车头像；用于决定“恢复默认”按钮是否显示。
    #[serde(default)]
    pub has_custom_avatar: bool,
    /// 角色卡音色；群聊里按发言者选择 TTS 音色，避免每次都要先打开角色卡。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// 第一张「主立绘」的访问地址；没有上传时不返回。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait_url: Option<String>,
    /// 第一张「三视图」的访问地址；没有上传时不返回。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turnaround_url: Option<String>,
}

impl From<&CharacterCard> for CharacterSummary {
    fn from(card: &CharacterCard) -> Self {
        Self {
            id: card.id.clone(),
            name: card.name.clone(),
            avatar_url: format!("api/characters/{}/avatar", card.id),
            tags: card.tags.clone(),
            creator: card.creator.clone(),
            has_avatar: false,
            has_custom_avatar: false,
            voice: card.voice.clone(),
            portrait_url: None,
            turnaround_url: None,
        }
    }
}

/// 角色立绘资产列表里的一项；`url` 直接指向图片字节接口。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CharacterAssetSummary {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub bytes: u64,
    pub updated_at_ms: u64,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterAssetsResponse {
    pub assets: Vec<CharacterAssetSummary>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GenerateMode {
    #[default]
    Normal,
    Regenerate,
    Continue,
    /// 沿用既有约定 `/impersonate`：AI 以玩家口吻代写下一句，结果只随 SSE done 回给
    /// 前端填进输入框，不落盘、不进聊天记录。
    Impersonate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateRequest {
    pub character_id: String,
    pub chat_id: String,
    #[serde(default)]
    pub user_input: String,
    #[serde(default)]
    pub mode: GenerateMode,
    /// 仅 `mode=regenerate` 使用：指定要重写的 assistant 消息下标。
    /// 缺省时沿用旧行为，重生成最后一条 assistant。
    #[serde(default)]
    pub regenerate_index: Option<usize>,
    /// 仅 `mode=impersonate` 使用：对应既有规则 `/impersonate <提示>` 的附加要求，
    /// 作为最后一条 system 控制提示注入。
    #[serde(default)]
    pub impersonate_instruction: Option<String>,
    #[serde(default)]
    pub author_note: Option<String>,
    /// 互动小说模式：输出仍落成一条普通 assistant 消息，但额外解析成
    /// 可持久化的场景/动作/对白/内心节拍，供前端按场景页排版。
    #[serde(default)]
    pub novel: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResponse {
    pub id: String,
    pub name: String,
}

/// 群聊自由接话时，本轮被广播的演员。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneCastMember {
    pub id: String,
    pub name: String,
}

/// 旁白这一拍的镜头卡。它不是正文，只描述镜头选择和场面调度。
///
/// 字段全部可选：模型偶尔只写正文，前端仍按普通旁白渲染；但只要模型给出
/// 镜头，就按同一套字段落盘，避免把“景别/焦点/声音/光”写回散文里。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneCamera {
    /// detail / close / medium / wide；保留字符串，兼容模型自造的细分景别。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shot: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub focus: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sound: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub light: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub movement: String,
}

impl SceneCamera {
    pub fn is_empty(&self) -> bool {
        self.shot.is_empty()
            && self.focus.is_empty()
            && self.sound.is_empty()
            && self.light.is_empty()
            && self.movement.is_empty()
    }
}

/// SSE 事件。`type` 字段用于前端分派，避免前端解析裸文本。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Delta {
        text: String,
    },
    /// 上游 reasoning_content；前端单独展示，不写入聊天正文。
    Reasoning {
        text: String,
    },
    Done {
        text: String,
        message_count: usize,
        /// 本轮实际激活的世界书 UID；前端据此执行 automationId 快捷回复。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        activated_world_info: Vec<u64>,
    },
    Error {
        message: String,
    },
    /// 自由接话开始：这几位演员收到了同一条玩家消息。
    SceneStart {
        cast: Vec<SceneCastMember>,
        /// 这一拍如果新生成了开场/转场旁白，放在演员之前显示。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        narrator: Option<String>,
    },
    /// 旁白在演员生成期间才写好；前端把它插到本轮用户消息之前。
    SceneNarration {
        text: String,
        /// 这一拍的镜头卡；旧版/纯文本旁白没有。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        camera: Option<SceneCamera>,
    },
    /// 另一条分线开始自行推进；前端在这里插一个地点分隔。
    SceneSideStart {
        location: String,
    },
    /// 某位演员开始生成；前端建立这一条草稿消息，不显示呼吸点动画。
    ActorStart {
        speaker_id: String,
        speaker_name: String,
        index: usize,
    },
    /// 某位演员已经生成的正文片段；前端直接追加到这条草稿里。
    ActorDelta {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员改口：用这段文本替换当前草稿，而不是追加。
    /// 空字符串表示先清空，随后继续发 `actor_delta`。
    ActorReplace {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员的上游 reasoning；前端单独显示为“思考过程”，不写入正文。
    ActorReasoning {
        speaker_id: String,
        speaker_name: String,
        text: String,
    },
    /// 某位演员已经落盘一条消息。
    ActorDone {
        speaker_id: String,
        speaker_name: String,
        text: String,
        message_count: usize,
        /// 这条消息在回谁；空表示对玩家或全场说。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
        /// 如果这是一句只给某个人听的低声话，这里写目标名；空表示公开。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aside_to: Option<String>,
        /// 这次发言的形态：full / reaction / nonverbal；空表示旧客户端未上报。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_type: Option<String>,
        /// 这条发言属于哪个对话簇；同一轮公开回复共享 turn-N，
        /// 两人低声往返共享 aside-N-...。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
    },
    /// 某位演员这一拍主动选择不接话。前端用它清掉 typing。
    ActorPass {
        speaker_id: String,
        speaker_name: String,
    },
    /// 某位演员调用或落盘失败。和主动 pass 分开，前端必须让玩家看见；
    /// 不能再把上游错误伪装成“角色不想说话”。
    ActorError {
        speaker_id: String,
        speaker_name: String,
        message: String,
    },
    /// 一轮自由接话结束。`spoke` 是实际开口人数，`failed` 是调用失败人数。
    SceneDone {
        message_count: usize,
        spoke: usize,
        failed: usize,
    },
}

fn default_summary_trigger_ratio() -> f32 {
    0.70
}

fn default_summary_keep_ratio() -> f32 {
    0.15
}

fn default_summary_min_new_ratio() -> f32 {
    0.25
}

/// 未校准的估算乘子：1.0 等价于旧的字符估算口径。
fn default_estimate_scale() -> f32 {
    1.0
}

#[path = "responses.rs"]
mod responses;
pub use responses::*;

#[cfg(test)]
#[path = "contract_tests.rs"]
mod tests;
