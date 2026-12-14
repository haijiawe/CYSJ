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

/// 提前建好注册表，让 `uptime_secs` 从进程启动开始算。
///
/// 注册表本身是懒初始化的：没有人写过指标时它还不存在，此时去读快照，
/// uptime 会显示 0。宿主进程启动时调一次即可。
pub fn init() {
    let _ = metrics();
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

/// 一段长任务的耗时守卫：`new` 起算，正常结束调 `ok()`，Drop 时写进指标。
///
/// 早退、`?` 失败和 panic 展开都算失败——只记成功会把问题藏起来。放在
/// 函数开头即可，不用在每条返回路径上手工调 `observe`。
pub struct Timing {
    name: &'static str,
    started: Instant,
    ok: bool,
}

impl Timing {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            started: Instant::now(),
            ok: false,
        }
    }

    /// 标记这次任务真正完成；没调这个就按失败记。
    pub fn ok(&mut self) {
        self.ok = true;
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        observe(self.name, self.started.elapsed(), self.ok);
    }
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
        let avg_ms = bucket.total_ms.checked_div(bucket.count).unwrap_or(0);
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

    #[test]
    fn timing_guard_records_failure_until_marked_ok() {
        // 名字是 &'static str，用固定串；这个进程里只有本测试会写这两个桶。
        {
            let _guard = Timing::new("test.timing.guard");
        }
        {
            let mut guard = Timing::new("test.timing.guard.ok");
            guard.ok();
        }
        let snap = snapshot();
        let failed_bucket = snap
            .timings
            .get("test.timing.guard")
            .expect("失败也应有记录");
        assert_eq!(failed_bucket.errors, 1);
        let ok_bucket = snap
            .timings
            .get("test.timing.guard.ok")
            .expect("成功应有记录");
        assert_eq!(ok_bucket.errors, 0);
    }
}
