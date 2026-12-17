//! Store 测试：search

use super::*;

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
