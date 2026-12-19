// 从 lib.rs 拆出的单元测试。子模块看不到父模块的私有 import，这里显式补齐。

use super::*;
use async_trait::async_trait;
use serde_json::json;

fn sample_request() -> ChatRequest {
    ChatRequest {
        model: "test-model".into(),
        messages: vec![
            InMessage::new("system", "You write {{char}}."),
            InMessage::named("user", "example_user", "Hello"),
            InMessage::named("assistant", "example_assistant", "Well met."),
            InMessage::new("user", "Open the door."),
        ],
        temperature: 1.0,
        top_p: 0.9,
        max_tokens: Some(300),
        frequency_penalty: 0.4,
        presence_penalty: 0.2,
        top_k: Some(40),
        min_p: 0.05,
        repetition_penalty: 1.1,
        dynatemp_range: 0.0,
        dynatemp_exponent: 1.0,
        logit_bias: std::collections::BTreeMap::from([("50256".into(), -1.0)]),
        reasoning_effort: Some("medium".into()),
        stop: vec!["\nUser:".into()],
        tools: Vec::new(),
    }
}

#[test]
fn parses_openai_usage_only_frame() {
    // OpenAI `stream_options.include_usage` 的收尾帧：choices 空、只有 usage。
    match parse_openai_sse(
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1234,\"completion_tokens\":56,\"prompt_tokens_details\":{\"cached_tokens\":1024}}}\n\n",
    ) {
        SseBlock::Usage(usage) => {
            assert_eq!(usage.prompt_tokens, 1234);
            assert_eq!(usage.completion_tokens, 56);
            assert_eq!(usage.cached_tokens, 1024);
        }
        _ => panic!("期望解析出 usage 帧"),
    }
}

#[test]
fn parses_deepseek_style_usage_without_details() {
    match parse_openai_sse(
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":900,\"completion_tokens\":12,\"cached_tokens\":640}}\n\n",
    ) {
        SseBlock::Usage(usage) => assert_eq!(usage.cached_tokens, 640),
        _ => panic!("DeepSeek 的 cached_tokens 直接挂在 usage 上"),
    }
}

#[test]
fn usage_frame_without_prompt_tokens_is_still_ignored() {
    // 有的端点只报 completion_tokens；缺 prompt_tokens 时不能当成账，
    // 否则用量统计会莫名其妙归零。
    match parse_openai_sse("data: {\"choices\":[],\"usage\":{\"completion_tokens\":7}}\n\n") {
        SseBlock::Ignore => {}
        _ => panic!("不完整的 usage 应当忽略"),
    }
}

#[test]
fn parses_openai_sse_delta() {
    match parse_openai_sse("data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n") {
        SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Hello")),
        _ => panic!("expected delta"),
    }
}

#[test]
fn parses_anthropic_delta_and_stop() {
    let delta = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Bonjour\"}}\n\n";
    match parse_anthropic_sse(delta) {
        SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Bonjour")),
        _ => panic!("expected delta"),
    }
    assert!(matches!(
        parse_anthropic_sse("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"),
        SseBlock::Done
    ));
}

#[test]
fn parses_gemini_parts() {
    let block = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"你好\"},{\"text\":\"，旅人\"}]}}]}\n\n";
    match parse_gemini_sse(block) {
        SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("你好，旅人")),
        _ => panic!("expected delta"),
    }
}

#[test]
fn parses_text_completion_delta() {
    match parse_text_completion_sse("data: {\"choices\":[{\"text\":\"Once\"}]}\n\n") {
        SseBlock::Delta { content, .. } => assert_eq!(content.as_deref(), Some("Once")),
        _ => panic!("expected delta"),
    }
}

#[test]
fn request_body_carries_sampling_and_names() {
    let body = build_request_body(&sample_request());
    assert_eq!(body["model"], "test-model");
    assert!((body["top_p"].as_f64().unwrap() - 0.9).abs() < 1e-6);
    assert!((body["frequency_penalty"].as_f64().unwrap() - 0.4).abs() < 1e-6);
    assert!((body["presence_penalty"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    assert_eq!(body["max_tokens"], 300);
    assert_eq!(body["stop"][0], "\nUser:");
    assert_eq!(body["messages"][1]["name"], "example_user");
}

#[test]
fn request_body_asks_for_usage_frame() {
    let request = sample_request();
    let body = build_request_body(&request);
    assert_eq!(body["stream_options"]["include_usage"], true);
    let bare = build_request_body_without_usage(&request);
    assert!(bare.get("stream_options").is_none());
    let text = build_text_completion_body(&request);
    assert_eq!(text["stream_options"]["include_usage"], true);
    let text_bare = build_text_completion_body_without_usage(&request);
    assert!(text_bare.get("stream_options").is_none());
}

#[test]
fn only_4xx_complaining_about_stream_options_triggers_fallback() {
    assert!(rejects_stream_options(
        400,
        r#"{"error":{"message":"Unrecognized request argument supplied: stream_options"}}"#
    ));
    assert!(rejects_stream_options(422, "unknown field stream_options"));
    assert!(!rejects_stream_options(400, "context length exceeded"));
    assert!(!rejects_stream_options(500, "stream_options boom"));
}

fn sample_tool() -> ChatToolSpec {
    ChatToolSpec::new(
        "dice.roll",
        "掷骰子",
        json!({"type": "object", "properties": {"sides": {"type": "integer"}}}),
    )
}

#[test]
fn request_body_carries_native_tools() {
    let mut request = sample_request();
    request.tools = vec![sample_tool()];
    let body = build_request_body(&request);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "dice.roll");
    assert_eq!(body["tool_choice"], "auto");

    let anthropic = build_anthropic_body(&request);
    assert_eq!(anthropic["tools"][0]["name"], "dice.roll");
    assert_eq!(anthropic["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(anthropic["tool_choice"]["type"], "auto");

    let gemini = build_gemini_body(&request);
    assert_eq!(
        gemini["tools"][0]["functionDeclarations"][0]["name"],
        "dice.roll"
    );
    assert_eq!(
        gemini["toolConfig"]["functionCallingConfig"]["mode"],
        "AUTO"
    );
}

#[test]
fn request_body_carries_tool_history() {
    let mut request = sample_request();
    request.messages = vec![
        InMessage::new("system", "你是决策器"),
        InMessage::new("user", "掷骰"),
        InMessage::tool_call("call_1", "dice.roll", "{\"sides\":20}"),
        InMessage::tool_result("call_1", "dice.roll", "{\"total\":16}"),
        InMessage::new("user", "继续"),
    ];

    let openai = build_request_body(&request);
    assert_eq!(openai["messages"][2]["role"], "assistant");
    assert_eq!(openai["messages"][2]["tool_calls"][0]["id"], "call_1");
    assert_eq!(
        openai["messages"][2]["tool_calls"][0]["function"]["name"],
        "dice.roll"
    );
    assert_eq!(openai["messages"][3]["role"], "tool");
    assert_eq!(openai["messages"][3]["tool_call_id"], "call_1");

    let anthropic = build_anthropic_body(&request);
    assert_eq!(anthropic["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(anthropic["messages"][1]["content"][0]["name"], "dice.roll");
    assert_eq!(
        anthropic["messages"][2]["content"][0]["type"],
        "tool_result"
    );
    assert_eq!(
        anthropic["messages"][2]["content"][0]["tool_use_id"],
        "call_1"
    );

    let gemini = build_gemini_body(&request);
    assert_eq!(
        gemini["contents"][1]["parts"][0]["functionCall"]["name"],
        "dice.roll"
    );
    assert_eq!(
        gemini["contents"][2]["parts"][0]["functionResponse"]["name"],
        "dice.roll"
    );
}

#[test]
fn parses_openai_tool_call_fragments() {
    let block = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"dice.roll","arguments":"{\"sides\":20}"}}]}}]}"#;
    match parse_openai_sse(block) {
        SseBlock::Delta { tool_calls, .. } => {
            assert_eq!(tool_calls.len(), 1);
            assert_eq!(tool_calls[0].index, 0);
            assert_eq!(tool_calls[0].id, "call_1");
            assert_eq!(tool_calls[0].name, "dice.roll");
            assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
        }
        _ => panic!("expected tool call delta"),
    }
}

#[test]
fn parses_anthropic_tool_use_stream() {
    let start = r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"dice.roll","input":{}}}"#;
    match parse_anthropic_sse(start) {
        SseBlock::Delta { tool_calls, .. } => {
            assert_eq!(tool_calls[0].index, 1);
            assert_eq!(tool_calls[0].id, "toolu_1");
            assert_eq!(tool_calls[0].name, "dice.roll");
            assert!(tool_calls[0].arguments.is_empty());
        }
        _ => panic!("expected tool_use start"),
    }

    let delta = r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"sides\":20}"}}"#;
    match parse_anthropic_sse(delta) {
        SseBlock::Delta { tool_calls, .. } => {
            assert_eq!(tool_calls[0].index, 1);
            assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
        }
        _ => panic!("expected input_json_delta"),
    }
}

#[test]
fn parses_gemini_function_call() {
    let block = r#"data: {"candidates":[{"content":{"parts":[{"functionCall":{"name":"dice.roll","args":{"sides":20}}}]}}]}"#;
    match parse_gemini_sse(block) {
        SseBlock::Delta { tool_calls, .. } => {
            assert_eq!(tool_calls[0].name, "dice.roll");
            assert_eq!(tool_calls[0].arguments, r#"{"sides":20}"#);
        }
        _ => panic!("expected function call"),
    }
}

#[test]
fn anthropic_moves_system_out_and_keeps_names() {
    let body = build_anthropic_body(&sample_request());
    assert_eq!(body["system"], "You write {{char}}.");
    assert_eq!(body["messages"].as_array().unwrap().len(), 3);
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "example_user: Hello");
    assert_eq!(body["max_tokens"], 300);
    assert_eq!(body["stop_sequences"][0], "\nUser:");
}

#[test]
fn gemini_uses_model_role_and_system_instruction() {
    let body = build_gemini_body(&sample_request());
    assert_eq!(body["contents"].as_array().unwrap().len(), 3);
    assert_eq!(body["contents"][1]["role"], "model");
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "You write {{char}}."
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 300);
}

#[test]
fn text_completion_flattens_messages() {
    let body = build_text_completion_body(&sample_request());
    let prompt = body["prompt"].as_str().unwrap();
    assert!(prompt.contains("System: You write {{char}}."));
    assert!(prompt.ends_with("\nAssistant:"));
}

#[test]
fn finds_event_boundary() {
    assert_eq!(find_subsequence(b"a\n\nb", b"\n\n"), Some(1));
    assert_eq!(find_subsequence(b"ab", b"\n\n"), None);
}

struct FlakyModel {
    failures: usize,
    calls: std::sync::atomic::AtomicUsize,
    status: u16,
}

impl FlakyModel {
    fn new(failures: usize, status: u16) -> Arc<Self> {
        Arc::new(Self {
            failures,
            calls: std::sync::atomic::AtomicUsize::new(0),
            status,
        })
    }
}

#[async_trait]
impl ModelPort for FlakyModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        if call <= self.failures {
            return Err(LlmError::Upstream(self.status, "temporary".into()));
        }
        Ok(ChatStream::new(futures_util::stream::iter(vec![Ok(
            ChatDelta::Content("ok".to_string()),
        )])))
    }
}

#[tokio::test]
async fn retries_retryable_upstream_errors_then_succeeds() {
    let model = FlakyModel::new(2, 503);
    let retrying = RetryingModel::new(model.clone(), RetryPolicy::new(3, 0));
    assert!(retrying.stream_chat(sample_request()).await.is_ok());
    assert_eq!(model.calls.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[tokio::test]
async fn does_not_retry_bad_request_or_exhausted_attempts() {
    let bad = FlakyModel::new(9, 400);
    let retrying = RetryingModel::new(bad.clone(), RetryPolicy::new(3, 0));
    assert!(retrying.stream_chat(sample_request()).await.is_err());
    assert_eq!(bad.calls.load(std::sync::atomic::Ordering::SeqCst), 1);

    let down = FlakyModel::new(9, 503);
    let retrying = RetryingModel::new(down.clone(), RetryPolicy::new(3, 0));
    assert!(retrying.stream_chat(sample_request()).await.is_err());
    assert_eq!(down.calls.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[test]
fn parses_model_catalog_with_and_without_reasoning_levels() {
    let catalog = parse_model_catalog(&json!({
        "data": [
            {
                "id": "vendor/alpha",
                "display_name": "Alpha",
                "context_length": 1000000,
                "context_window": 1000000,
                "max_input_tokens": 900000,
                "max_output_tokens": 64000,
                "created": 0,
                "created_at": "2025-01-01T00:00:00Z",
                "object": "model",
                "type": "model",
                "magpie_label": "Alpha · routing group",
                "native_endpoints": ["/v1/chat/completions"],
                "pricing": {
                    "prompt": "0.00000015",
                    "completion": "0.0000006",
                    "input_cache_read": 0
                },
                "reasoning": true,
                "reasoning_levels": ["low", "high", "max"],
                "tool_call": true,
                "supported_parameters": ["tools", "tool_choice", "reasoning"],
                "modalities": {"input": ["text", "image"], "output": ["text"]}
            },
            {
                "id": "vendor/beta",
                "supported_reasoning_levels": [{"effort": "none"}, {"effort": "high"}]
            },
            {"id": "vendor/gamma"}
        ]
    }))
    .unwrap();
    assert_eq!(catalog.len(), 3);
    assert_eq!(catalog[0].id, "vendor/alpha");
    assert_eq!(catalog[0].reasoning_levels, ["low", "high", "max"]);
    assert_eq!(catalog[0].context_length, Some(1_000_000));
    assert_eq!(catalog[0].context_window, Some(1_000_000));
    assert_eq!(catalog[0].max_input_tokens, Some(900_000));
    assert_eq!(catalog[0].created, Some(0));
    assert_eq!(
        catalog[0].created_at.as_deref(),
        Some("2025-01-01T00:00:00Z")
    );
    assert_eq!(catalog[0].object.as_deref(), Some("model"));
    assert_eq!(catalog[0].model_type.as_deref(), Some("model"));
    assert_eq!(
        catalog[0].magpie_label.as_deref(),
        Some("Alpha · routing group")
    );
    assert_eq!(catalog[0].native_endpoints, ["/v1/chat/completions"]);
    assert_eq!(
        catalog[0].pricing.get("prompt").map(String::as_str),
        Some("0.00000015")
    );
    assert_eq!(
        catalog[0]
            .pricing
            .get("input_cache_read")
            .map(String::as_str),
        Some("0")
    );
    assert!(catalog[0].tool_call);
    assert_eq!(
        catalog[0].supported_parameters,
        ["tools", "tool_choice", "reasoning"]
    );
    assert_eq!(catalog[0].input_modalities, ["text", "image"]);
    assert_eq!(catalog[0].output_modalities, ["text"]);
    assert_eq!(catalog[1].reasoning_levels, ["none", "high"]);
    assert!(!catalog[2].reasoning);
    assert!(catalog[2].reasoning_levels.is_empty());
}

#[test]
fn parses_model_catalog_from_models_key_and_nested_limits() {
    let catalog = parse_model_catalog(&json!({
        "models": [
            {
                "name": "deepseek-v4.1-flash",
                "display_name": "DeepSeek V4.1 Flash",
                "limit": { "context": 1000000, "output": 64000 },
                "reasoning": true
            },
            {
                "id": "deepseek-v4.1-flash",
                "limit": { "context": 1000000, "output": 64000 }
            }
        ]
    }))
    .unwrap();
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0].id, "deepseek-v4.1-flash");
    assert_eq!(
        catalog[0].display_name.as_deref(),
        Some("DeepSeek V4.1 Flash")
    );
    assert_eq!(catalog[0].context_length, Some(1_000_000));
    assert_eq!(catalog[0].max_output_tokens, Some(64_000));
    assert!(catalog[0].reasoning);

    let bare = parse_model_catalog(&json!([
        { "id": "a", "context_length": 0 },
        { "id": "b", "top_provider": { "context_length": 262144 } }
    ]))
    .unwrap();
    assert_eq!(bare.len(), 2);
    assert_eq!(bare[0].context_length, None);
    assert_eq!(bare[1].context_length, Some(262_144));
}

struct TaggedModel {
    tag: &'static str,
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}

#[async_trait]
impl ModelPort for TaggedModel {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        self.seen
            .lock()
            .expect("seen")
            .push(format!("{}:{}", self.tag, request.model));
        Ok(ChatStream::new(stream::iter(vec![Ok(ChatDelta::Content(
            self.tag.to_string(),
        ))])))
    }

    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        Ok(vec![ModelCatalogEntry {
            id: self.tag.to_string(),
            display_name: None,
            owned_by: None,
            context_length: None,
            context_window: None,
            max_input_tokens: None,
            max_output_tokens: None,
            created: None,
            created_at: None,
            object: None,
            model_type: None,
            magpie_label: None,
            reasoning: false,
            reasoning_levels: Vec::new(),
            tool_call: false,
            supported_parameters: Vec::new(),
            input_modalities: Vec::new(),
            output_modalities: Vec::new(),
            native_endpoints: Vec::new(),
            pricing: BTreeMap::new(),
        }])
    }
}

#[tokio::test]
async fn router_dispatches_by_provider_prefix_and_aggregates_models() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let default = Arc::new(TaggedModel {
        tag: "default",
        seen: Arc::clone(&seen),
    });
    let vendor = Arc::new(TaggedModel {
        tag: "vendor",
        seen: Arc::clone(&seen),
    });
    let router = ProviderRouter::new(default);
    router.install("vendor", vendor);
    router
        .stream_chat(ChatRequest {
            model: "vendor/model-a".into(),
            ..sample_request()
        })
        .await
        .expect("routed");
    router
        .stream_chat(ChatRequest {
            model: "gateway/model-b".into(),
            ..sample_request()
        })
        .await
        .expect("default");
    assert_eq!(
        seen.lock().expect("seen").as_slice(),
        ["vendor:model-a", "default:gateway/model-b"]
    );
    let ids: Vec<String> = router
        .list_models()
        .await
        .expect("catalog")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert!(ids.contains(&"default".to_string()));
    assert!(ids.contains(&"vendor/vendor".to_string()));
}

#[tokio::test]
async fn router_model_catalog_propagates_default_error_unless_other_provider_has_models() {
    let router = ProviderRouter::new(Arc::new(BrokenModel));
    assert!(router.list_models().await.is_err());

    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    router.install(
        "vendor",
        Arc::new(TaggedModel {
            tag: "vendor",
            seen,
        }),
    );
    let ids: Vec<String> = router
        .list_models()
        .await
        .expect("still list configured provider models")
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(ids, ["vendor/vendor"]);
}

struct BrokenModel;

#[async_trait]
impl ModelPort for BrokenModel {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Err(LlmError::Upstream(503, "unavailable".into()))
    }
}

struct HalfThenBroken;

#[async_trait]
impl ModelPort for HalfThenBroken {
    async fn stream_chat(&self, _request: ChatRequest) -> Result<ChatStream, LlmError> {
        Ok(ChatStream::new(stream::iter(vec![
            Ok(ChatDelta::Content("半".into())),
            Err(LlmError::Stream("中途断开".into())),
        ])))
    }
}

async fn collect_text(stream: &mut ChatStream) -> (String, Option<LlmError>) {
    let mut text = String::new();
    while let Some(item) = stream.next().await {
        match item {
            Ok(ChatDelta::Content(chunk)) => text.push_str(&chunk),
            Ok(_) => {}
            Err(err) => return (text, Some(err)),
        }
    }
    (text, None)
}

#[tokio::test]
async fn router_switches_to_fallback_when_primary_fails_before_first_delta() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let router = ProviderRouter::new(Arc::new(BrokenModel));
    router.install(
        "backup",
        Arc::new(TaggedModel {
            tag: "backup",
            seen: Arc::clone(&seen),
        }),
    );
    router.set_fallbacks(vec!["backup/model-b".into()]);
    let mut stream = router
        .stream_chat(ChatRequest {
            model: "gateway/model-a".into(),
            ..sample_request()
        })
        .await
        .expect("fallback stream");
    let (text, error) = collect_text(&mut stream).await;
    assert!(error.is_none());
    assert_eq!(text, "backup");
    assert_eq!(seen.lock().expect("seen").as_slice(), ["backup:model-b"]);
}

#[tokio::test]
async fn router_does_not_replay_after_the_first_delta() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let router = ProviderRouter::new(Arc::new(HalfThenBroken));
    router.install(
        "backup",
        Arc::new(TaggedModel {
            tag: "backup",
            seen: Arc::clone(&seen),
        }),
    );
    router.set_fallbacks(vec!["backup/model-b".into()]);
    let mut stream = router
        .stream_chat(ChatRequest {
            model: "gateway/model-a".into(),
            ..sample_request()
        })
        .await
        .expect("primary stream");
    let (text, error) = collect_text(&mut stream).await;
    assert_eq!(text, "半");
    assert!(
        error.is_some(),
        "已经出字后断开必须报错，不能悄悄换模型重放"
    );
    assert!(seen.lock().expect("seen").is_empty(), "备用模型不应被调用");
}

#[tokio::test]
async fn router_leaves_fallback_untouched_when_primary_works() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let router = ProviderRouter::new(Arc::new(TaggedModel {
        tag: "default",
        seen: Arc::clone(&seen),
    }));
    router.install(
        "backup",
        Arc::new(TaggedModel {
            tag: "backup",
            seen: Arc::clone(&seen),
        }),
    );
    router.set_fallbacks(vec!["backup/model-b".into()]);
    let mut stream = router.stream_chat(sample_request()).await.expect("primary");
    let (text, error) = collect_text(&mut stream).await;
    assert!(error.is_none());
    assert_eq!(text, "default");
    assert_eq!(
        seen.lock().expect("seen").as_slice(),
        ["default:test-model"]
    );
}

#[test]
fn fallback_chain_is_trimmed_deduped_and_capped() {
    let router = ProviderRouter::new(Arc::new(BrokenModel));
    router.set_fallbacks(vec![
        " a/one ".into(),
        "a/one".into(),
        "".into(),
        "b/two".into(),
        "c/three".into(),
        "d/four".into(),
        "e/five".into(),
    ]);
    assert_eq!(router.fallbacks(), ["a/one", "b/two", "c/three", "d/four"]);
}
