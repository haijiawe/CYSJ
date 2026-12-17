//! 群定义 CRUD、开场白、群会话列表与创建/读取。

use super::opening::{NARRATOR_BACKFILL_MAX, ensure_group_narrator_opening};
use super::*;

pub(crate) async fn list_groups(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<Group>>, ApiError> {
    let groups = state
        .engine
        .store
        .list_groups()
        .map_err(ApiError::from_store)?;
    Ok(Json(groups))
}

pub(crate) async fn create_group(
    State(state): State<Arc<ApiState>>,
    Json(mut group): Json<Group>,
) -> Result<Json<Group>, ApiError> {
    if group.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "群聊名不能为空"));
    }
    if group.members.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群聊至少需要一个成员",
        ));
    }
    group.id.clear();
    let saved = state
        .engine
        .store
        .save_group(&group)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

/// 导入本项目 Group JSON。成员可以是角色 id，也可以是 `characters/Foo.png`
/// 这样的文件名；文件名会按 id、再去扩展名、再按角色名匹配现有角色卡。
pub(crate) async fn import_group(
    State(state): State<Arc<ApiState>>,
    Json(raw): Json<serde_json::Value>,
) -> Result<Json<Group>, ApiError> {
    let mut group: Group = Group::from_json_value(&raw).map_err(|err| {
        ApiError::new(StatusCode::BAD_REQUEST, format!("群定义 JSON 无效：{err}"))
    })?;
    if group.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "群聊名不能为空"));
    }
    let cards = state
        .engine
        .store
        .list_characters()
        .map_err(ApiError::from_store)?;
    let mut resolved = Vec::new();
    for raw_member in &group.members {
        let trimmed = raw_member.trim();
        let file_name = trimmed.rsplit('/').next().unwrap_or(trimmed).to_string();
        let stem = file_name
            .strip_suffix(".png")
            .or_else(|| file_name.strip_suffix(".json"))
            .unwrap_or(&file_name);
        if state.engine.store.load_character(stem).is_ok() {
            resolved.push(stem.to_string());
            continue;
        }
        if let Some(card) = cards
            .iter()
            .find(|card| card.id == stem || card.name == stem || card.name == trimmed)
        {
            resolved.push(card.id.clone());
        }
    }
    if resolved.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群定义里没有能在角色库中找到的成员",
        ));
    }
    group.members = resolved;
    if group.metadata.is_null() {
        group.metadata = json!({});
    }
    group.id.clear();
    let saved = state
        .engine
        .store
        .save_group(&group)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn get_group(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Group>, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(group))
}

pub(crate) async fn update_group(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(mut group): Json<Group>,
) -> Result<Json<Group>, ApiError> {
    if group.name.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "群聊名不能为空"));
    }
    if group.members.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群聊至少需要一个成员",
        ));
    }
    group.id = id;
    let saved = state
        .engine
        .store
        .save_group(&group)
        .map_err(ApiError::from_store)?;
    Ok(Json(saved))
}

pub(crate) async fn delete_group(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    // 先确认群存在，再按合法 id 清向量；否则符号-only 的 id 可能在
    // store 拒绝之前就把清洗后同名的目录删掉。
    state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    // 先清向量再删群定义：清失败就保留群，避免留下“群已删但内容还能搜”的孤儿。
    let namespace = group_vector_namespace(&id);
    state
        .services
        .vectors
        .clear_namespace(&namespace)
        .map_err(ApiError::from_service)?;
    state
        .engine
        .store
        .delete_group(&id)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .delete_group_memory(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

/// 列出群成员可用的群专用开场白，供新建群会话时选择。
/// `source=group` 是角色卡 `group_only_greetings`；`source=first_mes` 是没有
/// 群开场时的个人首句回退，前端仍会把回退项呈现为“默认开场”。
pub(crate) async fn list_group_greetings(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<GroupGreetingsResponse>, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    let mut items: Vec<GroupGreetingItem> = Vec::new();
    for member_id in &group.members {
        let Ok(card) = state.engine.store.load_character(member_id) else {
            continue;
        };
        for (index, text) in card.group_only_greetings.iter().enumerate() {
            if text.trim().is_empty() {
                continue;
            }
            items.push(GroupGreetingItem {
                member_id: member_id.clone(),
                member_name: card.name.clone(),
                text: text.clone(),
                index,
                source: "group".into(),
            });
        }
    }
    if !items.iter().any(|item| item.source == "group") {
        for member_id in &group.members {
            let Ok(card) = state.engine.store.load_character(member_id) else {
                continue;
            };
            if card.first_mes.trim().is_empty() {
                continue;
            }
            items.push(GroupGreetingItem {
                member_id: member_id.clone(),
                member_name: card.name.clone(),
                text: card.first_mes.clone(),
                index: 0,
                source: "first_mes".into(),
            });
            break;
        }
    }
    Ok(Json(GroupGreetingsResponse { items }))
}

pub(crate) async fn list_group_chats(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    let chats = state
        .engine
        .store
        .list_group_chats(&id)
        .map_err(ApiError::from_store)?;
    Ok(Json(chats))
}

#[derive(Debug, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub(crate) struct CreateGroupChatRequest {
    chat_id: String,
    /// 可选：指定群专用开场白文本；不传时按成员顺序选第一条群开场。
    greeting: Option<String>,
    /// 可选：开场白所属成员的 id；传了就能把首条 assistant 绑定到正确发言者。
    speaker_id: Option<String>,
}

/// 新建群会话时写入群专用开场白（角色卡 `group_only_greetings`），
/// 没有群开场时退回成员的第一条开场白。避免前端只能 PUT 一个空聊天。
pub(crate) async fn create_group_chat(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<CreateGroupChatRequest>,
) -> Result<Json<CreatedChatResponse>, ApiError> {
    require_extension(&state, "groups")?;
    let chat_id = body.chat_id.trim();
    // 只收 safe_id 原样保留的字符。以前允许 `.`，但 safe_id 会把点丢掉，
    // 「a.b」会安静地落成「ab」，和已有的「ab」撞在一起。
    if chat_id.is_empty()
        || !chat_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群会话 ID 只能包含字母、数字、-、_（落盘时其它符号会被去掉，所以一律不收）",
        ));
    }
    let group = state
        .engine
        .store
        .load_group(&id)
        .map_err(ApiError::from_store)?;
    if state
        .engine
        .store
        .list_group_chats(&id)
        .map_err(ApiError::from_store)?
        .iter()
        .any(|name| name == chat_id)
    {
        return Err(ApiError::new(StatusCode::CONFLICT, "群会话已存在"));
    }

    let mut source: Option<(String, String, String)> = None;
    let mut narrator_opening: Option<String> = None;
    let provided_greeting = body.greeting.filter(|text| !text.trim().is_empty());
    if let Some(greeting) = provided_greeting {
        let member_id = body
            .speaker_id
            .clone()
            .or_else(|| group.members.first().cloned())
            .unwrap_or_default();
        let name = state
            .engine
            .store
            .load_character(&member_id)
            .map(|card| card.name)
            .unwrap_or_else(|_| group.name.clone());
        source = Some((member_id, name, greeting));
    } else if let Some(scenario) = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        // 群场景的开场属于旁白/导演，不是某个角色的台词。角色卡里的
        // group_only_greetings 往往写的是另一幕，直接拿来当群开场会串戏。
        // 导演写的新场景常带“原场景：…；场景：…；入口：…”结构化字段，
        // 不能原样倒给玩家；这类只取场景名，给一句干净的旁白。
        let text = if scenario.contains("原场景：") || scenario.contains("；场景：") {
            let scene = group
                .scene_name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(group.name.as_str());
            format!("{scene}。空气里浮着一层未散的尘，灯影在墙上晃了一下。")
        } else {
            scenario.to_string()
        };
        let rules = state
            .engine
            .store
            .load_regex_rules()
            .map_err(ApiError::from_store)?;
        narrator_opening = Some(apply_regex_rules(&rules, &text, RegexTarget::SlashCommand));
    } else {
        for member_id in &group.members {
            let Ok(card) = state.engine.store.load_character(member_id) else {
                continue;
            };
            if let Some(greeting) = card
                .group_only_greetings
                .iter()
                .find(|text| !text.trim().is_empty())
            {
                source = Some((member_id.clone(), card.name.clone(), greeting.clone()));
                break;
            }
        }
        if source.is_none() {
            for member_id in &group.members {
                let Ok(card) = state.engine.store.load_character(member_id) else {
                    continue;
                };
                if !card.first_mes.trim().is_empty() {
                    source = Some((member_id.clone(), card.name.clone(), card.first_mes.clone()));
                    break;
                }
            }
        }
    }

    let mut file = ChatFile {
        header: json!({
            "user_name": "User",
            "character_name": group.name,
            "chat_metadata": { "group": id },
        }),
        ..Default::default()
    };
    // 开场发生在这个群的初始场景。旧数据没有地点标签，会被所有分线地点
    // 当成公共历史读走；新会话从第一条消息起就钉住地点，旁白和角色都不
    // 会跑到别的地点去“全知”。
    let opening_location = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| group.name.trim().to_string());
    if !opening_location.is_empty() {
        let mut scene = dimworld_domain::SceneState {
            location: opening_location.clone(),
            ..Default::default()
        };
        scene.present = group.members.to_vec();
        for member_id in &group.members {
            scene.pin_actor(member_id, &opening_location);
        }
        file.set_scene_state(&scene);
    }
    if let Some(text) = narrator_opening {
        let mut message = ChatMessage::assistant("旁白", text.clone());
        message.send_date = json!(current_time_ms());
        message.extra = json!({
            "narrator": true,
            "dimworld_scene_location": opening_location,
        });
        message.swipes = vec![text];
        message.swipe_id = 0;
        file.messages.push(message);
    } else if let Some((member_id, name, text)) = source {
        let text = text
            .replace("{{char}}", &name)
            .replace("<BOT>", &name)
            .replace("{{user}}", "User");
        let mut message = ChatMessage::assistant(name.clone(), text.clone());
        message.send_date = json!(current_time_ms());
        message.extra = json!({
            "speaker_id": member_id,
            "dimworld_scene_location": opening_location,
        });
        message.set_emotion_from_text();
        message.swipes = vec![text];
        message.swipe_id = 0;
        file.messages.push(message);
    }
    state
        .engine
        .store
        .save_group_chat(&id, chat_id, &file)
        .map_err(ApiError::from_store)?;
    Ok(Json(CreatedChatResponse {
        ok: true,
        chat_id: chat_id.to_string(),
        messages: file.messages.len(),
    }))
}

pub(crate) async fn get_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Query(query): Query<ChatPageQuery>,
) -> Result<Response, ApiError> {
    // 取窗口：`?tail=` 优先，其次 `?offset=&limit=`，都不给就整份（导出和老客户端）。
    let (page, windowed) = match (query.tail, query.offset, query.limit) {
        (Some(tail), _, _) => (
            state
                .engine
                .store
                .load_group_chat_tail(&id, &chat_id, tail)
                .map_err(ApiError::from_store)?,
            true,
        ),
        (None, offset, limit) if offset.is_some() || limit.is_some() => (
            state
                .engine
                .store
                .load_group_chat_page(&id, &chat_id, offset.unwrap_or(0), limit.unwrap_or(200))
                .map_err(ApiError::from_store)?,
            true,
        ),
        _ => {
            let chat = state
                .engine
                .store
                .load_group_chat(&id, &chat_id)
                .map_err(ApiError::from_store)?;
            let total = chat.messages.len();
            (
                dimworld_store::ChatPage {
                    header: chat.header,
                    total,
                    offset: 0,
                    messages: chat.messages,
                },
                false,
            )
        }
    };
    let total = page.total;
    let offset = page.offset;
    let mut chat = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    if let Ok(group) = state.engine.store.load_group(&id) {
        backfill_group_speakers(&state, &group, &mut chat);
        // 只有窗口正好是整份（从头开始、且没被截断）时才补旁白开场：
        // 窗口看不到开头，补进去会随每次翻页重复多一条。
        let whole = offset == 0 && chat.messages.len() == total;
        // 而且只在会话还短的时候补。补一条要整份重写，几十万条的会话上
        // 那是几十秒到几分钟的单核满载，期间同库的 tail / PATCH 全被堵住；
        // 而尾巴本来也看不到开场，补了没意义。大群会话的 speaker 回填
        // 因此只在内存里生效，不落盘——每次打开重算一遍，代价是线性的内存操作。
        let short_enough = total <= NARRATOR_BACKFILL_MAX;
        if whole && short_enough && ensure_group_narrator_opening(&group, &mut chat) {
            // 旧群会话可能是在“旁白开场”之前建的：打开时补一次并落盘。
            // 失败不回滚内存里的修复，下次打开仍会再试。
            if let Err(err) = state.engine.store.save_group_chat(&id, &chat_id, &chat) {
                tracing::warn!(error = %err, group = %id, chat = %chat_id, "群会话补旁白开场失败");
            }
        }
    }
    if windowed {
        return Ok(Json(ChatPageResponse {
            header: chat.header,
            total,
            offset,
            messages: chat.messages,
        })
        .into_response());
    }
    Ok(Json(chat).into_response())
}
