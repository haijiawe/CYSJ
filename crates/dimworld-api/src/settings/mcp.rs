//! MCP server 运行时增删、配置维护与单 server 探测。
//!
//! 这里不直接改工具注册表，而是先改配置文件、在临时文件上完成一次真实连接，
//! 连接成功后才原子替换配置和工具。这样新增一个坏 server 不会破坏当前进程里
//! 已经可用的 MCP 工具。

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime};

use axum::Json;
use axum::extract::{Path as RoutePath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Html;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use url::Url;

use crate::{ApiError, ApiState, McpRuntimeStatus, PendingMcpOAuth};

#[path = "mcp_cache.rs"]
mod cache;
#[path = "mcp_config.rs"]
mod config;
#[path = "mcp_handlers.rs"]
mod handlers;
#[path = "mcp_oauth.rs"]
mod oauth;
#[path = "mcp_ops.rs"]
mod ops;
#[path = "mcp_resources.rs"]
mod resources;

pub use cache::clear_mcp_client_cache;
pub(crate) use config::refresh_all_oauth_tokens;
pub use config::{load_persisted_mcp_config, save_persisted_mcp_config};
pub use handlers::*;
pub use oauth::{oauth_callback, start_oauth};
pub(crate) use ops::server_summaries;
pub use resources::{
    get_prompt, list_prompts, list_resources, read_resource, refresh_server_tools,
    server_notifications,
};
pub(super) static CONFIG_LOCK: Mutex<()> = Mutex::const_new(());
pub(super) static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// resources/prompts 的进程内连接缓存。stdio server 每次重连都要拉子进程，
/// 这里按“配置路径 + server 名 + 配置修改时间”复用已经握手的客户端。
pub(super) struct CachedMcpClient {
    pub(super) client: Arc<dimworld_agent::McpClient>,
    pub(super) modified: Option<SystemTime>,
}

static CLIENT_CACHE: LazyLock<StdMutex<HashMap<String, CachedMcpClient>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

/// 一个进程内 + 进程外的配置写锁。进程内先由 `CONFIG_LOCK` 串行化，
/// 进程外再用配置文件旁的 `.lock` 文件做短临界区，避免两个 dimworld
/// 实例同时改同一份配置时互相覆盖。
pub(super) struct ConfigWriteLock {
    pub(super) _file: File,
}

#[cfg(test)]
mod tests {
    use super::config::*;
    use super::oauth::*;
    use super::ops::*;
    use super::*;

    #[test]
    fn well_known_urls_try_path_variant_then_root() {
        let base = Url::parse("https://mcp.example.com/mcp/v1").unwrap();
        let urls = well_known_urls(&base, "oauth-protected-resource");
        assert_eq!(
            urls.iter().map(|url| url.as_str()).collect::<Vec<_>>(),
            vec![
                "https://mcp.example.com/.well-known/oauth-protected-resource/mcp/v1",
                "https://mcp.example.com/.well-known/oauth-protected-resource",
            ]
        );
        let root = Url::parse("https://mcp.example.com/").unwrap();
        let urls = well_known_urls(&root, "oauth-authorization-server");
        assert_eq!(urls.len(), 1);
        assert_eq!(
            urls[0].as_str(),
            "https://mcp.example.com/.well-known/oauth-authorization-server"
        );
    }

    #[test]
    fn resource_metadata_issuer_is_the_first_authorization_server() {
        let meta = json!({"resource": "https://mcp.example.com/mcp",
            "authorization_servers": ["https://auth.example.com", "https://backup.example.com"]});
        assert_eq!(resource_issuer(&meta).unwrap(), "https://auth.example.com");
        assert!(resource_issuer(&json!({"authorization_servers": []})).is_err());
        assert!(resource_issuer(&json!({})).is_err());
    }

    #[test]
    fn upsert_updates_existing_server_and_appends_new_one() {
        let mut root = json!({
            "servers": [
                {"name": "old", "command": "old.exe"},
                {"name": "keep", "command": "keep.exe"}
            ]
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        let servers = root["servers"].as_array().unwrap();
        assert_eq!(servers.len(), 3);
        assert_eq!(servers[0]["command"], "new.exe");
        assert_eq!(servers[2], json!({"name": "new", "command": "new.exe"}));
    }

    #[test]
    fn upsert_and_remove_work_with_mcp_servers_object() {
        let mut root = json!({
            "mcpServers": {"old": {"command": "old.exe"}}
        });
        upsert_server_value(
            &mut root,
            "old",
            json!({"name": "old", "command": "new.exe"}),
        )
        .unwrap();
        upsert_server_value(
            &mut root,
            "new",
            json!({"name": "new", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["old"]["command"], "new.exe");
        assert!(root["mcpServers"].get("new").is_some());
        assert!(remove_server_value(&mut root, "new").unwrap());
        assert!(!remove_server_value(&mut root, "new").unwrap());
        assert!(root["mcpServers"].get("new").is_none());
    }

    #[test]
    fn duplicate_name_across_shapes_is_rejected() {
        let mut root = json!({
            "servers": [{"name": "same"}],
            "mcpServers": {"same": {}}
        });
        assert!(upsert_server_value(&mut root, "same", json!({"name": "same"})).is_err());
    }

    #[test]
    fn mcp_servers_key_and_explicit_name_are_both_matched() {
        let mut root = json!({"mcpServers": {"key-name": {"name": "explicit"}}});
        upsert_server_value(
            &mut root,
            "explicit",
            json!({"name": "explicit", "command": "new.exe"}),
        )
        .unwrap();
        assert_eq!(root["mcpServers"]["key-name"]["command"], "new.exe");
        assert!(remove_server_value(&mut root, "explicit").unwrap());
        assert!(root["mcpServers"].as_object().unwrap().is_empty());
    }

    #[test]
    fn normalize_requires_name_and_boolean_enabled() {
        assert_eq!(normalize_server(json!({"name": "ok"})).unwrap().0, "ok");
        assert!(normalize_server(json!({"command": "x"})).is_err());
        assert!(normalize_server(json!({"name": "x", "enabled": "yes"})).is_err());
    }

    #[test]
    fn unnamed_servers_can_be_found_and_removed_by_generated_name() {
        let mut root = json!({"servers": [{"command": "a.exe"}, {"name": "named"}]});
        assert!(find_server_value(&root, "server-1").unwrap().is_some());
        assert!(remove_server_value(&mut root, "server-1").unwrap());
        assert_eq!(root["servers"].as_array().unwrap().len(), 1);
        assert_eq!(root["servers"][0]["name"], "named");
    }

    #[test]
    fn server_summaries_expose_oauth_without_tokens() {
        let root = json!({
            "servers": [{
                "name": "remote",
                "url": "https://example.com/mcp",
                "oauth": {"token_url": "https://example.com/token", "access_token": "secret"}
            }]
        });
        let value = server_summary(&root["servers"][0], Some(1));
        assert_eq!(value["oauth"], true);
        assert_eq!(value["oauth_authorized"], true);
        assert!(value.get("token_url").is_none());
        assert!(value.get("access_token").is_none());
    }

    #[test]
    fn import_normalizes_wrapped_export_and_rejects_unknown_root() {
        let wrapped = json!({
            "ok": true,
            "path": "mcp.json",
            "config": {"servers": [{"name": "probe", "command": "probe.exe"}]}
        });
        let root = normalize_import_root(wrapped).unwrap();
        assert_eq!(root["servers"][0]["name"], "probe");

        assert!(normalize_import_root(json!({"servers": "bad"})).is_err());
        assert!(normalize_import_root(json!({"ok": true})).is_err());
    }

    #[test]
    fn persisted_config_path_roundtrips_and_clears() {
        let dir =
            std::env::temp_dir().join(format!("dimworld-mcp-pointer-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("mcp.json");
        fs::write(&config, r#"{"servers":[]}"#).unwrap();

        assert!(load_persisted_mcp_config(&dir).is_none());
        save_persisted_mcp_config(&dir, Some(&config)).unwrap();
        assert_eq!(load_persisted_mcp_config(&dir), Some(config.clone()));
        assert!(pointer_path(&dir).is_file());

        save_persisted_mcp_config(&dir, None).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());
        assert!(!pointer_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persisted_pointer_ignores_missing_or_relative_config() {
        let dir = std::env::temp_dir().join(format!(
            "dimworld-mcp-pointer-missing-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.json");
        save_persisted_mcp_config(&dir, Some(&missing)).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());

        fs::write(pointer_path(&dir), r#"{"path":"relative/mcp.json"}"#).unwrap();
        assert!(load_persisted_mcp_config(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oauth_candidates_only_take_expired_refreshable_enabled_servers() {
        let root = json!({
            "servers": [
                {
                    "name": "expired",
                    "enabled": true,
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "old",
                        "refresh_token": "r1",
                        "expires_at_ms": 1
                    }
                },
                {
                    "name": "fresh",
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "new",
                        "refresh_token": "r2"
                    }
                },
                {
                    "name": "disabled",
                    "enabled": false,
                    "oauth": {
                        "token_url": "http://127.0.0.1/token",
                        "client_id": "cid",
                        "access_token": "old",
                        "refresh_token": "r3",
                        "expires_at_ms": 1
                    }
                }
            ]
        });
        let all = oauth_candidates(&root, None).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, "expired");
        assert_eq!(all[0].1.refresh_token, "r1");

        assert!(oauth_candidates(&root, Some("fresh")).unwrap().is_empty());
        assert_eq!(oauth_candidates(&root, Some("expired")).unwrap().len(), 1);
    }

    #[test]
    fn oauth_token_writeback_keeps_old_refresh_when_response_omits_it() {
        let mut oauth = json!({
            "access_token": "old",
            "refresh_token": "keep-me",
            "expires_at_ms": 1
        });
        apply_oauth_tokens(
            &mut oauth,
            &dimworld_agent::McpOAuthTokens {
                access_token: "new-access".into(),
                refresh_token: None,
                expires_at_ms: Some(1234),
            },
        );
        assert_eq!(oauth["access_token"], "new-access");
        assert_eq!(oauth["refresh_token"], "keep-me");
        assert_eq!(oauth["expires_at_ms"], 1234);

        apply_oauth_tokens(
            &mut oauth,
            &dimworld_agent::McpOAuthTokens {
                access_token: "rotated-access".into(),
                refresh_token: Some("rotated-refresh".into()),
                expires_at_ms: None,
            },
        );
        assert_eq!(oauth["access_token"], "rotated-access");
        assert_eq!(oauth["refresh_token"], "rotated-refresh");
        assert_eq!(oauth["expires_at_ms"], 1234);
    }
}
