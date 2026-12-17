//! 小说导入：一次一章 → 故事圣经 → 一键落盘；另提供基于现有草稿的用户改编。
//!
//! 导入只读这一章，不把整本书塞进上下文；用户改编只改草稿副本，不覆盖原稿。

use super::creator::{
    CreatorDraftRequest, CreatorDraftResponse, estimate_prompt_tokens, parse_draft,
    record_aux_usage, run_model_with,
};
use super::*;
use dimworld_domain::{GroupGenerationMode, GroupSpeakerStrategy, SceneState};
use dimworld_llm::InMessage;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
mod normalize;
use normalize::*;

mod adopt;
mod book;
mod draft;
mod project;
mod scene;
mod search;
mod text;

pub(crate) use adopt::{adopt, undo_adopt};
pub(crate) use draft::{draft, remix};
pub(crate) use project::{delete_project, get_project, restore_project, save_project};
pub(crate) use scene::{apply_scene_facts, distill_scene, next_novel_scene};
pub(crate) use search::{get_source, index_book, list_projects, search_projects};

const CHUNK_TIMEOUT: Duration = Duration::from_secs(240);
const FINAL_TIMEOUT: Duration = Duration::from_secs(420);
/// 一次只导入一章。整本不在这里灌，避免按全书规模烧 token。
const MAX_CHAPTER_CHARS: usize = 30_000;
/// 整本索引只做本地拆章与原文落盘，不把整本书一次性灌进模型上下文。
const MAX_WHOLE_BOOK_CHARS: usize = 2_000_000;
const MAX_WHOLE_BOOK_CHAPTERS: usize = 500;
const CHUNK_CHARS: usize = 30_000;
const MAX_CHUNKS: usize = 1;
const CHUNK_MAX_TOKENS: u32 = 24_576;
const FINAL_MAX_TOKENS: u32 = 32_768;
const STORY_MAP_MAX_TOKENS: u32 = 32_768;
const GRAPH_MAX_TOKENS: u32 = 32_768;
const REVIEW_MAX_TOKENS: u32 = 32_768;
const SECTION_MAX_TOKENS: u32 = 32_768;
const STORY_MAP_TIMEOUT: Duration = Duration::from_secs(360);
const GRAPH_TIMEOUT: Duration = Duration::from_secs(420);
const REVIEW_TIMEOUT: Duration = Duration::from_secs(360);
const SECTION_TIMEOUT: Duration = Duration::from_secs(420);

#[derive(Debug, Deserialize)]
pub(crate) struct NovelAdoptRequest {
    pub(crate) draft: Value,
    /// 追加章节时指定已有世界；为空表示新建世界。
    #[serde(default)]
    pub(crate) target_world: Option<String>,
    /// 关联的小说项目；用于章节编号、来源记录和重复导入检测。
    #[serde(default)]
    pub(crate) project_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelProjectSaveRequest {
    #[serde(default)]
    pub(crate) id: Option<String>,
    pub(crate) draft: Value,
    #[serde(default)]
    pub(crate) adopted_world: Option<String>,
    /// 版本备注：首次导入填“导入”，改编填用户要求。
    #[serde(default)]
    pub(crate) note: Option<String>,
    /// 审稿状态：{问题指纹: "accepted" | "ignored"}；不改草稿正文，只记录用户是否确认过每条问题。
    #[serde(default)]
    pub(crate) review_state: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelProjectRestoreRequest {
    /// 草稿版本下标；缺省表示回滚到最近一版。
    #[serde(default)]
    pub(crate) version: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelSearchQuery {
    #[serde(default)]
    pub(crate) q: String,
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelDistillRequest {
    /// 要沉淀的群会话；不传时取该场景的第一条会话。
    #[serde(default)]
    pub(crate) chat_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct NovelFactEntry {
    #[serde(default)]
    pub(crate) comment: String,
    #[serde(default)]
    pub(crate) keys: Vec<String>,
    #[serde(default)]
    pub(crate) content: String,
    #[serde(default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) evidence: String,
    #[serde(default)]
    pub(crate) priority: Option<i64>,
    #[serde(default)]
    pub(crate) constant: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelFactApplyRequest {
    #[serde(default)]
    pub(crate) entries: Vec<NovelFactEntry>,
    /// 写入时对应会话的消息条数，用于判断沉淀后是否又聊了新内容。
    #[serde(default)]
    pub(crate) message_count: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelRemixRequest {
    /// 已经导入的故事圣经；改编只在这个副本上改，不覆盖原稿。
    pub(crate) draft: Value,
    /// 用户自己的改编要求。不预设穿越、系统、重生等桥段。
    pub(crate) instruction: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelBookIndexRequest {
    #[serde(default)]
    pub(crate) title: String,
    pub(crate) novel: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct NovelUndoRequest {
    /// 不传则撤销项目里最后一章；传第 N 章则撤销第 N 章及之后所有章节，
    /// 回到采用第 N 章之前的状态。
    #[serde(default)]
    pub(crate) chapter_index: Option<u32>,
}

#[cfg(test)]
mod tests;
