//! 向量索引落盘/追加/回读/检索的确定性微基准。
//!
//! 端到端压测的噪声在 ±15%，分辨不出 1～2 ms/轮的索引成本；
//! 这里把索引路径单独拿出来，进程内重复测量，给出可复算的数字。
//!
//! 用法：cargo run --release -p dimworld-services --example vec-bench
//!
//! 「整份写」是重建/截断路径，「追加 10 条」是每轮聊天真正走的路径。
//! 追加测量不做文件重置：真实聊天里索引也只增不减，重置反而会引入截断伪影
//! （Windows 上 `set_len` 缩小文件后的第一次读要等 NTFS 提交，单次能到 5 ms）。

use std::sync::Arc;
use std::time::{Duration, Instant};

use dimworld_services::{VectorEntry, VectorIndex, search_index};

fn make_index(n: usize) -> VectorIndex {
    let mut entries = Vec::with_capacity(n);
    for i in 0..n {
        let text = format!(
            "第 {i} 条记忆：北境旅店的炉火烧得正旺，旅人推门而入，带进一阵雪和外面的风声。"
        );
        let mut vector = vec![0f32; 128];
        for (k, slot) in vector.iter_mut().enumerate() {
            *slot = (((i * 31 + k * 17) % 1000) as f32 / 1000.0) - 0.5;
        }
        entries.push(VectorEntry {
            id: format!("m{i}"),
            text,
            vector,
            metadata: serde_json::json!({ "role": "assistant", "seq": i }),
        });
    }
    VectorIndex {
        model: "hash-128".to_string(),
        entries,
    }
}

fn bench<F: FnMut()>(rounds: usize, mut body: F) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..rounds {
        let start = Instant::now();
        body();
        best = best.min(start.elapsed());
    }
    best
}

fn main() {
    let rounds: usize = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let query: Vec<f32> = (0..128).map(|k| (k as f32 * 0.017) - 0.5).collect();

    println!("轮数={rounds}  维度=128  每轮追加=10 条");
    println!(
        "{:>6}  {:>10}  {:>12}  {:>10}  {:>10}  {:>8}  {:>10}",
        "条目", "整份写μs", "追加10条μs", "回读μs", "缓存命中μs", "检索μs", "文件KB"
    );

    for n in [200usize, 400, 2000, 5000] {
        let index = make_index(n);

        let dir = std::env::temp_dir().join("vec-bench-store");
        let store = dimworld_services::VectorStore::new(&dir);
        let _ = store.clear("bench", "bench");

        let write = bench(rounds, || {
            store.save("bench", "bench", &index).unwrap();
        });
        let read = bench(rounds, || {
            let loaded = store.load("bench", "bench").unwrap();
            std::hint::black_box(&loaded);
        });
        // 缓存命中：真实生成每轮走的就是这条路径（一次 stat + Arc 克隆）。
        let _ = store.shared("bench", "bench").unwrap();
        let cached = bench(rounds, || {
            let hit = store.shared("bench", "bench").unwrap();
            std::hint::black_box(&hit);
        });
        let search = bench(rounds, || {
            let hits = search_index(&index, &query, 4);
            std::hint::black_box(&hits);
        });

        // 追加：预建 rounds 份 n 条索引（不计时），每份只追加一批 10 条。
        // 不做原地重置——Windows 上截断文件后的第一次读要等 NTFS 提交，会掺进 5 ms 噪声。
        let chats: Vec<String> = (0..rounds).map(|i| format!("bench-{i}")).collect();
        for chat in &chats {
            store.save("bench", chat, &index).unwrap();
        }
        let base_bytes = std::fs::metadata(store.index_path("bench", "bench-0"))
            .map(|m| m.len())
            .unwrap_or(0);
        let grown = Arc::new(make_index(n + 10));
        let added = &grown.entries[n..];
        let mut samples = Vec::with_capacity(rounds);
        for chat in &chats {
            let start = Instant::now();
            store.append_shared("bench", chat, &grown, added).unwrap();
            samples.push(start.elapsed());
        }
        // 每份文件只追加一次，样本互相独立；取最小值滤掉杀毒扫描和调度抖动。
        samples.sort();
        let append = samples[0];
        for chat in &chats {
            let merged = store.load("bench", chat).unwrap();
            assert_eq!(merged.entries.len(), n + 10);
            let _ = store.clear("bench", chat);
        }

        println!(
            "{:>6}  {:>10.0}  {:>12.0}  {:>10.0}  {:>10.0}  {:>8.0}  {:>10.0}",
            n,
            write.as_secs_f64() * 1e6,
            append.as_secs_f64() * 1e6,
            read.as_secs_f64() * 1e6,
            cached.as_secs_f64() * 1e6,
            search.as_secs_f64() * 1e6,
            base_bytes as f64 / 1024.0
        );

        // 重写路径慢在哪：老格式一次 to_vec vs 新格式逐条 to_string。
        // 纯内存、不含 IO，同一进程背靠背测，可比。
        let old = bench(rounds, || {
            let bytes = serde_json::to_vec(&index).unwrap();
            std::hint::black_box(&bytes);
        });
        let new = bench(rounds, || {
            let mut body: Vec<u8> = Vec::with_capacity(64 + index.entries.len() * 512);
            body.extend_from_slice(b"{\"format\":\"dimworld-vectors-v1\",\"model\":");
            serde_json::to_writer(&mut body, &index.model).unwrap();
            body.extend_from_slice(b"}\n");
            for entry in &index.entries {
                serde_json::to_writer(&mut body, entry).unwrap();
                body.push(b'\n');
            }
            std::hint::black_box(&body);
        });
        println!(
            "  └ 序列化 {n:>4} 条：老 to_vec {:.0} μs / 新逐条 {:.0} μs（{:.2}×）",
            old.as_secs_f64() * 1e6,
            new.as_secs_f64() * 1e6,
            new.as_secs_f64() / old.as_secs_f64()
        );

        // 去重扫描：无重复时只有一次借用 HashSet 遍历，不该成为回读的新瓶颈。
        let dedup = bench(rounds, || {
            let mut seen = std::collections::HashSet::with_capacity(index.entries.len());
            let clean = index.entries.iter().all(|e| seen.insert(e.id.as_str()));
            std::hint::black_box(clean);
        });
        println!(
            "  └ 去重扫描 {n:>4} 条：{:.0} μs",
            dedup.as_secs_f64() * 1e6
        );
    }
}
