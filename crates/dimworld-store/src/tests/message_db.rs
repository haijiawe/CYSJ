//! Store 测试：message_db

use super::helpers::store_with_db;
use super::*;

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
    let version: i64 = {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    };
    assert_eq!(version, 1, "升级后必须写入 schema 版本号");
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
fn newer_message_db_schema_is_rejected() {
    let dir = std::env::temp_dir().join(format!("dimworld-mdb-newer-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("messages.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 999i64).unwrap();
    }
    let err = MessageDb::open(&path).unwrap_err().to_string();
    assert!(err.contains("版本 999"), "{err}");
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
