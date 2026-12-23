//! 群成员去重：合并同名角色卡，修正历史会话里的 id 引用。
//!
//! 同一个名字在群里有两张卡，通常是旧版导演反复 `add_character` 留下的：
//! 前端看起来就是同一个角色出现两次，自动选人也会把同一个人当成两个人。
//! 这里按名字归并，只保留一张卡，并把历史消息里指向被合并 id 的引用改到
//! 保留者；被合并的卡只有在“没有别的群引用”时才真正从角色库删掉，且所有
//! 原始文件都先备份到 `data/backups/merge-<时间戳>/`。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use serde::Serialize;
use serde_json::Value;

use dimworld_domain::Group;
use dimworld_store::{Store, safe_id};

use super::{ApiError, ApiState, director};

/// 一组同名成员：保留谁、合并掉谁。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DuplicateGroup {
    pub name: String,
    pub kept_id: String,
    pub duplicate_ids: Vec<String>,
}

/// 一个群的重复成员扫描结果。
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct DuplicateScan {
    pub group_id: String,
    pub group_name: String,
    pub duplicate_groups: Vec<DuplicateGroup>,
}

/// 合并报告。
#[derive(Debug, Default, Serialize)]
pub(crate) struct MergeReport {
    pub group_id: String,
    pub group_name: String,
    pub merged: Vec<DuplicateGroup>,
    /// 从本群成员里移掉的 id 数。
    pub removed_members: usize,
    /// 真正从角色库删掉的角色卡数。
    pub removed_cards: usize,
    /// 被别的群引用、因此只断开本群引用、没有删卡的 id。
    pub kept_cards: Vec<String>,
    /// 改写了 id 引用的会话文件数。
    pub rewritten_chats: usize,
    pub backup_dir: Option<String>,
}

fn is_director_guest(tags: &[String]) -> bool {
    tags.iter().any(|tag| tag == director::DIRECTOR_GUEST_TAG)
}

/// 找出群里的同名成员。保留顺序：非“暗场来客”优先，其次资料更全的，
/// 最后才是成员列表里靠前的那个。
fn collect_duplicates(store: &Store, group: &Group) -> Vec<DuplicateGroup> {
    let mut by_name: BTreeMap<String, Vec<(String, bool, usize)>> = BTreeMap::new();
    for id in &group.members {
        let Ok(card) = store.load_character(id) else {
            continue;
        };
        let name = card.name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let is_guest = is_director_guest(&card.tags);
        let detail = card.description.chars().count() + card.personality.chars().count();
        by_name
            .entry(name)
            .or_default()
            .push((id.clone(), is_guest, detail));
    }
    let mut out = Vec::new();
    for (name, mut items) in by_name {
        if items.len() < 2 {
            continue;
        }
        // sort_by_key 是稳定排序：前排条件都一样时保留成员顺序第一个。
        items.sort_by_key(|(_, is_guest, detail)| (*is_guest, std::cmp::Reverse(*detail)));
        let kept_id = items[0].0.clone();
        let duplicate_ids: Vec<String> = items[1..].iter().map(|(id, _, _)| id.clone()).collect();
        out.push(DuplicateGroup {
            name,
            kept_id,
            duplicate_ids,
        });
    }
    out
}

/// 扫描所有群，只返回真的有同名成员的群。
pub(crate) async fn list_duplicate_members(
    State(state): State<std::sync::Arc<ApiState>>,
) -> Result<Json<Vec<DuplicateScan>>, ApiError> {
    let store = state.engine.store.clone();
    let groups = store.list_groups().map_err(ApiError::from_store)?;
    let mut out = Vec::new();
    for group in groups {
        let duplicate_groups = collect_duplicates(&store, &group);
        if duplicate_groups.is_empty() {
            continue;
        }
        out.push(DuplicateScan {
            group_id: group.id.clone(),
            group_name: group.name.clone(),
            duplicate_groups,
        });
    }
    Ok(Json(out))
}

/// 合并一个群里的同名成员，并修正该群所有会话里的 id 引用。
pub(crate) async fn merge_duplicate_members(
    State(state): State<std::sync::Arc<ApiState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<MergeReport>, ApiError> {
    let store = state.engine.store.clone();
    Ok(Json(merge_group_duplicates(&store, &id)?))
}

#[path = "dedupe_merge.rs"]
mod merge;
use merge::*;
