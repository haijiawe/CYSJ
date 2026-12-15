//! 通用 Agent 的代码库能力：多文件 patch、checkpoint 回滚、符号检索、编译诊断
//! 和测试失败解析。
//!
//! 这里刻意不引入 LSP 常驻进程：对当前 Rust 工程，`cargo check
//! --message-format=json` 已经能给出可定位、可复核的错误；符号检索用工作区
//! 文本索引完成。两者都不依赖额外服务，Agent 可以在一次运行里完成
//! “定位 -> 修改 -> 再诊断”的闭环。

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use proc_macro2::Span;
use quote::ToTokens;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use syn::spanned::Spanned;

use dimworld_agent::{Tool, ToolCapability, ToolContext, ToolError, ToolPermission, ToolSpec};

use crate::agent_general::{Workspace, run_workspace_command, run_workspace_command_with_env};

const MAX_PATCH_BYTES: usize = 2_000_000;
const MAX_PATCH_FILE_BYTES: u64 = 1_048_576;
const MAX_CODE_FILE_BYTES: u64 = 1_048_576;
const MAX_CODE_MATCHES: usize = 500;
const MAX_DIAGNOSTICS: usize = 200;
const MAX_TEST_OUTPUT: usize = 3_000;
const MAX_TEST_CASES: usize = 300;
const MAX_TEST_MESSAGE: usize = 4_000;
const MAX_COMPILE_ERRORS: usize = 20;

pub(crate) fn coding_tools(root: &Path) -> Result<Vec<Arc<dyn Tool>>, String> {
    let workspace = Workspace::new(root.to_path_buf())?;
    Ok(vec![
        Arc::new(FilePatchTool {
            workspace: workspace.clone(),
        }),
        Arc::new(FileRollbackTool {
            workspace: workspace.clone(),
        }),
        Arc::new(CodeSearchTool {
            workspace: workspace.clone(),
        }),
        Arc::new(CodeIndexTool {
            workspace: workspace.clone(),
        }),
        Arc::new(CodeDiagnosticsTool {
            workspace: workspace.clone(),
        }),
        Arc::new(TestRunTool {
            workspace: workspace.clone(),
        }),
        Arc::new(GitStatusTool {
            workspace: workspace.clone(),
        }),
        Arc::new(GitDiffTool {
            workspace: workspace.clone(),
        }),
        Arc::new(GitLogTool { workspace }),
    ])
}

struct FilePatchTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FilePatchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.patch",
            "应用标准 unified diff，支持单次修改多个文件、创建和删除文件。只接受 `---`/`+++` 与 `@@` 头，不接受 `*** Begin Patch` / `*** Update File` 格式。会先完整校验所有 hunk，再统一写入；任一文件写入失败会自动回滚。写入前自动创建 checkpoint，可用 file.rollback 恢复。路径必须位于 Agent 工作区。",
            json!({
                "type": "object",
                "properties": {
                    "patch": {
                        "type": "string",
                        "description": "标准 unified diff（---/+++、@@，可含 diff --git/index 行），最多 2MB。路径使用 a/、b/ 前缀或相对路径。不要用 *** Begin Patch 格式。"
                    }
                },
                "required": ["patch"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let patch = required_text(&arguments, "patch")?;
        if patch.len() > MAX_PATCH_BYTES {
            return Err(ToolError::InvalidArguments("patch 最多 2MB".into()));
        }
        let files = parse_unified_diff(&patch)?;
        let targets = prepare_targets(&self.workspace, &files)?;
        let changed: Vec<&PatchTarget> = targets
            .iter()
            .filter(|target| target.original != target.updated)
            .collect();
        if changed.is_empty() {
            return Ok(json!({
                "checkpoint": null,
                "files": [],
                "created": 0,
                "modified": 0,
                "deleted": 0,
                "unchanged": targets.len(),
            }));
        }

        let checkpoint = create_checkpoint(&self.workspace, &changed)?;
        if let Err(error) = apply_targets(&changed).await {
            let restore = restore_checkpoint(&self.workspace, &checkpoint);
            let suffix = match restore {
                Ok(restored) => format!("已自动回滚 {restored} 个文件"),
                Err(restore_error) => format!("自动回滚失败: {restore_error}"),
            };
            return Err(ToolError::Failed(format!("{error}；{suffix}")));
        }

        let created = changed
            .iter()
            .filter(|target| target.status == "created")
            .count();
        let modified = changed
            .iter()
            .filter(|target| target.status == "modified")
            .count();
        let deleted = changed
            .iter()
            .filter(|target| target.status == "deleted")
            .count();
        let unchanged = targets.len().saturating_sub(changed.len());
        Ok(json!({
            "checkpoint": checkpoint,
            "files": changed.iter().map(|target| json!({
                "path": target.relative,
                "status": target.status,
            })).collect::<Vec<_>>(),
            "created": created,
            "modified": modified,
            "deleted": deleted,
            "unchanged": unchanged,
        }))
    }
}

struct FileRollbackTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for FileRollbackTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "file.rollback",
            "把 file.patch 创建的 checkpoint 恢复回写入前状态。只接受本工作区的 checkpoint id；恢复后 checkpoint 仍保留，可重复使用。",
            json!({
                "type": "object",
                "properties": {
                    "checkpoint": {"type": "string", "description": "file.patch 返回的 checkpoint id"}
                },
                "required": ["checkpoint"]
            }),
            ToolPermission::Write,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let checkpoint = required_text(&arguments, "checkpoint")?;
        let restored = restore_checkpoint(&self.workspace, &checkpoint)?;
        Ok(json!({
            "checkpoint": checkpoint,
            "restored": restored,
            "ok": true,
        }))
    }
}

struct CodeSearchTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for CodeSearchTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "code.search",
            "在工作区做代码索引检索。mode=symbols 返回函数、结构体、类、接口等定义；mode=definition 按符号名找定义；mode=references 找标识符引用。用于修改前定位调用点和定义，不执行代码。",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["symbols", "definition", "references"],
                        "description": "检索方式"
                    },
                    "query": {
                        "type": "string",
                        "description": "符号名；symbols 模式可省略，省略时列出全部定义"
                    },
                    "path": {
                        "type": "string",
                        "description": "工作区相对目录，默认 ."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 500,
                        "description": "最多返回条数，默认 100"
                    },
                    "case_sensitive": {
                        "type": "boolean",
                        "description": "是否区分大小写，默认 false"
                    }
                },
                "required": ["mode"]
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let mode_text = required_text(&arguments, "mode")?;
        let mode = match mode_text.as_str() {
            "symbols" => SearchMode::Symbols,
            "definition" => SearchMode::Definition,
            "references" => SearchMode::References,
            _ => {
                return Err(ToolError::InvalidArguments(
                    "mode 只能是 symbols、definition 或 references".into(),
                ));
            }
        };
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if query.chars().count() > 200 {
            return Err(ToolError::InvalidArguments("query 最多 200 字".into()));
        }
        if mode != SearchMode::Symbols && query.is_empty() {
            return Err(ToolError::InvalidArguments(
                "definition / references 模式必须提供 query".into(),
            ));
        }
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .clamp(1, MAX_CODE_MATCHES as u64) as usize;
        let case_sensitive = arguments
            .get("case_sensitive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let root = self.workspace.resolve(path, false)?;
        let metadata = tokio::fs::metadata(&root)
            .await
            .map_err(|err| ToolError::Failed(format!("读取检索目录失败: {err}")))?;
        if !metadata.is_dir() {
            return Err(ToolError::InvalidArguments("path 不是目录".into()));
        }

        let workspace = self.workspace.clone();
        let output = tokio::task::spawn_blocking(move || {
            search_code(&workspace, &root, mode, &query, limit, case_sensitive)
        })
        .await
        .map_err(|err| ToolError::Failed(format!("代码检索任务失败: {err}")))??;
        Ok(output)
    }
}

struct CodeIndexTool {
    workspace: Workspace,
}

#[async_trait]
impl Tool for CodeIndexTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "code.index",
            "构建工作区语法索引。mode=map 返回仓库地图（文件、语言、定义、导入）；mode=outline 返回单个文件的定义和导入。Rust 用 syn 解析 AST，TypeScript/JavaScript/Python 用轻量语法扫描；只读，不执行代码。",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["map", "outline"],
                        "description": "map 返回仓库地图，outline 返回单文件大纲，默认 map"
                    },
                    "path": {
                        "type": "string",
                        "description": "工作区相对路径；map 默认 .，outline 必须是文件"
                    },
                    "max_files": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 5000,
                        "description": "最多扫描文件数，默认 1200"
                    },
                    "max_symbols": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20000,
                        "description": "最多返回符号数，默认 8000"
                    }
                }
            }),
            ToolPermission::Read,
        )
        .with_capabilities(vec![ToolCapability::Filesystem])
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let mode = arguments
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("map");
        let path = arguments.get("path").and_then(Value::as_str).unwrap_or(".");
        let root = self.workspace.resolve(path, false)?;
        let max_files = arguments
            .get("max_files")
            .and_then(Value::as_u64)
            .unwrap_or(1_200)
            .clamp(1, 5_000) as usize;
        let max_symbols = arguments
            .get("max_symbols")
            .and_then(Value::as_u64)
            .unwrap_or(8_000)
            .clamp(1, 20_000) as usize;
        let metadata = tokio::fs::metadata(&root)
            .await
            .map_err(|err| ToolError::Failed(format!("读取索引路径失败: {err}")))?;

        if mode == "outline" {
            if !metadata.is_file() {
                return Err(ToolError::InvalidArguments(
                    "outline 模式的 path 必须是文件".into(),
                ));
            }
            let content = read_code_text(&root).await?;
            let outline = parse_code_outline(&root, &content);
            return Ok(json!({
                "mode": "outline",
                "path": self.workspace.display(&root),
                "language": outline.language,
                "lines": outline.lines,
                "parsed": outline.parsed,
                "symbols": outline.symbols,
                "imports": outline.imports,
            }));
        }
        if mode != "map" {
            return Err(ToolError::InvalidArguments(
                "mode 只能是 map 或 outline".into(),
            ));
        }

        let workspace = self.workspace.clone();
        let result = tokio::task::spawn_blocking(move || {
            build_code_index(&workspace, &root, max_files, max_symbols)
        })
        .await
        .map_err(|err| ToolError::Failed(format!("代码索引任务失败: {err}")))??;
        Ok(result)
    }
}

mod diag;
mod git;
mod outline;
mod patch;
mod search;
mod testrun;

use diag::*;
use git::*;
use outline::*;
use patch::*;
use search::*;
use testrun::*;

#[cfg(test)]
mod tests;
