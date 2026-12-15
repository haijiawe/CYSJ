//! 消息库的规模基准：造 N 条消息，量各操作耗时。
//!
//! ```text
//! cargo run --release -p dimworld-store --example msgdb_bench
//! cargo run --release -p dimworld-store --example msgdb_bench -- 2000000
//! ```
//!
//! 只用于看数量级，不是严格的 benchmark；跑完把 db 留在临时目录，方便再手查。

use std::time::Instant;

use dimworld_domain::ChatMessage;
use dimworld_store::{ChatKind, MessageDb};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let count: usize = std::env::args()
        .nth(1)
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(1_000_000);
    let dir = std::env::temp_dir().join("dimworld-msgdb-bench");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("messages.db");
    let db = MessageDb::open(&path)?;
    db.put_header(
        ChatKind::Character,
        "hero",
        "long",
        &json!({"character_name": "Hero", "user_name": "User"}),
    )?;

    // 导入：每批 1 万条，模拟老 JSONL 迁移。迁移阶段可以关 fsync，
    // 因为这时候 JSONL 原文件还在，崩了重跑一遍就行。
    db.tune_for_bulk_import()?;
    let batch = 10_000;
    let started = Instant::now();
    let mut written = 0;
    while written < count {
        let take = batch.min(count - written);
        let mut chunk = Vec::with_capacity(take);
        for offset in 0..take {
            let index = written + offset;
            let who = if index % 2 == 0 { "User" } else { "Hero" };
            chunk.push(ChatMessage::user(
                who,
                format!("第 {index} 条：雪线还在北坡，风把脚印埋了一半，接下来该怎么办。"),
            ));
        }
        db.append_batch(ChatKind::Character, "hero", "long", &chunk)?;
        written += take;
    }
    let import = started.elapsed();
    db.tune_for_runtime()?;
    println!(
        "导入 {count} 条：{:?}（{:.0} 条/秒）",
        import,
        count as f64 / import.as_secs_f64()
    );

    // 按 id 找下标：随机 1000 次。
    let ids: Vec<String> = db
        .page(ChatKind::Character, "hero", "long", count / 2, 1000)?
        .into_iter()
        .map(|(_, message)| message.id)
        .collect();
    let started = Instant::now();
    for id in &ids {
        let hit = db.index_of_id(ChatKind::Character, "hero", "long", id)?;
        assert!(hit.is_some());
    }
    let lookup = started.elapsed();
    println!(
        "按 id 找下标 1000 次：{:?}（平均 {:.3} ms）",
        lookup,
        lookup.as_secs_f64() * 1000.0 / ids.len() as f64
    );

    // 取一条。
    let started = Instant::now();
    for offset in 0..1000 {
        let _ = db.message_at(ChatKind::Character, "hero", "long", count / 2 + offset)?;
    }
    let read_one = started.elapsed();
    println!(
        "按下标取一条 1000 次：{:?}（平均 {:.3} ms）",
        read_one,
        read_one.as_secs_f64() * 1000.0 / 1000.0
    );

    // 改一条：JSON 解出来、改文本、写回。
    let started = Instant::now();
    for offset in 0..100 {
        let index = count / 2 + offset;
        if let Some(mut message) = db.message_at(ChatKind::Character, "hero", "long", index)? {
            message.mes = format!("第 {index} 条（改过）");
            db.put_at(ChatKind::Character, "hero", "long", index, &message)?;
        }
    }
    let edit = started.elapsed();
    println!(
        "改一条 100 次（含读）：{:?}（平均 {:.3} ms）",
        edit,
        edit.as_secs_f64() * 1000.0 / 100.0
    );

    // 追加一条。
    let started = Instant::now();
    for offset in 0..100 {
        db.append(
            ChatKind::Character,
            "hero",
            "long",
            &ChatMessage::user("User", format!("新的一句 {offset}")),
        )?;
    }
    let append = started.elapsed();
    println!(
        "追加一条 100 次：{:?}（平均 {:.3} ms，含提交)",
        append,
        append.as_secs_f64() * 1000.0 / 100.0
    );

    // 分页：从中间取 50 条。
    let started = Instant::now();
    let page = db.page(ChatKind::Character, "hero", "long", count / 2, 50)?;
    println!(
        "从第 {} 条起取 50 条：{:?}（拿到 {} 条）",
        count / 2,
        started.elapsed(),
        page.len()
    );

    // 打开整个会话（和现在的 GET 契约一样，整份返回）。
    let started = Instant::now();
    let whole = db
        .load_chat(ChatKind::Character, "hero", "long")?
        .expect("会话存在");
    println!(
        "整份读出 {} 条：{:?}",
        whole.messages.len(),
        started.elapsed()
    );

    // 导出 JSONL（导入导出接口、快照用）。
    let started = Instant::now();
    let text = db
        .export_jsonl(ChatKind::Character, "hero", "long")?
        .expect("会话存在");
    println!(
        "导出 JSONL {:.1} MB：{:?}",
        text.len() as f64 / 1024.0 / 1024.0,
        started.elapsed()
    );

    // 删中间一条：要重编号后半段，是最贵的一种写。
    let started = Instant::now();
    db.delete_at(ChatKind::Character, "hero", "long", 10)?;
    println!(
        "删中间一条（前面有 9 条，打墓碑不重编号）：{:?}",
        started.elapsed()
    );

    // 回滚到 1000 条：一次 DELETE，不重编号。
    let started = Instant::now();
    let removed = db.truncate_after(ChatKind::Character, "hero", "long", 1000)?;
    println!(
        "回滚到第 1000 条（删 {removed} 条）：{:?}",
        started.elapsed()
    );

    let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    println!(
        "db 文件 {:.1} MB，路径 {}",
        size as f64 / 1024.0 / 1024.0,
        path.display()
    );
    Ok(())
}
