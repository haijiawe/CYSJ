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
mod tests {
    use super::chapter_patch::ChapterPatchTool;
    use super::character::CharacterPatchTool;
    use super::memory::MemoryConsolidateTool;
    use super::outline::OutlinePatchTool;
    use super::search::RagSearchTool;
    use super::story_check::StoryCheckTool;
    use super::worldbook::WorldbookPatchTool;
    use super::*;
    use dimworld_domain::{
        CharacterCard, ChatFile, MemoryKind, MemoryRecord, MemoryScope, SceneState,
    };

    fn new_store(label: &str) -> (Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dimworld-creator-{label}-{}-{}",
            std::process::id(),
            current_time_ms()
        ));
        let store = Store::new(&dir).expect("创建测试存储");
        (store, dir)
    }

    fn context(actor: &str, chat: &str) -> ToolContext {
        ToolContext {
            run_id: "test-run".into(),
            step: 0,
            actor_id: Some(actor.into()),
            chat_id: Some(chat.into()),
        }
    }

    async fn call(tool: &dyn Tool, arguments: Value, context: &ToolContext) -> Value {
        tool.call(arguments, context).await.expect("工具应成功")
    }

    #[tokio::test]
    async fn worldbook_patch_dry_run_then_merge_and_delete() {
        let (store, dir) = new_store("worldbook-patch");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "旧正文".into(),
                comment: "港口".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let tool = WorldbookPatchTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let dry = call(
            &tool,
            json!({
                "dry_run": true,
                "operations": [{"op": "upsert", "id": "0", "entry": {"content": "新正文"}}]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(dry["saved"], json!(false));
        assert_eq!(dry["changes"][0]["changed_fields"], json!(["content"]));
        assert_eq!(
            store.load_world("夜航").unwrap().entries["0"].content,
            "旧正文"
        );

        let saved = call(
            &tool,
            json!({
                "operations": [
                    {"op": "upsert", "id": "0", "entry": {"content": "新正文"}},
                    {"op": "upsert", "entry": {"key": ["雾港"], "content": "新建条目"}}
                ]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(saved["saved"], json!(true));
        assert_eq!(saved["after_count"], json!(2));
        let book = store.load_world("夜航").unwrap();
        assert_eq!(book.entries["0"].content, "新正文");
        assert_eq!(book.entries["0"].key, vec!["星港".to_string()]);

        let deleted = call(
            &tool,
            json!({"operations": [{"op": "delete", "id": "1"}]}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(deleted["after_count"], json!(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn worldbook_patch_profile_merges_without_touching_entries() {
        let (store, dir) = new_store("worldbook-profile");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                content: "旧设定".into(),
                ..Default::default()
            },
        );
        store.save_world("玄洲", &book).unwrap();
        let tool = WorldbookPatchTool {
            store: store.clone(),
            default_world: "玄洲".into(),
        };

        let saved = call(
            &tool,
            json!({
                "profile": {
                    "genre": "修仙",
                    "summary": "旧简介",
                    "custom_fields": [{"key": "灵气等级", "value": "炼气→筑基", "note": "突破需灵石"}]
                }
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(saved["saved"], json!(true));
        assert_eq!(
            saved["profile_changed_fields"],
            json!(["custom_fields", "genre", "summary"])
        );
        let loaded = store.load_world("玄洲").unwrap();
        assert_eq!(loaded.profile.genre, "修仙");
        assert_eq!(loaded.profile.custom_fields[0].key, "灵气等级");
        assert_eq!(loaded.entries["0"].content, "旧设定");

        // 只改部分字段：其余资料与 entries 原样保留。
        let merged = call(
            &tool,
            json!({"profile": {"summary": "新简介"}}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(merged["profile_changed_fields"], json!(["summary"]));
        let loaded = store.load_world("玄洲").unwrap();
        assert_eq!(loaded.profile.genre, "修仙");
        assert_eq!(loaded.profile.summary, "新简介");
        assert_eq!(loaded.profile.custom_fields.len(), 1);

        // dry_run 不落盘。
        let dry = call(
            &tool,
            json!({"dry_run": true, "profile": {"tone": "克制"}}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(dry["saved"], json!(false));
        assert!(store.load_world("玄洲").unwrap().profile.tone.is_empty());

        assert!(
            tool.call(json!({"profile": {"genre": 123}}), &ToolContext::default())
                .await
                .is_err()
        );
        assert!(tool.call(json!({}), &ToolContext::default()).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn character_patch_only_changes_whitelisted_fields() {
        let (store, dir) = new_store("character-patch");
        let card = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                description: "旧描述".into(),
                tags: vec!["领航员".into()],
                ..Default::default()
            })
            .unwrap();
        let tool = CharacterPatchTool {
            store: store.clone(),
        };
        let result = call(
            &tool,
            json!({"patch": {"description": "新描述", "personality": "冷静", "tags": ["领航员", "夜航"]}}),
            &ToolContext {
                actor_id: Some(card.id.clone()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(result["saved"], json!(true));
        assert_eq!(
            result["changed_fields"],
            json!(["description", "personality", "tags"])
        );
        let loaded = store.load_character(&card.id).unwrap();
        assert_eq!(loaded.description, "新描述");
        assert_eq!(loaded.personality, "冷静");
        assert_eq!(loaded.tags, vec!["领航员".to_string(), "夜航".to_string()]);

        let rejected = tool
            .call(
                json!({"id": card.id, "patch": {"avatar": "x"}}),
                &ToolContext::default(),
            )
            .await
            .expect_err("头像字段必须被拒绝");
        assert!(matches!(rejected, ToolError::InvalidArguments(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn story_check_finds_empty_worldbook_and_missing_scene_character() {
        let (store, dir) = new_store("story-check");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let actor = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                description: "领航员".into(),
                personality: "冷静".into(),
                ..Default::default()
            })
            .unwrap();
        let mut chat = ChatFile {
            header: json!({"chat_metadata": {}}),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        chat.set_scene_state(&SceneState {
            present: vec!["missing-role".into()],
            ..Default::default()
        });
        store.save_chat(&actor.id, "chat-1", &chat).unwrap();
        let tool = StoryCheckTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let result = call(&tool, json!({}), &context(&actor.id, "chat-1")).await;
        assert_eq!(result["ok"], json!(false));
        let codes: Vec<&str> = result["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|issue| issue["code"].as_str())
            .collect();
        assert!(codes.contains(&"worldbook.empty_content"));
        assert!(codes.contains(&"scene.missing_character"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rag_search_returns_worldbook_memory_and_novel_citations() {
        let (store, dir) = new_store("rag-search");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["星港".into()],
                content: "星港是北境最大的港口。".into(),
                ..Default::default()
            },
        );
        store.save_world("夜航", &book).unwrap();
        let actor = store
            .save_character_json(&CharacterCard {
                name: "阿澈".into(),
                ..Default::default()
            })
            .unwrap();
        store
            .save_memory_record(&MemoryRecord {
                id: "m1".into(),
                scope: MemoryScope::Character {
                    character_id: actor.id.clone(),
                },
                kind: MemoryKind::Fact,
                text: "星港的灯塔每晚亮起。".into(),
                importance: 80,
                ..Default::default()
            })
            .unwrap();
        store
            .save_novel_project(
                "novel-1",
                &json!({
                    "id": "novel-1",
                    "title": "夜航故事",
                    "chapters": [{"index": 1, "title": "星港来信"}],
                    "draft": {"outline": [{"act": "抵达星港"}]}
                }),
            )
            .unwrap();
        let tool = RagSearchTool {
            store: store.clone(),
            default_world: "夜航".into(),
        };
        let result = call(
            &tool,
            json!({"query": "星港", "character_id": actor.id}),
            &ToolContext::default(),
        )
        .await;
        let sources: Vec<&str> = result["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|hit| hit["source"].as_str())
            .collect();
        assert!(sources.contains(&"worldbook"));
        assert!(sources.contains(&"memory"));
        assert!(sources.contains(&"novel"));
        assert!(
            result["hits"]
                .as_array()
                .unwrap()
                .iter()
                .all(|hit| hit["citation"].as_str().is_some())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rag_search_falls_back_to_all_worlds_when_default_missing() {
        let (store, dir) = new_store("rag-search-fallback");
        let mut book = WorldInfoBook::default();
        book.entries.insert(
            "0".into(),
            WorldInfoEntry {
                key: vec!["太玄剑宗".into()],
                content: "太玄剑宗是正道魁首，山门在云海之上。".into(),
                ..Default::default()
            },
        );
        store.save_world("修仙时代", &book).unwrap();
        let tool = RagSearchTool {
            store: store.clone(),
            default_world: "不存在的世界".into(),
        };
        let result = call(
            &tool,
            json!({"query": "太玄剑宗", "sources": ["worldbook"]}),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(result["count"], json!(1), "{result}");
        assert_eq!(result["hits"][0]["world"], json!("修仙时代"));
        assert_eq!(result["hits"][0]["citation"], json!("worldbook:修仙时代/0"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn memory_consolidate_dedupes_and_compacts() {
        let (store, dir) = new_store("memory-consolidate");
        let actor = "actor-1";
        let scope = MemoryScope::Character {
            character_id: actor.into(),
        };
        for (id, text, importance) in [
            ("a", "星港的灯塔亮着。", 20),
            ("b", "星港的灯塔亮着。", 90),
            ("c", "阿澈是领航员。", 30),
        ] {
            store
                .save_memory_record(&MemoryRecord {
                    id: id.into(),
                    scope: scope.clone(),
                    text: text.into(),
                    importance,
                    ..Default::default()
                })
                .unwrap();
        }
        let tool = MemoryConsolidateTool {
            store: store.clone(),
        };
        let dry = call(
            &tool,
            json!({"mode": "dedupe", "scope": "character", "dry_run": true}),
            &ToolContext {
                actor_id: Some(actor.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(dry["removed_count"], json!(1));
        assert_eq!(store.load_memory(&scope).unwrap().len(), 3);
        let saved = call(
            &tool,
            json!({"mode": "compact", "scope": "character", "keep": 1}),
            &ToolContext {
                actor_id: Some(actor.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(saved["deleted_count"], json!(2));
        let left = store.load_memory(&scope).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "b");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn creator_tool_permissions_are_explicit() {
        let (store, dir) = new_store("creator-permissions");
        let tools = creator_tools(store, "夜航".into());
        let permissions: BTreeMap<String, ToolPermission> = tools
            .iter()
            .map(|tool| {
                let spec = tool.spec();
                (spec.name, spec.permission)
            })
            .collect();
        for name in [
            "worldbook.patch",
            "character.patch",
            "memory.consolidate",
            "chapter.patch",
            "outline.patch",
        ] {
            assert_eq!(
                permissions[name],
                ToolPermission::Write,
                "{name} 必须逐次审批"
            );
        }
        for name in ["story.check", "rag.search", "chapter.read"] {
            assert_eq!(permissions[name], ToolPermission::Read, "{name} 必须只读");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn chapter_and_outline_patch_write_only_real_project_fields() {
        let (store, dir) = new_store("novel-patch");
        store
            .save_novel_project(
                "novel-1",
                &json!({
                    "id": "novel-1",
                    "title": "夜航",
                    "updated_at_ms": 10,
                    "chapters": [{"index": 1, "title": "旧章名", "world": "夜航", "starter": {"text": "旧"}, "scene_ids": []}],
                    "draft": {"outline": [{"act": "第一幕"}]}
                }),
            )
            .unwrap();
        let chapter_tool = ChapterPatchTool {
            store: store.clone(),
        };
        let chapter = call(
            &chapter_tool,
            json!({
                "project_id": "novel-1",
                "chapter_index": 1,
                "expected_updated_at_ms": 10,
                "patch": {"title": "新章名", "starter": {"text": "新"}}
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(chapter["saved"], json!(true));
        let project = store.load_novel_project("novel-1").unwrap();
        assert_eq!(project["chapters"][0]["title"], json!("新章名"));
        assert_eq!(project["chapters"][0]["starter"]["text"], json!("新"));
        let updated = project["updated_at_ms"].as_u64().unwrap();

        let outline_tool = OutlinePatchTool {
            store: store.clone(),
        };
        let outline = call(
            &outline_tool,
            json!({
                "project_id": "novel-1",
                "expected_updated_at_ms": updated,
                "operations": [{"op": "append", "act": {"act": "第二幕"}}]
            }),
            &ToolContext::default(),
        )
        .await;
        assert_eq!(outline["saved"], json!(true));
        let project = store.load_novel_project("novel-1").unwrap();
        assert_eq!(project["draft"]["outline"][1]["act"], json!("第二幕"));
        assert!(
            project["versions"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
