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

fn merge_group_duplicates(store: &Store, group_id: &str) -> Result<MergeReport, ApiError> {
    let mut group = store.load_group(group_id).map_err(ApiError::from_store)?;
    let duplicates = collect_duplicates(store, &group);
    let mut report = MergeReport {
        group_id: group.id.clone(),
        group_name: group.name.clone(),
        merged: duplicates.clone(),
        ..Default::default()
    };
    if duplicates.is_empty() {
        return Ok(report);
    }

    // id 映射：被合并的 id → 保留者。
    let mut mapping: BTreeMap<String, String> = BTreeMap::new();
    for duplicate in &duplicates {
        for removed in &duplicate.duplicate_ids {
            mapping.insert(removed.clone(), duplicate.kept_id.clone());
        }
    }

    // 别的群还在用这些卡时不能删，只能断开本群引用。
    let all_groups = store.list_groups().map_err(ApiError::from_store)?;
    let mut referenced_elsewhere: BTreeSet<String> = BTreeSet::new();
    for other in all_groups.iter().filter(|other| other.id != group.id) {
        for member in &other.members {
            referenced_elsewhere.insert(member.clone());
        }
    }

    // 成员配置：保留者没有配置时继承被合并成员的权重/冷却。
    for duplicate in &duplicates {
        if group.member_config.contains_key(&duplicate.kept_id) {
            continue;
        }
        if let Some(config) = duplicate
            .duplicate_ids
            .iter()
            .find_map(|id| group.member_config.get(id).cloned())
        {
            group
                .member_config
                .insert(duplicate.kept_id.clone(), config);
        }
    }
    for removed in mapping.keys() {
        group.member_config.remove(removed);
    }

    // 静音是用户的明确意图：被合并的成员原本静音，保留者也保持静音。
    let mut muted_keeps: BTreeSet<String> = BTreeSet::new();
    for duplicate in &duplicates {
        if duplicate
            .duplicate_ids
            .iter()
            .any(|id| group.disabled_members.iter().any(|known| known == id))
        {
            muted_keeps.insert(duplicate.kept_id.clone());
        }
    }
    group
        .disabled_members
        .retain(|id| !mapping.contains_key(id));
    for id in muted_keeps {
        if !group.disabled_members.iter().any(|known| known == &id) {
            group.disabled_members.push(id);
        }
    }

    // 群里至少要留一个成员。保留者若恰好不在群里（旧数据异常），先补回去。
    let kept_ids: Vec<String> = duplicates.iter().map(|item| item.kept_id.clone()).collect();
    for kept in &kept_ids {
        if !group.members.iter().any(|member| member == kept) {
            group.members.push(kept.clone());
        }
    }
    group.members.retain(|id| !mapping.contains_key(id));
    report.removed_members = mapping.len();

    // 备份目录按时间戳建，重复执行不会互相覆盖。
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let backup_dir = store.root().join("backups").join(format!("merge-{stamp}"));
    if let Err(err) = std::fs::create_dir_all(&backup_dir) {
        return Err(ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("建备份目录失败：{err}"),
        ));
    }
    report.backup_dir = Some(backup_dir.display().to_string());

    // 先备份群定义，再写回。
    let group_path = store
        .groups_dir()
        .join(format!("{}.json", safe_id(&group.id)));
    let _ = copy_into(&group_path, &backup_dir.join("groups"));

    // 备份并（在没人引用时）删除被合并的角色卡与演员档案。
    for removed in mapping.keys() {
        // 角色卡和演员档案分开备份：两者文件名都是 `<id>.json`，
        // 放在同一个目录里会互相覆盖，备份就只剩后写的那份。
        for path in character_files(store, removed) {
            let _ = copy_into(&path, &backup_dir.join("characters"));
        }
        if let Some(path) = actor_file(store, removed) {
            let _ = copy_into(&path, &backup_dir.join("actors"));
        }
        if referenced_elsewhere.contains(removed) {
            report.kept_cards.push(removed.clone());
            continue;
        }
        let _ = store.delete_actor(removed);
        if store.delete_character(removed).is_ok() {
            report.removed_cards += 1;
        }
    }

    store.save_group(&group).map_err(ApiError::from_store)?;

    // 历史会话：把被合并 id 的引用改到保留者。
    let chat_ids = store
        .list_group_chats(&group.id)
        .map_err(ApiError::from_store)?;
    for chat_id in chat_ids {
        let Ok(mut chat) = store.load_group_chat(&group.id, &chat_id) else {
            continue;
        };
        let mut changed = replace_ids(&mut chat.header, &mapping);
        for message in &mut chat.messages {
            if replace_ids(&mut message.extra, &mapping) {
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        let chat_path = store
            .root()
            .join("group_chats")
            .join(safe_id(&group.id))
            .join(format!("{chat_id}.jsonl"));
        let _ = copy_into(&chat_path, &backup_dir.join("group_chats"));
        store
            .save_group_chat(&group.id, &chat_id, &chat)
            .map_err(ApiError::from_store)?;
        report.rewritten_chats += 1;
    }

    Ok(report)
}

/// 角色卡相关的落盘文件（卡 JSON、PNG、头像）。
fn character_files(store: &Store, id: &str) -> Vec<PathBuf> {
    let safe = safe_id(id);
    let dir = store.characters_dir();
    let mut out = Vec::new();
    for name in [
        format!("{safe}.json"),
        format!("{safe}.png"),
        format!("{safe}.avatar.png"),
    ] {
        let path = dir.join(name);
        if path.exists() {
            out.push(path);
        }
    }
    out
}

/// 演员档案文件；没有档案时返回 None。
fn actor_file(store: &Store, id: &str) -> Option<PathBuf> {
    let path = store
        .root()
        .join("actors")
        .join(format!("{}.json", safe_id(id)));
    path.exists().then_some(path)
}

fn copy_into(source: &Path, target_dir: &Path) -> std::io::Result<()> {
    if !source.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(target_dir)?;
    if let Some(name) = source.file_name() {
        std::fs::copy(source, target_dir.join(name))?;
    }
    Ok(())
}

/// 把 JSON 里所有等于被合并 id 的字符串换成保留者 id。
///
/// 只替换“整值相等”的字符串：id 是 UUID 或稳定 slug，不会出现在正文里，
/// 所以不会误伤台词。字符串数组（`present`、`dimworld_earshot`）替换后会去重。
fn replace_ids(value: &mut Value, mapping: &BTreeMap<String, String>) -> bool {
    match value {
        Value::String(text) => {
            if let Some(replacement) = mapping.get(text.as_str())
                && replacement != text
            {
                *text = replacement.clone();
                return true;
            }
            false
        }
        Value::Array(items) => {
            let mut changed = false;
            for item in items.iter_mut() {
                if replace_ids(item, mapping) {
                    changed = true;
                }
            }
            if items.iter().all(Value::is_string) {
                let mut seen: Vec<String> = Vec::with_capacity(items.len());
                for item in items.iter() {
                    if let Some(text) = item.as_str()
                        && !seen.iter().any(|known| known == text)
                    {
                        seen.push(text.to_string());
                    }
                }
                if seen.len() != items.len() {
                    *items = seen.into_iter().map(Value::String).collect();
                    changed = true;
                }
            }
            changed
        }
        Value::Object(map) => {
            let mut changed = false;
            for item in map.values_mut() {
                if replace_ids(item, mapping) {
                    changed = true;
                }
            }
            changed
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{CharacterCard, ChatFile, ChatMessage, Group};

    fn card(store: &Store, id: &str, name: &str, guest: bool, detail: &str) {
        let mut tags = Vec::new();
        if guest {
            tags.push(director::DIRECTOR_GUEST_TAG.to_string());
        }
        store
            .save_character_json(&CharacterCard {
                id: id.into(),
                name: name.into(),
                description: detail.into(),
                tags,
                ..Default::default()
            })
            .unwrap();
    }

    #[test]
    fn merges_duplicates_and_rewrites_chat_ids() {
        let root = std::env::temp_dir().join(format!("dimworld-dedupe-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        card(&store, "lead", "沈照微", false, "大师姐");
        card(&store, "guest-old", "周铁栓", true, "短描述");
        card(
            &store,
            "guest-new",
            "周铁栓",
            true,
            "更完整的描述，带腕套、蜡泪和铜哨细节",
        );
        let group = Group {
            id: "scene".into(),
            name: "夜巡".into(),
            members: vec![
                "lead".into(),
                "guest-old".into(),
                "guest-new".into(),
                "guest-old".into(),
            ],
            ..Default::default()
        };
        store.save_group(&group).unwrap();
        let chat = ChatFile {
            header: serde_json::json!({
                "dimworld_focus": ["guest-old", "lead"],
                "dimworld_director": {"runtime_characters": [{"character_id": "guest-old"}]}
            }),
            messages: vec![ChatMessage {
                name: "周铁栓".into(),
                extra: serde_json::json!({
                    "speaker_id": "guest-old",
                    "present": ["guest-old", "lead", "guest-old"],
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        store.save_group_chat("scene", "opening", &chat).unwrap();

        let report = merge_group_duplicates(&store, "scene").unwrap();
        assert_eq!(report.merged.len(), 1);
        assert_eq!(report.merged[0].kept_id, "guest-new");
        assert_eq!(report.removed_members, 1);
        assert_eq!(report.removed_cards, 1);
        assert_eq!(report.rewritten_chats, 1);
        assert!(store.load_character("guest-old").is_err());

        let saved = store.load_group("scene").unwrap();
        assert_eq!(saved.members, vec!["lead", "guest-new"]);

        let rewritten = store.load_group_chat("scene", "opening").unwrap();
        assert_eq!(rewritten.header["dimworld_focus"][0], "guest-new");
        assert_eq!(
            rewritten.header["dimworld_director"]["runtime_characters"][0]["character_id"],
            "guest-new"
        );
        assert_eq!(rewritten.messages[0].extra["speaker_id"], "guest-new");
        assert_eq!(
            rewritten.messages[0].extra["present"],
            serde_json::json!(["guest-new", "lead"])
        );
        assert!(report.backup_dir.is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_cards_still_referenced_by_other_groups() {
        let root =
            std::env::temp_dir().join(format!("dimworld-dedupe-ref-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        card(&store, "lead", "沈照微", false, "大师姐");
        card(&store, "old", "何守拙", true, "旧描述");
        card(&store, "new", "何守拙", true, "更完整的描述");
        store
            .save_group(&Group {
                id: "scene".into(),
                name: "夜巡".into(),
                members: vec!["lead".into(), "old".into(), "new".into()],
                ..Default::default()
            })
            .unwrap();
        store
            .save_group(&Group {
                id: "other".into(),
                name: "别处".into(),
                members: vec!["old".into()],
                ..Default::default()
            })
            .unwrap();

        let report = merge_group_duplicates(&store, "scene").unwrap();
        assert_eq!(report.merged[0].kept_id, "new");
        assert!(report.kept_cards.contains(&"old".to_string()));
        assert_eq!(report.removed_cards, 0);
        // 卡还在，可以继续服务别的群。
        assert!(store.load_character("old").is_ok());
        assert_eq!(
            store.load_group("scene").unwrap().members,
            vec!["lead", "new"]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prefers_user_card_over_director_guest() {
        let root =
            std::env::temp_dir().join(format!("dimworld-dedupe-pick-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        card(
            &store,
            "guest",
            "赵怀灯",
            true,
            "更长的暗场来客描述，字更多一些",
        );
        card(&store, "mine", "赵怀灯", false, "短");
        let group = Group {
            id: "scene".into(),
            name: "夜巡".into(),
            members: vec!["guest".into(), "mine".into()],
            ..Default::default()
        };
        store.save_group(&group).unwrap();

        let report = merge_group_duplicates(&store, "scene").unwrap();
        assert_eq!(report.merged[0].kept_id, "mine");
        assert_eq!(report.merged[0].duplicate_ids, vec!["guest"]);
        assert_eq!(store.load_group("scene").unwrap().members, vec!["mine"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_keeps_card_and_actor_in_separate_dirs() {
        let root =
            std::env::temp_dir().join(format!("dimworld-dedupe-bak-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        card(&store, "a", "周铁栓", true, "一");
        card(&store, "b", "周铁栓", true, "两个字的描述");
        store
            .save_actor(&dimworld_domain::ActorProfile {
                id: "a".into(),
                display_name: "周铁栓".into(),
                model: Some("workbuddy/deepseek-v4.1-flash".into()),
                ..Default::default()
            })
            .unwrap();
        store
            .save_group(&Group {
                id: "scene".into(),
                name: "夜巡".into(),
                members: vec!["a".into(), "b".into()],
                ..Default::default()
            })
            .unwrap();

        let report = merge_group_duplicates(&store, "scene").unwrap();
        let backup = PathBuf::from(report.backup_dir.unwrap());
        // 角色卡和演员档案同名同 id，必须在不同子目录，否则会被互相覆盖。
        let card_backup = backup.join("characters").join("a.json");
        let actor_backup = backup.join("actors").join("a.json");
        assert!(card_backup.exists());
        assert!(actor_backup.exists());
        let card_text = std::fs::read_to_string(&card_backup).unwrap();
        assert!(card_text.contains("\"data\""));
        let actor_text = std::fs::read_to_string(&actor_backup).unwrap();
        assert!(actor_text.contains("kind"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn inherits_member_config_and_mute_state() {
        let root =
            std::env::temp_dir().join(format!("dimworld-dedupe-cfg-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        card(&store, "a", "周铁栓", true, "一");
        card(&store, "b", "周铁栓", true, "二");
        let mut group = Group {
            id: "scene".into(),
            name: "夜巡".into(),
            members: vec!["a".into(), "b".into()],
            disabled_members: vec!["b".into()],
            ..Default::default()
        };
        group.member_config.insert(
            "b".into(),
            dimworld_domain::GroupMemberConfig {
                weight: 7,
                cooldown: 2,
                ..Default::default()
            },
        );
        store.save_group(&group).unwrap();

        merge_group_duplicates(&store, "scene").unwrap();
        let saved = store.load_group("scene").unwrap();
        let kept = saved.members[0].clone();
        assert_eq!(saved.member_config.get(&kept).map(|c| c.weight), Some(7));
        assert!(saved.disabled_members.contains(&kept));

        let _ = std::fs::remove_dir_all(&root);
    }
}
