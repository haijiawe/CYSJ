//! 群发言顺序解析与请求结构。

use super::*;

#[derive(Debug, Deserialize)]
pub(crate) struct GroupGenerateRequest {
    /// 显式指定发言者；留空时按群策略自动选。
    #[serde(default)]
    pub(super) speaker_id: Option<String>,
    pub(super) user_input: String,
    /// 只对某个成员说的悄悄话；填写时该成员自动成为本轮发言者。
    #[serde(default)]
    pub(super) private_to: Option<String>,
    /// 让下一位角色接着上一轮说，不追加新的用户消息；用于 NPC/bot 连发。
    #[serde(default)]
    pub(super) continue_group: bool,
    /// 前端传入的输出风格/语言注；与导演舞台注合并后进入作者注。
    #[serde(default)]
    pub(super) author_note: Option<String>,
    /// 沿用既有约定群聊 `/impersonate`：随机选一个群成员当当前角色，用群上下文代写玩家下一句，
    /// 结果不落盘，只随 SSE done 返回给前端填输入框。
    #[serde(default)]
    pub(super) impersonate: bool,
    /// 代写附加要求（对应 `/impersonate <提示>`），作为末尾 system 控制提示。
    #[serde(default)]
    pub(super) impersonate_instruction: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedGroupTurn {
    pub(super) speaker_id: String,
    pub(super) speaker: CharacterCard,
    /// 最终生效的悄悄话对象；自动连发会继承上一条私密消息的目标。
    pub(super) private_to: Option<String>,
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
