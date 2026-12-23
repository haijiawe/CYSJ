//! 小说设定采纳的回滚与按章撤销。

use super::*;

pub(crate) fn rollback_novel_adopt(
    store: &dimworld_store::Store,
    world: &str,
    is_append: bool,
    world_before: Option<&dimworld_domain::WorldInfoBook>,
    created_groups: &[String],
    created_characters: &[String],
    created_actors: &[String],
    actor_world_before: &[(String, Option<String>)],
) -> Result<(), String> {
    let mut errors = Vec::new();
    for (actor_id, previous_world) in actor_world_before.iter().rev() {
        match store.load_actor(actor_id) {
            Ok(mut actor) => {
                actor.world_id = previous_world.clone();
                if let Err(error) = store.save_actor(&actor) {
                    errors.push(format!("恢复角色 {actor_id} 的世界失败：{error}"));
                }
            }
            Err(error) => errors.push(format!("回滚时读取角色 {actor_id} 失败：{error}")),
        }
    }
    for group_id in created_groups.iter().rev() {
        if let Err(error) = store.delete_group(group_id) {
            errors.push(format!("删除场景 {group_id} 失败：{error}"));
        }
    }
    for actor_id in created_actors.iter().rev() {
        if let Err(error) = store.delete_actor(actor_id) {
            errors.push(format!("删除 Actor {actor_id} 失败：{error}"));
        }
    }
    for character_id in created_characters.iter().rev() {
        if let Err(error) = store.delete_character(character_id) {
            errors.push(format!("删除角色 {character_id} 失败：{error}"));
        }
    }
    if is_append {
        if let Some(before) = world_before
            && let Err(error) = store.save_world(world, before)
        {
            errors.push(format!("恢复世界 {world} 失败：{error}"));
        }
    } else if let Err(error) = store.delete_world(world) {
        errors.push(format!("删除世界 {world} 失败：{error}"));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

/// 对单章执行采用时的逆操作：追加章节恢复世界书快照，新世界则删除。
/// 撤销多章时从最新一章往前逐条执行，保证快照链不会倒序覆盖。
pub(crate) fn apply_chapter_undo(
    store: &dimworld_store::Store,
    chapter: &Value,
) -> Result<Value, ApiError> {
    let undo = chapter
        .get("undo")
        .filter(|value| value.is_object())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这一章是旧版本采用的，没有撤销快照；只能手动删除资产",
            )
        })?;
    let world = chapter
        .get("world")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "章节记录缺少世界名"))?;
    let is_append = undo.get("append").and_then(Value::as_bool).unwrap_or(false);

    if is_append {
        let before = undo
            .get("world_before")
            .filter(|value| value.is_object())
            .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "章节缺少追加前的世界书快照"))?;
        let book: dimworld_domain::WorldInfoBook =
            serde_json::from_value(before.clone()).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("世界书快照损坏：{err}"),
                )
            })?;
        store
            .save_world(&world, &book)
            .map_err(ApiError::from_store)?;
    } else {
        let _ = store.delete_world(&world);
    }

    let ids = |key: &str| -> Vec<String> {
        undo.get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    for group_id in ids("created_groups").iter().rev() {
        let _ = store.delete_group(group_id);
    }
    for actor_id in ids("created_actors").iter().rev() {
        let _ = store.delete_actor(actor_id);
    }
    for character_id in ids("created_characters").iter().rev() {
        let _ = store.delete_character(character_id);
    }
    // 追加时复用的跨世界角色，恢复它原来的世界归属。
    if let Some(rows) = undo.get("actor_world_before").and_then(Value::as_array) {
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Ok(mut actor) = store.load_actor(id) {
                actor.world_id = row
                    .get("world_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let _ = store.save_actor(&actor);
            }
        }
    }

    Ok(json!({
        "index": chapter.get("index").cloned().unwrap_or(Value::Null),
        "title": chapter.get("title").cloned().unwrap_or(Value::Null),
        "world": world,
        "append": is_append,
    }))
}

pub(crate) async fn undo_adopt(
    State(state): State<Arc<ApiState>>,
    Path(project_id): Path<String>,
    Json(body): Json<NovelUndoRequest>,
) -> Result<Json<Value>, ApiError> {
    let store = &state.engine.store;
    let mut project = store
        .load_novel_project(&project_id)
        .map_err(ApiError::from_store)?;
    let mut chapters: Vec<Value> = project
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    chapters.sort_by_key(|chapter| chapter.get("index").and_then(Value::as_u64).unwrap_or(0));
    if chapters.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这个项目还没有采用过章节",
        ));
    }
    let target_index = match body.chapter_index {
        Some(index) => index,
        None => chapters
            .iter()
            .filter_map(|chapter| chapter.get("index").and_then(Value::as_u64))
            .max()
            .unwrap_or(chapters.len() as u64) as u32,
    };
    let position = chapters
        .iter()
        .position(|chapter| {
            chapter.get("index").and_then(Value::as_u64) == Some(target_index as u64)
        })
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                format!("项目里没有第 {target_index} 章"),
            )
        })?;
    // 章节撤销是有顺序的快照链：撤销第 N 章必须先把 N 之后的章节按
    // 逆序撤回。这样用户既能撤销最后一章，也能一次退回到任意早章节。
    let targets = &chapters[position..];
    for chapter in targets {
        let undo = chapter
            .get("undo")
            .filter(|value| value.is_object())
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::CONFLICT,
                    format!(
                        "第 {} 章是旧版本采用的，没有撤销快照；请先手动删除这一章及之后的资产",
                        chapter
                            .get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or_default()
                    ),
                )
            })?;
        if undo.get("append").and_then(Value::as_bool).unwrap_or(false)
            && !undo
                .get("world_before")
                .is_some_and(|value| value.is_object())
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "章节缺少追加前的世界书快照，无法撤销",
            ));
        }
    }
    let mut undone_chapters = Vec::with_capacity(targets.len());
    for chapter in targets.iter().rev() {
        undone_chapters.push(apply_chapter_undo(store, chapter)?);
    }
    undone_chapters.reverse();
    let target = undone_chapters
        .first()
        .cloned()
        .unwrap_or_else(|| json!({}));
    chapters.truncate(position);
    chapters.sort_by_key(|item| item.get("index").and_then(Value::as_u64).unwrap_or(0));
    project["chapters"] = Value::Array(chapters.clone());
    project["updated_at_ms"] = json!(current_time_ms());
    if let Some(last) = chapters.last() {
        project["adopted_world"] = last.get("world").cloned().unwrap_or(Value::Null);
    } else {
        project["adopted_world"] = Value::Null;
    }
    store
        .save_novel_project(&project_id, &project)
        .map_err(ApiError::from_store)?;
    Ok(Json(json!({
        "ok": true,
        "undone": target,
        "undone_chapters": undone_chapters,
        "remaining_chapters": chapters.len(),
    })))
}
