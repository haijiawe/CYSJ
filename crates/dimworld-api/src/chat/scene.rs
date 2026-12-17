//! 场景状态：地点、在场、最近事件，以及角色对彼此的私有认知。时间与天气
//! 已从叙事面移除，旧字段只为兼容旧会话保留，不再渲染或注入提示词。
//!
//! 状态存在聊天 header 的 `chat_metadata.dimworld_scene_state` /
//! `dimworld_actor_beliefs`。这样分支、导出、恢复都会带着这一场的事实走，
//! 不需要再维护第二份索引。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use dimworld_contract::{ChatStateResponse, ChatStateUpdate};
use dimworld_domain::{ActorBelief, ChatFile, ChatMessage, SceneState};
use dimworld_llm::{ChatRequest, InMessage};
use dimworld_services::ImageRequest;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ApiError;
use crate::ApiState;
use crate::aux_stream::{AuxStreamError, collect_stream};
use crate::{load_optional_character, load_optional_group};

#[path = "scene/extract.rs"]
mod extract;
#[path = "scene/movement.rs"]
mod movement;
#[path = "scene/state.rs"]
mod state;

pub(crate) use extract::*;
pub(crate) use movement::*;
pub(crate) use state::*;

#[cfg(test)]
#[path = "scene/tests.rs"]
mod tests;
