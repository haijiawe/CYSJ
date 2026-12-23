//! 记忆召回的算法部分：分词、BM25、打分与排序。
//!
//! 不碰 `ApiState`、不读文件、不发请求：输入是记录和查询串，输出是排好序的
//! 命中。单独成文件是为了让召回口径能被单测直接盯住，也让路由文件回归「只
//! 做 HTTP」。

use dimworld_domain::{MemoryHit, MemoryKind, MemoryRecord};
use dimworld_store::current_time_ms;

#[path = "recall_terms.rs"]
mod terms;
pub(crate) use terms::*;

/// 当前召回视角：给“和当前角色直接相关”的记忆一个小幅加分。
/// 只影响同分带内的排序，不会让不相关的记忆越过关键词命中组。
#[derive(Debug, Clone, Default)]
pub(crate) struct RecallPerspective {
    pub viewer_id: String,
    pub viewer_name: String,
}

/// 把一组记忆按关键词、重要性、新鲜度排序；没有 embedding 也能跑。
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn rank_memory_records(
    records: Vec<MemoryRecord>,
    query: &str,
    subject: Option<&str>,
    limit: usize,
) -> Vec<MemoryHit> {
    rank_memory_records_for(records, query, subject, limit, None)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn rank_memory_records_for(
    records: Vec<MemoryRecord>,
    query: &str,
    subject: Option<&str>,
    limit: usize,
    perspective: Option<&RecallPerspective>,
) -> Vec<MemoryHit> {
    rank_memory_records_inner(records, query, subject, limit, perspective, None)
}

/// 记忆条目自身 embedding 命中的最低余弦分；低于它不进入语义命中组，
/// 避免完全不相关的条目全部落进 0.52+ 的分数带。
const SEMANTIC_RECALL_MIN_COSINE: f32 = 0.30;

/// 带记忆条目语义分的排序入口：`semantic_scores` 的键是 `MemoryRecord.id`，
/// 值是查询向量与该条记忆向量的余弦相似度。没有语义分时退回纯关键词排序。
pub(crate) fn rank_memory_records_with_semantics(
    records: Vec<MemoryRecord>,
    query: &str,
    subject: Option<&str>,
    limit: usize,
    perspective: Option<&RecallPerspective>,
    semantic_scores: &std::collections::HashMap<String, f32>,
) -> Vec<MemoryHit> {
    rank_memory_records_inner(
        records,
        query,
        subject,
        limit,
        perspective,
        Some(semantic_scores),
    )
}

fn rank_memory_records_inner(
    records: Vec<MemoryRecord>,
    query: &str,
    subject: Option<&str>,
    limit: usize,
    perspective: Option<&RecallPerspective>,
    semantic_scores: Option<&std::collections::HashMap<String, f32>>,
) -> Vec<MemoryHit> {
    let query = query.trim();
    let now = current_time_ms();
    let superseded: std::collections::HashSet<String> = records
        .iter()
        .flat_map(|record| record.supersedes.iter().cloned())
        .collect();
    let candidates: Vec<MemoryRecord> = records
        .into_iter()
        .filter(|record| record.is_effective_at(now))
        .filter(|record| !superseded.contains(record.id.as_str()))
        .filter(|record| {
            subject
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none_or(|subject| {
                    record.subject.as_deref() == Some(subject)
                        || record
                            .subject
                            .as_deref()
                            .is_some_and(|value| value.contains(subject))
                })
        })
        .filter(|record| !record.text.trim().is_empty())
        .collect();
    // 同一 subject/kind 下的近似旧事实让位给更新的那条：模型抽取常换语序
    // 或加否定词，如果不压掉旧句，两条会同时被召回并互相矛盾。
    let candidates = suppress_older_revisions(candidates);

    let query_terms = query_token_counts(query);
    let docs: Vec<_> = candidates
        .iter()
        .map(|record| memory_token_counts(&record.text))
        .collect();
    let raw = bm25_scores(&docs, &query_terms);
    let best = raw.iter().copied().fold(0.0f32, f32::max);
    // 命中门槛：和最高分差一个量级以上就不算「查到」。
    // 「那只三条腿的猫」会切出单字「三」，不设门槛的话任何含「三十岁」的记忆
    // 都会进命中组，拿到和真答案同一个分数带（0.5～1.0），把真正相关的挤下去。
    const MIN_RELATIVE_SCORE: f32 = 0.15;
    let qualified: Vec<bool> = raw
        .iter()
        .map(|&score| best > 0.0 && score >= best * MIN_RELATIVE_SCORE)
        .collect();

    let mut hits: Vec<MemoryHit> = candidates
        .into_iter()
        .zip(raw)
        .zip(qualified)
        .map(|((record, bm25), matched)| {
            let age_days = now.saturating_sub(record.updated_at_ms) as f32 / 86_400_000.0;
            let recency = (1.0 - (age_days / 30.0)).clamp(0.0, 1.0);
            let importance = record.normalized_importance() as f32 / 100.0;
            let confidence = record.normalized_confidence();
            let summary_bonus = if record.kind == MemoryKind::Summary {
                0.08
            } else {
                0.0
            };
            let viewer_related = perspective
                .map(|view| viewer_related_memory(&record, view))
                .unwrap_or(false);
            let perspective_bonus = if viewer_related { 0.06 } else { 0.0 };
            let perspective_suffix = if viewer_related { "·视角" } else { "" };
            let semantic_cosine = semantic_scores
                .and_then(|scores| scores.get(record.id.as_str()).copied())
                .filter(|cosine| *cosine >= SEMANTIC_RECALL_MIN_COSINE);
            let semantic_score = semantic_cosine.map(|cosine| {
                let perspective_semantic = if viewer_related { 0.03 } else { 0.0 };
                (semantic_hit_score(cosine) + perspective_semantic).min(0.95)
            });
            // 命中与不命中分两个分数带：命中组落在 0.5～1.0，兜底组落在 0～0.49。
            // 否则一条 importance=100 的无关记忆会盖过真正被查到的记录，
            // 而「按重要性兜底」只在一条都没命中时才该生效。
            if matched && best > 0.0 && bm25 > 0.0 {
                // 关键词命中时让 BM25 主导：三项里只有它对查询有感知。
                let base = 0.72 * (bm25 / best)
                    + 0.18 * importance
                    + 0.10 * recency
                    + summary_bonus
                    + perspective_bonus;
                let mut score = (0.5 + 0.5 * base).min(1.0);
                let mut reason = format!("关键词{perspective_suffix}");
                if let Some(semantic_score) = semantic_score {
                    score = (score.max(semantic_score) + 0.03).min(1.0);
                    reason = format!("关键词+语义{perspective_suffix}");
                }
                MemoryHit {
                    record,
                    score,
                    reason,
                }
            } else if let Some(semantic_score) = semantic_score {
                MemoryHit {
                    record,
                    score: semantic_score,
                    reason: format!("语义{perspective_suffix}"),
                }
            } else {
                let base =
                    0.55 * importance + 0.30 * recency + 0.15 * confidence + perspective_bonus;
                let base = if record.kind == MemoryKind::Summary {
                    base + summary_bonus
                } else {
                    base
                };
                let reason = if record.kind == MemoryKind::Summary {
                    "摘要"
                } else {
                    "重要/最近"
                };
                MemoryHit {
                    record,
                    score: (0.49 * base).min(0.49),
                    reason: format!("{reason}{perspective_suffix}"),
                }
            }
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit);
    hits
}

/// 中文功能字：既不单独进索引，也会打断二元组的连续性。
///
/// 两件事一起解决：
/// 1. 「雪在钟楼」会切出「雪在」「在钟」这种跨词二元组，在语料里几乎不出现，
///    idf 反而很高，是纯粹的误召回来源；
/// 2. 「他」「这」「个」这类代词单独留在索引里，在四字短查询里能占掉四分之一权重，
///    却没有检索价值。
const CJK_STOP_CHARS: &str =
    "的了在是和与也就都而及或把被让给对从向为以于之着过呢吧啊吗呀嘛么这那个些们他她它我你您里人";

/// 语义召回的候选：正文 + 余弦相似度（0..1）。
#[derive(Debug, Clone)]
pub(crate) struct SemanticCandidate {
    pub text: String,
    pub score: f32,
}

/// 语义命中缩放到关键词命中同一分数带（0.52～0.92），避免 cosine 绝对值口径
/// 不同导致语义永远压过或永远压不过关键词。
pub(crate) fn semantic_hit_score(cosine: f32) -> f32 {
    (0.52 + 0.34 * cosine.clamp(0.0, 1.0)).min(0.92)
}

/// 合并关键词命中与语义命中：文本近似时只保留一条并标“+语义”，
/// 语义独立命中按分数插入，最后按分数截断到 `limit`。
pub(crate) fn merge_semantic_hits(
    mut lexical: Vec<MemoryHit>,
    semantic: Vec<MemoryHit>,
    limit: usize,
) -> Vec<MemoryHit> {
    for hit in semantic {
        if let Some(existing) = lexical.iter_mut().find(|existing| {
            memory_revision_similarity(&existing.record.text, &hit.record.text) >= 0.6
        }) {
            let best = existing.score.max(hit.score);
            existing.score = (best + 0.03).min(1.0);
            if !existing.reason.contains("语义") {
                existing.reason = format!("{}+语义", existing.reason);
            }
            // 让展示文本保留信息量更大的那条（通常是更长的关键词命中原文）。
            if hit.record.text.chars().count() > existing.record.text.chars().count() * 2 {
                existing.record.text = hit.record.text;
            }
        } else {
            lexical.push(hit);
        }
    }
    lexical.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    lexical.truncate(limit);
    lexical
}

#[cfg(test)]
#[path = "recall_tests.rs"]
mod tests;
