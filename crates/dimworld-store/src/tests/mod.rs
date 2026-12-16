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
fn legacy_expression_files_do_not_show_up_as_characters() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    store
        .save_character_json(&CharacterCard {
            id: "白石凛".into(),
            name: "白石凛".into(),
            ..Default::default()
        })
        .unwrap();
    std::fs::write(
        store.characters_dir().join("白石凛.expressions.json"),
        b"{}",
    )
    .unwrap();
    let cards = store.list_characters().unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].name, "白石凛");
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
fn rollback_truncates_in_place_and_keeps_a_snapshot() {
    let root = std::env::temp_dir().join(format!("dimworld-rollback-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("U", text));
    }
    store.save_chat("c", "default", &chat).unwrap();

    let cut = store.rollback_chat("c", "default", 1).unwrap();
    assert_eq!(cut.messages.len(), 2);
    assert_eq!(cut.messages[1].mes, "two");
    assert_eq!(store.load_chat("c", "default").unwrap().messages.len(), 2);

    // 截断前必须留一份快照：原始 4 条还能从快照里捞回来。
    let snapshot_dir = root.join("chat-snapshots").join("characters").join("c");
    let snapshots: Vec<_> = fs::read_dir(&snapshot_dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .collect();
    assert_eq!(snapshots.len(), 1);
    let raw = fs::read_to_string(snapshots[0].path()).unwrap();
    assert_eq!(
        raw.lines().filter(|line| !line.trim().is_empty()).count(),
        5
    );

    // 已经在末尾：原样返回，且不再产生快照。
    let same = store.rollback_chat("c", "default", 1).unwrap();
    assert_eq!(same.messages.len(), 2);
    assert_eq!(fs::read_dir(&snapshot_dir).unwrap().count(), 1);

    // 越界要报错，不能悄悄把会话清空。
    let err = store.rollback_chat("c", "default", 9).unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)), "实际: {err:?}");
    assert_eq!(store.load_chat("c", "default").unwrap().messages.len(), 2);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn chat_snapshots_can_be_listed_and_restored() {
    let root = std::env::temp_dir().join(format!("dimworld-snap-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("U", text));
    }
    store.save_chat("c", "default", &chat).unwrap();
    assert!(
        store
            .list_chat_snapshots("c", "default")
            .unwrap()
            .is_empty()
    );

    // 回滚会先留一份快照，这份快照就是"反悔"的入口。
    store.rollback_chat("c", "default", 1).unwrap();
    let snapshots = store.list_chat_snapshots("c", "default").unwrap();
    assert_eq!(snapshots.len(), 1);
    assert!(snapshots[0].id.starts_with("default-"));
    assert!(snapshots[0].bytes > 0);

    let restored = store
        .restore_chat_snapshot("c", "default", &snapshots[0].id)
        .unwrap();
    assert_eq!(restored.messages.len(), 4);
    assert_eq!(restored.messages[3].mes, "four");
    // 恢复本身也留了一份快照（内容是回滚后的两条），不会把可反悔的路径焊死。
    assert_eq!(store.list_chat_snapshots("c", "default").unwrap().len(), 2);

    // 不属于这条会话的快照、带路径分隔符的 id 都要拒绝。
    let err = store
        .restore_chat_snapshot("c", "default", "../evil")
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)), "实际: {err:?}");
    let err = store
        .restore_chat_snapshot("c", "default", "other-123-1-abc")
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)), "实际: {err:?}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn chat_lineage_links_branches_to_their_fork_point() {
    let root = std::env::temp_dir().join(format!("dimworld-lineage-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("U", text));
    }
    store.save_chat("c", "default", &chat).unwrap();
    store.create_branch("c", "default", 1, Some("alt")).unwrap();
    // 分支之后再长出两条消息，分叉点仍应停在 1，而不是跟着当前长度走。
    let mut alt = store.load_chat("c", "alt").unwrap();
    alt.messages.push(ChatMessage::user("U", "five"));
    alt.messages.push(ChatMessage::user("U", "six"));
    store.save_chat("c", "alt", &alt).unwrap();
    store
        .create_branch("c", "alt", 3, Some("alt_deep"))
        .unwrap();

    let nodes = store.chat_lineage("c").unwrap();
    let main = nodes.iter().find(|node| node.chat_id == "default").unwrap();
    assert_eq!(main.parent, None);
    assert_eq!(main.branch_at, None);
    assert_eq!(main.children, 1);
    assert_eq!(main.messages, 4);

    let branch = nodes.iter().find(|node| node.chat_id == "alt").unwrap();
    assert_eq!(branch.parent.as_deref(), Some("default"));
    assert_eq!(branch.branch_at, Some(1));
    assert_eq!(branch.branch_name, "alt");
    assert_eq!(branch.children, 1);
    assert_eq!(branch.messages, 4);

    let deep = nodes
        .iter()
        .find(|node| node.chat_id == "alt_deep")
        .unwrap();
    assert_eq!(deep.parent.as_deref(), Some("alt"));
    assert_eq!(deep.branch_at, Some(3));
    assert_eq!(deep.children, 0);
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
                        format!("t{thread}-r{round}-{index}"),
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

#[test]
fn legacy_chat_gets_message_ids_on_read_and_keeps_them_on_write() {
    let root = std::env::temp_dir().join(format!("dimworld-store-{}", Uuid::new_v4()));
    let store = Store::new(&root).unwrap();
    let path = store.chat_path("hero", "legacy");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    // 老文件：header + 两条没有 id 的消息。
    let raw = concat!(
        "{\"user_name\":\"User\",\"character_name\":\"Hero\"}\n",
        "{\"name\":\"User\",\"is_user\":true,\"mes\":\"第一条\"}\n",
        "{\"name\":\"Hero\",\"is_user\":false,\"mes\":\"第二条\"}\n"
    );
    std::fs::write(&path, raw).unwrap();

    let chat = store.load_chat("hero", "legacy").unwrap();
    assert_eq!(chat.messages.len(), 2);
    assert!(
        chat.messages.iter().all(|m| !m.id.is_empty()),
        "读出来必须带 id"
    );
    let ids: Vec<String> = chat.messages.iter().map(|m| m.id.clone()).collect();
    assert_ne!(ids[0], ids[1]);

    // 按下标找：旧数据也能用 idx-N 兜底写法定位。
    assert_eq!(
        store
            .message_index_by_id("hero", "legacy", &ids[1])
            .unwrap(),
        Some(1)
    );
    assert_eq!(
        store
            .message_index_by_id("hero", "legacy", &ids[0])
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        store
            .message_index_by_id("hero", "legacy", "ghost-id")
            .unwrap(),
        None
    );
    assert_eq!(
        store
            .message_index_by_id("hero", "legacy", "idx-1")
            .unwrap(),
        None,
        "有真 id 后不再认 idx-N"
    );

    // 任何一次落盘都会把 id 写回文件，之后 id 不再变化。
    store
        .update_message("hero", "legacy", 0, |message| {
            message.mes = "第一条（改过）".into();
        })
        .unwrap();
    let body = std::fs::read_to_string(&path).unwrap();
    assert!(body.contains(&ids[0]), "落盘后文件里要有 id");
    assert!(body.contains(&ids[1]));
    let reloaded = store.load_chat("hero", "legacy").unwrap();
    assert_eq!(reloaded.messages[0].id, ids[0]);
    assert_eq!(reloaded.messages[0].mes, "第一条（改过）");

    // 群聊会话走的是另一条读路径，老文件同样要补 id 并落盘。
    let group_path = store.group_chat_path("party", "legacy");
    std::fs::create_dir_all(group_path.parent().unwrap()).unwrap();
    std::fs::write(&group_path, raw).unwrap();
    let group = store.load_group_chat("party", "legacy").unwrap();
    assert!(group.messages.iter().all(|m| !m.id.is_empty()));
    let group_body = std::fs::read_to_string(&group_path).unwrap();
    assert!(
        group_body.contains(&group.messages[0].id),
        "群聊文件也要写回 id"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn message_db_keeps_order_and_ids_across_delete() {
    let db = MessageDb::in_memory().unwrap();
    let mut chat = ChatFile::default();
    for text in ["one", "two", "three", "four"] {
        chat.messages.push(ChatMessage::user("Traveler", text));
    }
    // 老式消息没有 id，进库时要补上，并且 id 不随下标变化。
    db.replace_chat(ChatKind::Character, "hero", "main", &chat)
        .unwrap();

    let loaded = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .expect("会话存在");
    assert_eq!(loaded.messages.len(), 4);
    assert!(loaded.messages.iter().all(|m| !m.id.is_empty()));
    let ids: Vec<String> = loaded.messages.iter().map(|m| m.id.clone()).collect();
    assert_eq!(loaded.messages[2].mes, "three");

    // 按 id 找下标走唯一索引，不用整份读。
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", &ids[2])
            .unwrap(),
        Some(2)
    );
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", "ghost")
            .unwrap(),
        None
    );

    // 改一条：内容变、下标和 id 都不动。
    let mut edited = loaded.messages[1].clone();
    edited.mes = "two（改）".into();
    db.put_at(ChatKind::Character, "hero", "main", 1, &edited)
        .unwrap();
    let after = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap();
    assert_eq!(after.messages[1].mes, "two（改）");
    assert_eq!(after.messages[1].id, ids[1]);

    // 删中间一条：后面的下标整体前移，id 还是各自原来那个。
    assert!(
        db.delete_at(ChatKind::Character, "hero", "main", 1)
            .unwrap()
    );
    let trimmed = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap();
    assert_eq!(trimmed.messages.len(), 3);
    assert_eq!(trimmed.messages[0].id, ids[0]);
    assert_eq!(trimmed.messages[1].id, ids[2]);
    assert_eq!(trimmed.messages[1].mes, "three");
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", &ids[2])
            .unwrap(),
        Some(1)
    );

    // 越界删除返回 false，不报错、不乱删。
    assert!(
        !db.delete_at(ChatKind::Character, "hero", "main", 99)
            .unwrap()
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 3);
}

#[test]
fn message_db_appends_pages_truncates_and_branches() {
    let db = MessageDb::in_memory().unwrap();
    let mut chat = ChatFile::default();
    chat.set_variables(&BTreeMap::from([("mood".to_string(), json!("cozy"))]));
    db.replace_chat(ChatKind::Character, "hero", "main", &chat)
        .unwrap();

    for index in 0..10 {
        let written = db
            .append(
                ChatKind::Character,
                "hero",
                "main",
                &ChatMessage::user("Traveler", format!("第 {index} 条")),
            )
            .unwrap();
        assert_eq!(written, index);
    }
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 10);

    // 分页：从 3 起取 2 条，带真实下标。
    let page = db.page(ChatKind::Character, "hero", "main", 3, 2).unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].0, 3);
    assert_eq!(page[0].1.mes, "第 3 条");
    assert_eq!(page[1].0, 4);

    // 单条读取：越界是 None 而不是错。
    assert_eq!(
        db.message_at(ChatKind::Character, "hero", "main", 9)
            .unwrap()
            .map(|m| m.mes),
        Some("第 9 条".into())
    );
    assert!(
        db.message_at(ChatKind::Character, "hero", "main", 10)
            .unwrap()
            .is_none()
    );

    // 分叉到第 4 条：新会话 5 条，源会话不动，header 一起搬过去。
    let branch = db
        .clone_prefix(ChatKind::Character, "hero", "main", "main_alt", Some(4))
        .unwrap();
    assert_eq!(branch.messages.len(), 5);
    assert_eq!(branch.messages[4].mes, "第 4 条");
    assert_eq!(
        branch
            .header
            .get("chat_metadata")
            .and_then(|m| m.get("variables")),
        Some(&json!({"mood": "cozy"}))
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 10);
    assert_eq!(
        db.list_chats(ChatKind::Character, "hero").unwrap(),
        vec!["main".to_string(), "main_alt".to_string()]
    );
    assert_eq!(db.chat_count().unwrap(), 2);

    // 回滚：留 0..=3，后面全删。
    assert_eq!(
        db.truncate_after(ChatKind::Character, "hero", "main", 3)
            .unwrap(),
        6
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 4);

    // 群聊和角色单聊是两个命名空间，同名的 chat_id 不会互相污染。
    db.append(
        ChatKind::Group,
        "hero",
        "main",
        &ChatMessage::user("Traveler", "群里的一句"),
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Group, "hero", "main").unwrap(), 1);
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 4);
}

/// 缓存的条数必须跟着每一条写路径走。写漏一处，翻页和「还有 N 条」就会
/// 整体偏移，所以这里把增、删、截断、分叉、整份覆盖、改 header、删会话全走一遍。
#[test]
fn message_count_cache_tracks_every_write_path() {
    let db = MessageDb::in_memory().unwrap();
    let mut chat = ChatFile::default();
    for index in 0..10 {
        chat.messages
            .push(ChatMessage::user("Traveler", format!("第 {index} 条")));
    }
    db.replace_chat(ChatKind::Character, "hero", "main", &chat)
        .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 10);

    // 单条追加：+1
    db.append(
        ChatKind::Character,
        "hero",
        "main",
        &ChatMessage::user("Traveler", "第十条"),
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 11);

    // 批量追加：+n
    db.append_batch(
        ChatKind::Character,
        "hero",
        "main",
        &[
            ChatMessage::assistant("Lyra", "a"),
            ChatMessage::assistant("Lyra", "b"),
            ChatMessage::assistant("Lyra", "c"),
        ],
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 14);

    // 删中间一条（打墓碑）：−1
    assert!(
        db.delete_at(ChatKind::Character, "hero", "main", 2)
            .unwrap()
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 13);
    // 删尾巴（物理删行）：−1
    assert!(
        db.delete_at(ChatKind::Character, "hero", "main", 12)
            .unwrap()
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 12);
    // 越界删除不动计数
    assert!(
        !db.delete_at(ChatKind::Character, "hero", "main", 99)
            .unwrap()
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 12);

    // 新会话只写 header：0 条
    db.put_header(
        ChatKind::Character,
        "hero",
        "fresh",
        &json!({"chat_metadata": {}}),
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "fresh").unwrap(), 0);
    // 老会话改 header：计数不能被清掉
    db.put_header(
        ChatKind::Character,
        "hero",
        "main",
        &json!({"chat_metadata": {"variables": {"mood": "cozy"}}}),
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 12);

    // 分叉 0..=4：新会话 5 条，源会话不变
    let branch = db
        .clone_prefix(ChatKind::Character, "hero", "main", "alt", Some(4))
        .unwrap();
    assert_eq!(branch.messages.len(), 5);
    assert_eq!(db.count(ChatKind::Character, "hero", "alt").unwrap(), 5);
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 12);

    // 回滚到第 2 条：剩 3 条
    assert_eq!(
        db.truncate_after(ChatKind::Character, "hero", "main", 2)
            .unwrap(),
        9
    );
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 3);

    // 整份覆盖成空会话
    db.replace_chat(ChatKind::Character, "hero", "main", &ChatFile::default())
        .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 0);

    // 删整个会话后不再有这个会话的条目
    db.delete_chat(ChatKind::Character, "hero", "alt").unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "alt").unwrap(), 0);
}

/// 升级路径：老库没有 `message_count` 列，打开时要自动补列并回填，
/// 否则第一次 `count()` 全是 0，翻页会直接错位。
#[test]
fn old_message_db_without_message_count_is_backfilled_on_open() {
    let dir = std::env::temp_dir().join(format!(
        "dimworld-mdb-backfill-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("messages.db");
    {
        // 老版本 schema：没有 revision，也没有 message_count。
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE chat_meta (
                 kind TEXT NOT NULL, owner_id TEXT NOT NULL, chat_id TEXT NOT NULL,
                 header TEXT NOT NULL, updated_at_ms INTEGER NOT NULL,
                 tombstones INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (kind, owner_id, chat_id));
             CREATE TABLE messages (
                 kind TEXT NOT NULL, owner_id TEXT NOT NULL, chat_id TEXT NOT NULL,
                 seq INTEGER NOT NULL, id TEXT NOT NULL, message TEXT NOT NULL,
                 deleted INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (kind, owner_id, chat_id, seq));",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chat_meta (kind, owner_id, chat_id, header, updated_at_ms, tombstones)
             VALUES ('character', 'hero', 'main', '{\"chat_metadata\":{}}', 0, 0)",
            [],
        )
        .unwrap();
        for seq in 0..7i64 {
            conn.execute(
                "INSERT INTO messages (kind, owner_id, chat_id, seq, id, message, deleted)
                 VALUES ('character', 'hero', 'main', ?1, ?2, ?3, ?4)",
                rusqlite::params![
                    seq,
                    format!("m{seq}"),
                    format!(
                        "{{\"name\":\"Lyra\",\"is_user\":false,\"is_system\":false,\"mes\":\"第 {seq} 条\"}}"
                    ),
                    if seq == 5 { 1 } else { 0 }
                ],
            )
            .unwrap();
        }
    }

    let db = MessageDb::open(&path).unwrap();
    // 7 行里有一条是墓碑，可用的是 6 条。
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 6);
    let loaded = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap();
    assert_eq!(loaded.messages.len(), 6);

    // 回填后继续写，缓存接着涨。
    db.append(
        ChatKind::Character,
        "hero",
        "main",
        &ChatMessage::user("Traveler", "新的一条"),
    )
    .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 7);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn message_db_export_round_trips_through_the_jsonl_parser() {
    let db = MessageDb::in_memory().unwrap();
    let mut chat = ChatFile::default();
    chat.set_variables(&BTreeMap::from([("mood".to_string(), json!("cozy"))]));
    chat.messages.push(ChatMessage::user("Traveler", "第一句"));
    chat.messages.push(ChatMessage::assistant("Lyra", "第二句"));
    db.replace_chat(ChatKind::Character, "hero", "main", &chat)
        .unwrap();

    // 导出的 JSONL 还要能被原来的解析器读回去：导入接口、下载、快照都靠这一点。
    let text = db
        .export_jsonl(ChatKind::Character, "hero", "main")
        .unwrap()
        .expect("会话存在");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "一行 header + 两条消息");
    let parsed = parse_chat_bytes(text.as_bytes()).unwrap();
    assert_eq!(parsed.messages.len(), 2);
    assert_eq!(parsed.messages[0].mes, "第一句");
    assert_eq!(
        parsed
            .header
            .get("chat_metadata")
            .and_then(|m| m.get("variables")),
        Some(&json!({"mood": "cozy"}))
    );
    assert!(!parsed.messages[0].id.is_empty(), "导出也要带 id");

    // 不存在的会话导出是 None，不是空字符串。
    assert!(
        db.export_jsonl(ChatKind::Character, "hero", "nope")
            .unwrap()
            .is_none()
    );
}

/// 墓碑模型：删中间一条只打墓碑、不搬后面的行，对外下标仍然连续。
#[test]
fn message_db_tombstones_keep_indices_contiguous() {
    let db = MessageDb::in_memory().unwrap();
    let mut chat = ChatFile::default();
    for index in 0..6 {
        chat.messages
            .push(ChatMessage::user("Traveler", format!("第 {index} 条")));
    }
    db.replace_chat(ChatKind::Character, "hero", "main", &chat)
        .unwrap();
    let ids: Vec<String> = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap()
        .messages
        .into_iter()
        .map(|message| message.id)
        .collect();

    // 删中间两条（下标 1 和 2：第二次删的是删完第一条之后的第 2 条，即原来的第 3 条）。
    assert!(
        db.delete_at(ChatKind::Character, "hero", "main", 1)
            .unwrap()
    );
    assert!(
        db.delete_at(ChatKind::Character, "hero", "main", 2)
            .unwrap()
    );

    // 对外还是连续下标 0..=3，内容按原顺序留下。
    let left = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap();
    assert_eq!(left.messages.len(), 4);
    let texts: Vec<&str> = left.messages.iter().map(|m| m.mes.as_str()).collect();
    assert_eq!(texts, vec!["第 0 条", "第 2 条", "第 4 条", "第 5 条"]);
    for (index, message) in left.messages.iter().enumerate() {
        assert_eq!(
            db.message_at(ChatKind::Character, "hero", "main", index)
                .unwrap()
                .map(|m| m.id),
            Some(message.id.clone()),
            "第 {index} 条要能按下标取到"
        );
    }

    // 按 id 找下标：跨过墓碑后要正确折算。
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", &ids[5])
            .unwrap(),
        Some(3)
    );
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", &ids[1])
            .unwrap(),
        None,
        "删掉的消息不能再按 id 定位"
    );

    // 分页在有墓碑时也按对外下标给。
    let page = db.page(ChatKind::Character, "hero", "main", 1, 2).unwrap();
    assert_eq!(page.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(page[0].1.mes, "第 2 条");
    assert_eq!(page[1].1.mes, "第 4 条");

    // 追加：排到最后，下标是 4。
    let appended = db
        .append(
            ChatKind::Character,
            "hero",
            "main",
            &ChatMessage::user("Traveler", "新的一条"),
        )
        .unwrap();
    assert_eq!(appended, 4);
    assert_eq!(db.count(ChatKind::Character, "hero", "main").unwrap(), 5);

    // 分叉出去的子会话把 seq 压平：没有墓碑，下标 0..n-1。
    let branch = db
        .clone_prefix(ChatKind::Character, "hero", "main", "main_alt", Some(2))
        .unwrap();
    assert_eq!(branch.messages.len(), 3);
    assert_eq!(branch.messages[2].mes, "第 4 条");
    let branch_page = db
        .page(ChatKind::Character, "hero", "main_alt", 0, 10)
        .unwrap();
    assert_eq!(
        branch_page.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );

    // 回滚到第 1 条：后面全删，墓碑标记跟着清掉。
    assert_eq!(
        db.truncate_after(ChatKind::Character, "hero", "main", 1)
            .unwrap(),
        3
    );
    let tail = db
        .load_chat(ChatKind::Character, "hero", "main")
        .unwrap()
        .unwrap();
    assert_eq!(tail.messages.len(), 2);
    assert_eq!(tail.messages[1].mes, "第 2 条");
    assert_eq!(
        db.index_of_id(ChatKind::Character, "hero", "main", &ids[5])
            .unwrap(),
        None
    );
}

/// 打开消息库模式的 Store：数据根 + `<root>/messages.db`。
fn store_with_db(root: &std::path::Path) -> Store {
    let db = Arc::new(MessageDb::open(root.join("messages.db")).unwrap());
    Store::with_messages_db(root, db).unwrap()
}

/// 消息库模式接管单聊：写、读、追加、改、删、回滚、分叉、改名、删除全走库，
/// 并且 JSONL 不再是真源（旧文件不会被顺手改掉）。
/// 只读 header 不该把正文一起读出来：`memory_summary` / `vector_memory_enabled`
/// 全靠这个。顺带验证「老 JSONL 还没进库」时读 header 会先迁移。
#[test]
fn chat_header_is_readable_without_reading_messages() {
    let root = std::env::temp_dir().join(format!("dimworld-store-header-{}", Uuid::new_v4()));

    // 先用文件模式写一份会话，再换消息库模式打开同一个目录：
    // 此时 header 还只在 JSONL 里。
    {
        let file_store = Store::new(&root).unwrap();
        let mut chat = ChatFile::default();
        chat.set_variables(&BTreeMap::from([("mood".to_string(), json!("cozy"))]));
        chat.messages.push(ChatMessage::user("Traveler", "第一句"));
        chat.messages.push(ChatMessage::assistant("Lyra", "第二句"));
        file_store.save_chat("hero", "main", &chat).unwrap();
        file_store.save_group_chat("inn", "night", &chat).unwrap();
    }

    let store = store_with_db(&root);
    // 单聊：header 读得到，settings 里的东西也在。
    let header = store.load_chat_header("hero", "main").unwrap();
    let as_chat = ChatFile {
        header,
        messages: Vec::new(),
        timing_len_hint: None,
    };
    assert_eq!(as_chat.variables().get("mood"), Some(&json!("cozy")));
    // 读 header 顺带把老会话迁进了库，正文一条不少。
    assert!(store.chat_exists("hero", "main"));
    assert_eq!(store.load_chat("hero", "main").unwrap().messages.len(), 2);

    // 群聊同一条路。
    let group_header = store.load_group_chat_header("inn", "night").unwrap();
    assert!(group_header.get("chat_metadata").is_some());
    assert_eq!(
        store
            .load_group_chat("inn", "night")
            .unwrap()
            .messages
            .len(),
        2
    );
}

#[test]
fn store_with_message_db_takes_over_single_chats() {
    let root = std::env::temp_dir().join(format!("dimworld-store-db-{}", Uuid::new_v4()));
    let store = store_with_db(&root);

    let mut chat = ChatFile::default();
    chat.messages.push(ChatMessage::user("Traveler", "第一句"));
    chat.messages.push(ChatMessage::assistant("Lyra", "第二句"));
    store.save_chat("hero", "main", &chat).unwrap();
    assert!(!root.join("chats/hero/main.jsonl").exists(), "不再写文件");

    let back = store.load_chat("hero", "main").unwrap();
    assert_eq!(back.messages.len(), 2);
    assert_eq!(store.list_chats("hero").unwrap(), vec!["main"]);
    assert!(store.chat_exists("hero", "main"));

    // 追加一条：只入库，不重读历史。
    store
        .append_chat_line("hero", "main", &ChatMessage::user("Traveler", "第三句"))
        .unwrap();
    assert_eq!(store.load_chat("hero", "main").unwrap().messages.len(), 3);

    // 改一条：按下标命中，id 保持不变。
    let before = store.load_chat("hero", "main").unwrap();
    let keep_id = before.messages[1].id.clone();
    let updated = store
        .update_message("hero", "main", 1, |message| {
            message.mes = "改过的第二句".into();
        })
        .unwrap();
    assert_eq!(updated.messages[1].mes, "改过的第二句");
    assert_eq!(updated.messages[1].id, keep_id);

    // 按 id 找下标：库模式是唯一索引定位，不扫全表。
    assert_eq!(
        store.message_index_by_id("hero", "main", &keep_id).unwrap(),
        Some(1)
    );
    assert_eq!(
        store.message_index_by_id("hero", "main", "idx-2").unwrap(),
        Some(2)
    );
    assert_eq!(
        store.message_index_by_id("hero", "main", "idx-9").unwrap(),
        None
    );

    // 删中间一条：后面不搬行，下标仍然连续。
    let after_delete = store.delete_message("hero", "main", 1).unwrap();
    assert_eq!(after_delete.messages.len(), 2);
    assert_eq!(after_delete.messages[1].mes, "第三句");

    // 改 header 的整份保存也走库。
    let mut renamed = after_delete.clone();
    renamed.header = json!({"chat_metadata": {"title": "新标题"}});
    store.save_chat("hero", "main", &renamed).unwrap();
    assert_eq!(
        store.load_chat("hero", "main").unwrap().header,
        json!({"chat_metadata": {"title": "新标题"}})
    );

    // 导出仍然是 JSONL，能被解析器读回。
    let bytes = store.export_chat_bytes("hero", "main").unwrap();
    let parsed = parse_chat_bytes(&bytes).unwrap();
    assert_eq!(parsed.messages.len(), 2);

    // 分叉：前缀复制 + 源消息记分支名。
    let branch = store.create_branch("hero", "main", 0, None).unwrap();
    let branch_chat = store.load_chat("hero", &branch).unwrap();
    assert_eq!(branch_chat.messages.len(), 1);
    let source = store.load_chat("hero", "main").unwrap();
    assert_eq!(
        source.messages[0]
            .extra
            .get("branches")
            .and_then(|b| b.as_array())
            .map(|b| b.len()),
        Some(1)
    );

    // 回滚到第 1 条：后面全删。
    let rolled = store.rollback_chat("hero", "main", 0).unwrap();
    assert_eq!(rolled.messages.len(), 1);
    assert_eq!(rolled.messages[0].mes, "第一句");

    // 改名、删除。
    let new_id = store.rename_chat("hero", "main", "改名后").unwrap();
    assert!(
        store.list_chats("hero").unwrap().contains(&new_id),
        "改名的会话还在列表里"
    );
    assert!(store.chat_exists("hero", &new_id));
    store.delete_chat("hero", &new_id).unwrap();
    assert!(!store.chat_exists("hero", &new_id));

    let _ = fs::remove_dir_all(&root);
}

/// 老数据懒迁移：先只有 JSONL，开了消息库以后第一次读就搬进库；
/// 之后的写入只进库，磁盘上那份旧文件原样留着当备份。
#[test]
fn legacy_jsonl_is_migrated_on_first_read() {
    let root = std::env::temp_dir().join(format!("dimworld-store-mig-{}", Uuid::new_v4()));
    // 手写一份没有 id 的老会话：迁移只往库里搬，不能顺手把用户的文件改写掉。
    let path = root.join("chats/hero/old.jsonl");
    fs::create_dir_all(path.parent().expect("会话目录")).unwrap();
    fs::write(
        &path,
        "{\"chat_metadata\":{}}\n{\"name\":\"Traveler\",\"is_user\":true,\"mes\":\"旧的一句\"}\n",
    )
    .unwrap();
    let original = fs::read(&path).unwrap();

    let store = store_with_db(&root);
    // 列表里老会话和新会话都能看见。
    assert_eq!(store.list_chats("hero").unwrap(), vec!["old"]);
    let migrated = store.load_chat("hero", "old").unwrap();
    assert_eq!(migrated.messages.len(), 1);
    assert!(!migrated.messages[0].id.is_empty(), "迁移时在内存里补 id");
    assert!(
        store
            .messages_db()
            .unwrap()
            .exists(ChatKind::Character, "hero", "old")
            .unwrap()
    );

    store
        .append_chat_line("hero", "old", &ChatMessage::user("Traveler", "新的一句"))
        .unwrap();
    assert_eq!(store.load_chat("hero", "old").unwrap().messages.len(), 2);
    assert_eq!(fs::read(&path).unwrap(), original, "迁移后旧文件不再被改写");

    let _ = fs::remove_dir_all(&root);
}

/// 群聊也走消息库，读写/改名/删除都成立。
#[test]
fn store_with_message_db_takes_over_group_chats() {
    let root = std::env::temp_dir().join(format!("dimworld-store-gdb-{}", Uuid::new_v4()));
    let store = store_with_db(&root);

    let mut chat = ChatFile::default();
    chat.messages
        .push(ChatMessage::assistant("Lyra", "群里第一句"));
    store.save_group_chat("team", "night", &chat).unwrap();
    assert!(!root.join("group_chats/team/night.jsonl").exists());

    assert_eq!(
        store
            .load_group_chat("team", "night")
            .unwrap()
            .messages
            .len(),
        1
    );
    assert_eq!(store.list_group_chats("team").unwrap(), vec!["night"]);
    assert!(store.group_chat_exists("team", "night"));
    let exported = store.export_group_chat_bytes("team", "night").unwrap();
    assert_eq!(parse_chat_bytes(&exported).unwrap().messages.len(), 1);

    let renamed = store.rename_group_chat("team", "night", "白天").unwrap();
    assert_eq!(
        store.list_group_chats("team").unwrap(),
        vec![renamed.clone()]
    );
    store.delete_group_chat("team", &renamed).unwrap();
    assert!(!store.group_chat_exists("team", &renamed));

    let _ = fs::remove_dir_all(&root);
}

/// 搜索与最近会话：库模式下不读文件也能命中正文，改一条之后缓存会失效。
#[test]
fn search_uses_message_db_and_invalidates_on_write() {
    let root = std::env::temp_dir().join(format!("dimworld-store-search-{}", Uuid::new_v4()));
    // 建一张角色卡，搜索只在角色下面找会话。
    let seeded = Store::new(&root).unwrap();
    let card_json = serde_json::json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {"name": "Lyra", "description": "A bard."}
    });
    let png = write_card_png(&card_json.to_string(), 1).unwrap();
    seeded.import_png(&png, Some("lyra")).unwrap();

    let store = store_with_db(&root);
    let mut chat = ChatFile::default();
    chat.messages
        .push(ChatMessage::user("Traveler", "北坡的雪线还在往下压"));
    store.save_chat("lyra", "main", &chat).unwrap();

    let hits = store.search_chats("雪线", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].chat_id, "main");

    // 改掉正文：版本号变了，缓存必须重新读库。
    let updated = store
        .update_message("lyra", "main", 0, |message| {
            message.mes = "雪线退了，风把脚印埋了一半".into();
        })
        .unwrap();
    assert_eq!(updated.messages[0].mes, "雪线退了，风把脚印埋了一半");
    let hits = store.search_chats("脚印", 10).unwrap();
    assert_eq!(hits.len(), 1);

    // 最近会话列表读得到标题和更新时间。
    let recent = store.recent_chats(10).unwrap();
    assert_eq!(recent.len(), 1);
    assert!(recent[0].updated_at_ms > 0);

    let _ = fs::remove_dir_all(&root);
}

/// 快照与恢复在库模式下也成立：快照是导出的 JSONL，恢复后回写进库。
#[test]
fn snapshots_round_trip_in_message_db_mode() {
    let root = std::env::temp_dir().join(format!("dimworld-store-snap-{}", Uuid::new_v4()));
    let store = store_with_db(&root);

    let mut chat = ChatFile::default();
    chat.messages
        .push(ChatMessage::user("Traveler", "要保住的一句"));
    chat.messages
        .push(ChatMessage::user("Traveler", "要被删掉的一句"));
    store.save_chat("hero", "main", &chat).unwrap();

    // 快照是靠破坏性写入自动留的：删一条就会留一份（改字不留，见上面那条测试）。
    store.delete_message("hero", "main", 1).unwrap();
    let snapshots = store.list_chat_snapshots("hero", "main").unwrap();
    assert_eq!(snapshots.len(), 1, "删一条留一份快照");
    assert!(snapshots[0].bytes > 0, "快照里要有内容");

    let restored = store
        .restore_chat_snapshot("hero", "main", &snapshots[0].id)
        .unwrap();
    assert_eq!(restored.messages.len(), 2);
    assert_eq!(restored.messages[1].mes, "要被删掉的一句");
    assert_eq!(
        store.load_chat("hero", "main").unwrap().messages[0].mes,
        "要保住的一句"
    );

    let _ = fs::remove_dir_all(&root);
}

/// 首屏取尾巴：文件模式和消息库模式都得给「最后 N 条」，
/// `offset` 指向这一段在整份会话里的起点，前端靠它算全局下标。
#[test]
fn chat_tail_returns_last_page_in_both_modes() {
    let root = std::env::temp_dir().join(format!("dimworld-store-tail-{}", Uuid::new_v4()));
    let file_store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for i in 0..10 {
        chat.messages
            .push(ChatMessage::user("Traveler", format!("第 {i} 条")));
    }
    file_store.save_chat("hero", "main", &chat).unwrap();

    let page = file_store.load_chat_tail("hero", "main", 4).unwrap();
    assert_eq!((page.total, page.offset, page.messages.len()), (10, 6, 4));
    assert_eq!(page.messages[0].mes, "第 6 条");
    assert_eq!(page.messages[3].mes, "第 9 条");

    // 要的比总数还多时给全部，起点归零，不是报错。
    let all = file_store.load_chat_tail("hero", "main", 50).unwrap();
    assert_eq!((all.total, all.offset, all.messages.len()), (10, 0, 10));

    // 消息库模式同一份内容，结果必须一致。
    let db_root = std::env::temp_dir().join(format!("dimworld-store-tail-db-{}", Uuid::new_v4()));
    let db_store = store_with_db(&db_root);
    db_store.save_chat("hero", "main", &chat).unwrap();
    let paged = db_store.load_chat_tail("hero", "main", 4).unwrap();
    assert_eq!(
        (paged.total, paged.offset, paged.messages.len()),
        (10, 6, 4)
    );
    assert_eq!(paged.messages[0].mes, "第 6 条");
    assert_eq!(paged.messages[3].mes, "第 9 条");

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&db_root);
}

#[test]
fn group_chat_window_and_single_message_ops() {
    let root = std::env::temp_dir().join(format!("dimworld-store-group-{}", Uuid::new_v4()));
    let file_store = Store::new(&root).unwrap();
    let mut chat = ChatFile::default();
    for i in 0..10 {
        chat.messages
            .push(ChatMessage::user("A", format!("群第 {i} 条")));
    }
    file_store.save_group_chat("g1", "main", &chat).unwrap();

    let tail = file_store.load_group_chat_tail("g1", "main", 4).unwrap();
    assert_eq!((tail.total, tail.offset, tail.messages.len()), (10, 6, 4));
    assert_eq!(tail.messages[0].mes, "群第 6 条");

    let page = file_store.load_group_chat_page("g1", "main", 2, 3).unwrap();
    assert_eq!((page.offset, page.messages.len()), (2, 3));
    assert_eq!(page.messages[0].mes, "群第 2 条");

    // 消息库模式：同一份内容，窗口与单条操作结果必须和文件模式一致。
    let db_root = std::env::temp_dir().join(format!("dimworld-store-group-db-{}", Uuid::new_v4()));
    let db_store = store_with_db(&db_root);
    db_store.save_group_chat("g1", "main", &chat).unwrap();

    for store in [&file_store, &db_store] {
        let tail = store.load_group_chat_tail("g1", "main", 4).unwrap();
        assert_eq!((tail.total, tail.offset, tail.messages.len()), (10, 6, 4));

        let (message, total) = store
            .update_group_message_one("g1", "main", 7, |message| {
                message.mes = "改过的".to_string();
            })
            .unwrap();
        assert_eq!((message.mes.as_str(), total), ("改过的", 10));
        assert_eq!(
            store.load_group_chat("g1", "main").unwrap().messages[7].mes,
            "改过的"
        );

        assert_eq!(store.delete_group_message("g1", "main", 0).unwrap(), 9);
        assert_eq!(
            store.load_group_chat("g1", "main").unwrap().messages[0].mes,
            "群第 1 条"
        );

        assert_eq!(store.rollback_group_chat("g1", "main", 3).unwrap(), 4);
        assert_eq!(
            store.load_group_chat("g1", "main").unwrap().messages.len(),
            4
        );
        // 已经是末尾时回滚是空操作，不是错误。
        assert_eq!(store.rollback_group_chat("g1", "main", 3).unwrap(), 4);
        // 越界删除要报错，不能静默忽略。
        assert!(store.delete_group_message("g1", "main", 99).is_err());
        assert!(
            store
                .update_group_message_one("g1", "main", 99, |_| {})
                .is_err()
        );
    }

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&db_root);
}

/// 整份读是分批取行的：跨过一批的边界后，条数、顺序、id 都不能错。
#[test]
fn message_db_load_chat_reads_across_batch_boundaries() {
    let db = MessageDb::in_memory().unwrap();
    let chat = ChatFile::default();
    // 批大小是 20000，这里刚好多 5 条，逼出「第二批不满整批」的收尾分支。
    let total = 20_005usize;
    let mut seed = Vec::with_capacity(total);
    for index in 0..total {
        seed.push(ChatMessage::user("Traveler", format!("第 {index} 条")));
    }
    db.replace_chat(ChatKind::Character, "hero", "big", &chat)
        .unwrap();
    db.append_batch(ChatKind::Character, "hero", "big", &seed)
        .unwrap();
    assert_eq!(db.count(ChatKind::Character, "hero", "big").unwrap(), total);

    let loaded = db
        .load_chat(ChatKind::Character, "hero", "big")
        .unwrap()
        .unwrap();
    assert_eq!(loaded.messages.len(), total);
    assert_eq!(loaded.messages[0].mes, "第 0 条");
    assert_eq!(loaded.messages[19_999].mes, "第 19999 条");
    assert_eq!(loaded.messages[20_000].mes, "第 20000 条");
    assert_eq!(
        loaded.messages[total - 1].mes,
        format!("第 {} 条", total - 1)
    );
    // 每条都有 id，且互不相同（分叉/按 id 定位都靠这个）。
    let mut ids: Vec<String> = loaded
        .messages
        .iter()
        .map(|message| message.resolve_id(0))
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), total);

    // 删掉第 20002 条（在第二批里）后，整份读仍然少一条、顺序不断。
    assert!(
        db.delete_at(ChatKind::Character, "hero", "big", 20_002)
            .unwrap()
    );
    let after = db
        .load_chat(ChatKind::Character, "hero", "big")
        .unwrap()
        .unwrap();
    assert_eq!(after.messages.len(), total - 1);
    assert_eq!(after.messages[20_001].mes, "第 20001 条");
    assert_eq!(after.messages[20_002].mes, "第 20003 条");
}

/// 文件库的整份读走独立读连接：它读得到主连接刚提交的字，跨批也不丢。
/// （主连接一把锁管到底时，1 GB 会话整份读会把同一时刻的 tail 压到几十秒以上。）
#[test]
fn message_db_load_chat_on_a_file_store_reads_through_its_own_connection() {
    let root = std::env::temp_dir().join(format!("dimworld-store-reader-{}", Uuid::new_v4()));
    let db = MessageDb::open(root.join("messages.db")).unwrap();
    db.replace_chat(ChatKind::Character, "hero", "big", &ChatFile::default())
        .unwrap();
    let total = 25_000usize;
    let seed: Vec<ChatMessage> = (0..total)
        .map(|index| ChatMessage::user("Traveler", format!("第 {index} 条")))
        .collect();
    db.append_batch(ChatKind::Character, "hero", "big", &seed)
        .unwrap();

    let loaded = db
        .load_chat(ChatKind::Character, "hero", "big")
        .unwrap()
        .unwrap();
    assert_eq!(loaded.messages.len(), total);
    assert_eq!(loaded.messages[0].mes, "第 0 条");
    assert_eq!(
        loaded.messages[total - 1].mes,
        format!("第 {} 条", total - 1)
    );

    // 读连接是另开的，之后主连接再写，下一读仍然是最新的。
    db.append(
        ChatKind::Character,
        "hero",
        "big",
        &ChatMessage::user("Traveler", "后来的"),
    )
    .unwrap();
    let loaded = db
        .load_chat(ChatKind::Character, "hero", "big")
        .unwrap()
        .unwrap();
    assert_eq!(loaded.messages.len(), total + 1);
    assert_eq!(loaded.messages[total].mes, "后来的");

    drop(db);
    let _ = fs::remove_dir_all(&root);
}
