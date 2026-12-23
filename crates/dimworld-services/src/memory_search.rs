//! 向量召回、余弦相似度、文本切片与安全 ID。

use super::*;

pub fn search_index(index: &VectorIndex, query: &[f32], top_k: usize) -> Vec<VectorHit> {
    let top_k = top_k.max(1);
    if query.is_empty() || index.entries.is_empty() {
        return Vec::new();
    }
    let query_norm = query.iter().map(|v| v * v).sum::<f32>().sqrt();
    if query_norm <= 0.0 {
        return Vec::new();
    }
    // 只对 (分数, 下标) 打分，选出 top_k 之后才 clone 真正要返回的文本与
    // metadata；旧实现给所有 score > 0 的条目都 clone 一份再截断，索引大时
    // 一次召回会白白复制几千条文本。
    let mut scored: Vec<(f32, usize)> = index
        .entries
        .iter()
        .enumerate()
        .filter_map(|(position, entry)| {
            if entry.vector.len() != query.len() {
                return None;
            }
            let score = cosine_with_query_norm(&entry.vector, query, query_norm);
            (score > 0.0).then_some((score, position))
        })
        .collect();
    let keep = top_k.min(scored.len());
    if keep == 0 {
        return Vec::new();
    }
    let by_score = |a: &(f32, usize), b: &(f32, usize)| a.0.total_cmp(&b.0);
    let split = scored.len() - keep;
    if split > 0 {
        scored.select_nth_unstable_by(split, by_score);
        scored.drain(..split);
    }
    scored.sort_unstable_by(|a, b| by_score(b, a));
    scored
        .into_iter()
        .map(|(score, position)| {
            let entry = &index.entries[position];
            VectorHit {
                id: entry.id.clone(),
                text: entry.text.clone(),
                score,
                metadata: entry.metadata.clone(),
            }
        })
        .collect()
}

/// 已知查询向量范数时的余弦：省掉对查询的重复平方和。
fn cosine_with_query_norm(a: &[f32], b: &[f32], query_norm: f32) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
    }
    if na <= 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * query_norm)
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= 0.0 || nb <= 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// 把长消息切成可索引的小段；保留段落边界，超长段再按字符切。
pub fn chunk_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(32);
    let mut chunks = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() {
            continue;
        }
        if paragraph.chars().count() <= max_chars {
            chunks.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        // 用计数器而不是每 push 一个字符就 `current.chars().count()` 重数整段：
        // 旧写法对长段落是 O(段落长度²)，而自动向量索引每轮都会跑这个函数。
        let mut current_chars = 0usize;
        for ch in paragraph.chars() {
            current.push(ch);
            current_chars += 1;
            if current_chars >= max_chars {
                chunks.push(current.trim().to_string());
                current.clear();
                current_chars = 0;
            }
        }
        if !current.trim().is_empty() {
            chunks.push(current.trim().to_string());
        }
    }
    chunks
}

pub(crate) fn safe_id(input: &str) -> String {
    // 已经不包含危险字符、长度合规的 ID 原样保留，避免影响现有数据路径；
    // 一旦发生字符替换、裁剪或空白变化，就追加输入原文的稳定哈希，防止
    // "a/b"、"a b"、"ab" 这类不同 ID 被清洗到同一个目录或文件。
    let bytes = input.as_bytes();
    let is_plain = !input.is_empty()
        && bytes.len() <= 64
        && input
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_')
        && input != "."
        && input != "..";
    if is_plain {
        return input.to_string();
    }

    let trimmed = input.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    // `String::truncate` 要求字节位置落在字符边界上：CJK 字符算 alphanumeric，
    // 长中文 id 直接 truncate(64) 可能停在多字节字符中间而 panic。
    if out.len() > 64 {
        let mut cut = 64;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    let trimmed_out = out.trim_matches('_').to_string();
    let prefix = if trimmed_out.is_empty() {
        "id"
    } else {
        trimmed_out.as_str()
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{prefix}-{hash:016x}")
}
