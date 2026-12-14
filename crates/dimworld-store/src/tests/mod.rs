use super::*;
use dimworld_domain::ChatSettings;
use serde_json::json;

#[test]
fn append_chat_line_keeps_header_and_round_trips() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    // 空会话直接追加：先补 header，再落第一条消息。
    let mut chat = ChatFile::default();
    chat.set_variables(&BTreeMap::from([("mood".to_string(), json!("cozy"))]));
    store.save_chat("hero", "append", &chat).unwrap();
    store
        .append_chat_line("hero", "append", &ChatMessage::user("Traveler", "Hello"))
        .unwrap();
    store
        .append_chat_line(
            "hero",
            "append",
            &ChatMessage::assistant("Seraphina", "Well met."),
        )
        .unwrap();
    let loaded = store.load_chat("hero", "append").unwrap();
    assert_eq!(loaded.messages.len(), 2);
    assert_eq!(loaded.messages[0].mes, "Hello");
    assert_eq!(loaded.messages[1].name, "Seraphina");
    // header 必须原样保留，追加不能把变量写丢。
    assert_eq!(loaded.variables().get("mood"), Some(&json!("cozy")));

    // 会话不存在时直接追加也要能落出合法文件。
    store
        .append_chat_line("hero", "fresh", &ChatMessage::user("Traveler", "Hi"))
        .unwrap();
    let fresh = store.load_chat("hero", "fresh").unwrap();
    assert_eq!(fresh.messages.len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn expression_files_do_not_show_up_as_characters() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "白石凛".into(),
            name: "白石凛".into(),
            ..Default::default()
        })
        .unwrap();
    let set = CharacterExpressions::empty("白石凛");
    store.save_expressions(&set).unwrap();
    let cards = store.list_characters().unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].name, "白石凛");
    let loaded = store.load_expressions("白石凛").unwrap();
    assert_eq!(loaded.items.len(), 10);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn character_and_chat_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();

    let card_json = serde_json::json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": "Seraphina",
            "description": "A knight.",
            "first_mes": "Well met."
        }
    });
    let png = write_card_png(&card_json.to_string(), 1).unwrap();
    let imported = store.import_png(&png, Some("seraphina")).unwrap();
    assert_eq!(imported.name, "Seraphina");

    let loaded = store.load_character("seraphina").unwrap();
    assert_eq!(loaded.description, "A knight.");

    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("Traveler", "Hello"));
    chat.messages
        .push(ChatMessage::assistant("Seraphina", "Well met."));
    store.save_chat("seraphina", "default", &chat).unwrap();

    let back = store.load_chat("seraphina", "default").unwrap();
    assert_eq!(back.messages.len(), 2);
    assert_eq!(back.messages[1].active_text(), "Well met.");
    assert_eq!(store.list_chats("seraphina").unwrap(), vec!["default"]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn backup_list_uses_meta_and_falls_back() {
    let root = std::env::temp_dir().join(format!("dimworld-backup-meta-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let backup = store.create_backup("meta").unwrap();
    let meta = store.backup_meta_path(&backup.id);
    assert!(meta.exists(), "新备份应写旁车摘要");

    let listed = store
        .list_backups()
        .unwrap()
        .into_iter()
        .find(|item| item.id == backup.id)
        .unwrap();
    assert_eq!(listed.files, backup.files);
    assert_eq!(listed.bytes, backup.bytes);

    // 摘要损坏时必须回退到真实目录统计，而不是让整个列表失败。
    fs::write(&meta, b"not-json").unwrap();
    let listed = store
        .list_backups()
        .unwrap()
        .into_iter()
        .find(|item| item.id == backup.id)
        .unwrap();
    assert_eq!(listed.files, backup.files);
    assert_eq!(listed.bytes, backup.bytes);

    // 删除备份时要同时清掉旁车文件，避免留下幽灵摘要。
    let second = store.create_backup("meta2").unwrap();
    let second_meta = store.backup_meta_path(&second.id);
    store.delete_backup(&second.id).unwrap();
    assert!(!second_meta.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn safe_id_keeps_chinese() {
    assert_eq!(safe_id("白露"), "白露");
    assert_eq!(safe_id("../etc/passwd"), "etcpasswd");
    assert_eq!(safe_id("%E5%8C%97%E5%A2%83%E6%97%85%E5%BA%97"), "北境旅店");
}

#[test]
fn safe_id_truncates_on_char_boundary() {
    let long = "汉".repeat(30);
    let cleaned = safe_id(&long);
    assert_eq!(cleaned, "汉".repeat(21));
    assert!(cleaned.len() <= 64);
}

#[test]
fn empty_or_symbol_only_ids_never_target_backup_root() {
    let root = std::env::temp_dir().join(format!("dimworld-backup-id-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let backup = store.create_backup("probe").unwrap();

    // safe_id("...") 是空串；过去 join("") 会指到 backups/ 根目录，
    // delete_backup 因而把整库备份删光。
    assert!(matches!(
        store.delete_backup("..."),
        Err(StoreError::NotFound(_))
    ));
    assert!(store.backup_path(&backup.id).exists());
    assert!(matches!(
        store.restore_backup("..."),
        Err(StoreError::NotFound(_))
    ));
    assert!(store.backup_path(&backup.id).exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn delete_group_rejects_symbol_only_id() {
    let root = std::env::temp_dir().join(format!("dimworld-group-id-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    assert!(matches!(
        store.delete_group("..."),
        Err(StoreError::NotFound(_))
    ));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn creating_a_character_whose_name_cleans_to_an_existing_id_is_rejected() {
    let root = std::env::temp_dir().join(format!("dimworld-id-clash-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let first = CharacterCard {
        name: "阿澈❤".into(),
        ..Default::default()
    };
    let saved = store.save_character_json(&first).unwrap();
    assert_eq!(saved.id, "阿澈");

    // 「阿澈!」清洗后同样是「阿澈」，必须报冲突而不是覆盖上一个角色。
    let second = CharacterCard {
        name: "阿澈!".into(),
        ..Default::default()
    };
    let err = store.save_character_json(&second).unwrap_err();
    assert!(matches!(err, StoreError::Conflict(_)), "实际: {err:?}");
    assert_eq!(store.load_character("阿澈").unwrap().name, "阿澈❤");

    // 显式给 id 的保存（改名/编辑）不受影响。
    let third = CharacterCard {
        id: "阿澈".into(),
        name: "阿澈!".into(),
        ..Default::default()
    };
    assert_eq!(store.save_character_json(&third).unwrap().name, "阿澈!");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn character_avatar_sidecar_rejects_non_png_and_tracks_custom() {
    let root = std::env::temp_dir().join(format!("dimworld-avatar-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = CharacterCard {
        name: "头像测试".into(),
        ..Default::default()
    };
    let saved = store.save_character_json(&card).unwrap();
    assert!(!store.has_custom_character_avatar(&saved.id));

    let err = store
        .save_character_avatar(&saved.id, b"not a png")
        .unwrap_err();
    assert!(matches!(err, StoreError::Card(_)), "实际: {err:?}");

    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];
    store.save_character_avatar(&saved.id, &png).unwrap();
    assert!(store.has_custom_character_avatar(&saved.id));
    assert!(store.has_character_avatar(&saved.id));
    assert_eq!(
        fs::read(store.character_avatar_path(&saved.id)).unwrap(),
        png
    );

    store.delete_character_avatar(&saved.id).unwrap();
    assert!(!store.has_custom_character_avatar(&saved.id));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn branch_copies_prefix_and_marks_source() {
    let root = std::env::temp_dir().join(format!("dimworld-branch-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("U", text));
    }
    store.save_chat("c", "default", &chat).unwrap();

    let branch = store.create_branch("c", "default", 2, Some("alt")).unwrap();
    assert_eq!(branch, "alt");
    let copy = store.load_chat("c", "alt").unwrap();
    assert_eq!(copy.messages.len(), 3);
    assert_eq!(copy.messages[2].mes, "three");
    assert_eq!(copy.header["chat_metadata"]["main_chat"], "default");
    assert_eq!(copy.header["chat_metadata"]["branch_name"], "alt");

    let source = store.load_chat("c", "default").unwrap();
    assert_eq!(source.messages.len(), 4);
    assert_eq!(source.messages[2].extra["branches"][0], "alt");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn memory_lifecycle_moves_branches_and_cleans() {
    let root = std::env::temp_dir().join(format!("dimworld-memory-life-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("U", text));
    }
    store.save_chat("c", "default", &chat).unwrap();

    let scope = MemoryScope::Chat {
        character_id: "c".into(),
        chat_id: "default".into(),
    };
    let early = MemoryRecord {
        id: "early".into(),
        scope: scope.clone(),
        kind: MemoryKind::Fact,
        text: "第一二条里发生的事".into(),
        source: MemorySource {
            chat_kind: "chat".into(),
            character_id: Some("c".into()),
            chat_id: "default".into(),
            message_from: Some(0),
            message_to: Some(1),
            ..Default::default()
        },
        ..Default::default()
    };
    let late = MemoryRecord {
        id: "late".into(),
        scope: scope.clone(),
        kind: MemoryKind::Event,
        text: "第四条里发生的事".into(),
        source: MemorySource {
            chat_kind: "chat".into(),
            character_id: Some("c".into()),
            chat_id: "default".into(),
            message_from: Some(3),
            message_to: Some(3),
            ..Default::default()
        },
        ..Default::default()
    };
    store
        .save_memory_records(&scope, &[early.clone(), late.clone()])
        .unwrap();

    let branch = store
        .create_branch("c", "default", 2, Some("early-alt"))
        .unwrap();
    let branch_scope = MemoryScope::Chat {
        character_id: "c".into(),
        chat_id: branch.clone(),
    };
    let branch_records = store.load_memory(&branch_scope).unwrap();
    assert_eq!(branch_records.len(), 1);
    assert_eq!(branch_records[0].text, early.text);
    assert_ne!(branch_records[0].id, early.id);
    assert_eq!(branch_records[0].source.chat_id, branch);

    let tail = store
        .create_branch("c", "default", 3, Some("tail-alt"))
        .unwrap();
    let tail_scope = MemoryScope::Chat {
        character_id: "c".into(),
        chat_id: tail.clone(),
    };
    assert_eq!(store.load_memory(&tail_scope).unwrap().len(), 2);

    let renamed = store.rename_chat("c", "default", "雪路").unwrap();
    let new_scope = MemoryScope::Chat {
        character_id: "c".into(),
        chat_id: renamed.clone(),
    };
    let moved = store.load_memory(&new_scope).unwrap();
    assert_eq!(moved.len(), 2);
    assert!(
        moved
            .iter()
            .all(|record| { record.scope == new_scope && record.source.chat_id == renamed })
    );
    assert!(store.load_memory(&scope).unwrap().is_empty());

    store.delete_chat("c", &renamed).unwrap();
    assert!(!store.memory_path(&new_scope).exists());

    let group_scope = MemoryScope::Group {
        group_id: "night".into(),
    };
    store
        .save_memory_record(&MemoryRecord {
            scope: group_scope.clone(),
            text: "群共享事实".into(),
            ..Default::default()
        })
        .unwrap();
    assert!(store.memory_path(&group_scope).exists());
    store.delete_group_memory("night").unwrap();
    assert!(!store.memory_path(&group_scope).exists());

    let world_scope = MemoryScope::World {
        world_id: "frost".into(),
    };
    store
        .save_memory_record(&MemoryRecord {
            scope: world_scope.clone(),
            text: "世界事实".into(),
            ..Default::default()
        })
        .unwrap();
    store.delete_world_memory("frost").unwrap();
    assert!(!store.memory_path(&world_scope).exists());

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
    assert_eq!(snapshot_count, 2, "单条消息改写和删除都应各留一份会话快照");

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

#[test]
fn chat_search_index_reuses_text_and_sees_file_updates() {
    let root = std::env::temp_dir().join(format!("dimworld-search-index-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let card = CharacterCard {
        id: "lyra".into(),
        name: "Lyra".into(),
        ..Default::default()
    };
    store.save_character_json(&card).unwrap();

    let mut chat = ChatFile::default();
    chat.header["chat_metadata"]["title"] = serde_json::json!("北境夜谈");
    chat.messages
        .push(ChatMessage::user("Traveler", "北境的灵根在夜里发亮。"));
    store.save_chat("lyra", "night", &chat).unwrap();

    let hits = store.search_chats("灵根", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].matched_messages, 1);
    assert_eq!(hits[0].message_index, 0);
    assert_eq!(hits[0].title, "北境夜谈");
    assert!(hits[0].snippet.contains("灵根"));

    // 第二次命中同一个会话时必须复用缓存，而不是重建。
    let cached = store.search_chats("灵根", 10).unwrap();
    assert_eq!(cached.len(), 1);
    let (entries, chars) = store.chat_index_stats();
    assert_eq!(entries, 1, "同一个会话只应缓存一份正文");
    assert!(chars > 0);

    // 追加消息会改变长度和 mtime，索引必须重新解析，命中数跟着涨。
    store
        .append_chat_line(
            "lyra",
            "night",
            &ChatMessage::assistant("Lyra", "灵根被带走了，只剩空匣。"),
        )
        .unwrap();
    let updated = store.search_chats("灵根", 10).unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].matched_messages, 2);
    assert_eq!(updated[0].message_index, 1);

    // 大小写不敏感保持原语义。
    store
        .append_chat_line(
            "lyra",
            "night",
            &ChatMessage::user("Traveler", "Moonlight again"),
        )
        .unwrap();
    assert_eq!(store.search_chats("moonlight", 10).unwrap().len(), 1);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn generation_lease_is_exclusive_across_store_handles() {
    let root = std::env::temp_dir().join(format!("dimworld-lease-{}", Uuid::new_v4()));
    let first = Store::new(&root).unwrap();
    let second = Store::new(&root).unwrap();

    let lease = first
        .try_lock_generation("chat", "owner", "same-chat")
        .unwrap()
        .expect("first lease");
    assert!(
        second
            .try_lock_generation("chat", "owner", "same-chat")
            .unwrap()
            .is_none(),
        "第二个 Store 句柄必须被文件锁挡住"
    );
    drop(lease);
    let lease = second
        .try_lock_generation("chat", "owner", "same-chat")
        .unwrap()
        .expect("lease after release");
    drop(lease);

    // 不同会话互不影响。
    let a = first
        .try_lock_generation("chat", "owner", "chat-a")
        .unwrap()
        .expect("chat-a");
    let b = second
        .try_lock_generation("chat", "owner", "chat-b")
        .unwrap()
        .expect("chat-b");
    drop(a);
    drop(b);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lease_file_name_is_bounded_and_stable() {
    let long = "x".repeat(4096);
    let name = lease_file_name(&long);
    assert_eq!(name.len(), "lease-".len() + 16 + ".lock".len());
    assert_eq!(name, lease_file_name(&long));
    assert_ne!(name, lease_file_name(&format!("{long}y")));
}

#[test]
fn repeated_lease_cycles_reuse_one_lock_file() {
    let root = std::env::temp_dir().join(format!("dimworld-lease-reuse-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    for _ in 0..50 {
        let lease = store
            .try_lock_generation("chat", "owner", "same-chat")
            .unwrap()
            .expect("lease");
        drop(lease);
    }
    let locks: Vec<_> = fs::read_dir(store.locks_dir())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("lease-"))
        .collect();
    // 锁文件按 key 固定复用，不随请求次数增长；目录规模由会话/群数量决定。
    assert_eq!(locks.len(), 1, "同一会话重复加锁不应产生新锁文件");
    assert_eq!(locks[0].metadata().unwrap().len(), 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn preset_and_variable_files_are_loadable() {
    let root = std::env::temp_dir().join(format!("dimworld-vars-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    fs::write(
        store.presets_dir().join("portable.json"),
        serde_json::to_vec(&serde_json::json!({
            "name": "portable",
            "story_string": "{{description}}",
            "chat_start": "***",
            "system_prompt": "MAIN",
            "post_history_instructions": "JAIL",
            "prompt_order_groups": [
                { "character_id": 100001, "order": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "jailbreak", "enabled": true }
                ] }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let preset = store.load_preset("portable").unwrap();
    assert_eq!(preset.story_string, "{{description}}");
    assert_eq!(preset.chat_start, "***");
    assert_eq!(preset.system_prompt, "MAIN");
    assert_eq!(preset.post_history_instructions, "JAIL");

    let global = BTreeMap::from([
        ("weather".to_string(), serde_json::json!("snow")),
        ("trust".to_string(), serde_json::json!(3)),
    ]);
    store.save_global_variables(&global).unwrap();
    let mut chat = ChatFile::default();
    chat.set_variables(&BTreeMap::from([(
        "scene".to_string(),
        serde_json::json!("inn"),
    )]));
    let vars = store.load_variable_store(&chat).unwrap();
    assert_eq!(vars.local("scene"), Some(&serde_json::json!("inn")));
    assert_eq!(vars.global("weather"), Some(&serde_json::json!("snow")));
    assert_eq!(store.load_global_variables().unwrap(), global);
    let _ = fs::remove_dir_all(&root);
}

// ---------- 并发与故障注入 ----------

#[test]
fn concurrent_usage_appends_keep_every_record() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let day = crate::current_day_index();
    // 8 路 × 25 条：usage_lock 少一次互斥就会丢行或写出交错半行。
    let mut handles = Vec::new();
    for thread in 0..8u64 {
        let store = store.clone();
        handles.push(std::thread::spawn(move || {
            for index in 0..25u64 {
                store
                    .append_usage(&UsageRecord {
                        day_index: day,
                        timestamp_ms: 0,
                        kind: "chat".into(),
                        model: "mock".into(),
                        character: "hero".into(),
                        chat: format!("t{thread}-{index}"),
                        prompt_tokens: 10,
                        completion_tokens: 1,
                    })
                    .unwrap();
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let summary = store.usage_summary(day).unwrap();
    assert_eq!(summary.total_tokens, 8 * 25 * 11, "并发生成必须逐条记账");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn concurrent_chat_saves_never_leave_a_torn_file() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut handles = Vec::new();
    for thread in 0..6usize {
        let store = store.clone();
        handles.push(std::thread::spawn(move || {
            for round in 0..10usize {
                let mut chat = ChatFile::default();
                for index in 0..(thread + 1) {
                    chat.messages.push(ChatMessage::user(
                        "Traveler",
                        &format!("t{thread}-r{round}-{index}"),
                    ));
                }
                store.save_chat("hero", "race", &chat).unwrap();
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    // 落盘走临时文件 + rename，最后一份必须能完整解析，不能读到半截 JSON。
    let loaded = store.load_chat("hero", "race").unwrap();
    assert!(
        (1..=6).contains(&loaded.messages.len()),
        "文件被写坏：读到 {} 条",
        loaded.messages.len()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn corrupt_chat_line_surfaces_error_instead_of_panicking() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("Traveler", "ok"));
    store.save_chat("hero", "broken", &chat).unwrap();
    // 故障注入：在合法行后面塞一条残缺记录，模拟掉电写了一半。
    let path = store.chat_path("hero", "broken");
    let mut body = std::fs::read_to_string(&path).unwrap();
    body.push_str("{\"mes\":\"truncated");
    std::fs::write(&path, body).unwrap();
    let result = store.load_chat("hero", "broken");
    assert!(result.is_err(), "残缺行必须报错，而不是静默返回半条历史");
    let _ = std::fs::remove_dir_all(&root);
}
