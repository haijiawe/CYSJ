//! 内置扩展清单与开关。
//!
//! 这一层不执行具体业务，只回答三个问题：系统里有哪些扩展、每个扩展属于前端还是后端、
//! 它现在开没开。前端管理页和 `/api/extensions` 读同一份 manifest；后端在处理请求前
//! 用 `is_enabled` 做闸门，关掉 TTS/图像/向量等扩展时接口直接返回 503。
//!
//! 目前是可声明的内置扩展。第三方扩展以后只需往 `data/extensions/*.json` 注册清单，
//! 不需要改 API 路由；真正的动态加载留给后面的 WASM/子进程宿主。

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionScope {
    Backend,
    Frontend,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub scope: ExtensionScope,
    /// 这个扩展负责的 API 前缀或页面，前端据此生成入口。
    #[serde(default)]
    pub endpoints: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 内置扩展不可删除，但可以开关；外部 manifest 恒为 false。
    #[serde(default)]
    pub builtin: bool,
}

fn default_true() -> bool {
    true
}

impl ExtensionManifest {
    fn new(
        id: &str,
        label: &str,
        description: &str,
        scope: ExtensionScope,
        endpoints: &[&str],
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: description.into(),
            scope,
            endpoints: endpoints.iter().map(|s| s.to_string()).collect(),
            enabled: true,
            builtin: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error("扩展不存在: {0}")]
    NotFound(String),
    #[error("扩展配置读写失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("扩展配置解析失败: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct ExtensionHost {
    path: PathBuf,
    external_dir: PathBuf,
    manifests: RwLock<Vec<ExtensionManifest>>,
}

impl ExtensionHost {
    pub fn new(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        let path = root.join("extensions.json");
        let external_dir = root.join("extensions");
        let host = Self {
            path,
            external_dir,
            manifests: RwLock::new(Vec::new()),
        };
        host.reload();
        host
    }

    /// 重新扫描内置清单与 `data/extensions/*.json`。后台保存外部 manifest
    /// 后无需重启进程；动态执行仍不在这一层，外部 manifest 只负责声明与开关。
    pub fn reload(&self) -> usize {
        let mut manifests = builtin_manifests();
        manifests.extend(read_external_manifests(&self.external_dir));
        if let Ok(raw) = std::fs::read_to_string(&self.path)
            && let Ok(saved) = serde_json::from_str::<BTreeMap<String, bool>>(&raw)
        {
            for manifest in &mut manifests {
                if let Some(enabled) = saved.get(&manifest.id) {
                    manifest.enabled = *enabled;
                }
            }
        }
        let count = manifests.len();
        // 清单锁中毒只说明上一次写入 panic 了，取回内层继续用，别让扩展列表整体失联。
        *self
            .manifests
            .write()
            .unwrap_or_else(|err| err.into_inner()) = manifests;
        count
    }

    pub fn list(&self) -> Vec<ExtensionManifest> {
        self.manifests
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn get(&self, id: &str) -> Option<ExtensionManifest> {
        self.list().into_iter().find(|m| m.id == id)
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.get(id).map(|m| m.enabled).unwrap_or(false)
    }

    pub fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<ExtensionManifest, ExtensionError> {
        let mut manifests = self
            .manifests
            .write()
            .unwrap_or_else(|err| err.into_inner());
        let manifest = manifests
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or_else(|| ExtensionError::NotFound(id.to_string()))?;
        manifest.enabled = enabled;
        let snapshot = manifest.clone();
        let flags: BTreeMap<String, bool> = manifests
            .iter()
            .map(|m| (m.id.clone(), m.enabled))
            .collect();
        drop(manifests);
        let raw = serde_json::to_vec_pretty(&flags)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, raw)?;
        Ok(snapshot)
    }

    /// 给 `/api/settings` 用的一行摘要，不暴露 manifest 细节。
    pub fn summary(&self) -> Value {
        let manifests = self.list();
        json!({
            "total": manifests.len(),
            "enabled": manifests.iter().filter(|m| m.enabled).count(),
            "backend": manifests.iter().filter(|m| matches!(m.scope, ExtensionScope::Backend | ExtensionScope::Both) && m.enabled).count(),
            "frontend": manifests.iter().filter(|m| matches!(m.scope, ExtensionScope::Frontend | ExtensionScope::Both) && m.enabled).count(),
        })
    }
}

fn valid_extension_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.')
}

/// 读取 `data/extensions/*.json`。每个文件可以是一个 manifest，也可以是
/// manifest 数组，或 `{ "extensions": [...] }`。坏文件只告警，不影响内置扩展。
fn read_external_manifests(dir: &Path) -> Vec<ExtensionManifest> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            tracing::warn!(dir = %dir.display(), error = %err, "读取外部扩展目录失败");
            return Vec::new();
        }
    };
    let builtin_ids: Vec<String> = builtin_manifests()
        .into_iter()
        .map(|manifest| manifest.id)
        .collect();
    let mut manifests: Vec<ExtensionManifest> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                tracing::warn!(error = %err, "跳过无法读取的外部扩展目录项");
                continue;
            }
        };
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "跳过无法读取的外部扩展 manifest");
                continue;
            }
        };
        let value: Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "外部扩展 manifest JSON 无效");
                continue;
            }
        };
        let items = match value {
            Value::Array(items) => items,
            Value::Object(mut object) => match object.remove("extensions") {
                Some(Value::Array(items)) => items,
                _ => vec![Value::Object(object)],
            },
            _ => {
                tracing::warn!(path = %path.display(), "外部扩展 manifest 必须是对象或数组");
                continue;
            }
        };
        for item in items {
            let mut manifest: ExtensionManifest = match serde_json::from_value(item) {
                Ok(manifest) => manifest,
                Err(err) => {
                    tracing::warn!(path = %path.display(), error = %err, "外部扩展字段不完整");
                    continue;
                }
            };
            if !valid_extension_id(&manifest.id) {
                tracing::warn!(path = %path.display(), id = %manifest.id, "外部扩展 id 非法");
                continue;
            }
            if builtin_ids.iter().any(|id| id == &manifest.id) {
                tracing::warn!(path = %path.display(), id = %manifest.id, "外部扩展不能覆盖内置扩展");
                continue;
            }
            manifest.builtin = false;
            if let Some(existing) = manifests.iter_mut().find(|m| m.id == manifest.id) {
                *existing = manifest;
            } else {
                manifests.push(manifest);
            }
        }
    }
    manifests
}

pub fn builtin_manifests() -> Vec<ExtensionManifest> {
    vec![
        ExtensionManifest::new(
            "protocols",
            "协议适配",
            "OpenAI Chat / Text Completion / Anthropic / Gemini 四族流式解析",
            ExtensionScope::Backend,
            &["/api/providers"],
        ),
        ExtensionManifest::new(
            "tts",
            "语音朗读",
            "OpenAI 兼容 /audio/speech，音频落在 data/media/tts",
            ExtensionScope::Backend,
            &["/api/tts"],
        ),
        ExtensionManifest::new(
            "asr",
            "本地语音识别",
            "Intel AI PC 本地 ASR；音频/视频转文字，只在 AIPC 门槛通过时注册",
            ExtensionScope::Backend,
            &["/api/agent/tools"],
        ),
        ExtensionManifest::new(
            "ocr",
            "本地文字识别",
            "Intel AI PC 本地 OCR；图片/PDF 提取文字，只在 AIPC 门槛通过时注册",
            ExtensionScope::Backend,
            &["/api/agent/tools"],
        ),
        ExtensionManifest::new(
            "browser",
            "浏览器自动化",
            "无头 Chrome：打开网页、读取页面、点击、输入与截图；需要进程与网络能力",
            ExtensionScope::Backend,
            &["/api/agent/tools"],
        ),
        ExtensionManifest::new(
            "translate",
            "翻译",
            "用当前模型只输出译文，不写回聊天原文",
            ExtensionScope::Backend,
            &["/api/translate"],
        ),
        ExtensionManifest::new(
            "image",
            "场景图",
            "OpenAI 兼容 /images/generations，支持 b64 落盘",
            ExtensionScope::Backend,
            &["/api/images/generate"],
        ),
        ExtensionManifest::new(
            "vectors",
            "向量记忆",
            "消息分段、嵌入、cosine 检索与生成前召回",
            ExtensionScope::Backend,
            &["/api/chats/{character}/{chat}/vectors"],
        ),
        ExtensionManifest::new(
            "branch",
            "聊天分支",
            "从任意消息复制前缀成新会话，并在源消息记 branches",
            ExtensionScope::Backend,
            &["/api/chats/{character}/{chat}/branch"],
        ),
        ExtensionManifest::new(
            "groups",
            "群聊",
            "多角色成员、群会话、手动/轮转/点名/随机发言",
            ExtensionScope::Backend,
            &["/api/groups"],
        ),
        ExtensionManifest::new(
            "presets",
            "生成预设",
            "采样参数、上下文预算与主/后置指令的读写",
            ExtensionScope::Backend,
            &["/api/presets"],
        ),
        ExtensionManifest::new(
            "worldbook",
            "世界书",
            "关键词触发、常量条目、递归扫描与位置注入",
            ExtensionScope::Backend,
            &["/api/worlds"],
        ),
        ExtensionManifest::new(
            "quick-replies",
            "快捷回复",
            "聊天输入框上方的常用句，点击填入不直接发送",
            ExtensionScope::Both,
            &["/api/quick-replies"],
        ),
        ExtensionManifest::new(
            "regex",
            "正则规则",
            "生成前后按作用位置替换文本，支持用户输入与角色回复",
            ExtensionScope::Backend,
            &["/api/regex-rules"],
        ),
        ExtensionManifest::new(
            "management",
            "后台",
            "人 / 世界 / 腔调 / 装置四组，承载角色、群像、世界书、预设、快捷与扩展",
            ExtensionScope::Frontend,
            &["/backstage"],
        ),
        ExtensionManifest::new(
            "tools-panel",
            "聊天工具面板",
            "朗读、翻译、场景图、向量记忆的聊天内入口",
            ExtensionScope::Frontend,
            &["/index.html?tab=tools"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_list_covers_backend_and_frontend() {
        let host = ExtensionHost::new(std::env::temp_dir().join("dimworld-ext-test"));
        let list = host.list();
        assert!(
            list.iter()
                .any(|m| m.id == "tts" && m.scope == ExtensionScope::Backend)
        );
        assert!(
            list.iter()
                .any(|m| m.id == "management" && m.scope == ExtensionScope::Frontend)
        );
        assert!(list.iter().any(|m| m.id == "regex"));
        assert!(list.iter().any(|m| m.id == "quick-replies"));
        assert!(host.is_enabled("vectors"));
    }

    #[test]
    fn toggle_persists_and_reloads() {
        let root = std::env::temp_dir().join(format!("dimworld-ext-{}", std::process::id()));
        let host = ExtensionHost::new(&root);
        host.set_enabled("tts", false).unwrap();
        assert!(!host.is_enabled("tts"));
        let reloaded = ExtensionHost::new(&root);
        assert!(!reloaded.is_enabled("tts"));
        assert!(reloaded.is_enabled("image"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unknown_extension_is_not_enabled() {
        let host = ExtensionHost::new(std::env::temp_dir().join("dimworld-ext-test-2"));
        assert!(!host.is_enabled("nope"));
        assert!(host.set_enabled("nope", true).is_err());
    }

    #[test]
    fn external_manifest_is_discovered_and_reloadable() {
        let root =
            std::env::temp_dir().join(format!("dimworld-ext-external-{}", std::process::id()));
        let dir = root.join("extensions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("sample.json"),
            r#"{"id":"sample","label":"示例","description":"外部声明","scope":"backend","endpoints":["/api/sample"]}"#,
        )
        .unwrap();
        let host = ExtensionHost::new(&root);
        let manifest = host.get("sample").expect("外部扩展应被发现");
        assert!(!manifest.builtin);
        assert!(manifest.enabled);
        assert!(host.is_enabled("sample"));

        std::fs::remove_file(dir.join("sample.json")).unwrap();
        assert_eq!(host.reload(), builtin_manifests().len());
        assert!(host.get("sample").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
