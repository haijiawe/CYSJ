//! Store 测试：storage

use super::*;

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
