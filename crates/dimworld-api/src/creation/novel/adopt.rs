//! 采用草稿落盘、章节追加与撤销。

use super::book::{
    build_book, draft_source_hash, merge_chapter_book, next_chapter_index, record_novel_chapter,
    string_field, string_list, unique_character_name, unique_group_name, unique_world_name,
};
use super::*;
use dimworld_domain::{CharacterProfile, SceneProfile};

pub(crate) async fn adopt(
    State(state): State<Arc<ApiState>>,
    Json(mut body): Json<NovelAdoptRequest>,
) -> Result<Json<Value>, ApiError> {
    normalize_value_text(&mut body.draft);
    let issues = novel_issues(&body.draft);
    if !issues.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("先修好：{}", issues[0]),
        ));
    }
    let store = &state.engine.store;
    let title = string_field(&body.draft, "title");
    let book_name = body
        .draft
        .get("world")
        .and_then(|world| world.get("book_name"))
        .and_then(Value::as_str)
        .unwrap_or(&title)
        .trim()
        .to_string();
    let target_world = body
        .target_world
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let project_id = body.project_id.clone();
    let is_append = target_world.is_some();
    let world_name = match target_world.as_deref() {
        Some(target) => {
            if !store.world_exists(target) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("要追加的世界不存在：{target}"),
                ));
            }
            target.to_string()
        }
        None => unique_world_name(store, &book_name),
    };
    let chapter_index = if is_append {
        next_chapter_index(store, &world_name, project_id.as_deref())?
    } else {
        1
    };
    let source_chars = body
        .draft
        .get("meta")
        .and_then(|meta| meta.get("source_chars"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let chapter_title = string_field(&body.draft, "title");
    let source_hash = body
        .draft
        .pointer("/meta/source_hash")
        .and_then(Value::as_str)
        .filter(|hash| hash.len() >= 16 && hash.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(str::to_string)
        .unwrap_or_else(|| draft_source_hash(&body.draft));
    if let Some(project_id) = project_id.as_deref()
        && let Ok(project) = store.load_novel_project(project_id)
        && let Some(chapters) = project.get("chapters").and_then(Value::as_array)
        && chapters.iter().any(|chapter| {
            chapter.get("source_hash").and_then(Value::as_str) == Some(source_hash.as_str())
        })
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "这一章已经采用过；如果要重新导入，请先改稿或删除旧项目记录",
        ));
    }
    let mut book = if is_append {
        store
            .load_world(&world_name)
            .map_err(ApiError::from_store)?
    } else {
        build_book(&body.draft)
    };
    // 追加章节的撤销基准是合并前的世界书；新世界则是“删除整个世界”。
    let world_before = if is_append { Some(book.clone()) } else { None };
    if is_append {
        merge_chapter_book(&mut book, &body.draft, chapter_index, &source_hash)?;
    }

    let mut created_groups: Vec<String> = Vec::new();
    let mut created_characters: Vec<String> = Vec::new();
    let mut created_actors: Vec<String> = Vec::new();
    let mut actor_world_before: Vec<(String, Option<String>)> = Vec::new();
    let result = (|| -> Result<Value, ApiError> {
        let all_characters = store.list_characters().map_err(ApiError::from_store)?;
        let target_character_ids: HashSet<String> = if is_append {
            store
                .list_actors()
                .map_err(ApiError::from_store)?
                .into_iter()
                .filter(|actor| actor.world_id.as_deref() == Some(world_name.as_str()))
                .map(|actor| actor.id)
                .collect()
        } else {
            HashSet::new()
        };
        let existing_by_name: HashMap<String, String> = all_characters
            .iter()
            .filter(|card| target_character_ids.contains(&card.id))
            .map(|card| (card.name.clone(), card.id.clone()))
            .collect();
        let mut used_names: HashSet<String> =
            all_characters.into_iter().map(|card| card.name).collect();
        let mut by_name: HashMap<String, String> = HashMap::new();
        let mut character_rows = Vec::new();
        for character in body
            .draft
            .get("characters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let source_name = string_field(&character, "name");
            if is_append && let Some(existing_id) = existing_by_name.get(&source_name).cloned() {
                // 同一世界的同名角色直接复用，避免出现“宋公·2”。
                if let Ok(mut actor) = store.load_actor(&existing_id)
                    && actor.world_id.as_deref() != Some(world_name.as_str())
                {
                    actor_world_before.push((actor.id.clone(), actor.world_id.clone()));
                    actor.world_id = Some(world_name.clone());
                    store.save_actor(&actor).map_err(ApiError::from_store)?;
                }
                by_name.insert(source_name, existing_id.clone());
                let reused_name = store
                    .load_character(&existing_id)
                    .map(|card| card.name)
                    .unwrap_or_else(|_| existing_id.clone());
                character_rows.push(json!({
                    "id": existing_id,
                    "name": reused_name,
                    "reused": true,
                }));
                continue;
            }
            let display_name = unique_character_name(&mut used_names, &source_name);
            let voice = string_field(&character, "voice");
            let role = string_field(&character, "role");
            let relationships = string_field(&character, "relationships");
            let knows = string_list(&character, "knows");
            let unknown = string_list(&character, "unknown");
            let mut system_prompt = format!(
                "你扮演{}。严格保留原著中的身份、关系、说话方式与已知信息；不要替玩家行动，不要编造原著没有的关键设定。",
                display_name
            );
            if !relationships.trim().is_empty() {
                system_prompt.push_str(&format!("\n人物关系：{relationships}"));
            }
            if !knows.is_empty() {
                system_prompt.push_str(&format!("\n你明确知道：{}", knows.join("；")));
            }
            if !unknown.is_empty() {
                system_prompt.push_str(&format!("\n你不知道或可能误解：{}", unknown.join("；")));
            }
            let tagline = string_field(&character, "tagline");
            let creator_notes = if role.trim().is_empty() {
                tagline
            } else if tagline.trim().is_empty() {
                format!("定位：{role}")
            } else {
                format!("{tagline}（定位：{role}）")
            };
            let card = CharacterCard {
                name: display_name.clone(),
                description: string_field(&character, "description"),
                personality: string_field(&character, "personality"),
                scenario: string_field(&character, "scenario"),
                first_mes: string_field(&character, "first_mes"),
                mes_example: string_field(&character, "mes_example"),
                creator_notes,
                tags: string_list(&character, "tags"),
                creator: "CYSJ · 小说导入".into(),
                character_version: "1.0".into(),
                voice: if voice.trim().is_empty() {
                    None
                } else {
                    Some(voice)
                },
                profile: CharacterProfile {
                    gender: string_field(&character, "gender"),
                    age: string_field(&character, "age"),
                    species: string_field(&character, "species"),
                    occupation: string_field(&character, "occupation"),
                    appearance: string_field(&character, "appearance"),
                    values: string_field(&character, "values"),
                    goals: string_field(&character, "goals"),
                    fears: string_field(&character, "fears"),
                    secrets: string_field(&character, "secrets"),
                    custom_fields: character
                        .get("custom_fields")
                        .cloned()
                        .and_then(|value| serde_json::from_value(value).ok())
                        .unwrap_or_default(),
                },
                // 角色卡只承载可生成字段；把完整小说字段留在 raw 里，后续
                // 改编/追踪还能找回 knows、unknown、relationships 和 playable。
                raw: json!({ "novel_import": character.clone() }),
                system_prompt,
                ..Default::default()
            };
            let saved = store
                .save_character_json(&card)
                .map_err(ApiError::from_store)?;
            created_characters.push(saved.id.clone());
            by_name.insert(source_name, saved.id.clone());
            let actor = ActorProfile {
                id: saved.id.clone(),
                display_name: saved.name.clone(),
                world_id: Some(world_name.clone()),
                faction: character
                    .get("faction")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                ..Default::default()
            };
            store.save_actor(&actor).map_err(ApiError::from_store)?;
            created_actors.push(saved.id.clone());
            character_rows.push(json!({
                "id": saved.id,
                "name": saved.name,
                "reused": false,
            }));
        }

        let mut scene_rows = Vec::new();
        let mut starter_scene_id: Option<String> = None;
        let scenes = body
            .draft
            .get("scenes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (index, scene) in scenes.iter().enumerate() {
            let source_cast = string_list(scene, "cast");
            let members: Vec<String> = source_cast
                .iter()
                .filter_map(|name| by_name.get(name).cloned())
                .collect();
            if members.is_empty() {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("场景 {} 的 cast 没有匹配到角色", index + 1),
                ));
            }
            let scene_name = string_field(scene, "name");
            let scene_mode = string_field(scene, "mode");
            let scene_unit = string_field(scene, "unit");
            let scene_place = string_field(scene, "place");
            let scene_time = string_field(scene, "time");
            let scene_entry = string_field(scene, "entry");
            let scene_exit = string_field(scene, "exit");
            let is_starter = scene
                .get("starter")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let group_name =
                unique_group_name(store, &format!("{}·{}", world_name, scene_name), index);
            let scene_text = string_field(scene, "scene");
            let goal = string_field(scene, "goal");
            let scene_profile = SceneProfile {
                place: scene_place.clone(),
                time: scene_time.clone(),
                mood: string_field(scene, "mood"),
                goal: goal.clone(),
                summary: scene_text.clone(),
                entry: scene_entry.clone(),
                exit: scene_exit.clone(),
                props: string_field(scene, "props"),
                danger: string_field(scene, "danger"),
                ..Default::default()
            };
            let mut scenario_parts = vec![scene_text.clone()];
            if !goal.trim().is_empty() {
                scenario_parts.push(format!("本场目标：{goal}"));
            }
            if !scene_entry.trim().is_empty() {
                scenario_parts.push(format!("入场条件：{scene_entry}"));
            }
            if !scene_exit.trim().is_empty() {
                scenario_parts.push(format!("退场条件：{scene_exit}"));
            }
            let scenario_text = scenario_parts.join("\n");
            let group = Group {
                name: group_name,
                members: members.clone(),
                speaker_strategy: GroupSpeakerStrategy::Smart,
                generation_mode: GroupGenerationMode::Swap,
                world_id: Some(world_name.clone()),
                scene_name: Some(scene_name.clone()),
                scenario: Some(scenario_text.clone()),
                scene_profile,
                metadata: json!({
                    "content_pack": "小说导入",
                    "source_title": title,
                    "scene_mode": scene_mode,
                    "novel": {
                        "source_title": title,
                        "chapter_title": chapter_title,
                        "project_id": project_id,
                        "source_chars": source_chars,
                        "source_hash": source_hash,
                        "chapter_index": chapter_index,
                        "scene_index": index,
                        "scene_mode": scene_mode,
                        "unit": scene_unit,
                        "place": scene_place,
                        "time": scene_time,
                        "entry": scene_entry,
                        "exit": scene_exit,
                        "goal": goal,
                        "starter": is_starter,
                    },
                }),
                ..Default::default()
            };
            let saved = store.save_group(&group).map_err(ApiError::from_store)?;
            created_groups.push(saved.id.clone());
            if is_starter && starter_scene_id.is_none() {
                starter_scene_id = Some(saved.id.clone());
            }
            let opening = string_field(scene, "opening");
            if !opening.trim().is_empty() {
                let speaker_name = {
                    let speaker = string_field(scene, "speaker");
                    if speaker.trim().is_empty() {
                        source_cast.first().cloned().unwrap_or_default()
                    } else {
                        speaker
                    }
                };
                let speaker_id = by_name
                    .get(&speaker_name)
                    .cloned()
                    .unwrap_or_else(|| members[0].clone());
                let speaker_display = store
                    .load_character(&speaker_id)
                    .map(|card| card.name)
                    .unwrap_or_else(|_| speaker_name);
                let mut chat = ChatFile {
                    header: json!({
                        "chat_metadata": {
                            "opening": true,
                            "novel_import": true,
                            "group": saved.id,
                            "scene": scene_name,
                            "starter": is_starter,
                        },
                        "user_name": "User",
                        "character_name": saved.name,
                    }),
                    messages: vec![ChatMessage {
                        id: ChatMessage::new_id(),
                        name: speaker_display,
                        is_user: false,
                        is_system: false,
                        send_date: json!(current_time_ms()),
                        mes: opening.clone(),
                        extra: json!({ "speaker_id": speaker_id }),
                        swipes: vec![opening.clone()],
                        swipe_id: 0,
                        swipe_info: Vec::new(),
                    }],
                    ..Default::default()
                };
                // 采用时就把地点和在场者写进场景状态，首轮生成不必
                // 再从自然语言里猜；后续用户仍可在后台编辑覆盖。
                // 时间不进入场景：叙事面只保留地点、在场和最近事件。
                chat.set_scene_state(&SceneState {
                    location: if scene_place.trim().is_empty() {
                        scene_text.clone()
                    } else {
                        scene_place.clone()
                    },
                    present: members.clone(),
                    notes: scenario_text.clone(),
                    updated_at_ms: current_time_ms(),
                    ..Default::default()
                });
                store
                    .save_group_chat(&saved.id, "opening", &chat)
                    .map_err(ApiError::from_store)?;
            }
            scene_rows.push(json!({
                "id": saved.id,
                "name": scene_name,
                "group_name": saved.name,
                "members": members.len(),
                "mode": scene_mode,
                "unit": scene_unit,
                "place": scene_place,
                "time": scene_time,
                "goal": goal,
                "entry": scene_entry,
                "exit": scene_exit,
                "starter": is_starter,
            }));
        }
        if starter_scene_id.is_none() {
            starter_scene_id = scene_rows
                .first()
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        store
            .save_world(&world_name, &book)
            .map_err(ApiError::from_store)?;

        let value = json!({
            "ok": true,
            "world": world_name,
            "book": book_name,
            "entries": book.entries.len(),
            "characters": character_rows,
            "scenes": scene_rows,
            "starter": starter_scene_id,
            "chapter_index": chapter_index,
            "append": is_append,
            "source_hash": source_hash,
        });
        // 章节记录是采用事务的一部分：写不进去就回滚资产，避免出现
        // “资产已采用但没有 undo 记录”的半成功状态。
        if let Some(project_id) = project_id.as_deref() {
            record_novel_chapter(
                store,
                project_id,
                &value,
                &world_name,
                chapter_index,
                &title,
                &source_hash,
                source_chars,
                world_before.as_ref(),
                &created_groups,
                &created_characters,
                &created_actors,
                &actor_world_before,
            )
            .map_err(|error| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("章节记录写入失败，已回滚本次采用：{error}"),
                )
            })?;
        }
        Ok(value)
    })();

    match result {
        Ok(value) => Ok(Json(value)),
        Err(err) => {
            if let Err(rollback_error) = rollback_novel_adopt(
                store,
                &world_name,
                is_append,
                world_before.as_ref(),
                &created_groups,
                &created_characters,
                &created_actors,
                &actor_world_before,
            ) {
                return Err(ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("{}；回滚未完成：{rollback_error}", err.message()),
                ));
            }
            Err(err)
        }
    }
}

/// 撤销一次未完成的采用。新建世界删除全部本轮资产；追加章节恢复世界书
/// 快照，并把复用角色的 world_id 改回采用前的值。
#[allow(clippy::too_many_arguments)]
pub(super) fn rollback_novel_adopt(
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
pub(super) fn apply_chapter_undo(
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
