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
mod tests {
    use super::*;
    #[test]
    fn memory_token_counts_include_cjk_bigrams() {
        let counts = memory_token_counts("小雪在钟楼");
        assert!(counts.contains_key("小"));
        assert!(counts.contains_key("小雪"));
        assert!(counts.contains_key("钟楼"));
        // 单字半权，双字全权：同一次出现，双字更该被当成信号。
        assert!(counts["小雪"] > counts["小"]);
        // 停用字不进索引，也不该和相邻字拼出跨词二元组。
        assert!(!counts.contains_key("在"));
        assert!(!counts.contains_key("雪在"));
        assert!(!counts.contains_key("在钟"));
        // 代词同样不进索引，也不要拼出「他手」这种跨词二元组。
        let pronoun = memory_token_counts("他手怎么了");
        assert!(!pronoun.contains_key("他"));
        assert!(!pronoun.contains_key("他手"));
        assert!(pronoun.contains_key("手"));
    }

    fn recall_record(id: &str, text: &str, importance: u8) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            text: text.into(),
            importance,
            confidence: 0.9,
            updated_at_ms: current_time_ms(),
            ..Default::default()
        }
    }

    #[test]
    fn bm25_prefers_rare_term_over_frequent_one() {
        // 「旅店」出现在 4 条里，「Seraphina」只出现在 1 条。
        // 旧口径是「命中词数 / 查询词数」，两者都只算命中 1 个词，拉不开差距；
        // BM25 用 idf 把稀有词顶上去。
        let records = vec![
            recall_record("a", "旅店今天来了三个客人", 20),
            recall_record("b", "旅店的炉火一直烧着", 20),
            recall_record("c", "旅店老板说雪要下三天", 20),
            recall_record("d", "旅店后院的柴房堆满了木头", 20),
            recall_record("e", "Seraphina 答应过春天前还清酒钱", 20),
        ];
        let hits = rank_memory_records(records, "Seraphina 旅店", None, 5);
        assert_eq!(hits[0].record.id, "e", "稀有词应该压过高频词");
        assert_eq!(hits[0].reason, "关键词");
    }

    #[test]
    fn bm25_penalizes_longer_documents_at_equal_term_frequency() {
        let records = vec![
            recall_record("short", "北边的路封了", 50),
            recall_record(
                "long",
                "北边的路封了，旅店里的客人都走不了，柴火快烧完，明天还得去镇上买盐和面粉",
                50,
            ),
        ];
        let hits = rank_memory_records(records, "北边", None, 2);
        assert_eq!(
            hits[0].record.id, "short",
            "同样命中一次，长文档该被长度归一再压下去"
        );
    }

    #[test]
    fn recall_skips_archived_and_expired_records() {
        let now = current_time_ms();
        let mut archived = recall_record("archived", "北边的路被雪封了", 100);
        archived.status = dimworld_domain::MemoryStatus::Archived;
        let mut expired = recall_record("expired", "北边的路暂时封了", 100);
        expired.valid_from_ms = Some(now.saturating_sub(10_000));
        expired.valid_to_ms = Some(now.saturating_sub(5_000));
        let mut future = recall_record("future", "北边的路明天才封", 100);
        future.valid_from_ms = Some(now + 60_000);
        let active = recall_record("active", "北边的路今晚封了", 40);
        let hits = rank_memory_records(vec![archived, expired, future, active], "北边", None, 10);
        let ids: Vec<&str> = hits.iter().map(|hit| hit.record.id.as_str()).collect();
        assert_eq!(ids, vec!["active"]);
    }

    #[test]
    fn semantic_scores_promote_records_without_keyword_overlap() {
        let records = vec![
            recall_record("mine", "掌柜把铜钥匙藏在柜台下面的暗格里", 20),
            recall_record("filler", "门外积雪已经没过脚踝", 80),
        ];
        let mut scores = std::collections::HashMap::new();
        scores.insert("mine".to_string(), 0.8);
        let hits =
            rank_memory_records_with_semantics(records, "怎么打开地窖", None, 2, None, &scores);
        assert_eq!(hits[0].record.id, "mine");
        assert_eq!(hits[0].reason, "语义");
        assert!(hits[0].score > 0.49, "语义命中应落在命中分数带");
        assert_eq!(hits[1].reason, "重要/最近");
        assert!(hits[1].score <= 0.49);
    }

    #[test]
    fn semantic_score_below_threshold_and_keyword_merge_are_handled() {
        let records = vec![recall_record("clock", "钟楼每天黄昏敲钟", 50)];
        let mut weak = std::collections::HashMap::new();
        weak.insert("clock".to_string(), 0.29);
        let hits =
            rank_memory_records_with_semantics(records.clone(), "月亮", None, 1, None, &weak);
        assert_ne!(hits[0].reason, "语义");
        assert!(hits[0].score <= 0.49, "低于阈值的语义分不进入命中组");

        let mut scores = std::collections::HashMap::new();
        scores.insert("clock".to_string(), 0.6);
        let hits = rank_memory_records_with_semantics(records, "钟楼", None, 1, None, &scores);
        assert_eq!(hits[0].reason, "关键词+语义");
        assert!(hits[0].score > 0.9);
    }

    #[test]
    fn recall_falls_back_to_importance_when_nothing_matches() {
        let records = vec![
            recall_record("vip", "旅店从不给陌生人赊账", 100),
            recall_record("filler", "院子里的雪积到膝盖", 10),
        ];
        // 「月亮」两个字和两条记忆都没有交集，走兜底分支。
        let hits = rank_memory_records(records, "月亮", None, 2);
        assert_eq!(hits[0].record.id, "vip", "没有关键词命中时按重要性兜底");
        assert!(hits.iter().all(|hit| hit.reason != "关键词"));
        assert!(
            hits.iter().all(|hit| hit.score <= 0.49),
            "兜底组必须落在 0.49 以下，不能被误判成命中"
        );
    }

    /// 改动前的分词：不分停用字、不记词频。
    fn legacy_tokens(text: &str) -> std::collections::HashSet<String> {
        let lower = text.to_lowercase();
        let mut out = std::collections::HashSet::new();
        for word in lower.split(|ch: char| !ch.is_alphanumeric()) {
            if !word.is_empty() {
                out.insert(word.to_string());
            }
        }
        let chars: Vec<char> = lower.chars().collect();
        for ch in &chars {
            if is_cjk(*ch) {
                out.insert(ch.to_string());
            }
        }
        for pair in chars.windows(2) {
            if pair.iter().all(|ch| is_cjk(*ch)) {
                out.insert(format!("{}{}", pair[0], pair[1]));
            }
        }
        out
    }

    /// 改动前的打分：交集比 + 三个结构特征线性相加。
    fn legacy_top_ids(records: &[MemoryRecord], query: &str, limit: usize) -> Vec<String> {
        let query_tokens = legacy_tokens(query);
        let now = current_time_ms();
        let mut scored: Vec<(String, f32)> = records
            .iter()
            .map(|record| {
                let tokens = legacy_tokens(&record.text);
                let overlap = if query_tokens.is_empty() {
                    0.0
                } else {
                    query_tokens.intersection(&tokens).count() as f32 / query_tokens.len() as f32
                };
                let age_days = now.saturating_sub(record.updated_at_ms) as f32 / 86_400_000.0;
                let recency = (1.0 - (age_days / 30.0)).clamp(0.0, 1.0);
                let importance = record.normalized_importance() as f32 / 100.0;
                let confidence = record.normalized_confidence();
                (
                    record.id.clone(),
                    0.40 * overlap + 0.25 * importance + 0.15 * recency + 0.12 * confidence,
                )
            })
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(limit).map(|(id, _)| id).collect()
    }

    #[test]
    fn bm25_beats_overlap_on_a_mixed_query_set() {
        // 20 条记忆 + 20 条查询，前十条含专有名词，后十条是代词/泛化问法。
        let records = vec![
            recall_record("m01", "Seraphina 是旅店的主人，三十岁上下，黑发", 60),
            recall_record("m02", "旅店地窖里存着三桶麦酒", 40),
            recall_record("m03", "Rowan 是常驻旅店的吟游诗人，随身带一把旧鲁特琴", 50),
            recall_record("m04", "北境的冬天会持续五个月，路上积雪齐腰", 30),
            recall_record("m05", "Seraphina 答应过春天前还清欠磨坊主的钱", 70),
            recall_record("m06", "钟楼的钥匙由老神父保管", 40),
            recall_record("m07", "旅店后院有一口井，井水冬暖夏凉", 20),
            recall_record("m08", "Rowan 右手小指缺了一截，是年轻时被琴弦割断的", 30),
            recall_record("m09", "镇上的集市每七天开一次，在钟楼广场", 25),
            recall_record("m10", "Seraphina 不喜欢别人打听她手臂上的旧伤", 65),
            recall_record("m11", "旅店二楼有六间客房，靠街的三间冬天漏风", 20),
            recall_record("m12", "老神父养了一只三条腿的猫，叫灰斑", 15),
            recall_record("m13", "磨坊主姓法尔，性子刻薄，收账时从不宽限", 35),
            recall_record("m14", "旅店的招牌是一盏铁皮灯笼，从不开火", 20),
            recall_record("m15", "Rowan 每晚在壁炉边唱同一首关于雪原的旧歌", 30),
            recall_record("m16", "北境的领主三年没来过这个镇子", 40),
            recall_record("m17", "Seraphina 的围裙口袋里总揣着一把短刀", 55),
            recall_record("m18", "地窖的木门受潮变形，要用肩膀顶才开得动", 15),
            recall_record("m19", "集市上用银币，铜币只在小铺里流通", 20),
            recall_record("m20", "雪原深处有座废弃的哨塔，据说是上一场战争留下的", 25),
        ];
        // 每条查询给出「首选答案 + 也算对的候选」。有些记忆本来就互为正确答案，
        // 比如 m01 和 m17 都在讲 Seraphina 是谁，picking 哪条不该算错。
        let cases: [(&str, &[&str]); 20] = [
            ("Seraphina 是谁", &["m01", "m17", "m10"]),
            ("Rowan 的琴", &["m03", "m08"]),
            ("钟楼钥匙在谁手上", &["m06"]),
            ("法尔这个人", &["m13"]),
            ("灰斑", &["m12"]),
            ("鲁特琴", &["m03"]),
            ("地窖的门怎么开", &["m18", "m02"]),
            ("哨塔", &["m20"]),
            ("铁皮灯笼", &["m14"]),
            ("银币", &["m19"]),
            ("她答应过什么", &["m05"]),
            ("谁欠了钱", &["m05"]),
            ("冬天的雪会下多久", &["m04"]),
            ("客栈里有几间房", &["m11"]),
            ("那只猫叫什么", &["m12"]),
            ("他手怎么了", &["m08"]),
            ("领主", &["m16"]),
            ("井水", &["m07"]),
            ("集市多久一次", &["m09"]),
            ("围裙", &["m17"]),
        ];

        let mut new_top1 = 0;
        let mut new_hit3 = 0;
        let mut old_top1 = 0;
        let mut old_hit3 = 0;
        let mut diffs = Vec::new();
        for (query, accepted) in cases {
            let new_ids: Vec<String> = rank_memory_records(records.clone(), query, None, 3)
                .into_iter()
                .map(|hit| hit.record.id)
                .collect();
            let old_ids = legacy_top_ids(&records, query, 3);
            let preferred = accepted[0];
            if new_ids.first().map(String::as_str) == Some(preferred) {
                new_top1 += 1;
            }
            if old_ids.first().map(String::as_str) == Some(preferred) {
                old_top1 += 1;
            }
            if new_ids.iter().any(|id| id == preferred) {
                new_hit3 += 1;
            }
            if old_ids.iter().any(|id| id == preferred) {
                old_hit3 += 1;
            }
            if !new_ids.iter().any(|id| id == preferred) {
                diffs.push(format!(
                    "前三未命中：{query} → 期望 {preferred}，新前三 {:?}，旧前三 {:?}",
                    new_ids, old_ids
                ));
            } else if new_ids.first().map(String::as_str) != Some(preferred) {
                diffs.push(format!(
                    "top1 让位：{query} → 首选 {preferred}，新前三 {:?}",
                    new_ids
                ));
            }
        }
        println!(
            "top1 首选命中：旧 {old_top1}/20，新 {new_top1}/20；top3 首选命中：旧 {old_hit3}/20，新 {new_hit3}/20"
        );
        for line in &diffs {
            println!("  前三未命中：{line}");
        }
        // 真正决定注入质量的是前六条里有没有答案（每个 scope 取 6 条），
        // top1 只是参考：语料里本来就存在互为正确答案的条目。
        assert!(
            new_hit3 > old_hit3,
            "top3 必须严格优于旧口径：旧 {old_hit3}，新 {new_hit3}"
        );
    }

    #[test]
    fn newer_revision_suppresses_older_contradiction() {
        let mut old = recall_record("old", "沈照微信任沈砚之", 60);
        old.subject = Some("character:shen".into());
        old.kind = MemoryKind::Relationship;
        old.updated_at_ms = current_time_ms().saturating_sub(3_600_000);
        let mut new = recall_record("new", "沈照微不再信任沈砚之", 60);
        new.subject = Some("character:shen".into());
        new.kind = MemoryKind::Relationship;
        new.updated_at_ms = current_time_ms();
        let hits = rank_memory_records(vec![old, new], "沈照微 信任 沈砚之", None, 6);
        let ids: Vec<&str> = hits.iter().map(|hit| hit.record.id.as_str()).collect();
        assert!(ids.contains(&"new"));
        assert!(
            !ids.contains(&"old"),
            "同主体同类型的旧事实应让位给更新版本：{ids:?}"
        );
    }

    #[test]
    fn perspective_boosts_character_related_memory_within_band() {
        let mut mine = recall_record("mine", "她记得钟楼的钥匙在神父手里", 50);
        mine.subject = Some("character:shen".into());
        let other = recall_record("other", "钟楼的钥匙挂在门房墙上", 50);
        let perspective = RecallPerspective {
            viewer_id: "shen".into(),
            viewer_name: "沈照微".into(),
        };
        let plain = rank_memory_records(vec![mine.clone(), other.clone()], "钟楼钥匙", None, 6);
        let biased =
            rank_memory_records_for(vec![mine, other], "钟楼钥匙", None, 6, Some(&perspective));
        let plain_mine = plain
            .iter()
            .find(|hit| hit.record.id == "mine")
            .expect("mine");
        let biased_mine = biased
            .iter()
            .find(|hit| hit.record.id == "mine")
            .expect("mine");
        assert!(biased_mine.score > plain_mine.score);
        assert!(biased_mine.reason.contains("视角"));
        assert_eq!(biased[0].record.id, "mine");
    }

    #[test]
    fn semantic_hits_merge_dedupes_and_blend_scores() {
        let lexical = rank_memory_records(
            vec![recall_record("a", "旅店二楼有六间客房", 60)],
            "客房",
            None,
            6,
        );
        let make_hit = |id: &str, text: &str, score: f32| MemoryHit {
            record: recall_record(id, text, 50),
            score,
            reason: "语义".into(),
        };
        let merged = merge_semantic_hits(
            lexical,
            vec![
                make_hit("dup", "旅店二楼一共有六间客房", semantic_hit_score(0.92)),
                make_hit("sem", "地窖里藏着三桶麦酒", semantic_hit_score(0.8)),
                make_hit("low", "门口的雪很深", semantic_hit_score(0.1)),
            ],
            6,
        );
        let ids: Vec<&str> = merged.iter().map(|hit| hit.record.id.as_str()).collect();
        assert_eq!(
            ids.iter().filter(|id| **id == "a" || **id == "dup").count(),
            1
        );
        assert!(ids.contains(&"a"), "保留关键词命中的原始记录");
        assert!(ids.contains(&"sem"));
        let a = merged.iter().find(|hit| hit.record.id == "a").expect("a");
        assert!(a.reason.contains("+语义"));
        assert!(merged[0].score >= merged[1].score);
        assert!(merged.iter().all(|hit| hit.score <= 1.0));
    }
}
