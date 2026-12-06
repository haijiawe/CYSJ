//! 记忆召回的算法部分：分词、BM25、打分与排序。
//!
//! 不碰 `ApiState`、不读文件、不发请求：输入是记录和查询串，输出是排好序的
//! 命中。单独成文件是为了让召回口径能被单测直接盯住，也让路由文件回归「只
//! 做 HTTP」。

use dimworld_domain::{MemoryHit, MemoryKind, MemoryRecord};
use dimworld_store::current_time_ms;
/// 把一组记忆按关键词、重要性、新鲜度排序；没有 embedding 也能跑。
pub(crate) fn rank_memory_records(
    records: Vec<MemoryRecord>,
    query: &str,
    subject: Option<&str>,
    limit: usize,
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
            // 命中与不命中分两个分数带：命中组落在 0.5～1.0，兜底组落在 0～0.49。
            // 否则一条 importance=100 的无关记忆会盖过真正被查到的记录，
            // 而「按重要性兜底」只在一条都没命中时才该生效。
            if matched && best > 0.0 && bm25 > 0.0 {
                // 关键词命中时让 BM25 主导：三项里只有它对查询有感知。
                let base =
                    0.72 * (bm25 / best) + 0.18 * importance + 0.10 * recency + summary_bonus;
                MemoryHit {
                    record,
                    score: (0.5 + 0.5 * base).min(1.0),
                    reason: "关键词".into(),
                }
            } else {
                let base = 0.55 * importance + 0.30 * recency + 0.15 * confidence;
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
                    reason: reason.into(),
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

fn is_cjk(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// 带词频的分词。中文：二元组权重 1.0、单字权重 0.5；英文/数字按词。
///
/// 单字保留半权是折中：纯二元组查不到「雪」（它只出现在「下雪」里），
/// 纯单字又会让「我」「你」这类高频字主导排序。
fn memory_token_counts(text: &str) -> std::collections::HashMap<String, f32> {
    let mut out: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
    let mut word = String::new();
    let mut prev_cjk: Option<char> = None;
    for ch in text.to_lowercase().chars() {
        if is_cjk(ch) {
            if !word.is_empty() {
                *out.entry(std::mem::take(&mut word)).or_insert(0.0) += 1.0;
            }
            if CJK_STOP_CHARS.contains(ch) {
                prev_cjk = None;
                continue;
            }
            // 单字半权再降到 0.2：中文单字歧义大（「三」既是「三条腿」也是「三十岁」），
            // 但它又是「客栈」对「客房」这类同义改写之间唯一的桥，不能直接丢。
            *out.entry(ch.to_string()).or_insert(0.0) += 0.2;
            if let Some(prev) = prev_cjk {
                *out.entry(format!("{prev}{ch}")).or_insert(0.0) += 1.0;
            }
            prev_cjk = Some(ch);
        } else {
            prev_cjk = None;
            if ch.is_alphanumeric() {
                word.push(ch);
            } else if !word.is_empty() {
                *out.entry(std::mem::take(&mut word)).or_insert(0.0) += 1.0;
            }
        }
    }
    if !word.is_empty() {
        *out.entry(word).or_insert(0.0) += 1.0;
    }
    out
}

/// `k1` 控制词频饱和（出现 5 次不等于相关 5 倍），`b` 控制长度归一。
const BM25_K1: f32 = 1.2;
const BM25_B: f32 = 0.75;

/// 提问噪声词：在查询里不构成相关性，在记忆里出现也只是顺带提到。
///
/// 「法尔这个人」如果留着「这个」，它会因为在语料里只出现一次而拿到
/// 和「法尔」一样高的 idf——这正是 BM25 用在高 idf 短查询上的典型误召回。
const QUERY_NOISE_WORDS: &[&str] = &[
    "什么",
    "怎么",
    "怎样",
    "怎么样",
    "哪个",
    "哪些",
    "哪里",
    "哪儿",
    "多少",
    "多久",
    "几个",
    "几天",
    "几次",
    "为什么",
    "是不是",
    "有没有",
    "这个",
    "那个",
    "这些",
    "那些",
    "一个",
    "一下",
    "我们",
    "你们",
    "他们",
    "她们",
    "它们",
    "自己",
    "可以",
    "因为",
    "所以",
    "但是",
    "如果",
    "然后",
    "还是",
    "就是",
    "不是",
    "没有",
    "已经",
    "正在",
    "现在",
    "时候",
    "东西",
    "事情",
];

/// 单字疑问词，直接换成空格（顺带打断二元组）。
const QUERY_NOISE_CHARS: &str = "谁什么哪怎";

/// 查询侧分词，比文档侧多一步：剔除提问噪声词。
///
/// 单字不能丢。「客栈里有几间房」和记忆里的「六间客房」只共享「间」「房」
/// 这两个单字——中文里同义改写极常见，单字是唯一的弱桥。
fn query_token_counts(text: &str) -> std::collections::HashMap<String, f32> {
    let mut cleaned = text.to_lowercase();
    for word in QUERY_NOISE_WORDS {
        cleaned = cleaned.replace(word, " ");
    }
    let cleaned: String = cleaned
        .chars()
        .map(|ch| {
            if QUERY_NOISE_CHARS.contains(ch) {
                ' '
            } else {
                ch
            }
        })
        .collect();
    memory_token_counts(&cleaned)
}

/// BM25 打分。
///
/// 和原来的「交集 / 查询词数」相比，三项都变了：
/// - `idf`：出现在 1 条记忆里的「Seraphina」权重远高于出现在 8 条里的「旅店」；
/// - `tf`：同一条记忆里反复出现同一个词，相关度上升但会饱和；
/// - 长度归一：长记忆天然容易撞词，按平均长度的比例把它的优势压下去。
///
/// 语料只有几十条（每个 scope 单独算），`N` 小，idf 的区分度有限但方向是对的。
fn bm25_scores(
    docs: &[std::collections::HashMap<String, f32>],
    query: &std::collections::HashMap<String, f32>,
) -> Vec<f32> {
    if docs.is_empty() || query.is_empty() {
        return vec![0.0; docs.len()];
    }
    let total = docs.len() as f32;
    let lengths: Vec<f32> = docs.iter().map(|doc| doc.values().sum()).collect();
    let avg_len = (lengths.iter().sum::<f32>() / total).max(1.0);

    // 只统计查询里出现过的词，不必给整个语料建倒排。
    let mut df: std::collections::HashMap<&str, f32> = std::collections::HashMap::new();
    for doc in docs {
        for term in doc.keys() {
            if query.contains_key(term) {
                *df.entry(term.as_str()).or_insert(0.0) += 1.0;
            }
        }
    }

    docs.iter()
        .enumerate()
        .map(|(i, doc)| {
            let norm = BM25_K1 * (1.0 - BM25_B + BM25_B * lengths[i] / avg_len);
            let mut score = 0.0;
            for (term, query_tf) in query {
                let Some(tf) = doc.get(term) else { continue };
                let matched = df.get(term.as_str()).copied().unwrap_or(0.0);
                let idf = (1.0 + (total - matched + 0.5) / (matched + 0.5)).ln();
                // 查询词重复出现不再加权：短查询里重复一次不代表更重要。
                let weight = query_tf.min(1.0);
                score += idf * (tf * (BM25_K1 + 1.0)) / (tf + norm) * weight;
            }
            score
        })
        .collect()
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
}
