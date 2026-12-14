//! `director/cast`：从 `chat/director.rs` 切出来的子模块。

use super::*;

/// 场景来客容量按“不同名字的导演来客”计算，而不是按群成员总数：
/// 常驻演员不占来客名额，历史同名成员也不该把场景卡死。
pub(crate) fn director_guest_names(store: &dimworld_store::Store, group: &Group) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for member in &group.members {
        let Ok(card) = store.load_character(member) else {
            continue;
        };
        if !card.tags.iter().any(|tag| tag == DIRECTOR_GUEST_TAG) {
            continue;
        }
        if !names.iter().any(|name| name == &card.name) {
            names.push(card.name.clone());
        }
    }
    names
}

/// 把导演写进 runtime state 的临时来客落成真正的角色卡、演员档案和群成员。
///
/// `start_index` 之后新增的来客一定处理；更早的临时客只有还在本场、还在场时
/// 才补落地——这样一次落库失败（例如上次场景 cast 满）不会让角色永远消失。
pub(crate) fn materialize_cast(
    store: &dimworld_store::Store,
    group: &Group,
    state: &mut DirectorState,
    start_index: usize,
) -> Vec<(String, String)> {
    let mut added = Vec::new();
    if state
        .runtime_characters
        .iter()
        .all(|runtime| !runtime.character_id.trim().is_empty() || runtime.name.trim().is_empty())
    {
        return added;
    }
    let mut latest_group = match store.load_group(&group.id) {
        Ok(group) => group,
        Err(err) => {
            tracing::warn!(error = %err, group = %group.id, "暗场导演：读取群失败，来客不落地");
            return added;
        }
    };
    let mut guest_names = director_guest_names(store, &latest_group);
    if guest_names.len() >= MAX_DIRECTOR_CAST {
        tracing::info!(group = %group.id, guests = guest_names.len(), "暗场导演：场景来客已满，新来客不落地");
        // 不直接 return：同名来客仍应复用已有成员，不能因为来客满就
        // 在群外新建一张同名角色卡。
    }

    let scene_name = latest_group
        .scene_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(latest_group.name.as_str())
        .to_string();
    // 新来客不是“另一套模型”：默认沿用本场已有演员的模型/思路强度，
    // 用户之后仍可在角色检查器里单独切换。
    let (inherited_model, inherited_effort) = inherited_guest_profile(store, &latest_group);
    for index in 0..state.runtime_characters.len() {
        let runtime = state.runtime_characters[index].clone();
        if !runtime.character_id.trim().is_empty() {
            continue;
        }
        if runtime.name.trim().is_empty() {
            continue;
        }
        let runtime_name = runtime.name.trim().to_string();
        if index < start_index
            && (runtime.scene.trim() != state.scene.trim()
                || !state.present.iter().any(|name| name == &runtime_name))
        {
            continue;
        }
        // 同名来客复用已有群成员。否则每轮导演都会给“何守拙”“赵怀灯”
        // 新建一个 UUID，群成员越滚越多，前端看起来就是同一角色出现两次。
        let existing = latest_group.members.iter().find_map(|member| {
            store
                .load_character(member)
                .ok()
                .filter(|card| card.name == runtime_name)
                .map(|_| member.clone())
        });
        if let Some(id) = existing {
            state.runtime_characters[index].character_id = id;
            if !state
                .present
                .iter()
                .any(|name| name.as_str() == runtime_name)
            {
                state.present.push(runtime_name);
            }
            continue;
        }
        if guest_names.len() >= MAX_DIRECTOR_CAST {
            tracing::info!(group = %group.id, name = %runtime_name, guests = guest_names.len(), "暗场导演：场景来客已满，来客不落地");
            break;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let card = CharacterCard {
            id: id.clone(),
            name: runtime.name.trim().to_string(),
            description: join_non_empty(&[
                runtime.surface_role.as_str(),
                runtime.visible_trait.as_str(),
                runtime.relationship.as_str(),
                runtime.goal.as_str(),
            ]),
            personality: join_non_empty(&[
                runtime.surface_role.as_str(),
                runtime.visible_trait.as_str(),
            ]),
            scenario: scene_name.clone(),
            creator_notes: "由暗场导演在本场景自动生成；可以在角色库里编辑或删除。".to_string(),
            tags: vec![DIRECTOR_GUEST_TAG.to_string()],
            creator: DIRECTOR_GUEST_CREATOR.to_string(),
            character_version: "1.0".to_string(),
            ..Default::default()
        };
        if let Err(err) = store.save_character_json(&card) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：角色卡落盘失败");
            continue;
        }
        let actor = ActorProfile {
            id: id.clone(),
            display_name: runtime.name.trim().to_string(),
            world_id: latest_group
                .world_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string),
            auto_speak: true,
            model: inherited_model.clone(),
            reasoning_effort: inherited_effort.clone(),
            ..Default::default()
        };
        if let Err(err) = store.save_actor(&actor) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：演员档案落盘失败");
            let _ = store.delete_character(&id);
            continue;
        }
        if !latest_group.members.iter().any(|member| member == &id) {
            latest_group.members.push(id.clone());
        }
        latest_group
            .member_config
            .entry(id.clone())
            .or_insert_with(dimworld_domain::GroupMemberConfig::default);
        if let Err(err) = store.save_group(&latest_group) {
            tracing::warn!(error = %err, name = %runtime.name, "暗场导演：加入群成员失败");
            let _ = store.delete_actor(&id);
            let _ = store.delete_character(&id);
            continue;
        }
        state.runtime_characters[index].character_id = id.clone();
        if !state
            .present
            .iter()
            .any(|name| name.as_str() == runtime_name)
        {
            state.present.push(runtime_name.clone());
        }
        if !guest_names.iter().any(|name| name == &runtime_name) {
            guest_names.push(runtime_name.clone());
        }
        added.push((id, runtime_name));
    }
    added
}

pub(crate) fn join_non_empty(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("；")
}

/// 把导演的 `add_scene` 落成一个真正可进入的场景：复制当前群成员和世界，
/// 建立新群定义与 `opening` 会话，左侧场景目录刷新后就能看到它。
///
/// 这不是“改当前群的 scene_name”，而是隔壁空间：当前聊天仍留在原场景，
/// 新场景作为独立入口存在，避免把同一条聊天记录突然搬到另一个地点。
pub(crate) fn materialize_scene(
    store: &dimworld_store::Store,
    group: &Group,
    state: &DirectorState,
    payload: &Value,
) -> Option<(String, String)> {
    if state.scenes.len() >= MAX_DIRECTOR_SCENES {
        tracing::info!(group = %group.id, "暗场导演：场景数已满，新场景不落地");
        return None;
    }
    let scene_name = text_field(payload, "name", "").trim().to_string();
    if scene_name.is_empty() {
        return None;
    }

    let mut next = group.clone();
    next.id = uuid::Uuid::new_v4().to_string();
    // 用“时代前缀·场景名”而不是把父群名整串再拼一层，避免左侧出现
    // “穿越做勇者·地下迷宫入口·临时水泥厂施工面”这种三截长标题。
    next.name = match group.name.split_once('·') {
        Some((prefix, _)) if !scene_name.contains(prefix.trim()) => {
            format!("{}·{}", prefix.trim(), scene_name)
        }
        _ => scene_name.clone(),
    };
    next.scene_name = Some(scene_name.clone());
    next.scenario = Some(scene_scenario(group, payload));
    next.chat_id = None;
    next.chats.clear();
    next.metadata = json!({
        "dimworld_director_scene": {
            "parent_group_id": group.id,
            "created_by": DIRECTOR_GUEST_CREATOR,
        }
    });

    let saved = match store.save_group(&next) {
        Ok(group) => group,
        Err(err) => {
            tracing::warn!(error = %err, name = %scene_name, "暗场导演：新场景落盘失败");
            return None;
        }
    };

    let mut chat = ChatFile {
        header: json!({
            "user_name": "User",
            "character_name": saved.name,
            "chat_metadata": {
                "group": saved.id,
                "dimworld_director_scene": {
                    "parent_group_id": group.id,
                }
            }
        }),
        ..Default::default()
    };
    let mut intro = ChatMessage::system("场景", scene_intro(payload));
    intro.send_date = json!(current_time_ms());
    intro.extra = json!({"dimworld_director_scene_intro": true});
    chat.messages.push(intro);
    if let Err(err) = store.save_group_chat(&saved.id, "opening", &chat) {
        tracing::warn!(error = %err, name = %scene_name, "暗场导演：新场景开场会话落盘失败");
        let _ = store.delete_group(&saved.id);
        return None;
    }
    Some((saved.id, scene_name))
}

pub(crate) fn strip_sentence_end(text: &str) -> String {
    text.trim()
        .trim_end_matches(|ch: char| {
            matches!(
                ch,
                '。' | '；' | '，' | '！' | '？' | '.' | ';' | ',' | '!' | '?'
            )
        })
        .trim()
        .to_string()
}

pub(crate) fn scene_scenario(group: &Group, payload: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(base) = group
        .scenario
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        parts.push(format!("原场景：{base}"));
    }
    for (label, key) in [
        ("场景", "name"),
        ("相邻", "adjacent_to"),
        ("入口", "entrance"),
        ("出口", "exit"),
        ("道具", "prop"),
        ("感官", "sensory"),
        ("危险", "danger"),
    ] {
        let value = strip_sentence_end(&text_field(payload, key, ""));
        if !value.is_empty() {
            parts.push(format!("{label}：{value}"));
        }
    }
    clip(&parts.join("；"), 1_600)
}

pub(crate) fn scene_intro(payload: &Value) -> String {
    let name = strip_sentence_end(&text_field(payload, "name", "附近的新地方"));
    let entrance = strip_sentence_end(&text_field(payload, "entrance", "从当前场景可以走过去"));
    let sensory = strip_sentence_end(&text_field(payload, "sensory", ""));
    let danger = strip_sentence_end(&text_field(payload, "danger", ""));
    let mut parts = vec![format!("[场景] {name}。入口：{entrance}")];
    if !sensory.is_empty() {
        parts.push(format!("可感知：{sensory}"));
    }
    if !danger.is_empty() {
        parts.push(format!("危险：{danger}"));
    }
    clip(&parts.join("。"), 600)
}

/// 把导演确认的 canon 世界观写进当前世界书。只接受一组很短的关键词，
/// 并限制自动写入数量；失败时退回传闻注，不阻塞聊天。
pub(crate) fn materialize_worldbuilding(
    store: &dimworld_store::Store,
    group: &Group,
    payload: &Value,
) -> Option<String> {
    let world = group
        .world_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    let claim = text_field(payload, "claim", "").trim().to_string();
    if claim.is_empty() {
        return None;
    }
    let source = text_field(payload, "source", "暗场导演");
    let mut book = store.load_world(world).ok()?;
    if book
        .entries
        .values()
        .any(|entry| entry.content.trim() == claim)
    {
        return Some(claim);
    }
    if book.entries.len() >= MAX_DIRECTOR_WORLD_ENTRIES {
        return None;
    }
    let uid = book
        .entries
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let mut entry = dimworld_domain::WorldInfoEntry {
        uid,
        key: vec![clip(&claim, 8)],
        comment: format!("暗场导演：{source}"),
        content: claim.clone(),
        constant: true,
        position: json!(0),
        order: 100,
        group: "暗场导演".into(),
        extensions: json!({"dimworld_director": true, "source": source}),
        ..Default::default()
    };
    entry.key.retain(|key| !key.trim().is_empty());
    book.entries.insert(uid.to_string(), entry);
    store.save_world(world, &book).ok()?;
    Some(claim)
}
