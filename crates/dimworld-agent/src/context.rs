//! 可寻址的上下文压缩块。
//!
//! 这里只做“记地址、查地址、查摘要”，不读日志、不碰模型。一个块指向运行
//! 日志里一段闭区间 `seq`；摘要可以进提示词，原文仍留在只追加日志里，模型
//! 交回块 id 就能取回。块之间不允许重叠，同一条记录只能有一个 owner。

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 单块摘要的硬上限。超过直接拒绝，不做静默截断，避免模型误以为原文很短。
pub const MAX_SUMMARY_BYTES: usize = 8 * 1024;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ContextError {
    #[error("上下文块 id 非法: {0}")]
    BadBlock(String),
    #[error("上下文块摘要为空")]
    EmptySummary,
    #[error("上下文块摘要过大: {bytes} 字节，上限 {max}")]
    SummaryTooLarge { bytes: usize, max: usize },
    #[error("上下文块区间非法: {0}..{1}")]
    BadRange(u64, u64),
    #[error("上下文块重叠: {left} 与 {right}")]
    Overlap { left: String, right: String },
}

/// 一段被摘要替换、但仍可按 id 取回原文的闭区间。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub id: String,
    /// 闭区间起点 `seq`（含）。
    pub from: u64,
    /// 闭区间终点 `seq`（含）。
    pub to: u64,
    pub summary: String,
    /// 建立时的消息条数，仅作诊断，不能拿来算地址。
    #[serde(default)]
    pub messages: usize,
}

impl Block {
    pub fn new(
        from: u64,
        to: u64,
        summary: impl Into<String>,
        messages: usize,
    ) -> Result<Self, ContextError> {
        Self::with_id(
            uuid::Uuid::new_v4().simple().to_string(),
            from,
            to,
            summary,
            messages,
        )
    }

    pub fn with_id(
        id: impl Into<String>,
        from: u64,
        to: u64,
        summary: impl Into<String>,
        messages: usize,
    ) -> Result<Self, ContextError> {
        let block = Self {
            id: id.into(),
            from,
            to,
            summary: summary.into(),
            messages,
        };
        block.validate()?;
        Ok(block)
    }

    pub fn validate(&self) -> Result<(), ContextError> {
        if !is_block_id(&self.id) {
            return Err(ContextError::BadBlock(self.id.clone()));
        }
        if self.from == 0 || self.to < self.from {
            return Err(ContextError::BadRange(self.from, self.to));
        }
        if self.summary.trim().is_empty() {
            return Err(ContextError::EmptySummary);
        }
        if self.summary.len() > MAX_SUMMARY_BYTES {
            return Err(ContextError::SummaryTooLarge {
                bytes: self.summary.len(),
                max: MAX_SUMMARY_BYTES,
            });
        }
        Ok(())
    }

    pub fn covers(&self, seq: u64) -> bool {
        seq >= self.from && seq <= self.to
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.from <= other.to && other.from <= self.to
    }

    /// 闭区间跨度；`from`/`to` 已由 `validate` 保证有序。
    pub fn span(&self) -> u64 {
        self.to.saturating_sub(self.from).saturating_add(1)
    }
}

pub fn is_block_id(value: &str) -> bool {
    value.len() == 32 && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// 搜索结果。摘要进模型，`id` 用于取回原文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub id: String,
    pub from: u64,
    pub to: u64,
    pub summary: String,
    pub messages: usize,
}

/// 区间登记簿。块按 `from` 排序，便于覆盖查询。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    blocks: Vec<Block>,
}

impl Ledger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_blocks(blocks: impl IntoIterator<Item = Block>) -> Result<Self, ContextError> {
        let mut ledger = Self::new();
        for block in blocks {
            ledger.insert(block)?;
        }
        Ok(ledger)
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn get(&self, id: &str) -> Option<&Block> {
        self.blocks.iter().find(|block| block.id == id)
    }

    pub fn covering(&self, seq: u64) -> Option<&Block> {
        self.blocks.iter().find(|block| block.covers(seq))
    }

    pub fn hides(&self, seq: u64) -> bool {
        self.covering(seq).is_some()
    }

    /// 所有块覆盖的最小/最大 seq。没有块时为 `None`。
    pub fn hidden_span(&self) -> Option<(u64, u64)> {
        let first = self.blocks.first()?;
        let last = self.blocks.last()?;
        Some((first.from, last.to))
    }

    pub fn insert(&mut self, block: Block) -> Result<(), ContextError> {
        block.validate()?;
        if self.blocks.iter().any(|existing| existing.id == block.id) {
            return Err(ContextError::BadBlock(block.id));
        }
        if let Some(existing) = self
            .blocks
            .iter()
            .find(|existing| existing.overlaps(&block))
        {
            return Err(ContextError::Overlap {
                left: existing.id.clone(),
                right: block.id,
            });
        }
        let index = self
            .blocks
            .partition_point(|existing| existing.from <= block.from);
        self.blocks.insert(index, block);
        Ok(())
    }

    /// 摘要子串搜索；空查询返回全部。大小写不敏感，不搜原文。
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let needle = query.trim().to_lowercase();
        self.blocks
            .iter()
            .filter(|block| needle.is_empty() || block.summary.to_lowercase().contains(&needle))
            .map(|block| Hit {
                id: block.id.clone(),
                from: block.from,
                to: block.to,
                summary: block.summary.clone(),
                messages: block.messages,
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(from: u64, to: u64, summary: &str) -> Block {
        Block::new(from, to, summary, 0).unwrap()
    }

    #[test]
    fn block_covers_and_overlap_are_closed_intervals() {
        let target = block(3, 5, "北门");
        assert!(target.covers(3));
        assert!(target.covers(5));
        assert!(!target.covers(2));
        assert!(!target.covers(6));
        assert!(target.overlaps(&block(5, 8, "南门")));
        assert!(!target.overlaps(&block(6, 8, "南门")));
        assert_eq!(target.span(), 3);
    }

    #[test]
    fn ledger_rejects_overlap_and_finds_covering_block() {
        let mut ledger = Ledger::new();
        ledger.insert(block(5, 7, "第二段")).unwrap();
        ledger.insert(block(1, 3, "第一段")).unwrap();
        assert_eq!(ledger.blocks()[0].from, 1);
        assert_eq!(ledger.covering(6).unwrap().summary, "第二段");
        assert!(ledger.covering(4).is_none());
        assert_eq!(ledger.hidden_span(), Some((1, 7)));
        assert!(matches!(
            ledger.insert(block(3, 6, "重叠")),
            Err(ContextError::Overlap { .. })
        ));
    }

    #[test]
    fn search_reads_summaries_only() {
        let ledger = Ledger::from_blocks([
            block(1, 2, "北境封锁，山路有雪"),
            block(3, 4, "南门商队迟到"),
        ])
        .unwrap();
        let hits = ledger.search("北境");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].from, 1);
        assert_eq!(ledger.search("").len(), 2);
        assert!(ledger.search("原文里没有").is_empty());
    }

    #[test]
    fn rejects_empty_or_huge_summary() {
        assert!(matches!(
            Block::new(1, 1, " ", 0),
            Err(ContextError::EmptySummary)
        ));
        let huge = "x".repeat(MAX_SUMMARY_BYTES + 1);
        assert!(matches!(
            Block::new(1, 1, huge, 0),
            Err(ContextError::SummaryTooLarge { .. })
        ));
        assert!(matches!(
            Block::with_id("not-hex", 1, 1, "ok", 0),
            Err(ContextError::BadBlock(_))
        ));
    }
}
