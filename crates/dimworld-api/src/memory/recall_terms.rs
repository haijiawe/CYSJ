//! 记忆召回的分词、BM25、修订抑制与视角加权。

use super::*;

pub(crate) fn is_cjk(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// 带词频的分词。中文：二元组权重 1.0、单字权重 0.5；英文/数字按词。
///
/// 单字保留半权是折中：纯二元组查不到「雪」（它只出现在「下雪」里），
/// 纯单字又会让「我」「你」这类高频字主导排序。
pub(crate) fn memory_token_counts(text: &str) -> std::collections::HashMap<String, f32> {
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
pub(crate) fn query_token_counts(text: &str) -> std::collections::HashMap<String, f32> {
    let mut cleaned = text.to_lowercase();
    for word in QUERY_NOISE_WORDS {
        // 短查询里大部分噪声词并不存在；先 contains 再 replace，避免每次都
        // 分配一份新字符串。
        if cleaned.contains(word) {
            cleaned = cleaned.replace(word, " ");
        }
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
pub(crate) fn bm25_scores(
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
/// 过滤语料噪声（空白、标点）后的字符二元组集合；短文本返回单字集合。
pub(crate) fn revision_grams(text: &str) -> std::collections::HashSet<(char, char)> {
    let chars: Vec<char> = text
        .chars()
        .filter(|ch| {
            !ch.is_whitespace()
                && !ch.is_ascii_punctuation()
                && !"，。！？；：、（）《》“”‘’…—".contains(*ch)
        })
        .collect();
    chars.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

/// 两条记忆文本的近似度：字符二元组 Jaccard。短文本只认完全相等。
pub(crate) fn memory_revision_similarity(left: &str, right: &str) -> f32 {
    let left_trim = left.trim();
    let right_trim = right.trim();
    if left_trim == right_trim {
        return 1.0;
    }
    if left_trim.chars().count() < 4 || right_trim.chars().count() < 4 {
        return 0.0;
    }
    let left_grams = revision_grams(left_trim);
    let right_grams = revision_grams(right_trim);
    if left_grams.is_empty() || right_grams.is_empty() {
        return 0.0;
    }
    let shared = left_grams.intersection(&right_grams).count();
    let union = left_grams.union(&right_grams).count();
    shared as f32 / union as f32
}

/// 同一 subject/kind 下，较新的记录若与较旧记录高度相似，视为对旧事实的改写
/// 或否定（如“信任”→“不再信任”），旧记录不再参与召回。返回结果保持原顺序。
/// suppress_older_revisions 的预计算指纹：同一条候选只建一次 gram 集合，
/// 避免在两两比较的循环里反复分配 HashSet。
pub(crate) struct RevisionFingerprint {
    trimmed: String,
    chars: usize,
    grams: std::collections::HashSet<(char, char)>,
}

pub(crate) fn revision_fingerprint(text: &str) -> RevisionFingerprint {
    let trimmed = text.trim();
    let chars = trimmed.chars().count();
    let grams = if chars < 4 {
        std::collections::HashSet::new()
    } else {
        revision_grams(trimmed)
    };
    RevisionFingerprint {
        trimmed: trimmed.to_string(),
        chars,
        grams,
    }
}

/// 与 `memory_revision_similarity` 同一套判定（文本相等 1.0、短文本非相等 0.0、
/// 否则字符二元组 Jaccard），但吃预计算指纹。
pub(crate) fn revision_similarity_with(
    left: &RevisionFingerprint,
    right: &RevisionFingerprint,
) -> f32 {
    if left.trimmed == right.trimmed {
        return 1.0;
    }
    if left.chars < 4 || right.chars < 4 {
        return 0.0;
    }
    if left.grams.is_empty() || right.grams.is_empty() {
        return 0.0;
    }
    let shared = left.grams.intersection(&right.grams).count();
    let union = left.grams.union(&right.grams).count();
    shared as f32 / union as f32
}

pub(crate) fn suppress_older_revisions(candidates: Vec<MemoryRecord>) -> Vec<MemoryRecord> {
    if candidates.len() < 2 {
        return candidates;
    }
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        candidates[b]
            .updated_at_ms
            .cmp(&candidates[a].updated_at_ms)
            .then_with(|| b.cmp(&a))
    });
    // gram 集合每条候选只算一次；记录放进 Option 槽位，被压掉的直接置 None、
    // 保留的用下标引用，不再为每条候选 clone 一份 MemoryRecord。
    let fingerprints: Vec<RevisionFingerprint> = candidates
        .iter()
        .map(|record| revision_fingerprint(&record.text))
        .collect();
    let mut slots: Vec<Option<MemoryRecord>> = candidates.into_iter().map(Some).collect();
    let mut kept: Vec<usize> = Vec::new();
    for index in order {
        let Some(record) = slots[index].as_ref() else {
            continue;
        };
        let shadowed = kept.iter().any(|&newer_index| {
            let Some(newer) = slots[newer_index].as_ref() else {
                return false;
            };
            newer.scope == record.scope
                && newer.subject == record.subject
                && newer.kind == record.kind
                && revision_similarity_with(&fingerprints[newer_index], &fingerprints[index])
                    >= 0.55
        });
        if shadowed {
            slots[index] = None;
        } else {
            kept.push(index);
        }
    }
    kept.sort_unstable();
    kept.into_iter()
        .filter_map(|index| slots[index].take())
        .collect()
}

/// 记忆是否和当前角色直接相关：主体是本人，或正文提到角色名。
pub(crate) fn viewer_related_memory(record: &MemoryRecord, view: &RecallPerspective) -> bool {
    let viewer_id = view.viewer_id.trim();
    if !viewer_id.is_empty() {
        let scoped = format!("character:{viewer_id}");
        if let Some(subject) = record.subject.as_deref() {
            let subject = subject.trim();
            if subject == viewer_id || subject == scoped || subject.contains(viewer_id) {
                return true;
            }
        }
    }
    let viewer_name = view.viewer_name.trim();
    !viewer_name.is_empty() && viewer_name.chars().count() >= 2 && record.text.contains(viewer_name)
}
