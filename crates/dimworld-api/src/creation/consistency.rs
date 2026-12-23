//! 创作者一致性助手：只读检查世界书、角色、小说草稿、活跃记忆与待检文本，
//! 返回分级问题与证据。纯规则，不调用模型；不修改任何数据。
//!
//! `POST /api/creator/consistency/check` 的入参：
//! `{ world?, characters?, project_id?, text?, max_issues? }`

use crate::{ApiError, ApiState};
use axum::{Json, extract::State};
use dimworld_contract::{ConsistencyCheckResponse, ConsistencyCounts, ConsistencyIssue};
use dimworld_domain::{MemoryRecord, MemoryScope, WorldInfoBook};
use dimworld_store::current_time_ms;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[path = "consistency_rules.rs"]
mod rules;
use rules::*;

const DEFAULT_MAX_ISSUES: usize = 80;
const MAX_TEXT_SCAN_CHARS: usize = 200_000;
const NEGATIONS: &[&str] = &[
    "没有",
    "并非",
    "不是",
    "从未",
    "不存在",
    "不再",
    "并不",
    "未曾",
    "毫无",
    "从不",
    "绝不",
    "不可能",
    "没再",
];

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ConsistencyCheckRequest {
    /// 世界书名；省略时不检查世界书。
    #[serde(default)]
    pub(crate) world: Option<String>,
    /// 追加检查的角色 id 列表；省略时只检查挂在该世界下的角色。
    #[serde(default)]
    pub(crate) characters: Option<Vec<String>>,
    /// 小说项目 id；检查草稿里的世界书条目、角色与场景文本。
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    /// 额外检查的文本；省略时用项目场景开场白拼接。
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) max_issues: Option<usize>,
}

#[derive(Debug, Clone)]
struct EntryInput {
    id: String,
    keys: Vec<String>,
    secondary_keys: Vec<String>,
    content: String,
    disabled: bool,
    constant: bool,
}

impl EntryInput {
    fn primary_keys(&self) -> impl Iterator<Item = &str> {
        self.keys
            .iter()
            .map(String::as_str)
            .filter(|key| !key.trim().is_empty())
    }

    fn all_keys(&self) -> impl Iterator<Item = &str> {
        self.keys
            .iter()
            .chain(self.secondary_keys.iter())
            .map(String::as_str)
            .filter(|key| !key.trim().is_empty())
    }
}

#[derive(Debug, Clone, Default)]
struct CharacterInput {
    id: String,
    name: String,
    description: String,
    personality: String,
}

pub(crate) async fn consistency_check(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ConsistencyCheckRequest>,
) -> Result<Json<ConsistencyCheckResponse>, ApiError> {
    let max_issues = body.max_issues.unwrap_or(DEFAULT_MAX_ISSUES).clamp(1, 200);
    let mut issues: Vec<ConsistencyIssue> = Vec::new();
    let mut checked = Map::new();
    let mut entries: Vec<EntryInput> = Vec::new();

    let world = body
        .world
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    if let Some(world) = world.as_deref() {
        checked.insert("world".into(), json!(world));
        if state.engine.store.world_exists(world) {
            let book = state
                .engine
                .store
                .load_world(world)
                .map_err(ApiError::from_store)?;
            let converted = entries_from_book(&book);
            checked.insert("world_entries".into(), json!(converted.len()));
            check_world_entries(&converted, world, &mut issues);
            entries.extend(converted);
        } else {
            issues.push(issue(
                "worldbook.missing",
                "error",
                "指定的世界书不存在",
                json!({ "world": world }),
            ));
        }
    }

    let mut draft_text = String::new();
    if let Some(project_id) = body
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        checked.insert("project_id".into(), json!(project_id));
        match state.engine.store.load_novel_project(project_id) {
            Ok(project) => {
                let draft = project.get("draft").cloned().unwrap_or(Value::Null);
                let draft_entries = draft_entries(&draft);
                checked.insert("project_entries".into(), json!(draft_entries.len()));
                check_world_entries(&draft_entries, project_id, &mut issues);
                entries.extend(draft_entries);
                let mut characters = draft_characters(&draft);
                checked.insert("project_characters".into(), json!(characters.len()));
                check_characters(&characters, &mut issues);
                characters.clear();
                draft_text = draft_scene_text(&draft);
            }
            Err(err) => issues.push(issue(
                "project.missing",
                "error",
                "小说项目不存在或无法读取",
                json!({ "project_id": project_id, "error": err.to_string() }),
            )),
        }
    }

    let requested_characters: Vec<String> = body
        .characters
        .unwrap_or_default()
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    let mut characters: Vec<CharacterInput> = Vec::new();
    let mut store_character_ids: Vec<String> = Vec::new();
    if !requested_characters.is_empty() {
        for id in &requested_characters {
            match state.engine.store.load_character(id) {
                Ok(card) => {
                    store_character_ids.push(card.id.clone());
                    characters.push(CharacterInput {
                        id: card.id,
                        name: card.name,
                        description: card.description,
                        personality: card.personality,
                    });
                }
                Err(err) => issues.push(issue(
                    "character.missing",
                    "error",
                    "角色卡不存在或无法读取",
                    json!({ "character": id, "error": err.to_string() }),
                )),
            }
        }
    } else if let Some(world) = world.as_deref() {
        // 未显式指定角色时，自动带上挂在该世界下的角色（ActorProfile.world_id）。
        if let Ok(all) = state.engine.store.list_characters() {
            for card in all {
                let actor = state.engine.store.load_actor(&card.id).ok();
                if actor.as_ref().and_then(|actor| actor.world_id.as_deref()) == Some(world) {
                    store_character_ids.push(card.id.clone());
                    characters.push(CharacterInput {
                        id: card.id,
                        name: card.name,
                        description: card.description,
                        personality: card.personality,
                    });
                }
            }
        }
    }
    checked.insert("characters".into(), json!(characters.len()));
    check_characters(&characters, &mut issues);

    // 活跃记忆检查：全局 + 世界 + 相关角色。
    let mut scopes: Vec<(String, MemoryScope)> = vec![("global".into(), MemoryScope::Global)];
    if let Some(world) = world.as_deref() {
        scopes.push((
            format!("world:{world}"),
            MemoryScope::World {
                world_id: world.to_string(),
            },
        ));
    }
    let mut seen_character_scopes: HashSet<String> = HashSet::new();
    for id in &store_character_ids {
        if seen_character_scopes.insert(id.clone()) {
            scopes.push((
                format!("character:{id}"),
                MemoryScope::Character {
                    character_id: id.clone(),
                },
            ));
        }
    }
    let mut memory_count = 0usize;
    for (label, scope) in &scopes {
        if let Ok(records) = state.engine.store.load_memory(scope) {
            memory_count += records.len();
            check_scope_memories(&records, label, &mut issues);
        }
    }
    checked.insert("memories".into(), json!(memory_count));

    let text = body
        .text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            let trimmed = draft_text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });
    if let Some(text) = text.as_deref() {
        checked.insert("text_chars".into(), json!(text.chars().count()));
        check_text_against_entries(text, &entries, &mut issues);
    }

    let total_before_truncate = issues.len();
    issues.truncate(max_issues);
    let counts = count_issues(&issues);
    checked.insert(
        "issues_before_truncation".into(),
        json!(total_before_truncate),
    );
    Ok(Json(ConsistencyCheckResponse {
        ok: counts.error == 0,
        checked: Value::Object(checked),
        counts,
        issues,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{MemoryKind, MemoryStatus};

    fn entry(id: &str, key: &str, content: &str) -> EntryInput {
        EntryInput {
            id: id.into(),
            keys: vec![key.into()],
            secondary_keys: Vec::new(),
            content: content.into(),
            disabled: false,
            constant: false,
        }
    }

    #[test]
    fn world_entries_flag_duplicates_shadowing_and_conflicts() {
        let entries = vec![
            entry("a", "钟楼", "钟楼每天黄昏开放，顶层挂着一口青铜老钟。"),
            EntryInput {
                content: String::new(),
                ..entry("b", "钟楼", "x")
            },
            entry(
                "c",
                "钟楼钥匙",
                "钟楼钥匙由老神父保管，平日挂在教堂侧门的木柜里。",
            ),
            entry(
                "d",
                "渡口",
                "北境渡口每年冬月初一封闭，冰面未冻实之前任何船只不得通行。",
            ),
            entry(
                "e",
                "渡口",
                "北境渡口每年冬月初一并不封闭，冰面未冻实之前任何船只都能通行。",
            ),
        ];
        let mut issues = Vec::new();
        check_world_entries(&entries, "北境", &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("worldbook.empty_content"), "{codes:?}");
        assert!(codes.contains("worldbook.duplicate_key"), "{codes:?}");
        assert!(codes.contains("worldbook.key_shadowing"), "{codes:?}");
        assert!(
            codes.contains("worldbook.possible_conflict")
                || codes.contains("worldbook.duplicate_content"),
            "{codes:?}"
        );
    }

    #[test]
    fn characters_flag_empty_duplicate_and_repetition() {
        let long_description = "他总是穿着洗得发白的旧斗篷，在镇口修钟表，说话很慢，从不主动提起自己的过去，只有下雪的夜里才会独自坐在檐下听钟声。";
        let characters = vec![
            CharacterInput {
                id: "c1".into(),
                name: "沈照微".into(),
                description: String::new(),
                personality: String::new(),
            },
            CharacterInput {
                id: "c2".into(),
                name: "沈照微".into(),
                description: long_description.into(),
                personality: long_description.into(),
            },
            CharacterInput {
                id: "c3".into(),
                name: "".into(),
                description: "x".into(),
                personality: "y".into(),
            },
        ];
        let mut issues = Vec::new();
        check_characters(&characters, &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("character.empty_name"));
        assert!(codes.contains("character.empty_persona"));
        assert!(codes.contains("character.duplicate_name"));
        assert!(codes.contains("character.profile_repetition"));
    }

    #[test]
    fn active_memories_flag_duplicates_and_negated_contradiction() {
        let make = |id: &str, text: &str| MemoryRecord {
            id: id.into(),
            kind: MemoryKind::Relationship,
            subject: Some("character:shen".into()),
            text: text.into(),
            status: MemoryStatus::Active,
            ..Default::default()
        };
        let records = vec![
            make("m1", "沈照微信任沈砚之"),
            make("m2", "沈照微不再信任沈砚之"),
            make("m3", "沈照微信任沈砚之"),
        ];
        let mut issues = Vec::new();
        check_scope_memories(&records, "character:shen", &mut issues);
        let codes: HashSet<&str> = issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("memory.duplicate"), "{codes:?}");
        assert!(codes.contains("memory.contradiction"), "{codes:?}");
    }

    #[test]
    fn text_negation_near_key_raises_possible_contradiction() {
        let entries = vec![entry(
            "a",
            "钟楼",
            "钟楼每天黄昏开放，顶层挂着一口青铜老钟。",
        )];
        let mut issues = Vec::new();
        check_text_against_entries("镇上的人都说，钟楼从来没有开放过。", &entries, &mut issues);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "text.possible_contradiction");
        assert!(issues[0].evidence.to_string().contains("没有"));
        let mut ok_issues = Vec::new();
        check_text_against_entries("黄昏时他走向钟楼，门正好开着。", &entries, &mut ok_issues);
        assert!(ok_issues.is_empty());
    }
}
