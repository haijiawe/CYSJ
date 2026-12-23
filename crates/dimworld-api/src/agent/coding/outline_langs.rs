//! 非 Rust 语言的轻量符号大纲解析。

use super::*;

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
