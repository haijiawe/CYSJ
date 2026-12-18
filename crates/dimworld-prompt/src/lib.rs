//! 提示词编译器。整个复刻项目的心脏：把角色卡 + 世界书 + 历史，编译成一次请求的 messages。
//!
//! 设计约束：
//! - 纯函数：不读文件、不发请求，可以用 golden 向量钉死语义；
//! - token 预算可用真实 BPE 计数（cl100k / o200k），未知模型回退字符估算；
//! - 默认顺序固定，但允许会话级 `prompt_order` 任意重排。

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use dimworld_domain::{
    CharacterCard, ChatMessage, CustomPrompt, DEFAULT_PROMPT_ORDER, DepthPrompt, GenerationConfig,
    InstructSettings, LEGACY_DEFAULT_PROMPT_ORDER, PromptPosition, PromptSection, RegexRule,
    RegexTarget, TimedWorldInfo, VariableStore, WorldInfoEntry,
    apply_character_prompt_only_scripts_at_depth,
    apply_character_regex_scripts_for_prompt_at_depth, apply_prompt_only_regex_rules,
    apply_prompt_regex_rules,
};
use serde::{Deserialize, Serialize};

mod types;
pub use types::*;
mod macros;
use macros::*;
mod worldinfo;
use worldinfo::*;
mod examples;
use examples::*;
mod compile;
pub use compile::*;

#[cfg(test)]
mod tests;
