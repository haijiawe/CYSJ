// 从 coding/mod.rs 拆出：代码大纲：Rust/JS/TS/Python/Go 的结构解析。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CodeSymbol {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) line: usize,
    pub(crate) column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) container: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CodeImport {
    pub(crate) module: String,
    pub(crate) line: usize,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct CodeOutline {
    pub(crate) language: String,
    pub(crate) lines: usize,
    pub(crate) parsed: bool,
    pub(crate) symbols: Vec<CodeSymbol>,
    pub(crate) imports: Vec<CodeImport>,
}

pub(crate) fn build_code_index(
    workspace: &Workspace,
    root: &Path,
    max_files: usize,
    max_symbols: usize,
) -> Result<Value, ToolError> {
    let (files, mut truncated) =
        workspace.collect_files(root, max_files.saturating_mul(3).max(1))?;
    let mut files_scanned = 0usize;
    let mut total_symbols = 0usize;
    let mut total_imports = 0usize;
    let mut languages = std::collections::BTreeMap::<String, usize>::new();
    let mut map = String::new();
    let mut entries = 0usize;

    for file in files {
        let Some(_language) = code_language(&file) else {
            continue;
        };
        if entries >= max_files {
            truncated = true;
            break;
        }
        let relative = workspace.display(&file);
        if relative.is_empty() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        if content.len() > MAX_CODE_FILE_BYTES as usize || content.contains('\0') {
            continue;
        }
        files_scanned += 1;
        let outline = parse_code_outline(&file, &content);
        *languages.entry(outline.language.clone()).or_default() += 1;
        entries += 1;
        total_symbols += outline.symbols.len();
        total_imports += outline.imports.len();
        if map.len() < 160_000 {
            map.push_str(&format!(
                "{} ({}, {} lines)\n",
                relative, outline.language, outline.lines
            ));
            for symbol in outline.symbols.iter().take(80) {
                let prefix = symbol
                    .container
                    .as_ref()
                    .map(|container| format!("{container}::"))
                    .unwrap_or_default();
                map.push_str(&format!(
                    "  {} {}{} @ {}\n",
                    symbol.kind, prefix, symbol.name, symbol.line
                ));
                if map.len() >= 160_000 {
                    truncated = true;
                    break;
                }
            }
            for import in outline.imports.iter().take(12) {
                map.push_str(&format!("  import {} @ {}\n", import.module, import.line));
                if map.len() >= 160_000 {
                    truncated = true;
                    break;
                }
            }
        } else {
            truncated = true;
            break;
        }
        if total_symbols >= max_symbols {
            truncated = true;
            break;
        }
    }

    Ok(json!({
        "mode": "map",
        "path": workspace.display(root),
        "files": entries,
        "files_scanned": files_scanned,
        "symbols": total_symbols,
        "imports": total_imports,
        "languages": languages,
        "map": map,
        "truncated": truncated,
    }))
}

pub(crate) async fn read_code_text(path: &Path) -> Result<String, ToolError> {
    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|err| ToolError::Failed(format!("读取代码文件失败: {err}")))?;
    if metadata.len() > MAX_CODE_FILE_BYTES {
        return Err(ToolError::InvalidArguments("文件超过 1MB 索引上限".into()));
    }
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|err| ToolError::Failed(format!("读取代码文件失败: {err}")))?;
    if bytes.contains(&0) {
        return Err(ToolError::InvalidArguments("不是 UTF-8 文本文件".into()));
    }
    String::from_utf8(bytes).map_err(|_| ToolError::InvalidArguments("文件不是 UTF-8".into()))
}

pub(crate) fn code_language(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    Some(match extension.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" | "pyi" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "scala" => "scala",
        "lua" => "lua",
        "sh" | "bash" | "zsh" => "shell",
        _ => return None,
    })
}

pub(crate) fn parse_code_outline(path: &Path, content: &str) -> CodeOutline {
    let language = code_language(path).unwrap_or("text");
    let mut outline = CodeOutline {
        language: language.to_string(),
        lines: content.lines().count(),
        parsed: false,
        symbols: Vec::new(),
        imports: Vec::new(),
    };
    match language {
        "rust" => {
            if let Some(parsed) = parse_rust_outline(content) {
                return parsed;
            }
        }
        "typescript" | "javascript" => parse_braced_outline(content, false, &mut outline),
        "python" => parse_python_outline(content, &mut outline),
        "go" => parse_go_outline(content, &mut outline),
        _ => {}
    }
    if outline.symbols.is_empty() {
        parse_generic_outline(content, &mut outline);
    }
    outline
}

pub(crate) fn parse_rust_outline(content: &str) -> Option<CodeOutline> {
    let file = syn::parse_file(content).ok()?;
    let mut outline = CodeOutline {
        language: "rust".into(),
        lines: content.lines().count(),
        parsed: true,
        symbols: Vec::new(),
        imports: Vec::new(),
    };
    walk_rust_items(&file.items, None, &mut outline);
    Some(outline)
}

pub(crate) fn walk_rust_items(
    items: &[syn::Item],
    container: Option<&str>,
    outline: &mut CodeOutline,
) {
    for item in items {
        match item {
            syn::Item::Fn(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.sig.ident.to_string(),
                "fn",
                item.span(),
                container,
            ),
            syn::Item::Struct(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "struct",
                item.span(),
                container,
            ),
            syn::Item::Enum(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "enum",
                item.span(),
                container,
            ),
            syn::Item::Trait(item) => {
                let name = item.ident.to_string();
                push_rust_symbol(&mut outline.symbols, &name, "trait", item.span(), container);
                for trait_item in &item.items {
                    if let syn::TraitItem::Fn(method) = trait_item {
                        push_rust_symbol(
                            &mut outline.symbols,
                            &method.sig.ident.to_string(),
                            "method",
                            method.span(),
                            Some(&name),
                        );
                    }
                }
            }
            syn::Item::Impl(item) => {
                let name = rust_type_name(&item.self_ty);
                for impl_item in &item.items {
                    match impl_item {
                        syn::ImplItem::Fn(method) => push_rust_symbol(
                            &mut outline.symbols,
                            &method.sig.ident.to_string(),
                            "method",
                            method.span(),
                            Some(&name),
                        ),
                        syn::ImplItem::Const(value) => push_rust_symbol(
                            &mut outline.symbols,
                            &value.ident.to_string(),
                            "const",
                            value.span(),
                            Some(&name),
                        ),
                        syn::ImplItem::Type(value) => push_rust_symbol(
                            &mut outline.symbols,
                            &value.ident.to_string(),
                            "type",
                            value.span(),
                            Some(&name),
                        ),
                        _ => {}
                    }
                }
            }
            syn::Item::Mod(item) => {
                let name = item.ident.to_string();
                if let Some((_, items)) = &item.content {
                    walk_rust_items(items, Some(&name), outline);
                } else {
                    push_rust_symbol(&mut outline.symbols, &name, "mod", item.span(), container);
                }
            }
            syn::Item::Type(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "type",
                item.span(),
                container,
            ),
            syn::Item::Union(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "union",
                item.span(),
                container,
            ),
            syn::Item::Const(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "const",
                item.span(),
                container,
            ),
            syn::Item::Static(item) => push_rust_symbol(
                &mut outline.symbols,
                &item.ident.to_string(),
                "static",
                item.span(),
                container,
            ),
            syn::Item::Macro(item) => {
                if let Some(ident) = &item.ident {
                    push_rust_symbol(
                        &mut outline.symbols,
                        &ident.to_string(),
                        "macro",
                        item.span(),
                        container,
                    );
                }
            }
            syn::Item::Use(item) => {
                let line = span_line(item.span());
                outline.imports.push(CodeImport {
                    module: item.tree.to_token_stream().to_string(),
                    line,
                });
            }
            syn::Item::ExternCrate(item) => {
                let line = span_line(item.span());
                outline.imports.push(CodeImport {
                    module: item.ident.to_string(),
                    line,
                });
            }
            _ => {}
        }
    }
}

pub(crate) fn push_rust_symbol(
    symbols: &mut Vec<CodeSymbol>,
    name: &str,
    kind: &str,
    span: Span,
    container: Option<&str>,
) {
    symbols.push(CodeSymbol {
        name: name.to_string(),
        kind: kind.to_string(),
        line: span_line(span),
        column: Some(span.start().column + 1),
        container: container.map(str::to_string),
    });
}

pub(crate) fn rust_type_name(ty: &syn::Type) -> String {
    if let syn::Type::Path(path) = ty
        && let Some(segment) = path.path.segments.last()
    {
        return segment.ident.to_string();
    }
    ty.to_token_stream().to_string()
}

pub(crate) fn span_line(span: Span) -> usize {
    span.start().line
}

pub(crate) fn parse_braced_outline(content: &str, _typescript: bool, outline: &mut CodeOutline) {
    let mut class_scope: Option<(String, usize)> = None;
    let mut brace_depth = 0usize;
    for (index, line) in content.lines().enumerate() {
        let line_number = index + 1;
        if let Some(module) = js_import_module(line) {
            outline.imports.push(CodeImport {
                module,
                line: line_number,
            });
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with('*') {
            if let Some((kind, name)) = js_definition(line) {
                if kind == "class" || kind == "interface" || kind == "enum" {
                    class_scope = Some((name.clone(), brace_depth));
                }
                outline.symbols.push(CodeSymbol {
                    name,
                    kind: kind.to_string(),
                    line: line_number,
                    column: line.find(trimmed).map(|value| value + 1),
                    container: None,
                });
            } else if let Some((name, _)) = class_scope.clone()
                && brace_depth > 0
                && let Some(method) = js_method(line)
            {
                outline.symbols.push(CodeSymbol {
                    name: method,
                    kind: "method".into(),
                    line: line_number,
                    column: line.find(trimmed).map(|value| value + 1),
                    container: Some(name),
                });
            }
        }
        brace_depth = brace_depth
            .saturating_add(line.matches('{').count())
            .saturating_sub(line.matches('}').count());
        if let Some((_, depth)) = &class_scope
            && brace_depth <= *depth
        {
            class_scope = None;
        }
    }
}

pub(crate) fn js_import_module(line: &str) -> Option<String> {
    let captures = js_import_re().captures(line)?;
    captures
        .get(1)
        .or_else(|| captures.get(2))
        .map(|value| value.as_str().to_string())
}

pub(crate) fn js_definition(line: &str) -> Option<(String, String)> {
    if let Some(captures) = js_definition_re().captures(line) {
        return Some((
            captures.get(1)?.as_str().to_string(),
            captures.get(2)?.as_str().to_string(),
        ));
    }
    let captures = js_arrow_re().captures(line)?;
    Some(("fn".into(), captures.get(1)?.as_str().to_string()))
}

pub(crate) fn js_method(line: &str) -> Option<String> {
    let captures = js_method_re().captures(line)?;
    let name = captures.get(1)?.as_str();
    if matches!(
        name,
        "if" | "for" | "while" | "switch" | "catch" | "function" | "constructor"
    ) {
        return None;
    }
    Some(name.to_string())
}

pub(crate) fn parse_python_outline(content: &str, outline: &mut CodeOutline) {
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (index, line) in content.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        while stack.last().is_some_and(|(level, _)| indent <= *level) {
            stack.pop();
        }
        if let Some(module) = python_import_module(trimmed) {
            outline.imports.push(CodeImport {
                module,
                line: line_number,
            });
        }
        if let Some((kind, name)) = python_definition(trimmed) {
            let container = stack
                .iter()
                .rev()
                .find(|(_, kind)| kind == "class" || kind == "fn")
                .map(|(_, name)| name.clone());
            outline.symbols.push(CodeSymbol {
                name: name.clone(),
                kind: kind.clone(),
                line: line_number,
                column: Some(indent + 1),
                container,
            });
            stack.push((indent, name));
        }
    }
}

pub(crate) fn python_import_module(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix("from ") {
        return rest.split_whitespace().next().map(str::to_string);
    }
    if let Some(rest) = line.strip_prefix("import ") {
        return Some(rest.split_whitespace().next()?.to_string());
    }
    None
}

pub(crate) fn python_definition(line: &str) -> Option<(String, String)> {
    let line = line.strip_prefix("async ").unwrap_or(line);
    for (prefix, kind) in [("def ", "fn"), ("class ", "class")] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let name = rest.split(['(', ':', ' ']).next()?.trim();
            if !name.is_empty() {
                return Some((kind.to_string(), name.to_string()));
            }
        }
    }
    None
}

pub(crate) fn parse_go_outline(content: &str, outline: &mut CodeOutline) {
    for (index, line) in content.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("func ") {
            let name = rest
                .trim_start_matches('(')
                .split(['(', ' '])
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                outline.symbols.push(CodeSymbol {
                    name: name.to_string(),
                    kind: "fn".into(),
                    line: line_number,
                    column: line.find(name).map(|value| value + 1),
                    container: None,
                });
            }
        } else if let Some(rest) = trimmed.strip_prefix("type ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            if !name.is_empty() {
                outline.symbols.push(CodeSymbol {
                    name: name.to_string(),
                    kind: "type".into(),
                    line: line_number,
                    column: line.find(name).map(|value| value + 1),
                    container: None,
                });
            }
        } else if let Some(rest) = trimmed.strip_prefix("import ") {
            outline.imports.push(CodeImport {
                module: rest.trim_matches('"').to_string(),
                line: line_number,
            });
        }
    }
}

pub(crate) fn parse_generic_outline(content: &str, outline: &mut CodeOutline) {
    for (index, line) in content.lines().enumerate() {
        if let Some((kind, name)) = match_symbol(line) {
            outline.symbols.push(CodeSymbol {
                name,
                kind,
                line: index + 1,
                column: None,
                container: None,
            });
        }
    }
}

pub(crate) fn js_import_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r#"(?i)^\s*import\s+(?:.*?\s+from\s+)?["']([^"']+)["']|require\(\s*["']([^"']+)["']"#,
        )
        .expect("JS import 正则")
    })
}

pub(crate) fn js_definition_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?(function|class|interface|type|enum|namespace)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
        )
        .expect("JS 定义正则")
    })
}

pub(crate) fn js_arrow_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*(?:async\s*)?(?:\([^)]*\)|[A-Za-z_$][A-Za-z0-9_$]*)\s*=>",
        )
        .expect("JS 箭头函数正则")
    })
}

pub(crate) fn js_method_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r"^\s{2,}(?:public\s+|private\s+|protected\s+|static\s+|async\s+|get\s+|set\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*\([^)]*\)\s*(?::\s*[^{]+)?\{",
        )
        .expect("JS 方法正则")
    })
}
