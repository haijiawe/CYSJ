//! 跨进程子代理生产 worker。
//!
//! 协议见 `dimworld-agent/src/subagent.rs`：stdin 一行 JSON，stdout 一行 JSON。
//! 这里不持有父进程的工具表，只负责把 prompt/system 交给配置好的模型，
//! 并把会话写进自己的状态目录，让 `resume` 在独立进程里也能续上。
//!
//! 配置来自环境变量，避免把密钥写进协议明文：
//! - `CYSJ_WORKER_API_BASE`：OpenAI 兼容网关，默认 `http://127.0.0.1:3425/v1`
//! - `CYSJ_WORKER_API_KEY`：可选
//! - `CYSJ_WORKER_MODEL`：默认模型 id
//! - `CYSJ_WORKER_STATE_DIR`：会话目录，默认 `<temp>/dimworld-subagent-worker`
//! - `CYSJ_WORKER_TIMEOUT_SECS`：整次模型请求与流读取超时秒数，默认 180（范围 5–3600）

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dimworld_llm::{
    ChatDelta, ChatRequest, InMessage, ModelPort, RetryPolicy, RetryingModel, create_provider,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const PROTOCOL_VERSION: u32 = 1;
const DEFAULT_MODEL: &str = "workbuddy-ai/deepseek-v4.1-flash";
const MAX_MESSAGES: usize = 24;

#[derive(Debug, Deserialize)]
struct WorkerRequest {
    v: u32,
    #[serde(default)]
    op: String,
    prompt: String,
    #[serde(default)]
    system: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    schema: Option<Value>,
    #[serde(default)]
    child_id: Option<String>,
}

#[derive(Debug, Serialize)]
struct WorkerOutcome {
    v: u32,
    ok: bool,
    child_id: String,
    answer: String,
    steps: usize,
    tool_calls: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedMessage {
    role: String,
    content: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SavedSession {
    messages: Vec<SavedMessage>,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn state_dir() -> PathBuf {
    std::env::var("CYSJ_WORKER_STATE_DIR")
        .ok()
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::env::temp_dir().join("dimworld-subagent-worker"))
}

fn safe_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(80)
        .collect();
    if cleaned.is_empty() {
        "child".into()
    } else {
        cleaned
    }
}

fn load_session_at(dir: &Path, child_id: &str) -> Result<SavedSession, String> {
    let path = dir.join(format!("{}.json", safe_id(child_id)));
    match std::fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map_err(|error| format!("会话文件损坏 {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(SavedSession::default()),
        Err(error) => Err(format!("读取会话失败 {}: {error}", path.display())),
    }
}

fn save_session_at(dir: &Path, child_id: &str, session: &SavedSession) -> Result<(), String> {
    let path = dir.join(format!("{}.json", safe_id(child_id)));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建会话目录失败 {}: {error}", parent.display()))?;
    }
    let raw =
        serde_json::to_vec_pretty(session).map_err(|error| format!("序列化会话失败: {error}"))?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    if let Err(error) = std::fs::write(&temp, raw) {
        return Err(format!("写入会话临时文件失败 {}: {error}", temp.display()));
    }
    if let Err(error) = std::fs::rename(&temp, &path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("替换会话文件失败 {}: {error}", path.display()));
    }
    Ok(())
}

fn load_session(child_id: &str) -> Result<SavedSession, String> {
    load_session_at(&state_dir(), child_id)
}

fn save_session(child_id: &str, session: &SavedSession) -> Result<(), String> {
    save_session_at(&state_dir(), child_id, session)
}

fn parse_timeout_secs(raw: Option<&str>) -> Duration {
    let secs = raw
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(180)
        .clamp(5, 3600);
    Duration::from_secs(secs)
}

fn request_timeout() -> Duration {
    parse_timeout_secs(std::env::var("CYSJ_WORKER_TIMEOUT_SECS").ok().as_deref())
}

fn rollback_and_fail(
    child_id: &str,
    session: &mut SavedSession,
    message: impl Into<String>,
) -> WorkerOutcome {
    let message = message.into();
    session.messages.pop();
    match save_session(child_id, session) {
        Ok(()) => fail(child_id, message),
        Err(error) => fail(child_id, format!("{message}；保存会话失败: {error}")),
    }
}

fn schema_matches(schema: &Value, value: &Value) -> bool {
    if let Some(kind) = schema.get("type").and_then(Value::as_str) {
        let ok = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array)
        && let Some(object) = value.as_object()
    {
        for name in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(name) {
                return false;
            }
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object)
        && let Some(object) = value.as_object()
    {
        for (name, child_schema) in properties {
            if let Some(child) = object.get(name)
                && !schema_matches(child_schema, child)
            {
                return false;
            }
        }
    }
    if let Some(items) = schema.get("items")
        && let Some(array) = value.as_array()
    {
        for item in array {
            if !schema_matches(items, item) {
                return false;
            }
        }
    }
    true
}

fn parse_structured(text: &str, schema: Option<&Value>) -> Option<Value> {
    let trimmed = text.trim();
    let candidates = [
        trimmed.to_string(),
        trimmed
            .strip_prefix("```json")
            .and_then(|rest| rest.strip_suffix("```"))
            .map(str::trim)
            .unwrap_or_default()
            .to_string(),
        trimmed
            .strip_prefix("```")
            .and_then(|rest| rest.strip_suffix("```"))
            .map(str::trim)
            .unwrap_or_default()
            .to_string(),
    ];
    for candidate in candidates.iter().filter(|candidate| !candidate.is_empty()) {
        if let Ok(value) = serde_json::from_str::<Value>(candidate)
            && schema.is_none_or(|schema| schema_matches(schema, &value))
        {
            return Some(value);
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start < end
        && let Ok(value) = serde_json::from_str::<Value>(&trimmed[start..=end])
        && schema.is_none_or(|schema| schema_matches(schema, &value))
    {
        return Some(value);
    }
    None
}

fn fail(child_id: &str, message: impl Into<String>) -> WorkerOutcome {
    WorkerOutcome {
        v: PROTOCOL_VERSION,
        ok: false,
        child_id: child_id.to_string(),
        answer: String::new(),
        steps: 0,
        tool_calls: 0,
        error: Some(message.into()),
        structured: None,
    }
}

async fn run_request(request: WorkerRequest) -> WorkerOutcome {
    if request.v != PROTOCOL_VERSION {
        return fail(
            request.child_id.as_deref().unwrap_or("unknown"),
            format!("协议版本 {} 不受支持，期望 {PROTOCOL_VERSION}", request.v),
        );
    }
    if request.prompt.trim().is_empty() {
        return fail(
            request.child_id.as_deref().unwrap_or("unknown"),
            "prompt 不能为空",
        );
    }
    let child_id = request
        .child_id
        .clone()
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| format!("worker-{}-{}", std::process::id(), now_ms()));
    let resume = request.op == "resume";
    if resume && request.child_id.as_deref().unwrap_or("").trim().is_empty() {
        return fail(&child_id, "resume 需要 child_id");
    }
    let mut session = if resume {
        match load_session(&child_id) {
            Ok(session) => session,
            Err(error) => return fail(&child_id, error),
        }
    } else {
        SavedSession::default()
    };
    session.messages.push(SavedMessage {
        role: "user".into(),
        content: request.prompt.clone(),
    });
    if session.messages.len() > MAX_MESSAGES {
        session
            .messages
            .drain(..session.messages.len() - MAX_MESSAGES);
    }

    let base = std::env::var("CYSJ_WORKER_API_BASE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:3425/v1".into());
    let api_key = std::env::var("CYSJ_WORKER_API_KEY").unwrap_or_default();
    let model = request
        .model
        .clone()
        .or_else(|| std::env::var("CYSJ_WORKER_MODEL").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.into());
    let port = RetryingModel::new(
        create_provider("openai-compatible", &base, &api_key),
        RetryPolicy::new(2, 500),
    );

    let mut system = request.system.clone().unwrap_or_else(|| {
        "你是父 Agent 分出来的子代理。只完成交给你的这一件事，答案直接、可核对；不要假装调用不存在的工具，也不要复述整段任务。".into()
    });
    if let Some(schema) = request.schema.as_ref() {
        system.push_str(
            "\n\n本次必须只输出一个 JSON 对象，不要代码围栏，不要额外解释；JSON 必须符合下面的 schema：\n",
        );
        system.push_str(&serde_json::to_string_pretty(schema).unwrap_or_default());
    }
    let mut messages = Vec::new();
    messages.push(InMessage::new("system", system));
    for message in &session.messages {
        messages.push(InMessage::new(
            message.role.clone(),
            message.content.clone(),
        ));
    }
    let chat = ChatRequest {
        model,
        messages,
        temperature: 0.3,
        max_tokens: Some(1_500),
        ..ChatRequest::default()
    };
    let deadline = tokio::time::Instant::now() + request_timeout();
    let mut stream = match tokio::time::timeout_at(deadline, port.stream_chat(chat)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            return rollback_and_fail(&child_id, &mut session, format!("调用模型失败: {error}"));
        }
        Err(_) => {
            return rollback_and_fail(&child_id, &mut session, "调用模型超时");
        }
    };
    let mut answer = String::new();
    loop {
        match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(ChatDelta::Content(text)))) => answer.push_str(&text),
            Ok(Some(Ok(_))) => {}
            Ok(Some(Err(error))) => {
                return rollback_and_fail(
                    &child_id,
                    &mut session,
                    format!("读取模型流失败: {error}"),
                );
            }
            Ok(None) => break,
            Err(_) => {
                return rollback_and_fail(&child_id, &mut session, "读取模型流超时");
            }
        }
    }
    let answer = answer.trim().to_string();
    if answer.is_empty() {
        return rollback_and_fail(&child_id, &mut session, "模型没有返回内容");
    }

    let structured = match request.schema.as_ref() {
        Some(schema) => match parse_structured(&answer, Some(schema)) {
            Some(value) => Some(value),
            None => {
                return rollback_and_fail(
                    &child_id,
                    &mut session,
                    "模型没有交回符合 schema 的 JSON；已保留原文供父层排查",
                );
            }
        },
        None => None,
    };
    session.messages.push(SavedMessage {
        role: "assistant".into(),
        content: answer.clone(),
    });
    if let Err(error) = save_session(&child_id, &session) {
        return fail(&child_id, format!("回答已生成但保存会话失败: {error}"));
    }
    WorkerOutcome {
        v: PROTOCOL_VERSION,
        ok: true,
        child_id,
        answer,
        steps: 1,
        tool_calls: 0,
        error: None,
        structured,
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() || line.trim().is_empty() {
        let outcome = fail("worker", "没有收到请求");
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            serde_json::to_string(&outcome).unwrap_or_default()
        );
        return;
    }
    let request: Result<WorkerRequest, _> = serde_json::from_str(line.trim());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let outcome = match (runtime, request) {
        (Ok(runtime), Ok(request)) => runtime.block_on(run_request(request)),
        (Err(error), _) => fail("worker", format!("启动 worker 运行时失败: {error}")),
        (_, Err(error)) => fail("worker", format!("解析请求失败: {error}")),
    };
    let _ = writeln!(
        std::io::stdout(),
        "{}",
        serde_json::to_string(&outcome).unwrap_or_else(|_| {
            json!({"v": PROTOCOL_VERSION, "ok": false, "error": "序列化响应失败"}).to_string()
        })
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": {"city": {"type": "string"}, "ok": {"type": "boolean"}},
            "required": ["city", "ok"]
        })
    }

    #[test]
    fn structured_json_accepts_raw_and_fenced_objects() {
        let raw = r#"{"city":"宿州","ok":true}"#;
        assert_eq!(
            parse_structured(raw, Some(&schema())).unwrap()["city"],
            "宿州"
        );
        let fenced = "```json\n{\"city\":\"宿州\",\"ok\":true}\n```";
        assert!(parse_structured(fenced, Some(&schema())).is_some());
        assert!(
            parse_structured(
                "结果如下：{\"city\":\"宿州\",\"ok\":true} 完",
                Some(&schema())
            )
            .is_some()
        );
    }

    #[test]
    fn structured_json_rejects_wrong_type_or_missing_fields() {
        assert!(parse_structured(r#"{"city":"宿州"}"#, Some(&schema())).is_none());
        assert!(parse_structured(r#"{"city":1,"ok":true}"#, Some(&schema())).is_none());
        assert!(parse_structured("不是 JSON", Some(&schema())).is_none());
    }

    #[test]
    fn child_ids_cannot_escape_state_dir() {
        assert_eq!(safe_id("../../etc/passwd"), "etcpasswd");
        assert_eq!(safe_id(""), "child");
        assert_eq!(safe_id("a-b_c"), "a-b_c");
    }

    fn temp_state_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dimworld-worker-{name}-{}-{}",
            std::process::id(),
            now_ms()
        ))
    }

    #[test]
    fn session_round_trip_and_missing_session_starts_empty() {
        let dir = temp_state_dir("roundtrip");
        let missing = load_session_at(&dir, "child-1").expect("缺失会话应返回空历史");
        assert!(missing.messages.is_empty());
        let session = SavedSession {
            messages: vec![SavedMessage {
                role: "user".into(),
                content: "你好".into(),
            }],
        };
        save_session_at(&dir, "child-1", &session).expect("保存会话");
        let loaded = load_session_at(&dir, "child-1").expect("读取会话");
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].content, "你好");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "保存成功后不应遗留临时文件");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_session_is_reported_instead_of_silently_reset() {
        let dir = temp_state_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("child-1.json"), "{not json").unwrap();
        let error = load_session_at(&dir, "child-1").expect_err("损坏会话必须报错");
        assert!(error.contains("会话文件损坏"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timeout_seconds_are_parsed_and_clamped() {
        assert_eq!(parse_timeout_secs(None), Duration::from_secs(180));
        assert_eq!(parse_timeout_secs(Some("30")), Duration::from_secs(30));
        assert_eq!(parse_timeout_secs(Some("0")), Duration::from_secs(5));
        assert_eq!(parse_timeout_secs(Some("99999")), Duration::from_secs(3600));
        assert_eq!(parse_timeout_secs(Some("abc")), Duration::from_secs(180));
    }
}
