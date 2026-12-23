use super::*;
use axum::body::Body;
use axum::http::{Method, Request};
use dimworld_core::EngineConfig;
use dimworld_domain::{ActorKind, ActorMemoryPolicy};
use dimworld_llm::{ChatDelta, ChatRequest, ChatStream, LlmError, ModelPort};
use dimworld_services::TranscriptionRequest;
use dimworld_store::Store;
use http_body_util::BodyExt;
use std::time::Duration;
use tower::ServiceExt;

/// 单聊/群聊落盘后，角色会用自己的模型跑一次“私密复盘”。
/// 测试里把它和演员/导演请求分开，免得复盘调用消费剧本队列、污染调用次数。
pub(super) const MIND_SELF_EDIT_MARKER: &str = "现在没有读者，只有你自己";

pub(super) fn is_mind_self_edit(request: &ChatRequest) -> bool {
    request
        .messages
        .iter()
        .any(|message| message.role == "system" && message.content.contains(MIND_SELF_EDIT_MARKER))
}

pub(super) fn mind_self_edit_stream() -> ChatStream {
    ChatStream::new(futures_util::stream::iter(vec![Ok(ChatDelta::Content(
        r#"{"desire":"把门闩好","fear":"有人看见袖口","secret":"炉灰里还有半枚残丹","stance":"防着对方","mood":"绷着","unresolved":"还没答那句问话","knowledge_gap":"不知道门外是谁"}"#
            .to_string(),
    ))]))
}

struct EmptyModel;

#[async_trait::async_trait]
impl ModelPort for EmptyModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Ok(ChatStream::new(futures_util::stream::empty()))
    }
}

struct FakeTranscription {
    seen: Arc<std::sync::Mutex<(String, Vec<u8>)>>,
}

#[async_trait::async_trait]
impl TranscriptionPort for FakeTranscription {
    async fn transcribe(
        &self,
        request: TranscriptionRequest,
    ) -> Result<dimworld_services::TranscriptionResult, ServiceError> {
        let bytes = std::fs::read(&request.path).unwrap_or_default();
        let ext = request
            .path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_string();
        *self.seen.lock().unwrap() = (ext, bytes);
        Ok(dimworld_services::TranscriptionResult {
            text: " 这是一段语音测试。 ".into(),
        })
    }
}

struct JsonModel {
    output: String,
    seen: Arc<std::sync::Mutex<String>>,
}

#[async_trait::async_trait]
impl ModelPort for JsonModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        if let Some(user) = request.messages.last() {
            *self.seen.lock().unwrap() = user.content.clone();
        }
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(self.output.clone()),
        )])))
    }
}

struct SequenceModel {
    outputs: Vec<String>,
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}
#[async_trait::async_trait]
impl ModelPort for SequenceModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let index = {
            let mut seen = self.seen.lock().unwrap();
            let index = seen.len();
            if let Some(user) = request.messages.last() {
                seen.push(user.content.clone());
            }
            index
        };
        let output = self
            .outputs
            .get(index)
            .or_else(|| self.outputs.last())
            .cloned()
            .unwrap_or_default();
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(output),
        )])))
    }
}

struct ModelRecordingModel {
    output: String,
    models: Arc<std::sync::Mutex<Vec<String>>>,
    efforts: Arc<std::sync::Mutex<Vec<Option<String>>>>,
}

#[async_trait::async_trait]
impl ModelPort for ModelRecordingModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        self.models.lock().unwrap().push(request.model.clone());
        self.efforts
            .lock()
            .unwrap()
            .push(request.reasoning_effort.clone());
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(self.output.clone()),
        )])))
    }
}

struct PromptRecordingModel {
    outputs: Vec<String>,
    systems: Arc<std::sync::Mutex<Vec<String>>>,
    users: Arc<std::sync::Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl ModelPort for PromptRecordingModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let system = request
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let user = request
            .messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .map(|message| message.content.clone())
            .unwrap_or_default();
        let index = {
            let mut systems = self.systems.lock().unwrap();
            let mut users = self.users.lock().unwrap();
            systems.push(system);
            users.push(user);
            systems.len() - 1
        };
        let output = self
            .outputs
            .get(index)
            .or_else(|| self.outputs.last())
            .cloned()
            .unwrap_or_default();
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(output),
        )])))
    }
}

struct SceneAuditModel {
    outputs: Vec<String>,
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl ModelPort for SceneAuditModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let joined = request
            .messages
            .iter()
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let index = {
            let mut seen = self.seen.lock().unwrap();
            let index = seen.len();
            seen.push(joined);
            index
        };
        let output = self
            .outputs
            .get(index)
            .or_else(|| self.outputs.last())
            .cloned()
            .unwrap_or_default();
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(output),
        )])))
    }
}

/// 按系统提示词区分导演和演员，专门验证两条生成路径并发时不会互相覆盖。
struct DirectorRouteModel;

#[async_trait::async_trait]
impl ModelPort for DirectorRouteModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let system = request
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let output = if system.contains("暗场导演") {
            json!({
                "action": "add_event",
                "payload": {
                    "event": "门外传来两短一长的敲门声",
                    "observable": "门板被敲了三下，掌柜抬头看向门口"
                },
                "reason": "给这一拍一个可观察的变化"
            })
            .to_string()
        } else {
            r#"{"speak":true,"text":"我去开门。","turn_type":"full"}"#.to_string()
        };
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(output),
        )])))
    }
}

/// 按系统提示词区分旁白和演员，验证两条流可以并发生成。
struct NarratorRouteModel;

#[async_trait::async_trait]
impl ModelPort for NarratorRouteModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        if is_mind_self_edit(&request) {
            return Ok(mind_self_edit_stream());
        }
        let system = request
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .map(|message| message.content.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let output = if system.contains("旁白 Agent") {
            r#"{"text":"灯影在墙上晃了一下。"}"#.to_string()
        } else {
            r#"{"speak":true,"text":"炉火很旺。","turn_type":"full"}"#.to_string()
        };
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content(output),
        )])))
    }
}

struct TestApp {
    router: Router,
    store: Store,
    state: Arc<ApiState>,
    _root: PathBuf,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self._root);
    }
}

fn test_app() -> TestApp {
    test_app_with_limits(ApiLimits::default())
}

fn test_app_with_limits(limits: ApiLimits) -> TestApp {
    test_app_with_model(Arc::new(EmptyModel), limits)
}

fn test_app_with_model(model: Arc<dyn ModelPort>, limits: ApiLimits) -> TestApp {
    test_app_full(model, limits, None, Vec::new())
}

/// 只放行指定来源的实例，用来验证跨域策略确实按白名单工作。
fn test_app_with_cors(origin: &str) -> TestApp {
    test_app_full(
        Arc::new(EmptyModel),
        ApiLimits::default(),
        None,
        vec![HeaderValue::from_str(origin).unwrap()],
    )
}

fn test_app_with_token(token: &str) -> TestApp {
    test_app_full(
        Arc::new(EmptyModel),
        ApiLimits::default(),
        Some(token.into()),
        Vec::new(),
    )
}

fn test_app_full(
    model: Arc<dyn ModelPort>,
    limits: ApiLimits,
    auth_token: Option<String>,
    cors_origins: Vec<HeaderValue>,
) -> TestApp {
    test_app_full_with_mcp(model, limits, auth_token, cors_origins, None)
}

fn test_app_with_mcp_config(path: std::path::PathBuf) -> TestApp {
    test_app_full_with_mcp(
        Arc::new(EmptyModel),
        ApiLimits::default(),
        None,
        Vec::new(),
        Some(path),
    )
}

fn test_app_with_transcription(transcription: Arc<dyn TranscriptionPort>) -> TestApp {
    let root = std::env::temp_dir().join(format!("dimworld-asr-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let store = Store::new(&root).unwrap();
    let engine = Arc::new(Engine::new(
        store.clone(),
        Arc::new(EmptyModel),
        EngineConfig::default(),
    ));
    let mut services = MediaServices::disabled(&root);
    services.transcription = Some(transcription);
    let state = Arc::new(ApiState {
        engine,
        web_dir: root.join("web"),
        agent_workspace: root.join("agent-workspace"),
        provider_id: "openai".into(),
        services,
        extensions: Arc::new(ExtensionHost::new(&root)),
        limits: ApiLimits::default(),
        auth_token: None,
        browser_allow_local: false,
        maintenance: Arc::new(AsyncRwLock::new(())),
        cors_origins: Vec::new(),
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(RwLock::new(Vec::new())),
        mcp_config_path: Arc::new(RwLock::new(None)),
        mcp_status: Arc::new(Mutex::new(McpRuntimeStatus::default())),
        mcp_oauth_pending: Arc::new(Mutex::new(HashMap::new())),
        agent_cancellations: Arc::new(Mutex::new(HashMap::new())),
        agent_steers: Arc::new(Mutex::new(HashMap::new())),
        agent_approvals: Arc::new(AgentApprovalHub::new()),
        agent_hooks: Arc::new(std::sync::RwLock::new(crate::AgentHooks::none())),
        watch: Arc::new(crate::WatchService::new(&root)),
        director_enabled: false,
        director_mode: String::new(),
        providers: None,
    });
    TestApp {
        router: router(state.clone()),
        store,
        state,
        _root: root,
    }
}

fn test_app_with_embedding(embedding: Arc<dyn dimworld_services::EmbeddingPort>) -> TestApp {
    let root = std::env::temp_dir().join(format!("dimworld-embed-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let store = Store::new(&root).unwrap();
    let engine = Arc::new(Engine::new(
        store.clone(),
        Arc::new(EmptyModel),
        EngineConfig::default(),
    ));
    let mut services = MediaServices::disabled(&root);
    services.embedding = Some(embedding);
    services.embedding_model = "fake-embed".into();
    services.embedding_provider = "hash".into();
    let state = Arc::new(ApiState {
        engine,
        web_dir: root.join("web"),
        agent_workspace: root.join("agent-workspace"),
        provider_id: "openai".into(),
        services,
        extensions: Arc::new(ExtensionHost::new(&root)),
        limits: ApiLimits::default(),
        auth_token: None,
        browser_allow_local: false,
        maintenance: Arc::new(AsyncRwLock::new(())),
        cors_origins: Vec::new(),
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(RwLock::new(Vec::new())),
        mcp_config_path: Arc::new(RwLock::new(None)),
        mcp_status: Arc::new(Mutex::new(McpRuntimeStatus::default())),
        mcp_oauth_pending: Arc::new(Mutex::new(HashMap::new())),
        agent_cancellations: Arc::new(Mutex::new(HashMap::new())),
        agent_steers: Arc::new(Mutex::new(HashMap::new())),
        agent_approvals: Arc::new(AgentApprovalHub::new()),
        agent_hooks: Arc::new(std::sync::RwLock::new(crate::AgentHooks::none())),
        watch: Arc::new(crate::WatchService::new(&root)),
        director_enabled: false,
        director_mode: String::new(),
        providers: None,
    });
    TestApp {
        router: router(state.clone()),
        store,
        state,
        _root: root,
    }
}

fn test_app_full_with_mcp(
    model: Arc<dyn ModelPort>,
    limits: ApiLimits,
    auth_token: Option<String>,
    cors_origins: Vec<HeaderValue>,
    mcp_config_path: Option<std::path::PathBuf>,
) -> TestApp {
    test_app_full_services(
        model,
        limits,
        auth_token,
        cors_origins,
        mcp_config_path,
        None,
    )
}

fn test_app_full_services(
    model: Arc<dyn ModelPort>,
    limits: ApiLimits,
    auth_token: Option<String>,
    cors_origins: Vec<HeaderValue>,
    mcp_config_path: Option<std::path::PathBuf>,
    image: Option<Arc<dyn ImagePort>>,
) -> TestApp {
    test_app_full_services_director(
        model,
        limits,
        auth_token,
        cors_origins,
        mcp_config_path,
        image,
        false,
        String::new(),
    )
}

fn test_app_with_director(model: Arc<dyn ModelPort>, mode: &str) -> TestApp {
    test_app_full_services_director(
        model,
        ApiLimits::default(),
        None,
        Vec::new(),
        None,
        None,
        true,
        mode.to_string(),
    )
}

#[allow(clippy::too_many_arguments)]
fn test_app_full_services_director(
    model: Arc<dyn ModelPort>,
    limits: ApiLimits,
    auth_token: Option<String>,
    cors_origins: Vec<HeaderValue>,
    mcp_config_path: Option<std::path::PathBuf>,
    image: Option<Arc<dyn ImagePort>>,
    director_enabled: bool,
    director_mode: String,
) -> TestApp {
    let root = std::env::temp_dir().join(format!("dimworld-api-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let store = Store::new(&root).unwrap();
    let engine = Arc::new(Engine::new(store.clone(), model, EngineConfig::default()));
    let mut services = MediaServices::disabled(&root);
    services.image = image;
    services.image_model = "fake-image".into();
    let state = Arc::new(ApiState {
        engine,
        web_dir: root.join("web"),
        agent_workspace: root.join("agent-workspace"),
        provider_id: "openai".into(),
        services,
        extensions: Arc::new(ExtensionHost::new(&root)),
        limits,
        auth_token,
        browser_allow_local: false,
        maintenance: Arc::new(AsyncRwLock::new(())),
        cors_origins,
        agent_tools: Vec::new(),
        mcp_tools: Arc::new(RwLock::new(Vec::new())),
        mcp_config_path: Arc::new(RwLock::new(mcp_config_path)),
        mcp_status: Arc::new(Mutex::new(McpRuntimeStatus::default())),
        mcp_oauth_pending: Arc::new(Mutex::new(HashMap::new())),
        agent_cancellations: Arc::new(Mutex::new(HashMap::new())),
        agent_steers: Arc::new(Mutex::new(HashMap::new())),
        agent_approvals: Arc::new(AgentApprovalHub::new()),
        agent_hooks: Arc::new(std::sync::RwLock::new(crate::AgentHooks::none())),
        watch: Arc::new(crate::WatchService::new(&root)),
        director_enabled,
        director_mode,
        providers: None,
    });
    TestApp {
        router: router(state.clone()),
        store,
        state,
        _root: root,
    }
}

async fn call(
    app: &TestApp,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    call_with_headers(app, method, uri, body, &[]).await
}

async fn call_raw(
    app: &TestApp,
    method: Method,
    uri: &str,
    body: Vec<u8>,
    content_type: &str,
) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", content_type);
    if body.is_empty() {
        request = Request::builder().method("GET").uri(uri);
    }
    let response = app
        .router
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec())
}

async fn call_with_headers(
    app: &TestApp,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = match body {
        Some(value) => {
            request = request.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }))
    };
    (status, value)
}

mod part1;
mod part1b;
mod part1c;

mod part2;
mod part3;
mod part4;
mod part5;
