//! Store 测试：snapshots

use super::*;

#[test]
fn backup_restore_roundtrip_with_messages_db() {
    let root = std::env::temp_dir().join(format!("dimworld-db-backup-{}", Uuid::new_v4()));
    let db = Arc::new(MessageDb::open(root.join("messages.db")).unwrap());
    let store = Store::with_messages_db(&root, db).unwrap();
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("U", "备份前内容"));
    store.save_chat("c", "default", &chat).unwrap();

    let backup = store.create_backup("db-manual").unwrap();
    assert!(store.backup_path(&backup.id).join("messages.db").exists());

    let mut changed = ChatFile::default();
    changed.messages.push(ChatMessage::user("U", "修改后内容"));
    store.save_chat("c", "default", &changed).unwrap();
    store.save_chat("c", "after", &changed).unwrap();

    let safety = store.restore_backup(&backup.id).unwrap();
    assert_eq!(safety.label, "restore-safety");
    assert!(store.messages_db().is_some(), "恢复后应重新打开消息库");
    assert_eq!(
        store.load_chat("c", "default").unwrap().messages[0].mes,
        "备份前内容"
    );
    assert_eq!(store.list_chats("c").unwrap(), vec!["default".to_string()]);
    assert!(
        store
            .messages_db()
            .unwrap()
            .exists(ChatKind::Character, "c", "default")
            .unwrap()
    );
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .all(|entry| !entry.file_name().to_string_lossy().starts_with(".restore-")),
        "恢复完成后不应残留临时目录"
    );

    let mut newest = ChatFile::default();
    newest.messages.push(ChatMessage::user("U", "恢复后继续写"));
    store.save_chat("c", "default", &newest).unwrap();
    assert_eq!(
        store.load_chat("c", "default").unwrap().messages[0].mes,
        "恢复后继续写"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn generation_active_detects_held_lease() {
    let root = std::env::temp_dir().join(format!("dimworld-lease-active-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    assert!(!store.generation_active("chat", "c", "default").unwrap());
    let lease = store
        .try_lock_generation("chat", "c", "default")
        .unwrap()
        .expect("应拿到租约");
    assert!(store.generation_active("chat", "c", "default").unwrap());
    assert!(!store.generation_active("chat", "c", "other").unwrap());
    drop(lease);
    assert!(!store.generation_active("chat", "c", "default").unwrap());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn backup_restore_and_chat_import_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-backup-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("U", "今天去北境"));
    store.save_chat("c", "default", &chat).unwrap();

    let backup = store.create_backup("manual").unwrap();
    assert!(store.backup_path(&backup.id).exists());
    assert_eq!(store.list_backups().unwrap()[0].id, backup.id);

    store.save_chat("c", "after", &chat).unwrap();
    let safety = store.restore_backup(&backup.id).unwrap();
    assert_eq!(safety.label, "restore-safety");
    assert_eq!(store.list_chats("c").unwrap(), vec!["default".to_string()]);
    assert!(!store.chat_path("c", "after").exists());
    assert!(store.backup_path(&safety.id).exists());

    let ndjson =
        "{\"user_name\":\"U\"}\n{\"name\":\"U\",\"is_user\":true,\"mes\":\"你好\"}\n".as_bytes();
    let imported = store
        .import_chat_bytes("c", "imported", ndjson, false)
        .unwrap();
    assert_eq!(imported.messages.len(), 1);
    assert!(matches!(
        store.import_chat_bytes("c", "imported", ndjson, false),
        Err(StoreError::Conflict(_))
    ));
    assert_eq!(
        store
            .import_chat_bytes("c", "imported", ndjson, true)
            .unwrap()
            .messages
            .len(),
        1
    );
    assert!(!store.export_chat_bytes("c", "imported").unwrap().is_empty());
    store.delete_backup(&backup.id).unwrap();
    assert!(!store.backup_path(&backup.id).exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn chat_import_rejects_invalid_without_overwriting() {
    let root = std::env::temp_dir().join(format!("dimworld-import-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("U", "原会话不能丢"));
    store.save_chat("c", "default", &chat).unwrap();
    let before = store.export_chat_bytes("c", "default").unwrap();

    let invalid_inputs: &[&[u8]] = &[
        b"plain text\n",
        b"{\"chat_metadata\":{}}\n",
        b"{\"chat_metadata\":{}}\nnot-json\n",
        b" \n\t\n",
    ];
    for input in invalid_inputs {
        let error = store
            .import_chat_bytes("c", "default", input, true)
            .unwrap_err();
        assert!(
            matches!(error, StoreError::Import(_)),
            "input={input:?} 实际错误={error:?}"
        );
        assert_eq!(
            store.export_chat_bytes("c", "default").unwrap(),
            before,
            "input={input:?} 覆盖失败后原会话被改动"
        );
    }

    let headerless = "{\"name\":\"U\",\"is_user\":true,\"mes\":\"没有 header\"}\n";
    let imported = store
        .import_chat_bytes("c", "headerless", headerless.as_bytes(), false)
        .unwrap();
    assert_eq!(imported.messages.len(), 1);
    assert_eq!(imported.messages[0].mes, "没有 header");

    let group_error = store
        .import_group_chat_bytes("g", "default", b"plain text\n", true)
        .unwrap_err();
    assert!(matches!(group_error, StoreError::Import(_)));
    assert!(!store.group_chat_path("g", "default").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn chat_overwrite_and_delete_leave_snapshots() {
    let root = std::env::temp_dir().join(format!("dimworld-snapshots-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let valid = "{\"name\":\"U\",\"is_user\":true,\"mes\":\"新会话\"}\n";
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("U", "原会话"));

    store.save_chat("c", "default", &chat).unwrap();
    store
        .import_chat_bytes("c", "default", valid.as_bytes(), true)
        .unwrap();
    let character_dir = root.join("chat-snapshots").join("characters").join("c");
    let count = |dir: &Path| {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter(|entry| {
                        entry.path().extension().and_then(|ext| ext.to_str()) == Some("jsonl")
                    })
                    .count()
            })
            .unwrap_or(0)
    };
    assert_eq!(count(&character_dir), 1);
    let first = fs::read_dir(&character_dir)
        .unwrap()
        .filter_map(Result::ok)
        .next()
        .unwrap()
        .path();
    assert!(fs::read_to_string(first).unwrap().contains("原会话"));

    store.delete_chat("c", "default").unwrap();
    assert_eq!(count(&character_dir), 2);
    assert!(!store.chat_path("c", "default").exists());

    store
        .import_group_chat_bytes("g", "default", valid.as_bytes(), false)
        .unwrap();
    store
        .import_group_chat_bytes("g", "default", valid.as_bytes(), true)
        .unwrap();
    let group_dir = root.join("chat-snapshots").join("groups").join("g");
    assert_eq!(count(&group_dir), 1);
    store.delete_group_chat("g", "default").unwrap();
    assert_eq!(count(&group_dir), 2);
    assert!(!store.group_chat_path("g", "default").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn group_and_preset_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-group-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let group = Group {
        id: "night".into(),
        name: "Night watch".into(),
        members: vec!["a".into(), "b".into()],
        ..Group::default()
    };
    store.save_group(&group).unwrap();
    assert_eq!(store.load_group("night").unwrap(), group);
    assert_eq!(store.list_groups().unwrap(), vec![group.clone()]);

    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("U", "今晚谁守夜？"));
    store.save_group_chat("night", "first", &chat).unwrap();
    assert_eq!(store.list_group_chats("night").unwrap(), vec!["first"]);
    store.save_group_chat("night", "first", &chat).unwrap();
    assert_eq!(store.list_group_chats("night").unwrap(), vec!["first"]);
    let exported = store.export_group_chat_bytes("night", "first").unwrap();
    let imported = store
        .import_group_chat_bytes("night", "copy", &exported, false)
        .unwrap();
    assert_eq!(imported.messages[0].mes, "今晚谁守夜？");
    assert!(matches!(
        store.import_group_chat_bytes("night", "copy", &exported, false),
        Err(StoreError::Conflict(_))
    ));

    store.save_group_chat("北境旅店", "night-1", &chat).unwrap();
    assert_eq!(store.list_group_chats("北境旅店").unwrap(), vec!["night-1"]);

    let preset = GenerationPreset {
        temperature: 0.7,
        ..GenerationPreset::default()
    };
    store.save_preset("warm", &preset).unwrap();
    assert_eq!(store.load_preset("warm").unwrap().temperature, 0.7);
    assert_eq!(store.list_presets().unwrap(), vec!["warm"]);
    store.delete_group("night").unwrap();
    assert!(!root.join("group_chats").join("night").exists());
    store.delete_preset("warm").unwrap();
    assert!(store.load_group("night").is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn saving_json_card_keeps_png_avatar() {
    let root = std::env::temp_dir().join(format!("dimworld-avatar-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let json = serde_json::json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {"name": "Lyra", "description": "first"}
    });
    let png = write_card_png(&json.to_string(), 3).unwrap();
    store.import_png(&png, Some("lyra")).unwrap();
    assert!(root.join("characters/lyra.png").exists());

    let mut card = store.load_character("lyra").unwrap();
    card.description = "second".into();
    store.save_character_json(&card).unwrap();
    assert!(root.join("characters/lyra.png").exists());
    assert!(!root.join("characters/lyra.json").exists());
    assert_eq!(store.load_character("lyra").unwrap().description, "second");

    // 导出时必须保留角色卡自带的像素头像，而不是退回 1x1 占位。
    let exported = store.export_character_png("lyra").unwrap();
    assert_eq!(&exported[12..16], b"IHDR");
    let width = u32::from_be_bytes(exported[16..20].try_into().unwrap());
    assert_eq!(width, 3);
    let value = read_card_json(&exported).unwrap();
    assert_eq!(value["data"]["description"], "second");

    store.delete_character("lyra").unwrap();
    assert!(store.load_character("lyra").is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn message_update_and_delete() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("Traveler", "Hello"));
    chat.messages
        .push(ChatMessage::assistant("Seraphina", "Hi"));
    store.save_chat("c", "default", &chat).unwrap();

    let updated = store
        .update_message("c", "default", 1, |msg| {
            msg.swipes = vec!["Hi".into(), "Well met.".into()];
            msg.swipe_id = 1;
            msg.mes = "Well met.".into();
        })
        .unwrap();
    assert_eq!(updated.messages[1].active_text(), "Well met.");

    let deleted = store.delete_message("c", "default", 0).unwrap();
    assert_eq!(deleted.messages.len(), 1);
    assert!(store.delete_message("c", "default", 9).is_err());

    let snapshots = root.join("chat-snapshots").join("characters").join("c");
    let snapshot_count = fs::read_dir(&snapshots)
        .map(|entries| entries.filter_map(Result::ok).count())
        .unwrap_or(0);
    // 改字不留快照（会话上万条时一份快照等于导一次整份 JSONL），删除才留。
    assert_eq!(snapshot_count, 1, "只有删除该留快照，改写不留");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn chat_rename_delete_and_group_chat_lifecycle() {
    let root = std::env::temp_dir().join(format!("dimworld-chat-life-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let chat = ChatFile::default();
    store.save_chat("Lyra", "default", &chat).unwrap();
    store.save_chat("Lyra", "winter-road", &chat).unwrap();
    let vector_dir = store.vectors_dir().join("Lyra");
    fs::create_dir_all(&vector_dir).unwrap();
    let old_vector = vector_dir.join("winter-road.json");
    fs::write(&old_vector, b"[]").unwrap();

    let renamed = store.rename_chat("Lyra", "winter-road", "雪路").unwrap();
    assert_eq!(renamed, "雪路");
    assert!(!old_vector.exists());
    assert!(vector_dir.join("雪路.json").exists());
    assert_eq!(
        store.list_chats("Lyra").unwrap(),
        vec!["default".to_string(), "雪路".to_string()]
    );
    assert!(store.rename_chat("Lyra", "default", "雪路").is_err());
    store.delete_chat("Lyra", "雪路").unwrap();
    assert_eq!(store.list_chats("Lyra").unwrap(), vec!["default"]);

    store.save_group_chat("北境旅店", "night-1", &chat).unwrap();
    let group_renamed = store
        .rename_group_chat("北境旅店", "night-1", "第一夜")
        .unwrap();
    assert_eq!(group_renamed, "第一夜");
    assert_eq!(
        store.list_group_chats("北境旅店").unwrap(),
        vec!["第一夜".to_string()]
    );
    store.delete_group_chat("北境旅店", "第一夜").unwrap();
    assert!(store.list_group_chats("北境旅店").unwrap().is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn quick_replies_and_regex_rules_roundtrip() {
    use dimworld_domain::{RegexRule, RegexTarget};
    let root = std::env::temp_dir().join(format!("dimworld-rules-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    assert!(store.load_quick_replies().unwrap().is_empty());
    assert!(store.load_regex_rules().unwrap().is_empty());

    store
        .save_quick_replies(&[QuickReply {
            id: "continue".into(),
            label: "继续".into(),
            message: "请继续。".into(),
            command: String::new(),
            automation_id: String::new(),
        }])
        .unwrap();
    let replies = store.load_quick_replies().unwrap();
    assert_eq!(replies[0].label, "继续");

    store
        .save_regex_rules(&[RegexRule {
            id: "strip-ooc".into(),
            name: "去掉旁白".into(),
            pattern: r"（OOC：.*?）".into(),
            replacement: String::new(),
            enabled: true,
            target: RegexTarget::Both,
            ..Default::default()
        }])
        .unwrap();
    assert_eq!(store.load_regex_rules().unwrap()[0].name, "去掉旁白");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn memory_scopes_roundtrip_and_import_summary() {
    let root = std::env::temp_dir().join(format!("dimworld-memory-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();

    let member_scope = MemoryScope::GroupMember {
        group_id: "night".into(),
        character_id: "lyra".into(),
    };
    let record = MemoryRecord {
        scope: member_scope.clone(),
        subject: Some("character:rowan".into()),
        kind: MemoryKind::Relationship,
        text: "Rowan 在雪原救过 Lyra。".into(),
        importance: 90,
        confidence: 0.9,
        visibility: MemoryVisibility::Private,
        source: MemorySource {
            chat_kind: "group".into(),
            group_id: Some("night".into()),
            chat_id: "first".into(),
            speaker_id: Some("lyra".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let saved = store.save_memory_record(&record).unwrap();
    assert!(!saved.id.is_empty());
    assert!(store.memory_path(&member_scope).exists());
    let loaded = store.load_memory(&member_scope).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].subject.as_deref(), Some("character:rowan"));
    assert_eq!(loaded[0].owner_key(), "group_member:night/lyra");

    let updated = MemoryRecord {
        id: saved.id.clone(),
        text: "Rowan 救过 Lyra，Lyra 欠他一次。".into(),
        ..saved.clone()
    };
    store.save_memory_record(&updated).unwrap();
    assert_eq!(store.load_memory(&member_scope).unwrap().len(), 1);
    assert!(store.delete_memory(&member_scope, &saved.id).unwrap());
    assert!(store.load_memory(&member_scope).unwrap().is_empty());

    let chat_scope = MemoryScope::Chat {
        character_id: "lyra".into(),
        chat_id: "default".into(),
    };
    assert!(
        store
            .import_chat_summary("lyra", "default", "她们在旅店相遇。")
            .unwrap()
    );
    assert!(
        !store
            .import_chat_summary("lyra", "default", "重复摘要")
            .unwrap()
    );
    let chat_memory = store.load_memory(&chat_scope).unwrap();
    assert_eq!(chat_memory.len(), 1);
    assert_eq!(chat_memory[0].kind, MemoryKind::Summary);
    assert_eq!(chat_memory[0].text, "她们在旅店相遇。");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn actor_sidecar_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-actor-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let profile = ActorProfile {
        id: "lyra".into(),
        kind: dimworld_domain::ActorKind::Npc,
        display_name: "Lyra".into(),
        world_id: Some("frost".into()),
        faction: Some("rangers".into()),
        auto_speak: true,
        ..Default::default()
    };
    store.save_actor(&profile).unwrap();
    assert_eq!(store.load_actor("lyra").unwrap(), profile);
    assert_eq!(store.list_actors().unwrap()[0].display_name, "Lyra");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn actor_global_and_group_shared_memory_are_always_disabled() {
    let root = std::env::temp_dir().join(format!("dimworld-actor-memory-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let profile = ActorProfile {
        id: "lyra".into(),
        display_name: "Lyra".into(),
        memory_policy: dimworld_domain::ActorMemoryPolicy {
            allow_global: true,
            allow_character: true,
            allow_group_shared: true,
            allow_group_private: true,
            auto_extract: false,
            auto_scene: false,
        },
        ..Default::default()
    };
    let saved = store.save_actor(&profile).unwrap();
    assert!(!saved.memory_policy.allow_global);
    assert!(!saved.memory_policy.allow_group_shared);
    assert!(saved.memory_policy.allow_character);
    assert!(saved.memory_policy.allow_group_private);
    let on_disk: Value =
        serde_json::from_str(&fs::read_to_string(store.actor_path("lyra")).unwrap()).unwrap();
    assert_eq!(on_disk["memory_policy"]["allow_global"], false);
    assert_eq!(on_disk["memory_policy"]["allow_group_shared"], false);
    let loaded = store.load_actor("lyra").unwrap();
    assert!(!loaded.memory_policy.allow_global);
    assert!(!loaded.memory_policy.allow_group_shared);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn personas_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-personas-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let items = vec![Persona {
        id: "traveler".into(),
        name: "旅人".into(),
        description: "A quiet traveler.".into(),
    }];
    store.save_personas(&items).unwrap();
    assert_eq!(store.load_personas().unwrap(), items);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn search_and_recent_skip_hidden_chats() {
    let root = std::env::temp_dir().join(format!("dimworld-search-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        ..Default::default()
    };
    store.save_character_json(&card).unwrap();

    let mut visible = ChatFile::default();
    visible.header["chat_metadata"]["title"] = serde_json::json!("月下旅店");
    visible
        .messages
        .push(ChatMessage::user("Traveler", "北境的月光落在雪上。"));
    store.save_chat("lyra", "moon", &visible).unwrap();

    let mut hidden = ChatFile::default();
    hidden.header["chat_metadata"]["title"] = serde_json::json!("隐藏会话");
    hidden
        .messages
        .push(ChatMessage::user("Traveler", "这段月光不该出现在搜索里。"));
    hidden.set_settings(&ChatSettings {
        hidden: true,
        ..Default::default()
    });
    store.save_chat("lyra", "secret", &hidden).unwrap();

    let hits = store.search_chats("月光", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].chat_id, "moon");
    assert_eq!(hits[0].title, "月下旅店");
    assert_eq!(hits[0].message_index, 0);
    assert!(hits[0].snippet.contains("月光"));

    let recent = store.recent_chats(10).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].chat_id, "moon");

    // 隐藏只影响列表，按 id 仍可正常读取。
    assert_eq!(store.load_chat("lyra", "secret").unwrap().messages.len(), 1);
    let _ = fs::remove_dir_all(&root);
}
