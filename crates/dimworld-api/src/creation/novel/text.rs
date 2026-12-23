//! 小说文本的章节拆分、摘要与相似度量工具。

use super::*;

pub(super) fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn sha256_hex(text: &str) -> String {
    sha256_hex_bytes(text.as_bytes())
}

pub(super) fn chapter_preview(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut preview: String = flat.chars().take(limit).collect();
    if flat.chars().count() > limit {
        preview.push('…');
    }
    preview
}

pub(super) fn dialogue_ratio(text: &str) -> f64 {
    let mut inside = false;
    let mut quoted = 0usize;
    let mut total = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total += 1;
        match ch {
            '“' => {
                inside = true;
                quoted += 1;
            }
            '”' => {
                if inside {
                    quoted += 1;
                }
                inside = false;
            }
            '"' => {
                inside = !inside;
                quoted += 1;
            }
            _ => {
                if inside {
                    quoted += 1;
                }
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        (quoted as f64 * 100.0 / total as f64).round() / 100.0
    }
}

pub(super) fn is_chapter_heading(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 48 {
        return false;
    }
    if trimmed.starts_with('#') {
        return !trimmed.trim_start_matches('#').trim().is_empty();
    }
    if !(trimmed.starts_with('第') || trimmed.starts_with('卷')) {
        return false;
    }
    if trimmed.contains('。') || trimmed.contains('！') || trimmed.contains('？') {
        return false;
    }
    let chars = trimmed.chars().count();
    chars <= 32
        && (trimmed.contains('章')
            || trimmed.contains('回')
            || trimmed.contains('节')
            || trimmed.contains('卷')
            || trimmed.contains('部'))
}

pub(super) fn clean_chapter_heading(line: &str) -> String {
    let trimmed = line.trim().trim_start_matches('#').trim();
    if trimmed.is_empty() {
        "未命名章节".to_string()
    } else {
        trimmed.chars().take(80).collect()
    }
}

pub(super) fn split_whole_book(text: &str) -> Vec<(String, String)> {
    let mut raw: Vec<(String, String)> = Vec::new();
    let mut current_title: Option<String> = None;
    let mut buf = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if is_chapter_heading(trimmed) {
            if !buf.trim().is_empty() {
                let title = current_title.take().unwrap_or_else(|| "序章".to_string());
                raw.push((title, buf.trim().to_string()));
                buf.clear();
            }
            current_title = Some(clean_chapter_heading(trimmed));
            buf.push_str(line.trim_end());
            buf.push('\n');
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if !buf.trim().is_empty() {
        let title = current_title.take().unwrap_or_else(|| "正文".to_string());
        raw.push((title, buf.trim().to_string()));
    }
    if raw.is_empty() {
        raw.push(("正文".to_string(), text.trim().to_string()));
    }
    let mut out = Vec::new();
    for (title, body) in raw {
        let chunks = split_long_text(&body, MAX_CHAPTER_CHARS);
        let count = chunks.len();
        for (index, chunk) in chunks.into_iter().enumerate() {
            let chapter_title = if count == 1 {
                title.clone()
            } else {
                format!("{}（{}/{}）", title, index + 1, count)
            };
            out.push((chapter_title, chunk));
        }
    }
    out
}

pub(super) fn split_long_text(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    for line in text.lines() {
        let line_chars = line.chars().count();
        if line_chars > limit {
            let chars: Vec<char> = line.chars().collect();
            let mut start = 0;
            if !current.trim().is_empty() {
                let room = limit.saturating_sub(current_chars + 1);
                if room > 0 {
                    let take = room.min(chars.len());
                    current.push('\n');
                    current.extend(chars[..take].iter().copied());
                    start = take;
                }
                out.push(current.trim().to_string());
                current.clear();
                current_chars = 0;
            }
            while start < chars.len() {
                let end = (start + limit).min(chars.len());
                out.push(chars[start..end].iter().collect());
                start = end;
            }
            continue;
        }
        let extra = if current.is_empty() {
            line_chars
        } else {
            line_chars + 1
        };
        if current_chars + extra > limit && !current.trim().is_empty() {
            out.push(current.trim().to_string());
            current.clear();
            current_chars = 0;
        }
        if !current.is_empty() {
            current.push('\n');
            current_chars += 1;
        }
        current.push_str(line);
        current_chars += line_chars;
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    if out.is_empty() {
        out.push(text.trim().chars().take(limit).collect());
    }
    out
}
