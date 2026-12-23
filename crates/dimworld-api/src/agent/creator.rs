//! 创作域 Agent 工具。
//!
//! 这些工具补的是“能改设定、能查一致性、能整理记忆”的缺口：世界书和角色卡
//! 只开放文本字段，所有写操作都支持 `dry_run` 预览；小说工具只改项目 JSON
//! 里真实存在的 `chapters` 和 `draft.outline`，不凭空造字段。

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use dimworld_agent::{Tool, ToolContext, ToolError, ToolPermission, ToolSpec};
use dimworld_domain::{MemoryRecord, MemoryScope, WorldInfoBook, WorldInfoEntry};
use dimworld_store::{Store, current_time_ms};
use serde_json::{Map, Value, json};

#[path = "creator/chapter_patch.rs"]
mod chapter_patch;
#[path = "creator/chapter_read.rs"]
mod chapter_read;
#[path = "creator/character.rs"]
mod character;
#[path = "creator/helpers.rs"]
mod helpers;
#[path = "creator/memory.rs"]
mod memory;
#[path = "creator/outline.rs"]
mod outline;
#[path = "creator/search.rs"]
mod search;
#[path = "creator/story_check.rs"]
mod story_check;
#[path = "creator/tools.rs"]
mod tools;
#[path = "creator/worldbook.rs"]
mod worldbook;

pub(crate) use tools::creator_tools;

#[cfg(test)]
#[path = "creator_tests.rs"]
mod tests;
