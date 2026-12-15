use super::*;
use crate::image::{
    apply_comfy_template, comfy_size, contains_comfy_placeholder, pollinations_url,
};
use crate::memory::hash_embed;
use async_trait::async_trait;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[test]
fn vector_clear_namespace_removes_all_chat_indexes() {
    let root = std::env::temp_dir().join(format!(
        "dimworld-vector-clear-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    let store = VectorStore::new(&root);
    store
        .save("group-demo", "chat-a", &VectorIndex::default())
        .unwrap();
    store
        .save("group-demo", "chat-b", &VectorIndex::default())
        .unwrap();
    assert!(store.index_path("group-demo", "chat-a").exists());
    assert!(store.index_path("group-demo", "chat-b").exists());

    store.clear_namespace("group-demo").unwrap();

    assert!(!root.join("group-demo").exists());
    assert!(!store.index_path("group-demo", "chat-a").exists());
    assert!(!store.index_path("group-demo", "chat-b").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn image_extension_detects_png_jpeg_and_webp() {
    assert_eq!(
        image_extension(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        "png"
    );
    assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0x00]), "jpg");
    let mut webp = b"RIFF0000WEBP".to_vec();
    webp[4..8].copy_from_slice(b"1234");
    assert_eq!(image_extension(&webp), "webp");
    assert_eq!(image_extension(b"not-an-image"), "png");
}

#[test]
fn pollinations_url_encodes_prompt_and_size() {
    let url = pollinations_url(
        "https://image.pollinations.ai/",
        "red circle / flat icon",
        Some("512x704"),
        "flux",
    )
    .unwrap();
    assert!(url.path().contains("red%20circle%20%2F%20flat%20icon"));
    let query = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(query.get("width").map(|value| value.as_ref()), Some("512"));
    assert_eq!(query.get("height").map(|value| value.as_ref()), Some("704"));
    assert_eq!(query.get("model").map(|value| value.as_ref()), Some("flux"));
    assert_eq!(
        query.get("nologo").map(|value| value.as_ref()),
        Some("true")
    );
}

#[test]
fn pollinations_model_only_accepts_known_names() {
    let image = PollinationsImage::new("https://image.pollinations.ai", "sana");
    assert_eq!(image.model_name(Some("pollinations/turbo")), "turbo");
    assert_eq!(image.model_name(Some("pollinations/sana")), "sana");
    assert_eq!(image.model_name(Some("unknown/model")), "sana");
}

#[test]
fn strips_ansi_and_parses_local_image_path() {
    let stdout =
            b"\x1b[32m\xe2\x9c\x85 \xe5\x9b\xbe\xe7\x89\x87\xe5\xb7\xb2\xe7\x94\x9f\xe6\x88\x90: C:\\Users\\me\\Pictures\\image_1.png\x1b[0m\n";
    assert_eq!(
        parse_generated_image_path(stdout),
        Some(PathBuf::from("C:\\Users\\me\\Pictures\\image_1.png"))
    );
    assert_eq!(strip_ansi("\x1b[31mred\x1b[0m"), "red");
    let edited = "✅ 图片已编辑: C:\\Users\\me\\Pictures\\image_2.png\n";
    assert_eq!(
        parse_generated_image_path(edited.as_bytes()),
        Some(PathBuf::from("C:\\Users\\me\\Pictures\\image_2.png"))
    );
}

#[test]
fn cleans_skill_logs_and_extracts_ocr_block() {
    let raw = "INFO: loading model\n正文第一行\n正文第二行\nWARN: slow\n";
    assert_eq!(clean_skill_text(raw.as_bytes()), "正文第一行\n正文第二行");
    let ocr = "\n[1/4] Checking environment...\n------------------------------------------------------------------------\n识别出的第一行\n识别出的第二行\n------------------------------------------------------------------------\n[OK] OCR complete | 1 image(s) | 2 line(s)\n";
    assert_eq!(parse_ocr_text(ocr), "识别出的第一行\n识别出的第二行");
    assert_eq!(parse_ocr_text("[no text found]"), "[no text found]");
}

#[tokio::test]
#[ignore = "需要本机 Chrome 与一个正在监听的网页，默认不跑"]
async fn cdp_browser_opens_and_snapshots_real_chrome() {
    let dir =
        std::env::temp_dir().join(format!("dimworld-cdp-browser-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let browser = CdpBrowser::new(dir.clone());
    let opened = browser
        .run(BrowserRequest {
            action: "open".into(),
            url: Some("http://127.0.0.1:8014".into()),
            selector: None,
            text: None,
            submit: false,
            x: None,
            y: None,
            dy: None,
            path: None,
            expression: None,
            timeout_ms: Some(30_000),
        })
        .await
        .expect("打开页面");
    assert!(!opened.value["title"].as_str().unwrap_or("").is_empty());
    let snapshot = browser
        .run(BrowserRequest {
            action: "snapshot".into(),
            url: None,
            selector: None,
            text: None,
            submit: false,
            x: None,
            y: None,
            dy: None,
            path: None,
            expression: None,
            timeout_ms: Some(30_000),
        })
        .await
        .expect("读取快照");
    assert!(
        !snapshot.value["elements"]
            .as_array()
            .map(|items| items.is_empty())
            .unwrap_or(true)
    );
    let _ = browser
        .run(BrowserRequest {
            action: "close".into(),
            url: None,
            selector: None,
            text: None,
            submit: false,
            x: None,
            y: None,
            dy: None,
            path: None,
            expression: None,
            timeout_ms: Some(10_000),
        })
        .await;
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn accepts_partial_local_skill_sets() {
    let root = std::env::temp_dir().join(format!(
        "dimworld-local-media-partial-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("local-ocr-npu").join("scripts")).unwrap();
    std::fs::write(
        root.join("local-ocr-npu").join("scripts").join("run.ps1"),
        "",
    )
    .unwrap();
    let media = LocalSkillMedia::new(&root).expect("只装 OCR 技能也应允许启动");
    assert!(!media.skills_root.join("local-tts").exists());
    let missing = LocalSkillMedia::new(root.join("missing-root"))
        .err()
        .expect("不存在的根目录必须报错")
        .to_string();
    assert!(missing.contains("不存在"), "{missing}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hash_embedding_is_normalized_and_deterministic() {
    let a = hash_embed("林间旅店 北境封锁", 128);
    let b = hash_embed("林间旅店 北境封锁", 128);
    assert_eq!(a, b);
    let norm = a.iter().map(|v| v * v).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-5);
}

#[test]
fn cosine_search_returns_related_chunk() {
    let index = VectorIndex {
        model: "hash".into(),
        entries: vec![
            VectorEntry {
                id: "a".into(),
                text: "北境封锁，旅店老板提到山路有雪".into(),
                vector: hash_embed("北境封锁 山路 雪", 128),
                metadata: json!({}),
            },
            VectorEntry {
                id: "b".into(),
                text: "厨房里烤着面包".into(),
                vector: hash_embed("厨房 面包", 128),
                metadata: json!({}),
            },
        ],
    };
    let query = hash_embed("北境 封锁", 128);
    let hits = search_index(&index, &query, 3);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].id, "a");
}

#[test]
fn vector_store_roundtrip() {
    let root = std::env::temp_dir().join(format!("dimworld-vectors-{}", uuid::Uuid::new_v4()));
    let store = VectorStore::new(&root);
    let entry = VectorEntry {
        id: "m1".into(),
        text: "你好".into(),
        vector: vec![1.0, 0.0],
        metadata: json!({"message_index": 0}),
    };
    store
        .upsert("seraphina", "default", "test", vec![entry])
        .unwrap();
    let (count, model) = store.status("seraphina", "default").unwrap();
    assert_eq!(count, 1);
    assert_eq!(model, "test");
    let hits = store
        .search("seraphina", "default", &[1.0, 0.0], 2)
        .unwrap();
    assert_eq!(hits.len(), 1);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn chunks_long_paragraphs() {
    let chunks = chunk_text(
        "短段\n\n这是一段超过三十个字符的叙述，需要被切开以便进入向量索引。",
        18,
    );
    assert!(chunks.len() >= 2);
}

fn entry(id: &str, message_index: u64) -> VectorEntry {
    VectorEntry {
        id: id.into(),
        text: format!("第 {message_index} 条记忆"),
        vector: vec![1.0, 0.0],
        metadata: json!({ "message_index": message_index }),
    }
}

#[test]
fn append_keeps_old_entries_and_reads_back() {
    let root = std::env::temp_dir().join(format!("dimworld-append-{}", uuid::Uuid::new_v4()));
    let store = VectorStore::new(&root);
    let first = Arc::new(VectorIndex {
        model: "hash".into(),
        entries: vec![entry("m0", 0), entry("m1", 1)],
    });
    store
        .append_shared("s", "c", &first, &first.entries)
        .unwrap();
    // 追加两条：文件里应该变成 4 条，且不重写已有 2 条。
    let second = Arc::new(VectorIndex {
        model: "hash".into(),
        entries: vec![
            entry("m0", 0),
            entry("m1", 1),
            entry("m2", 2),
            entry("m3", 3),
        ],
    });
    store
        .append_shared("s", "c", &second, &second.entries[2..])
        .unwrap();
    let (count, model) = store.status("s", "c").unwrap();
    assert_eq!(count, 4);
    assert_eq!(model, "hash");
    // 再读一次文件，确认不是只靠缓存。
    let reread = VectorStore::new(&root).load("s", "c").unwrap();
    assert_eq!(reread.entries.len(), 4);
    assert_eq!(reread.entries[3].id, "m3");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn old_single_object_index_still_loads() {
    let root = std::env::temp_dir().join(format!("dimworld-old-{}", uuid::Uuid::new_v4()));
    let store = VectorStore::new(&root);
    let path = store.index_path("s", "c");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // 老格式：整份一个 JSON 对象，没有格式标记。
    let legacy = serde_json::json!({
        "model": "legacy",
        "entries": [{"id": "m0", "text": "旧索引", "vector": [1.0, 0.0], "metadata": {}}]
    });
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let (count, model) = store.status("s", "c").unwrap();
    assert_eq!(count, 1);
    assert_eq!(model, "legacy");
    // 老格式上加追加：应退回全量重写，并升级成新格式。
    let upgraded = Arc::new(VectorIndex {
        model: "legacy".into(),
        entries: vec![entry("m0", 0), entry("m1", 1)],
    });
    store
        .append_shared("s", "c", &upgraded, &upgraded.entries[1..])
        .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("{\"format\":\"dimworld-vectors-v1\""));
    assert_eq!(store.load("s", "c").unwrap().entries.len(), 2);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn torn_last_line_is_skipped_not_fatal() {
    let root = std::env::temp_dir().join(format!("dimworld-torn-{}", uuid::Uuid::new_v4()));
    let store = VectorStore::new(&root);
    let path = store.index_path("s", "c");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text = String::new();
    text.push_str("{\"format\":\"dimworld-vectors-v1\",\"model\":\"hash\"}\n");
    text.push_str(&serde_json::to_string(&entry("m0", 0)).unwrap());
    text.push('\n');
    // 模拟写到一半被杀：最后一行只有半截，且没有换行。
    text.push_str("{\"id\":\"m1\",\"text\":\"半");
    fs::write(&path, text).unwrap();
    let index = store.load("s", "c").unwrap();
    assert_eq!(index.entries.len(), 1);
    // 继续追加时应补一个换行，坏行被隔离，新条目仍可读。
    let next = Arc::new(VectorIndex {
        model: "hash".into(),
        entries: vec![entry("m0", 0), entry("m2", 2)],
    });
    store
        .append_shared("s", "c", &next, &next.entries[1..])
        .unwrap();
    let index = VectorStore::new(&root).load("s", "c").unwrap();
    assert_eq!(index.entries.len(), 2);
    assert_eq!(index.entries[1].id, "m2");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn duplicate_ids_collapse_and_last_wins() {
    let root = std::env::temp_dir().join(format!("dimworld-dup-{}", uuid::Uuid::new_v4()));
    let store = VectorStore::new(&root);
    let path = store.index_path("s", "c");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let old = VectorEntry {
        id: "m0-c0".into(),
        text: "旧版本".into(),
        vector: vec![1.0, 0.0],
        metadata: json!({ "message_index": 0 }),
    };
    let new = VectorEntry {
        id: "m0-c0".into(),
        text: "新版本".into(),
        vector: vec![1.0, 0.0],
        metadata: json!({ "message_index": 0 }),
    };
    let mut text = String::from("{\"format\":\"dimworld-vectors-v1\",\"model\":\"hash\"}\n");
    for entry in [&old, &new] {
        text.push_str(&serde_json::to_string(entry).unwrap());
        text.push('\n');
    }
    fs::write(&path, text).unwrap();

    let index = store.load("s", "c").unwrap();
    assert_eq!(index.entries.len(), 1, "重复 id 应该塌成一条");
    assert_eq!(index.entries[0].text, "新版本", "后者胜出");

    // 没有重复时顺序必须原样保留。
    let clean = VectorIndex {
        model: "hash".into(),
        entries: vec![entry("m2", 2), entry("m0", 0), entry("m1", 1)],
    };
    store.save("s", "c", &clean).unwrap();
    let back = store.load("s", "c").unwrap();
    assert_eq!(
        back.entries
            .iter()
            .map(|e| e.id.as_str())
            .collect::<Vec<_>>(),
        vec!["m2", "m0", "m1"]
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn comfy_size_normalizes_and_rejects_extremes() {
    assert_eq!(comfy_size(Some("1024x768")).unwrap(), (1024, 768));
    assert_eq!(comfy_size(None).unwrap(), (1024, 1024));
    assert_eq!(comfy_size(Some("1025×769")).unwrap(), (1024, 768));
    assert!(comfy_size(Some("128x128")).is_err());
    assert!(comfy_size(Some("4096x4096")).is_err());
}

#[test]
fn comfy_template_replaces_strings_and_numbers() {
    let template = json!({
        "1": {"class_type": "CLIPTextEncode", "inputs": {"text": "{{prompt}}"}},
        "2": {"class_type": "EmptyLatentImage", "inputs": {"width": "{{width}}", "height": "{{height}}"}},
        "3": {"class_type": "KSampler", "inputs": {"seed": "{{seed}}"}}
    });
    let vars = vec![
        ("prompt", Value::String("一只橘猫".into())),
        ("width", json!(1024)),
        ("height", json!(768)),
        ("seed", json!(42)),
    ];
    let out = apply_comfy_template(template, &vars);
    assert_eq!(out.pointer("/1/inputs/text").unwrap(), "一只橘猫");
    assert_eq!(out.pointer("/2/inputs/width").unwrap(), &json!(1024));
    assert_eq!(out.pointer("/3/inputs/seed").unwrap(), &json!(42));
    assert!(!contains_comfy_placeholder(&out));
}

#[test]
fn comfy_template_leaves_unknown_placeholder_visible() {
    let out = apply_comfy_template(
        json!({"x": "{{unknown}}"}),
        &[("prompt", Value::String("猫".into()))],
    );
    assert!(contains_comfy_placeholder(&out));
}

#[test]
fn comfy_edit_template_binds_uploaded_image() {
    let template = json!({
        "4": {"class_type": "LoadImage", "inputs": {"image": "{{image}}"}},
        "5": {"class_type": "TextEncodeQwenImageEditPlus", "inputs": {"prompt": "{{prompt}}"}}
    });
    let vars = vec![
        ("prompt", Value::String("改成夜晚".into())),
        ("image", Value::String("dimworld-source.png".into())),
    ];
    let out = apply_comfy_template(template, &vars);
    assert_eq!(
        out.pointer("/4/inputs/image").unwrap(),
        "dimworld-source.png"
    );
    assert_eq!(out.pointer("/5/inputs/prompt").unwrap(), "改成夜晚");
    assert!(!contains_comfy_placeholder(&out));
}

struct FakeImagePort {
    backend: &'static str,
    fail: bool,
    calls: Arc<Mutex<usize>>,
}

#[async_trait]
impl ImagePort for FakeImagePort {
    async fn generate(&self, _request: ImageRequest) -> Result<ImageResult, ServiceError> {
        *self.calls.lock().unwrap() += 1;
        if self.fail {
            return Err(ServiceError::Protocol(format!("{} 故意失败", self.backend)));
        }
        Ok(ImageResult {
            bytes: Some(vec![1, 2, 3]),
            url: None,
            revised_prompt: None,
            backend: Some(self.backend.into()),
        })
    }
}

fn image_request(provider: Option<&str>) -> ImageRequest {
    ImageRequest {
        prompt: "一只橘猫".into(),
        size: None,
        model: None,
        provider: provider.map(str::to_string),
        response_format: Some("b64_json".into()),
    }
}

#[tokio::test]
async fn routed_image_auto_falls_back_to_cloud_and_marks_backend() {
    let local_calls = Arc::new(Mutex::new(0));
    let cloud_calls = Arc::new(Mutex::new(0));
    let router = RoutedImage::new(
        Some(Arc::new(FakeImagePort {
            backend: "local",
            fail: true,
            calls: local_calls.clone(),
        })),
        Some(Arc::new(FakeImagePort {
            backend: "cloud",
            fail: false,
            calls: cloud_calls.clone(),
        })),
        ImageBackend::Auto,
    )
    .unwrap();
    let result = router.generate(image_request(None)).await.unwrap();
    assert_eq!(result.backend.as_deref(), Some("cloud"));
    assert!(result.revised_prompt.unwrap().contains("回退云端"));
    assert_eq!(*local_calls.lock().unwrap(), 1);
    assert_eq!(*cloud_calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn routed_image_explicit_local_does_not_silently_fallback() {
    let local_calls = Arc::new(Mutex::new(0));
    let cloud_calls = Arc::new(Mutex::new(0));
    let router = RoutedImage::new(
        Some(Arc::new(FakeImagePort {
            backend: "local",
            fail: true,
            calls: local_calls.clone(),
        })),
        Some(Arc::new(FakeImagePort {
            backend: "cloud",
            fail: false,
            calls: cloud_calls.clone(),
        })),
        ImageBackend::Auto,
    )
    .unwrap();
    let error = router
        .generate(image_request(Some("local")))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("故意失败"));
    assert_eq!(*local_calls.lock().unwrap(), 1);
    assert_eq!(*cloud_calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn routed_image_without_local_uses_cloud() {
    let cloud_calls = Arc::new(Mutex::new(0));
    let router = RoutedImage::new(
        None,
        Some(Arc::new(FakeImagePort {
            backend: "cloud",
            fail: false,
            calls: cloud_calls.clone(),
        })),
        ImageBackend::Auto,
    )
    .unwrap();
    let result = router.generate(image_request(None)).await.unwrap();
    assert_eq!(result.backend.as_deref(), Some("cloud"));
    assert_eq!(*cloud_calls.lock().unwrap(), 1);
}

#[test]
fn timeout_configuration_parses_and_clamps() {
    use std::time::Duration;
    assert_eq!(
        parse_timeout_secs(None, 600, 5, 7200),
        Duration::from_secs(600)
    );
    assert_eq!(
        parse_timeout_secs(Some(" 30 "), 600, 5, 7200),
        Duration::from_secs(30)
    );
    assert_eq!(
        parse_timeout_secs(Some("0"), 600, 5, 7200),
        Duration::from_secs(5)
    );
    assert_eq!(
        parse_timeout_secs(Some("99999"), 600, 5, 7200),
        Duration::from_secs(7200)
    );
    assert_eq!(
        parse_timeout_secs(Some("abc"), 600, 5, 7200),
        Duration::from_secs(600)
    );
}

#[tokio::test]
async fn command_output_times_out_and_kills_child() {
    let mut command = if cfg!(windows) {
        let mut command = tokio::process::Command::new("cmd");
        command.args(["/C", "ping -n 6 127.0.0.1 > nul"]);
        command
    } else {
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", "sleep 5"]);
        command
    };
    let started = std::time::Instant::now();
    let result = command_output_with_timeout(
        &mut command,
        std::time::Duration::from_millis(200),
        "测试命令",
    )
    .await;
    assert!(matches!(result, Err(ServiceError::Timeout(_))));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "超时必须及时返回而不是等子进程自然结束"
    );
}
