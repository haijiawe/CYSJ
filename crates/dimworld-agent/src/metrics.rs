//! 进程内轻量指标。
//!
//! 目的只有一个：长跑之后能回答“哪一步慢、哪个工具老失败、压缩了多少次”，
//! 而不是接一套 OTel + 时序库。指标只活在当前进程里，重启清零；需要长期
//! 趋势时再看日志，不要把这里做成第二个监控系统。

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

/// 每个名字保留最近多少个耗时样本，用于算 P50/P95。
const SAMPLES_PER_NAME: usize = 512;

#[derive(Debug, Default)]
struct Bucket {
    count: u64,
    errors: u64,
    total_ms: u64,
    max_ms: u64,
    samples: Vec<u32>,
}

impl Bucket {
    fn record(&mut self, duration: Duration, ok: bool) {
        let ms = duration.as_millis().min(u32::MAX as u128) as u32;
        self.count += 1;
        if !ok {
            self.errors += 1;
        }
        self.total_ms += ms as u64;
        self.max_ms = self.max_ms.max(ms as u64);
        if self.samples.len() >= SAMPLES_PER_NAME {
            self.samples.remove(0);
        }
        self.samples.push(ms);
    }

    fn percentile(&self, percent: f64) -> u64 {
        if self.samples.is_empty() {
            return 0;
        }
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        let index = ((sorted.len() as f64 - 1.0) * percent).round() as usize;
        sorted[index.min(sorted.len() - 1)] as u64
    }
}

#[derive(Debug)]
struct Inner {
    started: Instant,
    timings: HashMap<String, Bucket>,
    counters: BTreeMap<String, u64>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            timings: HashMap::new(),
            counters: BTreeMap::new(),
        }
    }
}

static METRICS: OnceLock<Mutex<Inner>> = OnceLock::new();

fn metrics() -> &'static Mutex<Inner> {
    METRICS.get_or_init(|| Mutex::new(Inner::default()))
}

fn guard() -> std::sync::MutexGuard<'static, Inner> {
    // 指标是纯统计，锁中毒也不该让业务崩；取回内层继续计数。
    metrics().lock().unwrap_or_else(|err| err.into_inner())
}

/// 记一次耗时。`name` 建议用 `tool.file.read`、`chat.search` 这种点分名字。
pub fn observe(name: &str, duration: Duration, ok: bool) {
    guard()
        .timings
        .entry(name.to_string())
        .or_default()
        .record(duration, ok);
}

/// 记一次事件计数，例如 `compaction`、`fallback.switch`。
pub fn bump(name: &str) {
    *guard().counters.entry(name.to_string()).or_insert(0) += 1;
}

#[derive(Debug, Serialize)]
pub struct TimingSnapshot {
    pub count: u64,
    pub errors: u64,
    pub avg_ms: u64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub max_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub uptime_secs: u64,
    pub counters: BTreeMap<String, u64>,
    pub timings: BTreeMap<String, TimingSnapshot>,
}

/// 当前进程的指标快照。按名字排序，方便人读和 diff。
pub fn snapshot() -> Snapshot {
    let inner = guard();
    let mut timings = BTreeMap::new();
    for (name, bucket) in &inner.timings {
        let avg_ms = if bucket.count == 0 {
            0
        } else {
            bucket.total_ms / bucket.count
        };
        timings.insert(
            name.clone(),
            TimingSnapshot {
                count: bucket.count,
                errors: bucket.errors,
                avg_ms,
                p50_ms: bucket.percentile(0.5),
                p95_ms: bucket.percentile(0.95),
                max_ms: bucket.max_ms,
            },
        );
    }
    Snapshot {
        uptime_secs: inner.started.elapsed().as_secs(),
        counters: inner.counters.clone(),
        timings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_counts_errors_and_percentiles() {
        let name = format!("test.metric.{}", uuid::Uuid::new_v4());
        for ms in [1u64, 2, 3, 4, 100] {
            observe(&name, Duration::from_millis(ms), true);
        }
        observe(&name, Duration::from_millis(50), false);
        bump(&format!("{name}.event"));
        let snap = snapshot();
        let timing = snap.timings.get(&name).expect("timing exists");
        assert_eq!(timing.count, 6);
        assert_eq!(timing.errors, 1);
        assert_eq!(timing.max_ms, 100);
        assert!(timing.p50_ms <= timing.p95_ms);
        assert_eq!(snap.counters.get(&format!("{name}.event")), Some(&1));
    }
}