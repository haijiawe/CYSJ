//! 全量向量重建接口：503 门禁、单聊/群聊汇总、空会话跳过与单会话失败隔离。

use super::*;

struct FakeEmbedding;

#[async_trait::async_trait]
impl dimworld_services::EmbeddingPort for FakeEmbedding {
    async fn embed(
        &self,
        request: dimworld_services::EmbeddingRequest,
    ) -> Result<Vec<Vec<f32>>, dimworld_services::ServiceError> {
        if request.texts.iter().any(|text| text.contains("坏")) {
            return Err(dimworld_services::ServiceError::Unavailable(
                "fake embedding failure".into(),
            ));
        }
        Ok(request.texts.iter().map(|_| vec![0.1, 0.2, 0.3]).collect())
    }
}

#[tokio::test]
async fn reindex_all_vectors_requires_embedding_service() {
    let app = test_app();
    let (status, body) = call(&app, Method::POST, "/api/memory/vectors/reindex", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("未配置嵌入服务"),
        "{body}"
    );
}

#[tokio::test]
async fn reindex_all_vectors_aggregates_and_isolates_failures() {
    let app = test_app_with_embedding(Arc::new(FakeEmbedding));

    app.store
        .save_character_json(&dimworld_domain::CharacterCard {
            id: "lyra".into(),
            name: "Lyra".into(),
            ..Default::default()
        })
        .unwrap();

    let one_message = |text: &str| ChatFile {
        messages: vec![ChatMessage::user("Traveler", text)],
        ..Default::default()
    };
    app.store
        .save_chat("lyra", "good", &one_message("正常内容"))
        .unwrap();
    app.store
        .save_chat("lyra", "empty", &ChatFile::default())
        .unwrap();
    app.store
        .save_chat("lyra", "bad", &one_message("坏掉的嵌入"))
        .unwrap();

    let group = Group {
        id: "g".into(),
        name: "测试群".into(),
        ..Default::default()
    };
    app.store.save_group(&group).unwrap();
    app.store
        .save_group_chat("g", "good", &one_message("群里的正常内容"))
        .unwrap();
    app.store
        .save_group_chat("g", "empty", &ChatFile::default())
        .unwrap();
    app.store
        .save_group_chat("g", "bad", &one_message("群里的坏嵌入"))
        .unwrap();

    let (status, body) = call(&app, Method::POST, "/api/memory/vectors/reindex", None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["chats"], 1, "{body}");
    assert_eq!(body["groups"], 1, "{body}");
    assert_eq!(body["entries"], 2, "{body}");
    assert_eq!(body["skipped"], 2, "{body}");
    let failed = body["failed"].as_array().expect("failed array");
    assert_eq!(failed.len(), 2, "{body}");
    assert!(
        failed
            .iter()
            .any(|item| item.as_str().unwrap_or_default().contains("lyra/bad")),
        "{body}"
    );
    assert!(
        failed
            .iter()
            .any(|item| item.as_str().unwrap_or_default().contains("群 g/bad")),
        "{body}"
    );
}
