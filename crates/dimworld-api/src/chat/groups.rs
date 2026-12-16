//! 群聊：群定义、成员、群会话、开场白，以及多角色轮流发言的生成。

use super::*;
use crate::messages::{
    ChatPageQuery, ChatPageResponse, MessageWriteResponse, apply_message_edit_regex,
};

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

/// 群聊一条消息的改动请求，字段与单聊 `MessageUpdate` 一致。
#[derive(Debug, Deserialize)]
pub(crate) struct GroupMessageUpdate {
    mes: String,
    #[serde(default)]
    hidden: Option<bool>,
}

/// 群聊路径里的消息定位：数字下标，或旧数据的 `idx-N`。群消息没有 uuid 索引，
/// 前端一直按窗口下标操作。
fn group_message_index(raw: &str) -> Result<usize, ApiError> {
    let raw = raw.trim();
    let digits = raw.strip_prefix("idx-").unwrap_or(raw);
    digits
        .parse::<usize>()
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("消息定位看不懂：{raw}")))
}

/// 改群聊的一条消息。只回改动的那条和总条数，前端就地替换，不用重拉窗口。
pub(crate) async fn update_group_message(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id, index)): Path<(String, String, String)>,
    Json(body): Json<GroupMessageUpdate>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let index = group_message_index(&index)?;
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let speaker_card = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .ok()
        .and_then(|chat| {
            chat.messages
                .get(index)
                .and_then(|message| message.speaker_id())
                .map(ToOwned::to_owned)
        })
        .and_then(|speaker_id| load_optional_character(&state.engine.store, &speaker_id));
    let (message, total) = state
        .engine
        .store
        .update_group_message_one(&id, &chat_id, index, |message| {
            let edited =
                apply_message_edit_regex(&rules, speaker_card.as_ref(), message, &body.mes);
            message.mes = edited.clone();
            if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
                *slot = edited;
            }
            if let Some(hidden) = body.hidden {
                message.set_hidden(hidden);
            }
            message.set_emotion_from_text();
        })
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::one(message, total)))
}

/// 删群聊的一条，只回删完剩多少条。
pub(crate) async fn delete_group_message(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id, index)): Path<(String, String, String)>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let index = group_message_index(&index)?;
    let total = state
        .engine
        .store
        .delete_group_message(&id, &chat_id, index)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::removed_total(total)))
}

/// 群聊专用回滚请求：只认下标（前端拿的就是窗口里的绝对下标）。
#[derive(Debug, Deserialize)]
pub(crate) struct GroupRollbackRequest {
    message_index: usize,
}

/// 群聊就地回滚到某条（含），后面的从会话里截掉。截之前 store 会留快照。
pub(crate) async fn rollback_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(body): Json<GroupRollbackRequest>,
) -> Result<Json<MessageWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let total = state
        .engine
        .store
        .rollback_group_chat(&id, &chat_id, body.message_index)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(MessageWriteResponse::removed_total(total)))
}

/// 群场景的旁白开场。结构化场景只取场景名，不把“原场景/入口/道具”
/// 这些导演字段原样倒给玩家。
fn group_narrator_opening(group: &Group) -> Option<String> {
    let scenario = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    if scenario.contains("原场景：") || scenario.contains("；场景：") {
        let scene = group
            .scene_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(group.name.as_str());
        Some(format!(
            "{scene}。空气里浮着一层未散的尘，灯影在墙上晃了一下。"
        ))
    } else {
        Some(scenario.to_string())
    }
}

/// 旧数据里偶尔会把“场景名 + 一句环境”写成某个角色的第一句话。
/// 只认很短、没有引号/动作/人称/问句的纯布景句，避免把真正的角色台词
/// 误判成旁白。
fn looks_like_scene_summary(text: &str, group: &Group) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 30 {
        return false;
    }
    if text.chars().any(|ch| {
        matches!(
            ch,
            '“' | '”'
                | '「'
                | '」'
                | '『'
                | '』'
                | '（'
                | '）'
                | '我'
                | '你'
                | '自'
                | '己'
                | '谁'
                | '？'
                | '！'
        )
    }) {
        return false;
    }
    let scene = group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(group.name.as_str());
    let overlap = scene
        .chars()
        .filter(|ch| !ch.is_whitespace() && text.contains(*ch))
        .count();
    overlap >= 4
}

/// 群会话的第一条可见消息必须是旁白。新会话在 `create_group_chat` 里已经
/// 这样写；这里负责旧会话：
/// - 第一句是很短的纯布景句，直接把它改成旁白（不额外加重复消息）；
/// - 第一句是角色开场白，则在前面补一条场景旁白。
///
/// 返回是否修改了会话。
///
/// 只在短会话上调用：补一条要整份回写，几十万条的会话上要按分钟计。
/// 阈值取 2000，比任何“还在看开头”的会话都宽。
const NARRATOR_BACKFILL_MAX: usize = 2000;

fn ensure_group_narrator_opening(group: &Group, chat: &mut ChatFile) -> bool {
    if chat
        .messages
        .iter()
        .take(3)
        .any(|message| message.extra.get("narrator") == Some(&json!(true)))
    {
        return false;
    }
    let Some(opening) = group_narrator_opening(group) else {
        return false;
    };
    if let Some(index) = chat.messages.iter().position(|message| !message.is_system) {
        let first = &chat.messages[index];
        if !first.is_user && looks_like_scene_summary(&first.mes, group) {
            let text = first.mes.trim().to_string();
            let send_date = first.send_date.clone();
            let mut message = ChatMessage::assistant("旁白", text.clone());
            message.send_date = send_date;
            message.extra = json!({ "narrator": true });
            message.swipes = vec![text];
            message.swipe_id = 0;
            chat.messages[index] = message;
            return true;
        }
    }
    let mut message = ChatMessage::assistant("旁白", opening.clone());
    message.send_date = json!(current_time_ms());
    message.extra = json!({ "narrator": true });
    message.swipes = vec![opening];
    message.swipe_id = 0;
    chat.messages.insert(0, message);
    true
}

/// 旧群消息只有角色名。打开时按“角色名 → 成员 id”回填一次 speaker_id；
/// 找不到或重名时保留空值，不阻塞旧数据。
pub(crate) fn backfill_group_speakers(state: &ApiState, group: &Group, chat: &mut ChatFile) {
    let mut names = std::collections::HashMap::new();
    for member_id in &group.members {
        if let Ok(card) = state.engine.store.load_character(member_id) {
            names
                .entry(card.name.clone())
                .or_insert_with(|| member_id.clone());
        }
    }
    for message in &mut chat.messages {
        if !message.is_user
            && !message.is_system
            && message.speaker_id().is_none()
            && let Some(id) = names.get(&message.name)
        {
            message.set_speaker_id(id);
        }
    }
}

pub(crate) async fn save_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(chat): Json<ChatFile>,
) -> Result<Json<ChatWriteResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    // 同单聊：只有「新输入的名字被 safe_id 改写后又撞上已有会话」才拦。
    let canonical = safe_id(&chat_id);
    if canonical != chat_id && state.engine.store.group_chat_exists(&id, &chat_id) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            format!(
                "群会话「{canonical}」已存在；ID 里的符号落盘时会被去掉，换个名字或直接用「{canonical}」"
            ),
        ));
    }
    state
        .engine
        .store
        .snapshot_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    state
        .engine
        .store
        .save_group_chat(&id, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    invalidate_group_chat_vectors(&state, &id, &chat_id);
    Ok(Json(ChatWriteResponse {
        ok: true,
        messages: chat.messages.len(),
    }))
}

pub(crate) async fn get_group_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
) -> Result<Json<ChatSettings>, ApiError> {
    let chat = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat.settings()))
}

pub(crate) async fn save_group_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((id, chat_id)): Path<(String, String)>,
    Json(settings): Json<ChatSettings>,
) -> Result<Json<ChatSettings>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat_id)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(&id, &chat_id)
        .map_err(ApiError::from_store)?;
    let mut settings = settings;
    if settings.variables.is_none() {
        settings.variables = chat.settings().variables;
    }
    validate_chat_settings(&settings)?;
    chat.set_settings(&settings);
    state
        .engine
        .store
        .save_group_chat(&id, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(settings))
}

pub(crate) async fn rename_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
    Json(body): Json<RenameRequest>,
) -> Result<Json<ChatIdResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat)?;
    let new_id = state
        .engine
        .store
        .rename_group_chat(&id, &chat, &body.name)
        .map_err(ApiError::from_store)?;
    Ok(Json(ChatIdResponse {
        ok: true,
        chat_id: new_id,
    }))
}

pub(crate) async fn delete_group_chat(
    State(state): State<Arc<ApiState>>,
    Path((id, chat)): Path<(String, String)>,
) -> Result<Json<OkResponse>, ApiError> {
    ensure_group_chat_idle(&state, &id, &chat)?;
    if !state.engine.store.group_chat_exists(&id, &chat) {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("群会话 {chat} 不存在"),
        ));
    }
    let namespace = group_vector_namespace(&id);
    state
        .services
        .vectors
        .clear(&namespace, &chat)
        .map_err(ApiError::from_service)?;
    state
        .engine
        .store
        .delete_group_chat(&id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(OkResponse::default()))
}

#[derive(Debug, Deserialize)]
pub(crate) struct GroupGenerateRequest {
    /// 显式指定发言者；留空时按群策略自动选。
    #[serde(default)]
    speaker_id: Option<String>,
    user_input: String,
    /// 只对某个成员说的悄悄话；填写时该成员自动成为本轮发言者。
    #[serde(default)]
    private_to: Option<String>,
    /// 让下一位角色接着上一轮说，不追加新的用户消息；用于 NPC/bot 连发。
    #[serde(default)]
    continue_group: bool,
    /// 前端传入的输出风格/语言注；与导演舞台注合并后进入作者注。
    #[serde(default)]
    author_note: Option<String>,
    /// 对齐酒馆群聊 `/impersonate`：随机选一个群成员当当前角色，用群上下文代写玩家下一句，
    /// 结果不落盘，只随 SSE done 返回给前端填输入框。
    #[serde(default)]
    impersonate: bool,
    /// 代写附加要求（对应 `/impersonate <提示>`），作为末尾 system 控制提示。
    #[serde(default)]
    impersonate_instruction: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedGroupTurn {
    speaker_id: String,
    speaker: CharacterCard,
    /// 最终生效的悄悄话对象；自动连发会继承上一条私密消息的目标。
    private_to: Option<String>,
}

/// 生成与上下文预览共用的“这一轮谁来说”。把点名、悄悄话、静音、
/// 自动发言开关和群策略都收在这里，避免预览和真实生成选到不同的人。
pub(crate) fn resolve_group_turn(
    state: &ApiState,
    group: &Group,
    chat: &ChatFile,
    explicit: Option<&str>,
    requested_private_to: Option<&str>,
    user_input: &str,
    is_continue: bool,
) -> Result<ResolvedGroupTurn, ApiError> {
    let mut private_to = requested_private_to
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned);
    // 自动连发如果上一条是悄悄话，就留在同一条私密线程里；
    // 否则下一位会以公开消息接话，把只该某个成员知道的秘密带到群里。
    if is_continue && private_to.is_none() {
        private_to = chat
            .messages
            .iter()
            .rev()
            .find(|message| !message.is_system && !message.mes.trim().is_empty())
            .and_then(|message| {
                let is_private = message
                    .extra
                    .get("visibility")
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v == "private");
                if !is_private {
                    return None;
                }
                message
                    .extra
                    .get("visible_to")
                    .and_then(|v| v.as_array())
                    .and_then(|ids| ids.first())
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned)
            });
    }
    if let Some(target) = private_to.as_deref() {
        if !group.contains_member(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象不在这个群聊里",
            ));
        }
        if group.is_member_disabled(target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象已被静音，请先取消静音",
            ));
        }
        if let Some(explicit) = explicit
            && explicit != target
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象的发言者与 speaker_id 不一致",
            ));
        }
    }
    let profiles: Vec<GroupMemberProfile> = group
        .members
        .iter()
        .map(|id| match state.engine.store.load_character(id) {
            Ok(card) => GroupMemberProfile {
                id: card.id.clone(),
                name: card.name.clone(),
                description: card.description,
                personality: card.personality,
                scenario: card.scenario,
                tags: card.tags,
            },
            Err(_) => GroupMemberProfile {
                id: id.clone(),
                name: id.clone(),
                ..Default::default()
            },
        })
        .collect();
    // NPC/bot 可以关闭自动发言；手动点名和悄悄话始终可以覆盖。
    let auto_members: Vec<String> = group
        .members
        .iter()
        .filter(|id| {
            !group.is_member_disabled(id)
                && state
                    .engine
                    .store
                    .load_actor(id)
                    .map(|actor| actor.auto_speak)
                    .unwrap_or(true)
        })
        .cloned()
        .collect();
    let auto_group = Group {
        members: auto_members.clone(),
        ..group.clone()
    };
    let auto_profiles: Vec<GroupMemberProfile> = profiles
        .iter()
        .filter(|profile| auto_members.contains(&profile.id))
        .cloned()
        .collect();
    let speaker_id = if let Some(target) = private_to.as_deref() {
        target.to_string()
    } else {
        match explicit {
            Some(id) => {
                if !group.contains_member(id) {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "发言者不在这个群聊里",
                    ));
                }
                if group.is_member_disabled(id) {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "发言者已被静音，请先取消静音",
                    ));
                }
                id.to_string()
            }
            None => auto_group
                .pick_speaker_rolled(
                    chat,
                    user_input,
                    &auto_profiles,
                    dimworld_core::roll_nonce(),
                )
                .filter(|id| !id.is_empty())
                .ok_or_else(|| {
                    ApiError::new(
                        StatusCode::BAD_REQUEST,
                        if group.enabled_members().is_empty() {
                            "这个群没有可用成员，请先取消成员静音"
                        } else if auto_members.is_empty() {
                            "这个群没有允许自动发言的成员，请手动指定 speaker_id"
                        } else {
                            "当前群策略是手动发言，请先指定 speaker_id"
                        },
                    )
                })?,
        }
    };
    let speaker = state
        .engine
        .store
        .load_character(&speaker_id)
        .map_err(ApiError::from_store)?;
    Ok(ResolvedGroupTurn {
        speaker_id,
        speaker,
        private_to,
    })
}

/// 群聊 prompt 调试：只构建上下文，不写消息、不调用模型。返回这一轮
/// 实际选中的发言者、群/成员/世界记忆和激活的世界书条目。
/// 调试接口，和 `context_preview` 同理：`stats` 是提示词编译的中间结果。
pub(crate) async fn group_context_preview(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Query(query): Query<ContextPreviewQuery>,
    Json(request): Json<GroupGenerateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    // 预览只读尾巴：真实生成也只用最近的若干条，没必要整份读再序列化。
    let window = query.tail.unwrap_or(2000).clamp(1, 2000);
    let page = state
        .engine
        .store
        .load_group_chat_tail(&group_id, &chat_id, window)
        .map_err(ApiError::from_store)?;
    let total = page.total;
    let offset = page.offset;
    let shown = page.messages.len();
    let mut chat = ChatFile {
        header: page.header,
        messages: page.messages,
        timing_len_hint: None,
    };
    backfill_group_speakers(&state, &group, &mut chat);
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    let user_input = if request.continue_group {
        String::new()
    } else {
        apply_regex_rules(&rules, request.user_input.trim(), RegexTarget::UserInput)
    };
    let resolved = resolve_group_turn(
        &state,
        &group,
        &chat,
        request
            .speaker_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty()),
        request.private_to.as_deref(),
        &user_input,
        request.continue_group,
    )?;
    let user_input =
        apply_character_regex_scripts(&resolved.speaker, &user_input, RegexTarget::UserInput);
    let memory =
        recall_group_memory_bundle(&state, &group, &chat_id, &resolved.speaker_id, &user_input)
            .await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &resolved.speaker_id,
            chat: &chat,
            user_input: &user_input,
            author_note: None,
            continue_mode: request.continue_group,
            generation_type: if request.continue_group {
                "continue"
            } else {
                "normal"
            },
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;
    let entries = state
        .engine
        .group_world_info(&group, &resolved.speaker_id)
        .map_err(ApiError::from_engine)?;
    let activated: Vec<_> = build
        .plan
        .activated_world_info
        .iter()
        .filter_map(|uid| {
            entries.iter().find(|entry| entry.uid == *uid).map(|entry| {
                json!({
                    "uid": entry.uid,
                    "label": if entry.comment.trim().is_empty() {
                        entry.key.first().cloned().unwrap_or_else(|| format!("条目 {uid}"))
                    } else {
                        entry.comment.clone()
                    },
                })
            })
        })
        .collect();
    Ok(Json(json!({
        "speaker_id": resolved.speaker_id,
        "speaker_name": state
            .engine
            .store
            .load_actor(&resolved.speaker_id)
            .ok()
            .map(|actor| actor.display_name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| resolved.speaker.name.clone()),
        "private_to": resolved.private_to,
        "stats": build.plan.stats,
        "budget_tokens": build.plan.budget_tokens,
        "activated_world_info": activated,
        "preview_window": {
            "total": total,
            "offset": offset,
            "shown": shown,
            "truncated": offset > 0,
        },
        "memory": memory_hits_json(&state, &build.memory),
        "settings": {
            "temperature": build.settings.temperature,
            "top_p": build.settings.top_p,
            "max_tokens": build.settings.max_tokens,
        }
    })))
}

pub(crate) async fn generate_group(
    State(state): State<Arc<ApiState>>,
    Path((group_id, chat_id)): Path<(String, String)>,
    Json(request): Json<GroupGenerateRequest>,
) -> Result<Response, ApiError> {
    require_extension(&state, "groups")?;
    let started_at = std::time::Instant::now();
    let is_continue = request.continue_group;
    let impersonate = request.impersonate;
    if impersonate && is_continue {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "代写不能和群聊连发同时使用",
        ));
    }
    if !impersonate && !is_continue && request.user_input.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "用户输入不能为空"));
    }
    if is_continue && request.private_to.is_some() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "自动连发不能同时指定悄悄话对象",
        ));
    }
    enforce_token_quota(&state).await?;
    // 和单聊共用同一套生成租约：同一群会话的两次生成不能同时改 chat header。
    // 群聊的 owner 是 group_id，避免不同群里同名 chat 互相阻塞。
    let lease_group = group_id.clone();
    let lease_chat = chat_id.clone();
    let generation_lease = state
        .blocking(move |state| {
            state
                .engine
                .store
                .try_lock_generation("group", &lease_group, &lease_chat)
                .map_err(ApiError::from_store)
        })
        .await?
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "这个群聊正在生成，请等当前回复完成后再试",
            )
        })?;
    let mut group = state
        .engine
        .store
        .load_group(&group_id)
        .map_err(ApiError::from_store)?;
    let mut chat = state
        .engine
        .store
        .load_group_chat(&group_id, &chat_id)
        .map_err(ApiError::from_store)?;
    backfill_group_speakers(&state, &group, &mut chat);
    let rules = state
        .engine
        .store
        .load_regex_rules()
        .map_err(ApiError::from_store)?;
    if impersonate {
        return generate_group_impersonate(
            state,
            group_id,
            chat_id,
            group,
            chat,
            rules,
            request,
            generation_lease,
            started_at,
        )
        .await;
    }
    let user_input = if is_continue {
        String::new()
    } else {
        apply_regex_rules(&rules, request.user_input.trim(), RegexTarget::UserInput)
    };
    // 普通群聊回合也按玩家明确的移动推进场景：单聊、群聊、群场景共用同一套
    // 地点规则。先换场再跑导演，导演和演员看到的就是新地点。
    if !is_continue {
        let previous_scene = chat
            .scene_state()
            .map(|scene| scene.location.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                group
                    .scene_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_default();
        if let Some(shift) = super::scene::apply_user_scene_cue_shift(&mut chat, &user_input) {
            let from = if shift.from.trim().is_empty() {
                previous_scene
            } else {
                shift.from
            };
            // 没单独定位的成员留在旧地点；谁在这一拍声明 move_to 谁才跟过去。
            super::scene::pin_actors_to_location(&mut chat, &group.members, &from);
            // 换场推进了故事时钟：到点的世界节拍当场落地。
            super::director::drain_due_beats(&mut chat);
        }
    }
    // 暗场导演：默认关闭；CLI `--director` 或 `dimworld_DIRECTOR=1` 时在角色生成前做一次小决策。
    // 它只改 chat header 里的导演状态，并把一条舞台注交给当前发言者的上下文。
    let director_turn = if is_continue {
        Default::default()
    } else {
        let turn = super::director::current_turn(&chat).saturating_add(1);
        super::director::run(&state, &group, &mut chat, &chat_id, &user_input, turn).await
    };
    if !director_turn.added_scenes.is_empty() {
        tracing::info!(
            group = group_id.as_str(),
            added_scenes = ?director_turn
                .added_scenes
                .iter()
                .map(|(_, name)| name.as_str())
                .collect::<Vec<_>>(),
            "暗场导演：新场景已落地"
        );
    }
    // 导演可能刚把临时来客落成群成员；当前请求的内存 group 要同步，
    // 否则这一轮选人仍会用旧 cast，新来客要等下一轮才能说话。
    for (id, _name) in &director_turn.added_cast {
        if !group.members.iter().any(|member| member == id) {
            group.members.push(id.clone());
            group
                .member_config
                .entry(id.clone())
                .or_insert_with(dimworld_domain::GroupMemberConfig::default);
        }
    }
    let director_note = director_turn.note;
    let mut author_note = super::generate::merge_director_note(
        request.author_note.as_deref(),
        director_note.as_deref(),
    );

    let explicit = request
        .speaker_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let resolved = resolve_group_turn(
        &state,
        &group,
        &chat,
        explicit,
        request.private_to.as_deref(),
        &user_input,
        is_continue,
    )?;
    let speaker_id = resolved.speaker_id;
    let speaker = resolved.speaker;
    let private_to = resolved.private_to;
    // 普通群聊虽然只让一个人回，但导演仍要知道同场每个人这一拍想要
    // 什么，否则每轮都会由同一个欲望最强的人抢话。
    let roster_note = group
        .members
        .iter()
        .filter_map(|member| load_optional_character(&state.engine.store, member))
        .map(|card| match super::beat::group_latest(&chat, &card.id) {
            Some(contract) if !contract.want.trim().is_empty() => {
                format!("- {}：{}", card.name.trim(), contract.want.trim())
            }
            _ => format!("- {}：这一拍还没有明确的欲望", card.name.trim()),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let actor_goal = state
        .engine
        .store
        .load_actor(&speaker_id)
        .ok()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    if let Some(goal) = super::generate::actor_goal_note(&state, &speaker_id) {
        author_note = super::generate::append_author_note(author_note.as_deref(), Some(&goal));
    }
    author_note = super::director::merge_offscreen_note(author_note, &chat, &speaker.name);
    // 普通群聊也维护同一份场景账本：它不替代多演员 `/scene`，但至少让
    // 单发言者链路也有因果链、未结问题和道具/身份约束。
    if !is_continue {
        let mut ledger_cards = Vec::new();
        for member in &group.members {
            if let Ok(card) = state.engine.store.load_character(member) {
                ledger_cards.push((member.clone(), card));
            }
        }
        let mut present = super::director::present_names(&chat);
        if present.is_empty() {
            present = ledger_cards
                .iter()
                .map(|(_, card)| card.name.clone())
                .collect();
        }
        let turn = super::director::current_turn(&chat).saturating_add(1);
        let private = request.private_to.is_some();
        let ledger = super::continuity::SceneLedger::prepare(
            &group,
            &chat,
            &ledger_cards,
            &present,
            &user_input,
            turn as usize,
            private,
        );
        let ledger_block = if private {
            String::new()
        } else {
            ledger.render_for_actor_named(&speaker_id, &speaker.name, false)
        };
        let constraints = ledger.actor_constraints(&speaker.name);
        ledger.apply_to_chat(&mut chat);
        if !ledger_block.trim().is_empty() {
            author_note = Some(match author_note {
                Some(note) if !note.trim().is_empty() => format!("{ledger_block}\n\n{note}"),
                _ => ledger_block,
            });
        }
        if !constraints.trim().is_empty() {
            author_note = Some(match author_note {
                Some(note) if !note.trim().is_empty() => format!("{constraints}\n\n{note}"),
                _ => constraints,
            });
        }
    }
    // 群聊的每个角色都有一份自己的变化卡：先看自己前几拍，再看心智卡，
    // 然后导演只为这一拍排一张新卡。悄悄话也照样排，防止低声时动机漂移。
    let mut beat_note = author_note.clone();
    if let Some(memory) = super::beat::group_actor_note(&chat, &speaker_id) {
        beat_note = super::generate::append_author_note(beat_note.as_deref(), Some(&memory));
    }
    if let Some(mind) = super::mind::actor_note(
        &chat,
        &speaker_id,
        &speaker.name,
        None,
        actor_goal.as_deref(),
    ) {
        beat_note = super::generate::append_author_note(beat_note.as_deref(), Some(&mind));
    }
    let beat_contract =
        if state.engine.config.beat_plan && !is_continue && !user_input.trim().is_empty() {
            super::beat::plan_group(
                &state,
                &speaker,
                &chat,
                &user_input,
                beat_note.as_deref(),
                &speaker_id,
                &roster_note,
            )
            .await
        } else {
            None
        };
    if let Some(contract) = beat_contract.as_ref() {
        beat_note = super::generate::append_author_note(
            beat_note.as_deref(),
            Some(&contract.render_actor_note()),
        );
    }
    author_note = beat_note;
    let card_regex = speaker.clone();
    let user_input = apply_character_regex_scripts(&speaker, &user_input, RegexTarget::UserInput);
    let memory =
        recall_group_memory_bundle(&state, &group, &chat_id, &speaker_id, &user_input).await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &speaker_id,
            chat: &chat,
            user_input: &user_input,
            author_note: author_note.as_deref(),
            continue_mode: is_continue,
            generation_type: if is_continue { "continue" } else { "normal" },
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;

    // 和单聊一样按实际编译出的 prompt 预扣；群聊一轮可能有多个角色，
    // 这里先按当前发言者的上下文估算，收尾再用上游 usage 结算。
    let prompt_tokens = build.plan.stats.total_tokens;
    let estimated = (prompt_tokens as u64).saturating_add(1_024);
    let quota = reserve_token_quota_for(&state, estimated).await?;

    // 一轮只写一次：变量、用户消息、时间轴合并进同一次保存。变量没变、又是自动
    // 连发时，开流前根本不用碰磁盘（旧实现固定多读一次、多写一次整份群聊）。
    let mut saved = chat;
    let next_variables = build.chat.variables();
    let mut dirty = director_turn.changed || saved.variables() != next_variables;
    if dirty {
        saved.set_variables(&next_variables);
    }
    if !is_continue {
        let mut user_message =
            ChatMessage::user(build.settings.user_name.clone(), user_input.clone());
        if let Some(target) = private_to.as_deref() {
            user_message.set_visibility(true, &[target.to_string()]);
        }
        // 群聊和单聊共用一套时间轴：顺手把历史行补齐（幂等）。
        dimworld_core::story_time::stamp_story_days(&mut saved.messages);
        dimworld_core::story_time::stamp_next(&saved.messages, &mut user_message);
        saved.messages.push(user_message);
        dirty = true;
    }
    if dirty {
        state
            .engine
            .store
            .save_group_chat(&group_id, &chat_id, &saved)
            .map_err(ApiError::from_store)?;
    }

    let mut chat_request = state.engine.chat_request_for(&build);
    super::expression::apply_expression_tool(&mut chat_request);
    let engine = state.engine.clone();
    let auto_extract = state
        .engine
        .store
        .load_actor(&speaker_id)
        .map(|actor| actor.memory_policy.auto_extract)
        .unwrap_or(false);
    let auto_scene = state
        .engine
        .store
        .load_actor(&speaker_id)
        .map(|actor| actor.memory_policy.auto_scene)
        .unwrap_or(false);
    let auto_state = state.clone();
    let speaker_name = state
        .engine
        .store
        .load_actor(&speaker_id)
        .ok()
        .map(|actor| actor.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| speaker.name.clone());
    let speaker_id_for_save = speaker_id.clone();
    let private_target = private_to.clone();
    let timed_world_info = build.plan.timed_world_info.clone();
    let activated_world_info = build.plan.activated_world_info.clone();
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        // 租约活到这一轮回复落盘、usage 结算和 Done 帧发完。
        let _generation_lease = generation_lease;
        // 上游偶尔只吐推理、没有正文。群聊和单聊一样先静默重试一次，
        // 第二次给更大的 token 预算；两次都没有正文才向客户端报错。
        let mut attempt: i32 = 0;
        let mut expression_emotion: Option<String> = None;
        let mut tool_rounds = 0;
        let mut tool_fallback = false;
        let (reply, text) = loop {
            attempt += 1;
            let mut stream = match engine.model.stream_chat(chat_request.clone()).await {
                Ok(stream) => stream,
                Err(err) => {
                    if !chat_request.tools.is_empty() && !tool_fallback {
                        tool_fallback = true;
                        chat_request.tools.clear();
                        attempt = attempt.saturating_sub(1);
                        tracing::warn!(error = %err, "群聊上游拒绝工具请求，去工具重试一次");
                        continue;
                    }
                    send_event(
                        &tx,
                        StreamEvent::Error {
                            message: err.to_string(),
                        },
                    )
                    .await;
                    return;
                }
            };

            // 取消、上游报错、客户端断开：和单聊走同一条 pump，语义只有一份。
            let Some(reply) = pump(&mut stream, &tx).await else {
                return;
            };
            if !reply.tool_calls.is_empty() && tool_rounds < 2 {
                tool_rounds += 1;
                super::expression::handle_expression_tool_calls(
                    &mut chat_request,
                    &reply.tool_calls,
                    &mut expression_emotion,
                );
                if reply.text.trim().is_empty() {
                    attempt = attempt.saturating_sub(1);
                    continue;
                }
            }
            let current_text = finalize_text(&rules, &card_regex, &reply.text);
            if !current_text.trim().is_empty() {
                break (reply, current_text);
            }
            if attempt <= 1 {
                let previous = chat_request.max_tokens.unwrap_or(1024);
                // 群聊提示词比单聊更长，角色也更容易先进行大段推理；
                // 只翻倍到 2048 仍可能被推理吃满，直接给 4 倍预算。
                chat_request.max_tokens = Some(previous.saturating_mul(4).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = chat_request.max_tokens.unwrap_or_default(),
                    "群聊上游只返回推理或空正文，自动重试一次"
                );
                continue;
            }
            let message = if reply.reasoning.trim().is_empty() {
                "模型没有返回正文，本轮未保存"
            } else {
                "模型只返回了推理、没有正文，本轮未保存；请重试"
            };
            send_event(
                &tx,
                StreamEvent::Error {
                    message: message.into(),
                },
            )
            .await;
            return;
        };
        let Reply {
            reasoning, usage, ..
        } = reply;
        // 推理文本走 target = reasoning 的正则与角色卡 placement 6 脚本。
        let reasoning = finalize_reasoning(&rules, &card_regex, &reasoning);
        let turn = GroupTurn {
            group_id: &group_id,
            chat_id: &chat_id,
            speaker_id: &speaker_id_for_save,
            speaker_name: &speaker_name,
            private_to: private_target.as_deref(),
            timed_world_info: &timed_world_info,
            beat_contract,
            emotion: expression_emotion.as_deref(),
        };
        let chat = match commit_group_reply(&engine, &turn, &text, reasoning).await {
            Ok(chat) => chat,
            Err(err) => {
                send_event(&tx, StreamEvent::Error { message: err }).await;
                return;
            }
        };

        let (prompt_used, completion_used, cached_used) = match usage {
            Some(usage) => (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            ),
            None => (prompt_tokens as u64, engine.count_tokens(&text) as u64, 0),
        };
        record_generation_usage_tokens(
            &engine,
            "group",
            &speaker_id_for_save,
            &chat_id,
            prompt_used,
            completion_used,
            cached_used,
        )
        .await;
        quota.record_actual(prompt_used.saturating_add(completion_used));
        quota.settle().await;
        tracing::info!(
            group = group_id.as_str(),
            chat = chat_id.as_str(),
            speaker = speaker_id_for_save.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            prompt_tokens = prompt_used,
            completion_tokens = completion_used,
            cached_tokens = cached_used,
            output_chars = text.chars().count(),
            "群聊生成完成"
        );
        // 事件 Agent 只需要这一轮的正文和身份；先克隆，Done 帧还要拿走 text。
        let text_for_event = text.clone();
        let user_input_for_event = user_input.clone();
        let chat_id_for_event = chat_id.clone();
        let speaker_id_for_event = speaker_id_for_save.clone();
        send_event(
            &tx,
            StreamEvent::Done {
                text,
                message_count: chat.messages.len(),
                activated_world_info: activated_world_info.clone(),
            },
        )
        .await;
        // 回复已经落盘，先释放生成租约，后台自动状态更新才能拿到锁写回。
        drop(_generation_lease);
        crate::agent::spawn_event_agents(
            state.clone(),
            "chat.done",
            crate::agent::EventContext {
                text: text_for_event,
                user_input: user_input_for_event,
                chat_id: chat_id_for_event,
                actor_id: speaker_id_for_event,
            },
        );
        spawn_group_post(
            auto_state,
            group_id,
            chat_id,
            speaker_id_for_save,
            auto_extract,
            auto_scene,
        );
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response())
}

fn select_group_impersonate_index(len: usize, seed: u64) -> usize {
    if len == 0 { 0 } else { (seed as usize) % len }
}

/// 群聊 impersonate：对齐酒馆 `generateGroupWrapper` 的 `activateImpersonate` —
/// 从群成员里随机挑一个作为当前角色，用群聊上下文 + impersonation 控制提示生成玩家草稿。
/// 结果不写进群聊记录、不推进变量/时间轴，只随 SSE done 回给前端。
#[allow(clippy::too_many_arguments)]
async fn generate_group_impersonate(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
    group: Group,
    chat: ChatFile,
    rules: Vec<RegexRule>,
    request: GroupGenerateRequest,
    generation_lease: dimworld_store::ChatGenerationLease,
    started_at: std::time::Instant,
) -> Result<Response, ApiError> {
    if group.members.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这个群聊还没有成员，无法代写",
        ));
    }
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let start = select_group_impersonate_index(group.members.len(), seed);
    let mut chosen: Option<(String, CharacterCard)> = None;
    for offset in 0..group.members.len() {
        let member_id = &group.members[(start + offset) % group.members.len()];
        if let Ok(card) = state.engine.store.load_character(member_id) {
            chosen = Some((member_id.clone(), card));
            break;
        }
    }
    let Some((speaker_id, speaker)) = chosen else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "群聊成员的角色卡都无法读取，无法代写",
        ));
    };
    let instruction = request
        .impersonate_instruction
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let query = if instruction.is_empty() {
        chat.messages
            .last()
            .map(|message| message.active_text().to_string())
            .unwrap_or_default()
    } else {
        instruction.to_string()
    };
    let memory = recall_group_memory_bundle(&state, &group, &chat_id, &speaker_id, &query).await;
    let build = state
        .engine
        .build_group_context_with_memory(GroupContextInput {
            group: &group,
            speaker_id: &speaker_id,
            chat: &chat,
            user_input: instruction,
            author_note: None,
            continue_mode: false,
            generation_type: "impersonate",
            extra_memory: &[],
            vectorized_world_info: &[],
            memory: Some(&memory),
            present_ids: None,
        })
        .map_err(ApiError::from_engine)?;
    let prompt_tokens = build.plan.stats.total_tokens;
    let estimated = (prompt_tokens as u64).saturating_add(1_024);
    let quota = reserve_token_quota_for(&state, estimated).await?;
    let mut chat_request = state.engine.chat_request_for(&build);
    let engine = state.engine.clone();
    let user_name = build.settings.user_name.clone();
    let mut wrong_names: Vec<String> = Vec::new();
    for member in &group.members {
        if let Ok(card) = engine.store.load_character(member)
            && !card.name.trim().is_empty()
        {
            wrong_names.push(card.name.trim().to_string());
        }
    }
    if !wrong_names.iter().any(|name| name == speaker.name.trim()) {
        wrong_names.push(speaker.name.trim().to_string());
    }
    let activated_world_info = build.plan.activated_world_info.clone();
    let message_count = chat.messages.len();
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    tokio::spawn(async move {
        let _generation_lease = generation_lease;
        let mut attempt: i32 = 0;
        let (reply, text) = loop {
            attempt += 1;
            let mut stream = match engine.model.stream_chat(chat_request.clone()).await {
                Ok(stream) => stream,
                Err(err) => {
                    send_event(
                        &tx,
                        StreamEvent::Error {
                            message: err.to_string(),
                        },
                    )
                    .await;
                    return;
                }
            };
            let Some(reply) = pump(&mut stream, &tx).await else {
                return;
            };
            let cleaned = finalize_impersonation_text_with_names(
                &rules,
                &speaker,
                &user_name,
                &wrong_names,
                &reply.text,
            );
            if !cleaned.trim().is_empty() {
                break (reply, cleaned);
            }
            if attempt <= 1 {
                let previous = chat_request.max_tokens.unwrap_or(1024);
                chat_request.max_tokens = Some(previous.saturating_mul(4).min(16_384));
                tracing::warn!(
                    attempt,
                    reasoning_chars = reply.reasoning.chars().count(),
                    next_max_tokens = chat_request.max_tokens.unwrap_or_default(),
                    "群聊代写只返回推理或空正文，自动重试一次"
                );
                continue;
            }
            let message = if reply.reasoning.trim().is_empty() {
                "模型没有写出代写内容，请重试"
            } else {
                "模型只返回了推理、没有代写正文；请重试"
            };
            send_event(
                &tx,
                StreamEvent::Error {
                    message: message.into(),
                },
            )
            .await;
            return;
        };
        let Reply { usage, .. } = reply;
        let (prompt_used, completion_used, cached_used) = match usage {
            Some(usage) => (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            ),
            None => (prompt_tokens as u64, engine.count_tokens(&text) as u64, 0),
        };
        record_generation_usage_tokens(
            &engine,
            "group",
            &speaker_id,
            &chat_id,
            prompt_used,
            completion_used,
            cached_used,
        )
        .await;
        quota.record_actual(prompt_used.saturating_add(completion_used));
        quota.settle().await;
        tracing::info!(
            group = group_id.as_str(),
            chat = chat_id.as_str(),
            speaker = speaker_id.as_str(),
            elapsed_ms = started_at.elapsed().as_millis() as u64,
            prompt_tokens = prompt_used,
            completion_tokens = completion_used,
            cached_tokens = cached_used,
            output_chars = text.chars().count(),
            "群聊代写完成"
        );
        send_event(
            &tx,
            StreamEvent::Done {
                text,
                message_count,
                activated_world_info,
            },
        )
        .await;
    });
    Ok(Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response())
}

/// 群聊一轮的落盘身份：说话人、悄悄话目标、本轮计时世界书。
struct GroupTurn<'a> {
    group_id: &'a str,
    chat_id: &'a str,
    speaker_id: &'a str,
    speaker_name: &'a str,
    private_to: Option<&'a str>,
    timed_world_info: &'a dimworld_domain::TimedWorldInfo,
    beat_contract: Option<super::beat::BeatContract>,
    emotion: Option<&'a str>,
}

/// 流结束后重新读一遍群聊再追加：生成要几秒，期间可能有别的回合写进来。
async fn commit_group_reply(
    engine: &Engine,
    turn: &GroupTurn<'_>,
    text: &str,
    reasoning: String,
) -> Result<ChatFile, String> {
    let mut chat = engine
        .store
        .load_group_chat(turn.group_id, turn.chat_id)
        .map_err(|err| err.to_string())?;
    let mut assistant = ChatMessage::assistant(turn.speaker_name, text);
    assistant.set_speaker_id(turn.speaker_id);
    if let Some(emotion) = turn.emotion {
        assistant.set_emotion(emotion);
    } else {
        assistant.set_emotion_from_text();
    }
    assistant.set_reasoning(reasoning);
    if let Some(target) = turn.private_to {
        assistant.set_visibility(true, &[target.to_string()]);
    }
    dimworld_core::story_time::stamp_next(&chat.messages, &mut assistant);
    chat.messages.push(assistant);
    if let Some(contract) = turn.beat_contract.as_ref() {
        super::beat::record_group(&mut chat, turn.speaker_id, contract, text);
    }
    let actor_profile = load_optional_actor(&engine.store, turn.speaker_id);
    let actor_goal = actor_profile
        .as_ref()
        .map(|actor| actor.goal.trim().to_string())
        .filter(|goal| !goal.is_empty());
    let mind_model = actor_profile
        .as_ref()
        .and_then(|actor| actor.model.as_deref())
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .unwrap_or_else(super::ensemble::actor_model);
    super::mind::record(
        &mut chat,
        turn.speaker_id,
        turn.speaker_name,
        turn.beat_contract.as_ref(),
        actor_goal.as_deref(),
    );
    super::mind::self_edit(
        engine.model.clone(),
        &mind_model,
        &mut chat,
        turn.speaker_id,
        turn.speaker_name,
        text,
        actor_goal.as_deref(),
    )
    .await;
    // 普通群聊也做回合结算：导演没覆盖到的离场角色，把上一拍的
    // “下一步”变成已经发生的动作；回来时能看到世界动过。
    let present = super::director::present_names(&chat);
    let turn_now = super::director::current_turn(&chat);
    super::director::advance_offscreen(&mut chat, &present, turn_now);
    chat.set_timed_world_info(turn.timed_world_info);
    engine
        .store
        .save_group_chat(turn.group_id, turn.chat_id, &chat)
        .map_err(|err| err.to_string())?;
    Ok(chat)
}

/// 生成后的后台活儿：自动摘要总是尝试，自动抽取私有记忆按说话人的策略开。
fn spawn_group_post(
    state: Arc<ApiState>,
    group_id: String,
    chat_id: String,
    speaker_id: String,
    auto_extract: bool,
    auto_scene: bool,
) {
    spawn_group_auto_memory_maintenance(state.clone(), group_id.clone(), chat_id.clone());
    if auto_scene {
        let scene_state = state.clone();
        let scene_group = group_id.clone();
        let scene_chat = chat_id.clone();
        tokio::spawn(async move {
            if let Err(error) = scene::auto_update_state(
                &scene_state,
                scene::ChatTarget::Group(scene_group.clone()),
                &scene_chat,
            )
            .await
            {
                tracing::warn!(
                    error = %error,
                    group = %scene_group,
                    chat = %scene_chat,
                    "群聊生成后自动更新场景状态失败"
                );
            }
        });
    }
    if !auto_extract {
        return;
    }
    tokio::spawn(async move {
        let result = extract_group_memory(
            State(state),
            Path((group_id.clone(), chat_id.clone())),
            Json(ExtractMemoryRequest {
                limit: Some(40),
                member_id: Some(speaker_id.clone()),
                scope_type: None,
            }),
        )
        .await;
        if let Err(err) = result {
            tracing::warn!(
                error = %err.message,
                group = %group_id,
                chat = %chat_id,
                speaker = %speaker_id,
                "群聊生成后自动抽取私有记忆失败"
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::select_group_impersonate_index;

    #[test]
    fn impersonate_member_selection_covers_members_and_handles_zero() {
        assert_eq!(select_group_impersonate_index(0, 42), 0);
        assert_eq!(select_group_impersonate_index(2, 0), 0);
        assert_eq!(select_group_impersonate_index(2, 1), 1);
        assert_eq!(select_group_impersonate_index(2, 2), 0);
        assert_eq!(select_group_impersonate_index(3, 5), 2);
    }
}
