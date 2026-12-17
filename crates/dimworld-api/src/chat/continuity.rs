//! 剧情锚点账本：把这一场不能丢的事实、未结问题、道具归属、地点
//! 和上一拍的连续性问题压成一份硬上下文，演员和旁白都只能在这个范围内接。
//!
//! 账本存在聊天 header 的 `chat_metadata.dimworld_scene_ledger`，跟着分支、
//! 导出和恢复一起走。它只记录公开舞台事实，不收录悄悄话和私密消息。

use std::collections::BTreeSet;

use dimworld_domain::{
    CharacterCard, ChatFile, ChatMessage, Group, expression_label, infer_emotion,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LEDGER_KEY: &str = "dimworld_scene_ledger";
const MAX_FACTS: usize = 8;
const MAX_QUESTIONS: usize = 6;
const MAX_THREADS: usize = 4;
/// 开场埋下的威胁/数量/承诺连续这么多拍没人接，就提醒一次。
/// 不要求每拍都答，只要求别当它不存在。
const THREAD_STALE_TURNS: usize = 2;
/// 太久没人接的线不再无限催；长聊里角色可以明确搁置。
const THREAD_DROP_TURNS: usize = 6;
/// 一个问题连续这么多拍没有被正面回答，就从“未结”降为“过期”。
/// 长聊里玩家可能故意不接、角色也可能用行动带过；账本不能永远催。
const QUESTION_EXPIRY_TURNS: usize = 3;
const MAX_ISSUES: usize = 5;
const MAX_CONTRADICTIONS: usize = 8;
const MAX_TERMS: usize = 10;
const MAX_ROLES: usize = 8;
const MAX_PROPS: usize = 8;
const MAX_CAUSAL: usize = 16;
const MAX_PRIVATE_FACTS: usize = 12;
const MAX_PLANS: usize = 12;
/// 这场夜巡最容易把主线带偏的“丹房线”。账本没有这些地点/物件时，
/// 演员不能把它们当成既成事实；提到也只能是猜测、传闻或提议。
const STAGE_BREAK_TERMS: &[&str] = &["丹房", "丹炉", "残丹", "炉渣"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SceneLedger {
    /// 群场景的原始冲突；这是整场戏不能换掉的主线。
    pub premise: String,
    pub time: String,
    pub location: String,
    pub present: Vec<String>,
    pub roles: Vec<RoleFact>,
    pub props: Vec<PropFact>,
    /// 最近几拍已经发生、不能改口的公开事实。
    pub facts: Vec<String>,
    pub open_questions: Vec<OpenQuestion>,
    /// 开场/首轮埋下的威胁、数量、承诺。和 open_questions 的区别是：
    /// 问题由玩家提出，线由舞台先埋；线不需要“回答”，只需要有下文。
    pub threads: Vec<SceneThread>,
    /// 这一拍要演员修正的连续性问题；每轮重算，不无限累积。
    pub issues: Vec<String>,
    /// 检测到的具体矛盾，保留一两轮供下一次开口修正。
    pub contradictions: Vec<Contradiction>,
    /// 原始冲突里的关键词，用来发现主线被丢掉。
    pub term_last_seen: Vec<TermSeen>,
    /// 每一拍的因果边：谁因为什么做了什么，后果有没有闭合。
    /// 和 facts 的区别是 facts 只记“发生了什么”，causal 记“为什么发生”。
    pub causal: Vec<CausalBeat>,
    /// 只在少数人之间成立的事实：悄悄话、私密回复。演员只看到自己
    /// 听见/参与的那几条，导演能看到全部用于调度。
    pub private_facts: Vec<PrivateFact>,
    /// 角色自己的当前计划：长期目标落到这一拍的具体步骤。
    pub plans: Vec<ActorPlan>,
    /// 单聊的叙事视角锁：first 表示“我”说自己、“你”说玩家。
    /// 群聊留空，由 ensemble 的场景视角契约管。
    pub pov: String,
    /// 单聊里持续的心情：上一拍的情绪会留到下一拍，不会每轮重置。
    pub mood: MoodState,
    /// 最近三拍的开头，用来发现“我+动作”的模板化节奏。
    pub recent_openings: Vec<Opening>,
    /// 已经审计到哪一轮的演员回复。
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MoodState {
    /// 情绪 id，沿用文字表情的固定集合。
    pub label: String,
    /// 1–5；0 表示已经平复。
    pub intensity: u8,
    /// 这一拍是什么把情绪顶上来的。
    pub cause: String,
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Opening {
    /// 去掉空白后的前几个字，只用来判断开头节奏。
    pub text: String,
    pub turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct RoleFact {
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PropFact {
    pub name: String,
    pub owner: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct OpenQuestion {
    pub text: String,
    pub asked_turn: usize,
    /// open / answered / dropped
    pub status: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SceneThread {
    /// 开场原话的短摘录，让演员知道“是哪条线”。
    pub text: String,
    /// 用来判断后文有没有接住的词：数量词、动作词、对象名。
    pub terms: Vec<String>,
    pub opened_turn: usize,
    pub last_seen: usize,
    /// open / resolved / dropped
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Contradiction {
    pub text: String,
    pub turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct TermSeen {
    pub term: String,
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CausalBeat {
    pub turn: usize,
    /// player / director / actor
    pub source: String,
    /// 触发原因：玩家这一句要什么，或导演这一步在铺什么。
    pub cause: String,
    /// 已经发生的可观察后果；空表示因果还没落地。
    pub effect: String,
    pub actors: Vec<String>,
    /// open / resolved。open 表示问题没答、后果未闭合，下一拍要接。
    pub status: String,
    /// 角色间因果的起点和终点；玩家/导演边留空。
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    /// player / director / reaction / action；旧记录为空时按 source 解释。
    #[serde(default)]
    pub kind: String,
}

/// 只在部分角色之间成立的事实。`owners` 存角色 id 或名字，渲染时两者都匹配。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PrivateFact {
    pub text: String,
    pub owners: Vec<String>,
    pub turn: usize,
}

/// 角色当前计划：长期目标在某一拍的具体步骤、卡点和状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ActorPlan {
    pub name: String,
    pub goal: String,
    pub current_step: String,
    pub blocker: String,
    /// active / done / paused
    pub status: String,
    pub updated_turn: usize,
}

#[path = "continuity/answers.rs"]
mod answers;
#[path = "continuity/detect.rs"]
mod detect;
#[path = "continuity/extract.rs"]
mod extract;
#[path = "continuity/lifecycle.rs"]
mod lifecycle;
#[path = "continuity/observe.rs"]
mod observe;
#[path = "continuity/props.rs"]
mod props;
#[path = "continuity/render.rs"]
mod render;
#[path = "continuity/terms.rs"]
mod terms;
#[cfg(test)]
#[path = "continuity/tests.rs"]
mod tests;
#[path = "continuity/threads.rs"]
mod threads;

use answers::*;
use extract::*;
use terms::*;
use threads::*;
