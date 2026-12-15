// 从 coding/mod.rs 拆出：代码检索与符号匹配。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

pub(crate) fn search_code(
    workspace: &Workspace,
    root: &Path,
    mode: SearchMode,
    query: &str,
    limit: usize,
    case_sensitive: bool,
) -> Result<Value, ToolError> {
    let (files, mut truncated) = workspace.collect_files(root, 50_000)?;
    let reference_regex = if mode == SearchMode::References {
        let pattern = format!(r"\b{}\b", regex::escape(query));
        Some(
            regex::RegexBuilder::new(&pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|err| ToolError::InvalidArguments(format!("检索词无效: {err}")))?,
        )
    } else {
        None
    };
    let query_lower = query.to_lowercase();
    let mut matches = Vec::new();
    let mut files_scanned = 0usize;

    'files: for file in files {
        if files_scanned >= 50_000 {
            truncated = true;
            break;
        }
        let relative = workspace.display(&file);
        if relative.is_empty() {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&file) else {
            continue;
        };
        if metadata.len() > MAX_CODE_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        files_scanned += 1;
        for (line_index, line) in content.lines().enumerate() {
            let line_number = line_index + 1;
            match mode {
                SearchMode::Symbols => {
                    let Some((kind, symbol)) = match_symbol(line) else {
                        continue;
                    };
                    if !query.is_empty() {
                        let matches_query = if case_sensitive {
                            symbol.contains(query)
                        } else {
                            symbol.to_lowercase().contains(&query_lower)
                        };
                        if !matches_query {
                            continue;
                        }
                    }
                    let column = line.find(&symbol).map(|value| value + 1).unwrap_or(1);
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": column,
                        "kind": kind,
                        "symbol": symbol,
                        "signature": truncate_chars(line.trim(), 240),
                    }));
                }
                SearchMode::Definition => {
                    let Some((kind, symbol)) = match_symbol(line) else {
                        continue;
                    };
                    let is_match = if case_sensitive {
                        symbol == query
                    } else {
                        symbol.to_lowercase() == query_lower
                    };
                    if !is_match {
                        continue;
                    }
                    let column = line.find(&symbol).map(|value| value + 1).unwrap_or(1);
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": column,
                        "kind": kind,
                        "symbol": symbol,
                        "signature": truncate_chars(line.trim(), 240),
                    }));
                }
                SearchMode::References => {
                    let Some(regex) = reference_regex.as_ref() else {
                        continue;
                    };
                    let Some(found) = regex.find(line) else {
                        continue;
                    };
                    matches.push(json!({
                        "path": relative,
                        "line": line_number,
                        "column": found.start() + 1,
                        "text": truncate_chars(line.trim(), 300),
                    }));
                }
            }
            if matches.len() >= limit {
                truncated = true;
                break 'files;
            }
        }
    }

    Ok(json!({
        "mode": match mode {
            SearchMode::Symbols => "symbols",
            SearchMode::Definition => "definition",
            SearchMode::References => "references",
        },
        "query": query,
        "path": workspace.display(root),
        "count": matches.len(),
        "matches": matches,
        "files_scanned": files_scanned,
        "truncated": truncated,
    }))
}

pub(crate) fn match_symbol(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return None;
    }
    for (kind, regex) in symbol_patterns() {
        let Some(captures) = regex.captures(line) else {
            continue;
        };
        let symbol = captures.get(1)?.as_str().to_string();
        if symbol == "fn" {
            continue;
        }
        return Some(((*kind).to_string(), symbol));
    }
    for (fallback_kind, regex) in dynamic_symbol_patterns() {
        let Some(captures) = regex.captures(line) else {
            continue;
        };
        let symbol = captures.get(2)?.as_str().to_string();
        let kind = captures
            .get(1)
            .map(|value| value.as_str().to_string())
            .unwrap_or_else(|| (*fallback_kind).to_string());
        return Some((kind, symbol));
    }
    None
}

pub(crate) fn symbol_patterns() -> &'static [(&'static str, Regex)] {
    static CELL: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    CELL.get_or_init(|| {
        vec![
            (
                "fn",
                Regex::new(
                    r#"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+"[^"]*"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"#,
                )
                .expect("fn 正则"),
            ),
            (
                "struct",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("struct 正则"),
            ),
            (
                "enum",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("enum 正则"),
            ),
            (
                "trait",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?trait\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("trait 正则"),
            ),
            (
                "type",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?type\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("type 正则"),
            ),
            (
                "union",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?union\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("union 正则"),
            ),
            (
                "mod",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("mod 正则"),
            ),
            (
                "macro",
                Regex::new(r"^\s*macro_rules!\s+([A-Za-z_][A-Za-z0-9_]*)")
                    .expect("macro 正则"),
            ),
            (
                "const",
                Regex::new(
                    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("const 正则"),
            ),
        ]
    })
}

pub(crate) fn dynamic_symbol_patterns() -> &'static [(&'static str, Regex)] {
    static CELL: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    CELL.get_or_init(|| {
        vec![
            (
                "js",
                Regex::new(
                    r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(function|class|interface|type|enum)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
                )
                .expect("js 正则"),
            ),
            (
                "python",
                Regex::new(
                    r"^\s*(?:async\s+)?(def|class)\s+([A-Za-z_][A-Za-z0-9_]*)",
                )
                .expect("python 正则"),
            ),
        ]
    })
}
