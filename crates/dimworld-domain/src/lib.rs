//! 领域层：只放类型和纯规则，不做 IO。
//!
//! 这一层的字段名刻意沿用社区通用的磁盘格式（角色卡 v2、聊天消息、
//! 世界书条目），因为“能被旧数据导入”是复刻的第一优先级。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod chat;
pub use chat::*;

mod expression;
pub use expression::*;
mod chat_message;
pub use chat_message::*;
mod memory;
pub use memory::*;
mod actor;
pub use actor::*;
mod group;
pub use group::*;
mod worldinfo;
pub use worldinfo::*;
mod character_asset;
pub use character_asset::*;
mod generation_config;
pub use generation_config::*;
mod regex;
pub use regex::*;

#[cfg(test)]
mod tests;
