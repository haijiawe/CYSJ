//! Store 测试：migrations

use super::helpers::store_with_db;
use super::*;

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
        json!({"chat_metadata": {"title": "新标题", "dimworld_schema_version": 1}})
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
