//! 小说项目读取、保存、恢复与删除。

use super::book::string_field;
use super::*;

pub(crate) async fn get_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let project = state
        .engine
        .store
        .load_novel_project(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(project))
}

pub(crate) async fn save_project(
    State(state): State<Arc<ApiState>>,
    Json(mut body): Json<NovelProjectSaveRequest>,
) -> Result<Json<Value>, ApiError> {
    normalize_value_text(&mut body.draft);
    let now = current_time_ms();
    let id = body
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("novel-{now}-{}", uuid::Uuid::new_v4().simple()));
    let mut project = state
        .engine
        .store
        .load_novel_project(&id)
        .unwrap_or_else(|_| json!({ "id": id, "created_at_ms": now }));
    let created_at = project
        .get("created_at_ms")
        .and_then(Value::as_u64)
        .unwrap_or(now);
    let title = body
        .draft
        .pointer("/world/book_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| string_field(&body.draft, "title"));
    let previous_draft = project.get("draft").cloned();
    let mut versions = project
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(previous) = previous_draft
        && previous != body.draft
    {
        versions.push(json!({
            "saved_at_ms": now,
            "note": body.note.clone().unwrap_or_else(|| "更新".into()),
            "draft": previous,
        }));
        while versions.len() > 8 {
            versions.remove(0);
        }
    }
    project["id"] = json!(id);
    project["title"] = json!(title);
    project["draft"] = body.draft;
    project["versions"] = Value::Array(versions);
    project["created_at_ms"] = json!(created_at);
    project["updated_at_ms"] = json!(now);
    if let Some(world) = body.adopted_world.filter(|value| !value.trim().is_empty()) {
        project["adopted_world"] = json!(world);
    }
    if let Some(review_state) = body.review_state {
        let Some(map) = review_state.as_object() else {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "review_state 必须是对象",
            ));
        };
        for (key, value) in map {
            if key.trim().is_empty() || !matches!(value.as_str(), Some("accepted" | "ignored")) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "review_state 的值只能是 accepted 或 ignored",
                ));
            }
        }
        project["review_state"] = review_state;
    }
    state
        .engine
        .store
        .save_novel_project(&id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "id": id,
        "title": project.get("title").cloned().unwrap_or(Value::Null),
        "updated_at_ms": now,
    })))
}

pub(crate) async fn restore_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<NovelProjectRestoreRequest>,
) -> Result<Json<Value>, ApiError> {
    let mut project = state
        .engine
        .store
        .load_novel_project(&id)
        .map_err(ApiError::from_store)?;
    let mut versions = project
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if versions.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个项目还没有可回滚的版本",
        ));
    }
    let index = body.version.unwrap_or(versions.len() - 1);
    let selected = versions
        .get(index)
        .and_then(|version| version.get("draft"))
        .cloned()
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "版本下标越界"))?;
    let now = current_time_ms();
    let current = project.get("draft").cloned().unwrap_or(Value::Null);
    if current != selected {
        versions.push(json!({
            "saved_at_ms": now,
            "note": "回滚前自动保存",
            "draft": current,
        }));
        while versions.len() > 8 {
            versions.remove(0);
        }
    }
    project["draft"] = selected.clone();
    project["versions"] = Value::Array(versions);
    project["updated_at_ms"] = json!(now);
    if let Some(title) = selected
        .pointer("/world/book_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        project["title"] = json!(title);
    }
    state
        .engine
        .store
        .save_novel_project(&id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(project))
}

pub(crate) async fn delete_project(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .engine
        .store
        .delete_novel_project(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({ "ok": true })))
}
