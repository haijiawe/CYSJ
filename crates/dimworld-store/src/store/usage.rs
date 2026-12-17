//! Token 用量账本与按天聚合。

use crate::*;

impl Store {
    // ---------- token 用量 ----------

    /// 追加一条用量记录。文件只追加不重写；进程内互斥避免多路流式生成
    /// 同时写同一行时交叉。跨进程仍建议只跑一个 Dimworld 服务实例。
    pub fn append_usage(&self, record: &UsageRecord) -> Result<(), StoreError> {
        let _guard = self
            .usage_lock
            .lock()
            .map_err(|_| StoreError::Card("用量账本锁已中毒".into()))?;
        let mut record = record.clone();
        if record.day_index == 0 {
            record.day_index = current_day_index();
        }
        if record.timestamp_ms == 0 {
            record.timestamp_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
        }
        let line = serde_json::to_string(&record)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.usage_path())?;
        writeln!(file, "{line}")?;
        Ok(())
    }

    /// 读取并聚合指定 UTC 天数的用量。坏行跳过，不让一条残缺记录导致
    /// 整个配额接口 500；如果文件不存在，返回全零。
    pub fn usage_summary(&self, day_index: u64) -> Result<UsageSummary, StoreError> {
        let path = self.usage_path();
        let mut summary = UsageSummary {
            day_index,
            ..Default::default()
        };
        if !path.exists() {
            return Ok(summary);
        }
        let text = fs::read_to_string(path)?;
        for line in text.lines() {
            let Ok(record) = serde_json::from_str::<UsageRecord>(line) else {
                continue;
            };
            if record.day_index == day_index {
                summary.add(&record);
            }
        }
        Ok(summary)
    }
}
